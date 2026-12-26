use super::visual::{Visuals, heights};
use crate::audio::Bank;
use crate::media::{Frame, GUIDE, OLDER, Pool, SLOT, Spec};
use crate::model::*;
use crate::render::between::{Passes, Tween};
use crate::render::blur::{Blur, samples, times};
use crate::render::mask::MaskPainter;
use crate::render::steady::Steady;
use crate::render::*;
use eframe::wgpu;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use wgpu::util::DeviceExt;

mod deep;
mod globe;
mod solid;
mod warm;
use deep::{Deep, Stage, Stand};
pub(super) use globe::wide_enough;
use globe::{Panel, RAW};
use solid::{Lathe, Skin, Solid, full_part};

struct Picture {
    frame: Arc<Frame>,
    tex: [wgpu::Texture; 2],
    bind: wgpu::BindGroup,
}

/// something to draw on the canvas
#[derive(Clone, Copy)]
struct Layer {
    clip: Id,
    u: Uniform,
    blend: Blend,
    from: From,
    /// the clip whose place in space it has, when it stands there
    space: Option<Id>,
}

/// The picture of a layer: straight from its clip, out of one of the stacks, all that a blurred clip was during the
/// frame, or the whole of a transition.
#[derive(Clone, Copy)]
enum From {
    Clip,
    Stack(usize),
    Blur(usize),
    Turn(usize),
    /// what effects make of all that is drawn so far
    Below(usize),
    /// a clip cut out by another track
    Matte(usize),
    /// a layer in space with what light and focus do to it
    Deep(usize),
    /// a flat one somewhere around in a 360° timeline
    Panel(usize),
}

impl From {
    /// It is made when everything below it is drawn, as it needs that or other layers.
    fn is_late(self) -> bool {
        matches!(self, From::Turn(_) | From::Below(_) | From::Matte(_) | From::Deep(_) | From::Panel(_))
    }
}

/// The layers of a clip and those of the track that cuts it.
struct Matted {
    layers: [Vec<Layer>; 2],
    how: Matte,
    /// where the uniforms of both begin
    at: [usize; 2],
}

/// everything `compose` needs to draw a layer, made before it
struct Ready<'a> {
    uniforms: &'a wgpu::BindGroup,
    stacks: &'a [Made],
    /// None for those that are made when their turn has come
    blurred: &'a [Option<Made>],
    moving: &'a [Moving],
    deeps: &'a [Deep],
    adjusts: &'a [Adjust],
    matted: &'a [Matted],
    panels: &'a [Panel],
    turns: &'a [Turn],
    size: (u32, u32),
}

/// a transition: all that is seen of the clip that goes and of the one that comes, and what turns one into the other
#[derive(Clone)]
struct Turn {
    /// the third is the picture some kinds go by
    sides: [Vec<Layer>; 3],
    /// where the uniforms of each begin
    at: [usize; 3],
    look: EffectNow,
    scene: Scene,
}

/// an adjustment layer
struct Adjust {
    clip: Id,
    masks: Vec<MaskNow>,
    effects: Vec<EffectNow>,
    scene: Scene,
    /// how large it is on the canvas, that is how large its mask has to be
    size: (u32, u32),
}

/// a clip that moves while the shutter is open: what to draw at each moment
struct Moving {
    clip: Id,
    from: From,
    samples: Vec<Vec<Uniform>>,
    /// where its uniforms begin
    at: usize,
    /// it belongs to a layer that gets a picture of its own
    alone: bool,
}

/// a texture from the shelf, ready to be drawn
type Made = (wgpu::Texture, wgpu::BindGroup);

/// The last two pictures of a clip that shows what is between them, by decoder, pace of playing and number. While it
/// plays they can be proxies, which must not stay when it stops.
type Pair = (Spec, i64, [(i64, Arc<Frame>); 2]);

/// a clip on its way through its effects
#[derive(Clone)]
struct Stack {
    clip: Id,
    sheet: Sheet,
    /// effects that need earlier pictures, with the textures of those. They come before all others.
    time: Vec<(EffectNow, Vec<Id>)>,
    masks: Vec<MaskNow>,
    effects: Vec<EffectNow>,
    scene: Scene,
}

impl Adjust {
    fn new(u: &Uniform, masks: Vec<MaskNow>, effects: Vec<EffectNow>, look: Look, limit: u32) -> Adjust {
        let (w, h) = (u.origin[2], u.origin[3]);
        let (wide, high) = (u.ax[0].hypot(u.ax[1]), u.ax[2].hypot(u.ax[3]));
        let [x, y] = u.at(0.5, 0.5);
        let scene = Scene {
            rect: [0.0, 0.0, 1.0, 1.0],
            // ponytail: points and masks of effects do not turn with a turned layer, its own masks do
            all: [(x - wide / 2.0) / w, (y - high / 2.0) / h, (x + wide / 2.0) / w, (y + high / 2.0) / h],
            // a canvas height on the layer
            unit: high,
            solid: true,
            time: look.time,
            frame: look.frame,
            seed: look.seed as u32,
            clip: look.clip,
            turn: [1.0; 4],
        };
        let px = |v: f32| (v.round() as u32).clamp(1, limit);
        Adjust { clip: look.clip, masks, effects, scene, size: (px(wide), px(high)) }
    }
}

/// what a stack has to know about its clip
struct Look {
    clip: Id,
    seed: Id,
    /// the picture is a full rectangle without anything transparent
    solid: bool,
    /// it becomes a thick thing, whose edges have to be in the picture
    body: bool,
    time: f32,
    frame: i32,
}

impl Stack {
    /// `u` is where the clip goes, drawn at `scale` times `natural`. `sheet.place` says where the finished texture goes instead.
    fn new(
        u: &Uniform,
        look: Look,
        (scale, natural): (f32, (f32, f32)),
        (masks, effects): (Vec<MaskNow>, Vec<EffectNow>),
        limit: u32,
        split: impl FnOnce(Uniform) -> Vec<Uniform>,
    ) -> Option<Stack> {
        let (mut full, mut room) = (look.solid && !look.body, if look.body { 3.0 / 1080.0 } else { 0.0 });
        for e in &effects {
            full &= !matches!(e.kind.room, Room::Open(_));
            room += e.room(full);
        }
        let sheet = sheet(u, scale, natural, (room, full), limit, split)?;
        let scene = Scene {
            rect: sheet.rect,
            all: sheet.all,
            unit: sheet.unit,
            solid: look.solid,
            time: look.time,
            frame: look.frame,
            seed: look.seed as u32,
            clip: look.clip,
            turn: [1.0; 4],
        };
        Some(Stack { clip: look.clip, sheet, time: vec![], masks, effects, scene })
    }
}

/// The blurred background of a clip: the `shown` part of its picture, so large that it covers the canvas, and how that is
/// drawn. `u` is the clip itself.
fn behind_clip(u: Uniform, [l, t, r, b]: [f32; 4], natural: (f32, f32), e: EffectNow, look: Look, limit: u32) -> Option<(Stack, Uniform)> {
    let canvas = (u.origin[2], u.origin[3]);
    let part = [(r - l) * natural.0, (b - t) * natural.1];
    let k = (canvas.0 / part[0]).max(canvas.1 / part[1]);
    if !k.is_finite() {
        return None;
    }
    // what would hang over the canvas is cut off
    let half = [canvas.0 / k / natural.0 / 2.0, canvas.1 / k / natural.1 / 2.0];
    let mid = [(l + r) / 2.0, (t + b) / 2.0];
    let size = [natural.0 * k, natural.1 * k];
    let clip = Clip::new(look.clip, Kind::Text(TextStyle::default()), 0, 1);
    let mut full = place(&clip, 0.0, &[], (size[0], size[1]), canvas);
    full.crop = [mid[0] - half[0], mid[1] - half[1], mid[0] + half[0], mid[1] + half[1]];
    full.shift(1.0, [(0.5 - mid[0]) * size[0], (0.5 - mid[1]) * size[1]]);
    (full.more, full.texel) = (u.more, u.texel);
    // half of the pixels are enough for something that is blurred
    let stack = Stack::new(&full, look, (0.5 * k, natural), (vec![], vec![EffectNow { mix: 1.0, ..e }]), limit, |u| vec![u])?;
    let placed = stack.sheet.place(&full);
    Some((stack, placed))
}

/// Which clips are cut by which tracks at a frame: track of the clip, the clip, the track that cuts it.
struct Mattes(Vec<(usize, Id, usize)>, Vec<Matte>);

impl Mattes {
    fn new(p: &Project, frame: i64) -> Mattes {
        let mut out = Mattes(vec![], vec![]);
        if p.tracks.iter().all(|t| t.clips.iter().all(|c| c.matte.is_none())) {
            return out;
        }
        for (t, track) in p.tracks.iter().enumerate().filter(|(_, t)| t.kind == TrackKind::Video) {
            let Some(s) = track.showing(frame) else { continue };
            for c in s.leaving.into_iter().chain([s.clip]).map(|i| &track.clips[i]) {
                let by = c.matte.filter(|m| m.track != 0);
                let Some((m, by)) = by.and_then(|m| Some((m, p.tracks.iter().position(|t| t.id == m.track)?))) else { continue };
                // two that cut each other would leave nothing, the first one wins
                if p.tracks[by].kind == TrackKind::Video && !out.leads(by, t) {
                    out.0.push((t, c.id, by));
                    out.1.push(m);
                }
            }
        }
        out
    }
    fn leads(&self, from: usize, to: usize) -> bool {
        // each track once: in a transition two clips can be cut by the same one
        let (mut seen, mut todo) = (HashSet::new(), vec![from]);
        while let Some(t) = todo.pop() {
            if t == to {
                return true;
            }
            if seen.insert(t) {
                todo.extend(self.0.iter().filter(|m| m.0 == t).map(|m| m.2));
            }
        }
        false
    }
    /// The layers of a track, with one instead of all those of a clip that is cut. Clips in a transition are cut before it.
    fn resolve<'a>(
        &self,
        own: &[Layer],
        of: &impl Fn(usize) -> &'a [Layer],
        canvas: (f32, f32),
        (matted, turns, deep): (&mut Vec<Matted>, &mut [Turn], usize),
    ) -> Vec<Layer> {
        let mut all = vec![];
        for own in own.chunk_by(|a, b| a.clip == b.clip) {
            if let [Layer { from: From::Turn(n), .. }] = own {
                for i in 0..2 {
                    let side = std::mem::take(&mut turns[*n].sides[i]);
                    turns[*n].sides[i] = self.resolve(&side, of, canvas, (&mut *matted, &mut *turns, deep));
                }
            }
            // a track that cuts several clips comes by several times, but its own clips are cut once
            let done = matches!(own[0].from, From::Turn(_) | From::Matte(_));
            // a line of tracks that cut each other, with transitions, takes twice as long for each: a file could stop the program
            let Some(i) = self.0.iter().position(|m| m.1 == own[0].clip).filter(|_| !done && deep < 6) else {
                all.extend_from_slice(own);
                continue;
            };
            let mut by = self.resolve(of(self.0[i].2), of, canvas, (&mut *matted, &mut *turns, deep + 1));
            // a layer that only changes others has no shape
            by.retain(|l| !matches!(l.from, From::Below(_)));
            let own_blend = own[0].blend;
            let layers = [own.to_vec(), by].map(|l| l.into_iter().map(|l| Layer { blend: Blend::Normal, ..l }).collect());
            matted.push(Matted { layers, how: self.1[i], at: [0; 2] });
            all.push(Layer {
                clip: own[0].clip,
                u: Uniform::sheet(canvas),
                blend: own_blend,
                from: From::Matte(matted.len() - 1),
                space: own[0].space,
            });
        }
        all
    }
}

pub struct Renderer {
    pub gpu: Gpu,
    pub pool: Pool,
    /// it moves right now: shadows and what is out of focus may be a little rough. Never for an export
    pub quick: bool,
    /// Decoders go on for a canvas of this size while the one that is drawn is smaller for a while: another size for them would
    /// be another decoder, and a third of a second without pictures. Never for an export
    pub footage: Option<(u32, u32)>,
    /// Something in the last picture is not as it will be: nobody has looked for people there yet.
    pub looking: bool,
    /// that size for the timeline that is being drawn
    films: (u32, u32),
    /// playing goes around between these frames, so the other end has to be ready in time
    pub round: Option<(i64, i64)>,
    text: Text,
    /// by clip and canvas size, the preview and `natural` ask for different ones
    texts: HashMap<(Id, u32, u32), (TextStyle, Arc<Frame>)>,
    /// texts that move letter by letter right now, with the boxes of the letters and the font size
    letters: HashMap<Id, (TextStyle, u32, u32, Arc<Frame>, Vec<[f32; 4]>, f32)>,
    /// shapes with the pixels asked for in a canvas height, and how many they got
    shapes: HashMap<Id, (ShapeNow, f32, Arc<Frame>, f32, Option<shape::Finished>)>,
    pictures: HashMap<Id, Picture>,
    pairs: HashMap<Id, Pair>,
    /// made on the side once a clip wants pictures between its frames, drivers take their time with shaders
    passes: Option<Passes>,
    making: Option<std::thread::JoinHandle<Passes>>,
    tweens: HashMap<Id, (Tween, wgpu::BindGroup)>,
    /// made when the first layer is blurred
    blur: Option<Blur>,
    layer: wgpu::RenderPipeline,
    /// the same into a texture for effects, and one that mixes with the picture below. Made when first needed.
    deep: Option<wgpu::RenderPipeline>,
    blender: Option<[wgpu::RenderPipeline; 2]>,
    pub chain: Chain,
    /// made when the first mask is drawn
    masks: Option<MaskPainter>,
    /// the frame drawn last, `natural` means that moment
    now: i64,
    /// The key of the clip whose timeline is being drawn, 0 for the one on the canvas, and the keys of the clips in there.
    inside: u64,
    keys: HashMap<(u64, Id), u64>,
    insides: Insides,
    /// what was drawn in this frame, on the canvas and in all timelines inside
    seen: HashSet<u64>,
    /// how many pixels timelines inside may still take in this frame, and how many may still get their decoders ready
    room: (i64, i32),
    /// what was drawn last has no hole
    full: bool,
    luma: wgpu::RenderPipeline,
    chroma: wgpu::RenderPipeline,
    /// made when the first layer in space needs it
    stage: Option<Stage>,
    /// the same for thick ones, with what is kept of them
    lathe: Option<Lathe>,
    /// for 360° pictures, and what the player shows of one
    globes: Option<[wgpu::RenderPipeline; 2]>,
    seen_around: Option<wgpu::Texture>,
    /// both are being made on the side, with what else a scene in space needs
    building: Option<std::thread::JoinHandle<Building>>,
    basic: Option<std::thread::JoinHandle<warm::Basics>>,
    /// The thread for `basic` or `building` broke down. It is not asked again, what it would have made is made where it is used
    lost: [bool; 2],
    /// hands over its work in small pieces, so that others get to draw between them
    polite: bool,
    skins: HashMap<u64, Skin>,
    /// where in the picture of a clip something is, worked out once
    parts: HashMap<u64, (Arc<Frame>, [f32; 4])>,
    /// how many times something was drawn
    drawn: u64,
    sampler: wgpu::Sampler,
    pub target: wgpu::Texture,
    /// takes the place of `target` for `effect_picture`
    card: Option<wgpu::Texture>,
    nv12: Option<[wgpu::Texture; 2]>,
    /// where pictures that move with the sound listen, the one of the player and the export
    pub sound: Bank,
    /// what no layer covers stays clear and is not black, for files that can be seen through
    pub clear: bool,
    visuals: Visuals,
    pub(super) steady: Steady,
}

type Building = (Option<Stage>, Option<Lathe>, Option<wgpu::RenderPipeline>, Option<MaskPainter>, HashMap<&'static str, chain::Pipes>);

/// pictures per second of the footage on the cards of the library
pub const CARD_RATE: Fps = Fps { num: 12, den: 1 };
/// Keys of clips inside of others begin here. Above are the bits for `OLDER` and the like.
const NESTED: u64 = 1 << (SLOT - 1);
/// Pixels that all timelines inside of one frame can have together, that is 1 GB. A project from a stranger can show the
/// same clip billions of times.
const ROOM: i64 = 250_000_000;
/// This driver shows nothing of textures with two channels, so they get four.
pub(super) static FOUR: AtomicBool = AtomicBool::new(false);
/// the first renderer finds that out
static ASKED: Once = Once::new();

pub fn loses_two_channels() -> bool {
    FOUR.load(Ordering::Relaxed)
}
/// stands for the clip in the numbers of their earlier pictures
const CARD_OLDER: Id = (1 << 40) - 1;

impl Renderer {
    pub fn new(gpu: Gpu) -> Renderer {
        let d = &gpu.device;
        let shader = d.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let uniform = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: None },
            count: None,
        };
        let sampler = wgpu::BindGroupLayoutEntry {
            binding: 2,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let group = |entries: &[_]| d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries });
        let (g0, g1, g2) = (group(&[uniform]), group(&[texture(0), texture(1), sampler]), group(&[texture(0)]));
        let pipe = |groups: &[_], v: &str, f: &str, format, strip: bool| pipe(d, &shader, groups, v, f, format, strip);
        let layer = pipe(&[Some(&g0), Some(&g1)], "layer_v", "layer_f", wgpu::TextureFormat::Rgba8Unorm, true);
        let luma = pipe(&[Some(&g2)], "full_v", "luma_f", wgpu::TextureFormat::R8Unorm, false);
        let chroma = pipe(&[Some(&g2)], "full_v", "chroma_f", wgpu::TextureFormat::Rg8Unorm, false);
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let target = canvas(d, 16, 16, wgpu::TextureFormat::Rgba8Unorm);
        let mut r = Renderer {
            pool: Pool::default(),
            quick: false,
            footage: None,
            looking: false,
            films: (0, 0),
            round: None,
            text: Text::default(),
            texts: HashMap::new(),
            letters: HashMap::new(),
            shapes: HashMap::new(),
            pictures: HashMap::new(),
            pairs: HashMap::new(),
            passes: None,
            making: None,
            tweens: HashMap::new(),
            blur: None,
            layer,
            deep: None,
            blender: None,
            chain: Chain::new(&gpu, sampler.clone()),
            masks: None,
            now: 0,
            inside: 0,
            keys: HashMap::new(),
            insides: Insides::default(),
            seen: HashSet::new(),
            room: (0, 0),
            full: false,
            luma,
            chroma,
            stage: None,
            lathe: None,
            globes: None,
            seen_around: None,
            building: None,
            basic: None,
            lost: [false; 2],
            polite: false,
            skins: HashMap::new(),
            parts: HashMap::new(),
            drawn: 0,
            sampler,
            target,
            card: None,
            nv12: None,
            sound: Bank::default(),
            clear: false,
            visuals: Visuals::default(),
            steady: Steady::default(),
            gpu,
        };
        ASKED.call_once(|| FOUR.store(r.red([102, 240]) == Some(false), Ordering::Relaxed));
        r
    }

    /// Draws a small video picture with these colours. Is it red? None when nothing can be read back.
    pub(super) fn red(&mut self, colours: [u8; 2]) -> Option<bool> {
        let (id, (w, h)) = (Id::MAX, (16, 16));
        let data = [vec![63; 256], colours.repeat(64)].concat();
        self.upload(id, Arc::new(Frame { w, h, rgba: false, data }));
        let plain = Uniform::sheet((w as f32, h as f32));
        let u = Uniform { more: [1.0, 0.0, 0.0, 0.0], ..plain };
        let mut layers = vec![Layer { clip: id, u, blend: Blend::Normal, from: From::Clip, space: None }];
        self.compose(&mut layers, (&[], &[], &mut vec![], &mut []), &mut [], &mut [], &mut [], (w, h));
        self.pictures.remove(&id);
        let gpu = self.gpu.clone();
        let px = self.grab(false).read(&gpu).ok()?;
        let at = (8 * 16 + 8) * 4;
        Some(px[at] > 200 && px[at + 1] < 50 && px[at + 2] < 50)
    }

    /// the frame that is drawn, or was drawn last
    pub(super) fn frame(&self) -> i64 {
        self.now
    }

    pub fn fonts(&self) -> Vec<String> {
        self.text.fonts()
    }

    /// what a style looks like on a canvas of `w` by `h`, for the list of ready ones
    pub fn text_picture(&mut self, s: &TextStyle, w: u32, h: u32) -> Frame {
        self.text.draw(s, w, h)
    }

    /// What decoders and textures of a clip are kept by. A clip inside of another one can be on screen twice, at different
    /// moments, so there it depends on the clips around it. On the canvas it is the id.
    fn key(&mut self, id: Id) -> u64 {
        if self.inside == 0 {
            return id;
        }
        let new = NESTED + self.keys.len() as u64;
        *self.keys.entry((self.inside, id)).or_insert(new)
    }

    fn text_frame(&mut self, key: u64, s: &TextStyle, size: (u32, u32), sharp: f32) -> Arc<Frame> {
        let h = (size.1 as f32 * sharp) as u32;
        let w = (size.0 as f32 * sharp) as u32;
        if let Some(t) = self.texts.get(&(key, w, h)).filter(|t| t.0 == *s) {
            return t.1.clone();
        }
        let f = Arc::new(self.text.draw(s, w, h));
        self.texts.insert((key, w, h), (s.clone(), f.clone()));
        f
    }

    fn shape(&mut self, id: Id, now: ShapeNow, unit: f32) -> (Arc<Frame>, f32) {
        let made = match self.shapes.remove(&id) {
            Some(old) if (&old.0, old.1) == (&now, unit) => old,
            old => {
                let mut kept = old.and_then(|o| o.4);
                let (f, real) = shape::draw(&now, unit, &mut kept);
                (now, unit, f, real, kept)
            }
        };
        let out = (made.2.clone(), made.3);
        self.shapes.insert(id, made);
        out
    }

    /// size at 100% scale on the project canvas
    pub fn natural(&mut self, p: &Project, c: &Clip) -> (f32, f32) {
        match &c.kind {
            Kind::Media(_) => fit_of(p, c, (p.w as f32, p.h as f32)),
            Kind::Visual(v) => v.size((p.w as f32, p.h as f32)),
            Kind::Controller | Kind::Camera(_) | Kind::Light(_) => (p.h as f32 * 0.15, p.h as f32 * 0.15),
            Kind::Material(_) => (p.w as f32, p.h as f32),
            Kind::Shape(_) => {
                let now = c.shape_at((self.now - c.start) as f64, p.w as f32 / p.h as f32);
                now.map_or((1.0, 1.0), |s| s.size().map(|x| x * p.h as f32).into())
            }
            Kind::Adjust => (p.w as f32, p.h as f32),
            Kind::Text(_) => {
                let k = p.h as f32 / 540.0;
                let Some(s) = c.style((self.now - c.start) as f64) else { return (1.0, 1.0) };
                let f = self.text_frame(c.id, &s, ((p.w as f32 / k) as u32, 540), 1.0);
                (f.w as f32 * k, f.h as f32 * k)
            }
        }
    }

    /// Where the cursor can stand in the words of a clip, in parts of its picture.
    pub fn places(&mut self, p: &Project, c: &Clip) -> Vec<Caret> {
        let Some(s) = c.style((self.now - c.start) as f64) else { return vec![] };
        self.text.places(&s, (p.w as f32 / p.h as f32 * 540.0) as u32, 540)
    }

    /// How far down in its picture a clip ends, as a part of its height: below the letters of a text there is empty room.
    pub fn ground(&mut self, p: &Project, c: &Clip) -> f32 {
        let Some(s) = c.style((self.now - c.start) as f64) else { return 1.0 };
        let f = self.text_frame(c.id, &s, ((p.w as f32 / p.h as f32 * 540.0) as u32, 540), 1.0);
        let row = f.w as usize * 4;
        let last = f.data.chunks_exact(row.max(1)).take(f.h as usize).rposition(|r| r.iter().skip(3).step_by(4).any(|a| *a > 127));
        last.map_or(1.0, |y| (y + 1) as f32 / f.h as f32)
    }

    /// Draw one frame of the project into `target`. False when some pictures were not ready.
    pub fn draw(&mut self, p: &Project, frame: i64, size: (u32, u32), wait: bool) -> bool {
        (self.now, self.inside, self.room) = (frame, 0, (ROOM, 256));
        self.seen.clear();
        self.looking = false;
        self.films = self.footage.unwrap_or(size);
        self.chain.quick = self.quick;
        self.pool.turn_page();
        let ready = self.scene(p, frame, size, wait);
        if !wait {
            self.pool.thin_out();
        }
        // textures and text of clips that left the screen
        let seen = |id: &u64| self.seen.contains(id);
        self.pictures.retain(|id, _| seen(id));
        self.letters.retain(|id, _| seen(id));
        self.shapes.retain(|id, _| seen(id));
        self.pairs.retain(|id, _| seen(id));
        self.tweens.retain(|id, _| seen(id));
        self.parts.retain(|id, _| seen(id));
        self.skins.retain(|id, _| seen(id));
        if self.texts.len() > 200 {
            self.texts.retain(|t, _| seen(&t.0));
        }
        ready
    }

    /// The picture of a compound clip: what its timeline shows at frame `k` of the clip, on a clear canvas as large as the clip
    /// will be. It becomes the picture `to`. None when there is nothing, else whether it is complete.
    #[allow(clippy::too_many_arguments)]
    fn nested(&mut self, p: &Project, c: &Clip, (key, to): (u64, u64), k: i64, canvas_px: (f32, f32), wait: bool) -> Option<bool> {
        let m = p.media_of(c)?;
        let (n, q) = (p.frame_inside(c, m, k)?, self.insides.of(p, m)?);
        let size = self.size_inside(p, c, m, canvas_px);
        self.room.0 -= size.0 as i64 * size.1 as i64;
        if self.room.0 < 0 {
            return None;
        }
        let old = self.pictures.remove(&to).map(|p| p.tex[0].clone());
        let old = old.filter(|t| (t.width(), t.height()) == size && t.usage().contains(wgpu::TextureUsages::RENDER_ATTACHMENT));
        let new = old.unwrap_or_else(|| canvas(&self.gpu.device, size.0, size.1, wgpu::TextureFormat::Rgba8Unorm));
        let mine = std::mem::replace(&mut self.target, new);
        let was = self.enter(key, c.rate(k as f64, p.fps), wait);
        let now = std::mem::replace(&mut self.now, n);
        let films = self.size_inside(p, c, m, (self.films.0 as f32, self.films.1 as f32));
        let films = std::mem::replace(&mut self.films, films);
        let ready = self.scene(&q, n, size, wait);
        (self.now, self.films) = (now, films);
        self.leave(was);
        let tex = std::mem::replace(&mut self.target, mine);
        self.drawn(to, tex, !self.full);
        Some(ready)
    }

    fn size_inside(&self, p: &Project, c: &Clip, m: &Media, canvas_px: (f32, f32)) -> (u32, u32) {
        material::size(fit(m.w as f32, m.h as f32, canvas_px), detail(p, c), self.gpu.device.limits().max_texture_dimension_2d)
    }

    /// From here on everything belongs to the timeline in this clip. `rate` is how fast that one goes by, below zero backwards.
    fn enter(&mut self, key: u64, rate: f64, wait: bool) -> (u64, i64, Option<(i64, i64)>) {
        let was = (self.inside, self.pool.step, self.round.take());
        self.inside = key;
        self.pool.step = match was.1 {
            _ if rate.abs() < 1e-6 => 0,
            // an export stands still for the decoders, but they have to know when it goes backwards
            s if wait => {
                if rate < 0.0 {
                    -1
                } else {
                    s.max(0)
                }
            }
            s => s * rate.signum() as i64 * rate.abs().round().max(1.0) as i64,
        };
        was
    }
    fn leave(&mut self, was: (u64, i64, Option<(i64, i64)>)) {
        (self.inside, self.pool.step, self.round) = was;
    }

    /// Start the decoders of a clip before it is on screen, for its frame `k`.
    fn prepare(&mut self, p: &Project, c: &Clip, k: i64, size: (u32, u32), wait: bool) {
        let Some(m) = p.media_of(c).filter(|m| m.video) else { return };
        let key = self.key(c.id);
        if !m.is_line() {
            let l = pick(p, c, m, size, k);
            self.pool.rate = Some(l.rate);
            return self.pool.prepare(key, &l.spec, l.k);
        }
        self.room.1 -= 1;
        let (Some(n), Some(q), true) = (p.frame_inside(c, m, k), self.insides.of(p, m), self.room.1 >= 0) else { return };
        let size = self.size_inside(p, c, m, (size.0 as f32, size.1 as f32));
        let was = self.enter(key, c.rate(k as f64, p.fps), wait);
        for t in q.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hide) {
            for i in t.showing(n).into_iter().flat_map(|s| s.leaving.into_iter().chain([s.clip])) {
                self.prepare(&q, &t.clips[i], n - t.clips[i].start, size, wait);
            }
        }
        self.leave(was);
    }

    /// Give up decoders of clips that are far from this frame, `secs` after they were seen.
    pub fn close_far(&mut self, p: &Project, frame: i64, secs: f64) {
        (self.inside, self.room.1) = (0, 10_000);
        let mut near = HashSet::new();
        self.near(p, (frame - (secs * p.fps.f64()) as i64, frame + (2.0 * p.fps.f64()) as i64), &mut near);
        self.pool.keep_only(&near);
    }
    fn near(&mut self, p: &Project, (from, to): (i64, i64), out: &mut HashSet<u64>) {
        for c in p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.start <= to && c.end() >= from) {
            let key = self.key(c.id);
            out.insert(key);
            let Some(m) = p.media_of(c).filter(|m| m.is_line()) else { continue };
            self.room.1 -= 1;
            let (Some(q), true) = (self.insides.of(p, m), self.room.1 >= 0) else { continue };
            // with keyframes for the time it can be anywhere
            let ends = if c.remapped() { c.part(p.fps).into() } else { [from, to].map(|t| c.moment((t - c.start) as f64, p.fps)) };
            let [a, b] = ends.map(|s| (s * q.fps.f64()) as i64);
            let was = std::mem::replace(&mut self.inside, key);
            self.near(&q, (a.min(b) - 1, a.max(b) + 1), out);
            self.inside = was;
        }
    }

    /// Draw a timeline into `target`, and first of all everything that lies in its compound clips.
    fn scene(&mut self, p: &Project, frame: i64, size: (u32, u32), wait: bool) -> bool {
        let canvas_px = (size.0 as f32, size.1 as f32);
        let mut ready = true;
        let mut layers: Vec<Layer> = vec![];
        let mut stacks: Vec<Stack> = vec![];
        let mut moving: Vec<Moving> = vec![];
        let mut turns: Vec<Turn> = vec![];
        let mut adjusts: Vec<Adjust> = vec![];
        let mut stands: HashMap<Id, Stand> = HashMap::new();
        let mut deeps: Vec<Deep> = vec![];
        let mut panels: Vec<Panel> = vec![];
        if self.passes.is_none() && p.tracks.iter().flat_map(|t| &t.clips).any(|c| c.between != Between::Repeat) {
            let d = self.gpu.device.clone();
            let making = self.making.take().unwrap_or_else(|| std::thread::spawn(move || Passes::new(&d)));
            if wait || making.is_finished() {
                self.passes = making.join().ok();
            } else {
                self.making = Some(making);
            }
        }
        let limit = self.gpu.device.limits().max_texture_dimension_2d;
        let mut mattes = Mattes::new(p, frame);
        mattes.0.iter_mut().for_each(|m| m.1 = self.key(m.1));
        let used = |i: usize| mattes.0.iter().any(|m| m.2 == i);
        let video: Vec<(usize, &Track)> =
            p.tracks.iter().enumerate().filter(|(i, t)| t.kind == TrackKind::Video && (!t.hide || used(*i))).collect();
        // which layers came from which track
        let mut spans = vec![];

        for (n, track) in &video {
            spans.push((*n, layers.len()));
            // open the next clip early, so the cut to it does not wait for a decoder
            let step = self.pool.step;
            let next = if step < 0 {
                // backwards a clip shows up first where the transition out of it ends
                track.clips.iter().enumerate().rev().find_map(|(i, c)| {
                    let end = c.end() + track.tail(i);
                    (end <= frame && !c.off).then_some((c, frame - end, end - 1 - c.start))
                })
            } else {
                // and forwards where the transition into it begins
                let from = |i: usize| track.clips[i].start - track.lead(i);
                let i = track.clips.partition_point(|c| c.start <= frame);
                (i..track.clips.len())
                    .find(|i| from(*i) > frame && !track.clips[*i].off)
                    .map(|i| (&track.clips[i], from(i) - frame, -track.lead(i)))
            };
            if (wait || step != 0)
                && let Some((n, away, k)) = next
                && away < p.fps.f64() as i64 * step.abs().max(1)
            {
                self.prepare(p, n, k, self.films, wait);
            }
            // the last frame before it goes around, and the first one after
            let jump = self.round.map(|(from, to)| if step < 0 { (frame - from, to - 1) } else { (to - 1 - frame, from) });
            if let Some((_, to)) = jump.filter(|(away, _)| step != 0 && (0..p.fps.f64() as i64 * step.abs()).contains(away))
                && let Some(s) = track.showing(to)
            {
                for c in s.leaving.into_iter().chain([s.clip]).map(|i| &track.clips[i]) {
                    if let Some(m) = p.media_of(c).filter(|m| m.video && !m.is_line()) {
                        let key = self.key(c.id);
                        self.pool.prepare_again(key, &spec(p, c, m, self.films), to - c.start);
                    }
                }
            }
            let Some(showing) = track.showing(frame) else { continue };
            let mut sides = [vec![], vec![], vec![]];

            for i in showing.leaving.into_iter().chain([showing.clip]) {
                let (c, leaving) = (&track.clips[i], i != showing.clip);
                let key = self.key(c.id);
                let t = (frame - c.start) as f64;
                let tail = track.tail(i);
                // ponytail: a text whose size or colour moves is painted anew for every frame, on the processor
                let leads = self.leads(p, c).waiting(wait);
                let now = leads.live(p, c, t);
                let style = now.style(t);
                let mut between = None;
                let globe = now.globe_at(t);
                let mut effects = now.effects_at(t);
                let line = p.media_of(c).is_some_and(|m| m.is_line());
                // before the picture of now, so the decoder only has to go forwards
                ready &= self.steady.tell(p, track, i, t, &mut effects, wait);
                self.looking |= !super::people::tell(p, track, i, frame - c.start, &mut effects);
                let older = self.older(p, c, key, &mut effects, frame, size, wait, &mut ready);
                let (pic, natural) = match &c.kind {
                    Kind::Text(s) => {
                        let s = style.as_deref().unwrap_or(s);
                        let sharp = detail(p, c).clamp(0.5, 4.0);
                        let f = self.text_frame(key, s, size, sharp);
                        let n = (f.w as f32 / sharp, f.h as f32 / sharp);
                        (Some(f), n)
                    }
                    Kind::Visual(v) => {
                        let natural = v.size(canvas_px);
                        let px = |x: f32| ((x * detail(p, c).clamp(0.25, 4.0)) as u32).clamp(4, limit);
                        ready &= self.visual(p, key, v, frame, (px(natural.0), px(natural.1)), wait);
                        (self.pictures.get(&key).map(|p| p.frame.clone()), natural)
                    }
                    Kind::Controller | Kind::Camera(_) | Kind::Light(_) => continue,
                    Kind::Material(_) => {
                        let Some(now) = now.material_at(t) else { continue };
                        let run = t as i64 + c.done;
                        // One colour is the same however large it is, and a floor in space is five times as large as the canvas. A flat
                        // one stays as it always was, to the bit
                        let px = if c.space.is_some() && now.kind.key == "mat_solid" {
                            (16, 16)
                        } else {
                            material::size(canvas_px, detail(p, c), self.gpu.device.limits().max_texture_dimension_2d)
                        };
                        self.material(key, &now, (p.fps.secs(run), run), px);
                        (self.pictures.get(&key).map(|p| p.frame.clone()), canvas_px)
                    }
                    Kind::Shape(_) => {
                        let Some(now) = now.shape_at(t, canvas_px.0 / canvas_px.1) else { continue };
                        let sharp = detail(p, c).clamp(0.5, 4.0);
                        let (f, unit) = self.shape(key, now, canvas_px.1 * sharp);
                        let k = canvas_px.1 / unit;
                        let n = (f.w as f32 * k, f.h as f32 * k);
                        (Some(f), n)
                    }
                    Kind::Adjust => (Some(Arc::new(Frame { w: size.0, h: size.1, rgba: true, data: vec![] })), canvas_px),
                    Kind::Media(_) if line => {
                        let Some(right) = self.nested(p, c, (key, key), frame - c.start, canvas_px, wait) else { continue };
                        ready &= right;
                        (self.pictures.get(&key).map(|p| p.frame.clone()), fit_of(p, c, canvas_px))
                    }
                    Kind::Media(_) => {
                        let Some(m) = p.media_of(c).filter(|m| m.video) else { continue };
                        let l = pick(p, c, m, self.films, frame - c.start);
                        if m.loops {
                            // all of it stays, or a decoder would have to start each time around
                            let all = l.spec.frame_bytes() as f64 * (m.dur * l.spec.fps.f64() + 16.0);
                            self.pool.keep = self.pool.keep.max(all.min(5e8) as usize);
                        }
                        self.pool.rate = Some(l.rate);
                        let (f, right) = match l.mix {
                            None => self.pool.get(key, &l.spec, l.k, wait),
                            Some((x, next)) => {
                                let (mut pair, mut right) = self.pair(key, &l, next, wait);
                                if self.passes.is_none() {
                                    (pair, right) = (Err(pair.map_or_else(|f| f, |p| Some(p[0].clone()))), false);
                                }
                                // while it plays the quick way has to do
                                let how = if step != 0 && !wait { Between::Blend } else { c.between };
                                between = pair.as_ref().ok().map(|p| (p.clone(), x, how));
                                (pair.map_or_else(|f| f, |p| Some(p[0].clone())), right)
                            }
                        };
                        ready &= right;
                        match (globe.as_ref(), f) {
                            (Some(g), Some(f)) => {
                                let kind = if between.is_some() { 3.0 } else { f.rgba as u8 as f32 };
                                let wide = (f.w, f.h);
                                self.seen.insert(key | RAW);
                                self.source(key | RAW, f, between.take());
                                let px = material::size(canvas_px, detail(p, c), limit);
                                self.globe(key, g, (kind, wide), px);
                                (self.pictures.get(&key).map(|p| p.frame.clone()), canvas_px)
                            }
                            (_, f) => (f, fit(m.w as f32, m.h as f32, canvas_px)),
                        }
                    }
                };
                let Some(pic) = pic else { continue };
                let kind = match () {
                    _ if c.material().is_some() || line || globe.is_some() => 3.0 - pic.rgba as u8 as f32,
                    _ if c.kind == Kind::Adjust => 4.0,
                    _ if c.shape().is_some() => 2.0,
                    _ if pic.rgba => 1.0,
                    // what was made of two video pictures has nothing transparent either
                    _ if between.is_some() => 3.0,
                    _ => 0.0,
                };
                let texels = [pic.w as f32, pic.h as f32, 1.0, 0.0];
                let k = canvas_px.1 / p.h as f32;
                let carried = |t: f64| carry(p, c, (natural.0 / k, natural.1 / k), c.start as f64 + t, &leads);
                // where it is at a moment, for motion blur also between two frames
                let spot = |t: f64| {
                    let (c, clip) = (&*leads.live(p, c, t), c);
                    let poses = c.poses(t, tail, p.fps);
                    let (mut u, world) = if c.space.is_some() {
                        let at = c.start as f64 + t;
                        let by = carry_in_space(p, clip, (natural.0 / k, natural.1 / k), at, &leads);
                        let to = (eye(p, at, canvas_px, &leads), by.map(|m| m.on(k as f64)));
                        place_in(c, t, &poses, natural, canvas_px, Some(&to))
                    } else {
                        (place(c, t, &poses, natural, canvas_px), None)
                    };
                    if world.is_none() {
                        carried(t).into_iter().for_each(|m| m.put(&mut u, k));
                    }
                    // after its end, under a transition, it stays as dark as it was faded
                    u.more[0] *= c.fade((t + 0.5).min(c.len as f64 - 0.5));
                    u.more[1] = kind;
                    u.texel = texels;
                    u.texel[3] = world.is_some() as u8 as f32;
                    u.texel[2] = u.shrink();
                    (u, world)
                };
                let whole = |t: f64| spot(t).0;
                let mut pic = pic;
                let mut letters = None;
                if let Some(s) = style.as_deref().filter(|_| c.moves_letters(t, tail)) {
                    let sharp = detail(p, c).clamp(0.5, 4.0);
                    let (w, h) = ((size.0 as f32 * sharp) as u32, (size.1 as f32 * sharp) as u32);
                    if self.letters.get(&key).is_none_or(|l| (&l.0, l.1, l.2) != (s, w, h)) {
                        let l = self.text.letters(s, w, h);
                        self.letters.insert(key, (s.clone(), w, h, Arc::new(l.frame), l.boxes, l.size));
                    }
                    pic = self.letters[&key].3.clone();
                    letters = Some((s.back, &self.letters[&key]));
                }
                // one picture, or all the letters of a text
                let split = |u: Uniform, t: f64| {
                    let Some((back, l)) = letters else { return vec![u] };
                    let mut out = vec![];
                    if let Some(back) = back {
                        let a = back[3] as f32 / 255.0;
                        let fill = [0, 1, 2].map(|i| back[i] as f32 / 255.0 * a);
                        // it has to be there before the letters are
                        let x = ((t as f32 + 0.5) / (p.fps.f64() as f32 * 0.2))
                            .min((c.len as f32 + tail as f32 - t as f32 - 0.5) / (p.fps.f64() as f32 * 0.2));
                        let mut b = u;
                        b.more[0] *= x.clamp(0.0, 1.0);
                        b.fill = [fill[0], fill[1], fill[2], a];
                        out.push(b);
                    }
                    for (i, part) in l.4.iter().enumerate().filter(|(_, b)| b[0] < b[2]) {
                        let poses = c.letter(t, tail, p.fps, i, l.4.len());
                        out.push(u.letter(i, *part, &poses, (l.3.w as f32, l.3.h as f32), l.5));
                    }
                    out
                };

                let body = now.body_at(t);
                let run = t as i64 + c.done;
                let look = Look {
                    clip: key,
                    seed: if c.seed == 0 { c.id } else { c.seed },
                    solid: !pic.rgba && c.masks_at(t).is_empty(),
                    body: body.is_some(),
                    time: p.fps.secs(run) as f32,
                    frame: run as i32,
                };
                let (behind, effects): (Vec<_>, Vec<_>) = effects.into_iter().partition(|e| e.kind.key == BACKDROP);
                if c.kind == Kind::Adjust {
                    if effects.is_empty() && c.blend == Blend::Normal {
                        continue; // the picture over itself
                    }
                    let mut u = whole(t);
                    // It has no picture that could go anywhere, so with any transition it fades. Both would be at work half way.
                    if let Some((x, _)) = showing.turn {
                        u.more[0] *= if leaving { 1.0 - x } else { x };
                    }
                    layers.push(Layer { clip: key, u, blend: c.blend, from: From::Below(adjusts.len()), space: None });
                    adjusts.push(Adjust::new(&u, now.masks_at(t), effects, look, limit));
                    ready &= leads.heard();
                    continue;
                }
                if let Some(e) = behind.into_iter().next().filter(|_| matches!(c.kind, Kind::Media(_))) {
                    let look =
                        Look { clip: key, seed: c.id, solid: !pic.rgba, body: false, time: p.fps.secs(run) as f32, frame: run as i32 };
                    let mut u = whole(t);
                    u.more[0] *= e.mix;
                    let shown = u.crop;
                    if let Some((stack, u)) = behind_clip(u, shown, natural, e, look, limit) {
                        let side = if showing.turn.is_some() { &mut sides[!leaving as usize] } else { &mut layers };
                        side.push(Layer { clip: key, u, blend: Blend::Normal, from: From::Stack(stacks.len()), space: None });
                        stacks.push(stack);
                    }
                }
                // In a 360° timeline what is flat stands somewhere around, or it would be bent. Backgrounds are all around by themselves
                let whole_globe = globe.as_ref().is_some_and(|g| g.get("view") == WHOLE);
                let posted = p.globe && !whole_globe && c.space.is_none() && c.material().is_none();
                // ponytail: no motion blur there
                let (shutter, end) = (if posted { 0.0 } else { c.shutter.unwrap_or(p.shutter) }, (c.len + tail) as f64);
                let mid = whole(t).at(0.5, 0.5);
                let mut show = |from: From, mut samples: Vec<Vec<Uniform>>| {
                    let (boxes, from) = if samples.len() == 1 {
                        (samples.remove(0), from)
                    } else {
                        moving.push(Moving { clip: key, from, samples, at: 0, alone: false });
                        (vec![Uniform::sheet(canvas_px)], From::Blur(moving.len() - 1))
                    };
                    let side = if showing.turn.is_some() { &mut sides[!leaving as usize] } else { &mut layers };
                    let space = c.space.map(|_| key);
                    if posted {
                        let flat = boxes.into_iter().map(|u| Layer { clip: key, u, blend: Blend::Normal, from, space: None }).collect();
                        side.push(Layer {
                            clip: key,
                            u: Uniform::sheet(canvas_px),
                            blend: c.blend,
                            from: From::Panel(panels.len()),
                            space: None,
                        });
                        panels.push(Panel::new(flat, mid, canvas_px));
                        return;
                    }
                    side.extend(boxes.into_iter().map(|u| Layer { clip: key, u, blend: c.blend, from, space }));
                };
                // for shadows, and what is in front of what
                let mut stand = |from: From, flat: &dyn Fn(Uniform) -> Vec<Uniform>| {
                    let (u, Some(world)) = spot(t) else { return };
                    let boxes = flat(Uniform {
                        ax: [1.0, 0.0, 0.0, 1.0],
                        origin: [0.0, 0.0, u.origin[2], u.origin[3]],
                        depth: [0.0, 0.0, 1.0, 0.0],
                        ..u
                    });
                    stands
                        .insert(key, Stand { world, space: c.space.unwrap_or_default(), clip: key, from, boxes, other: None, solid: None });
                };

                let masks = now.masks_at(t);
                // letters that mix with the picture below have to become one picture first, they overlap
                if body.is_none()
                    && effects.is_empty()
                    && older.is_empty()
                    && masks.is_empty()
                    && (letters.is_none() || c.blend == Blend::Normal)
                {
                    show(From::Clip, samples(shutter, t, end, |t| split(whole(t), t)));
                    stand(From::Clip, &|u| split(u, t));
                    ready &= leads.heard();
                    self.source(key, pic, between);
                    continue;
                }
                let plain = effects.is_empty() && older.is_empty() && masks.is_empty() && letters.is_none() && between.is_none();
                // a floor of one colour that ends softly has nothing in it that needs many pixels, and it can be very large
                let soft = !masks.is_empty() && masks.iter().all(|m| m.feather >= 0.1);
                let plenty = soft && effects.is_empty() && body.is_none() && c.material().is_some_and(|m| m.kind == "mat_solid");
                let Some(mut stack) = Stack::new(
                    &whole(t),
                    look,
                    (
                        sharpness(c, &now, t)
                            * if plenty { 0.05 } else { 1.0 }
                            * if c.space.is_some() {
                                close(&whole(t), natural, now.scales(t).into_iter().fold(0.0, f32::max))
                            } else {
                                carried(t).map_or(1.0, |m| m.size())
                            },
                        natural,
                    ),
                    (masks, effects),
                    limit,
                    |u| split(u, t),
                ) else {
                    continue;
                };
                stack.time = older;
                if let Some(body) = body {
                    // Both have the same places. Who has no such effect is his own shape
                    let mut shape = stack.clone();
                    shape.effects.retain(|e| !e.kind.goes_around());
                    let own = shape.effects.len() < stack.effects.len();
                    let from = [stacks.len(), stacks.len() + own as usize];
                    let ends = |t: f64| vec![stack.sheet.place(&whole(t))];
                    let ways = times(shutter, t, end, &ends).into_iter().filter_map(|t| {
                        let at = c.start as f64 + t;
                        Some((eye(p, at, canvas_px, &leads), spot(t).1?))
                    });
                    let ways: Vec<_> = ways.collect();
                    let u = whole(t);
                    stand(From::Stack(stacks.len()), &|u| vec![stack.sheet.place(&u)]);
                    if let (false, Some(s)) = (ways.is_empty() || u.more[0] <= 0.0, stands.get_mut(&key)) {
                        // only what stays the same as long as its picture does
                        let print = (plain && !pic.data.is_empty()).then(|| {
                            let parts = stack.sheet.parts.iter().flat_map(|u| bytemuck::bytes_of(u).to_vec()).collect();
                            (Arc::as_ptr(&pic) as usize, parts)
                        });
                        let full = if plain && !c.flip_h && !c.flip_v {
                            let old = self.parts.remove(&key).filter(|p| Arc::ptr_eq(&p.0, &pic));
                            let old = old.unwrap_or_else(|| (pic.clone(), full_part(&pic)));
                            self.parts.insert(key, old.clone());
                            stack.sheet.inside(old.1)
                        } else {
                            [0.0, 0.0, 1.0, 1.0]
                        };
                        let space = c.space.unwrap_or_default();
                        let solid = Arc::new(Solid::new(key, (from, &stack.sheet), &u, ways, full, body, space, print));
                        let deep = Deep::alone(&solid, size, self.quick);
                        let mut on = deep.sheet(canvas_px);
                        on.more[0] = u.more[0];
                        s.solid = Some(solid);
                        let side = if showing.turn.is_some() { &mut sides[!leaving as usize] } else { &mut layers };
                        side.push(Layer { clip: key, u: on, blend: c.blend, from: From::Deep(deeps.len()), space: Some(key) });
                        deeps.push(deep);
                    }
                    ready &= leads.heard();
                    stacks.push(stack);
                    stacks.extend(own.then_some(shape));
                    self.source(key, pic, between);
                    continue;
                }
                show(From::Stack(stacks.len()), samples(shutter, t, end, |t| vec![stack.sheet.place(&whole(t))]));
                stand(From::Stack(stacks.len()), &|u| vec![stack.sheet.place(&u)]);
                ready &= leads.heard();
                stacks.push(stack);
                self.source(key, pic, between);
            }

            let c = &track.clips[showing.clip];
            let key = self.key(c.id);
            let Some((x, gone)) = showing.turn else { continue };
            if sides.iter().all(|s| s.is_empty()) {
                continue;
            }
            let (Some(t), Some(look)) = (&c.trans, c.trans_now()) else { continue };
            let scene = Scene {
                time: p.fps.secs(gone) as f32,
                frame: gone as i32,
                seed: if c.seed == 0 { c.id } else { c.seed } as u32,
                clip: key,
                ..Scene::of_turn(size, t.at(x), x)
            };
            if let Some(m) = t.picture.filter(|_| t.kind().picture).and_then(|id| p.media(id)).filter(|m| m.video && !m.is_line()) {
                // a video is played once from its start to its end, however long the transition is
                let guide = key | GUIDE;
                let (before, after) = track.around(showing.clip);
                let mut film = Clip::new(guide, Kind::Media(m.id), 0, before + after);
                film.speed = (m.dur / p.fps.secs(before + after)).max(0.01);
                let (f, right) = self.pool.get(guide, &spec(p, &film, m, self.films), gone, wait);
                ready &= right;
                if let Some(f) = f {
                    // it covers the canvas
                    let (w, h) = (canvas_px.0 / m.w.max(1) as f32, canvas_px.1 / m.h.max(1) as f32);
                    let natural = [m.w, m.h].map(|x| x as f32 * w.max(h));
                    let mut u = place(&film, 0.0, &[], (natural[0], natural[1]), canvas_px);
                    u.more[1] = f.rgba as u8 as f32;
                    u.texel = [f.w as f32, f.h as f32, 1.0, 0.0];
                    self.upload(guide, f);
                    sides[2].push(Layer { clip: guide, u, blend: Blend::Normal, from: From::Clip, space: None });
                }
            }
            // the mode of the clip one sees more of
            let more = if x < 0.5 { showing.leaving.unwrap_or(showing.clip) } else { showing.clip };
            let blend = track.clips[more].blend;
            // it is in space where that one is, and both throw their shadows
            let both = [showing.leaving, Some(showing.clip)].map(|i| i.map(|i| self.key(track.clips[i].id)));
            for (id, much) in both.into_iter().zip([1.0 - x, x]) {
                id.and_then(|id| stands.get_mut(&id)).into_iter().flat_map(|s| &mut s.boxes).for_each(|b| b.more[0] *= much);
            }
            let space = Some(self.key(track.clips[more].id)).filter(|id| stands.contains_key(id));
            if let Some(s) = space.and_then(|id| stands.get_mut(&id)) {
                s.other = both.into_iter().flatten().find(|id| Some(*id) != space);
            }
            layers.push(Layer { clip: key, u: Uniform::sheet(canvas_px), blend, from: From::Turn(turns.len()), space });
            turns.push(Turn { sides, at: [0; 3], look, scene });
        }
        let drawn = layers.iter().chain(turns.iter().flat_map(|t| t.sides.iter().flatten())).map(|l| l.clip);
        let older = stacks.iter().flat_map(|s| &s.time).flat_map(|t| &t.1).copied();
        self.seen.extend(drawn.chain(older));
        let mut matted = vec![];
        let showing = video.iter().filter_map(|(n, t)| Some((*n, *t, t.showing(frame)?)));
        let showing = showing.flat_map(|(n, t, s)| s.leaving.into_iter().chain([s.clip]).map(move |i| (n, t, i)));
        let cutting: HashSet<Id> = showing.filter(|(n, _, i)| p.cuts(*n, *i)).map(|(_, t, i)| self.key(t.clips[i].id)).collect();
        if !mattes.0.is_empty() || !cutting.is_empty() {
            let of = |i: usize| spans.iter().position(|s| s.0 == i).map(|s| spans[s].1..spans.get(s + 1).map_or(layers.len(), |s| s.1));
            let of = |i: usize| of(i).map_or(&[][..], |r| &layers[r]);
            let mut all = vec![];
            for (n, _) in video.iter().filter(|t| !t.1.hide) {
                let mut own = of(*n).to_vec();
                own.retain_mut(|l| {
                    let From::Turn(k) = l.from else { return !cutting.contains(&l.clip) };
                    if turns[k].sides[..2].iter().flatten().any(|l| cutting.contains(&l.clip)) {
                        // between one that cuts and one that does not: that one comes or goes alone, what cuts needs both
                        let mut t = turns[k].clone();
                        t.sides[..2].iter_mut().for_each(|s| s.retain(|l| !cutting.contains(&l.clip)));
                        turns.push(t);
                        l.from = From::Turn(turns.len() - 1);
                    }
                    let From::Turn(k) = l.from else { return false };
                    turns[k].sides[..2].iter().any(|s| !s.is_empty())
                });
                all.extend(mattes.resolve(&own, &of, canvas_px, (&mut matted, &mut turns, 0)));
            }
            layers = all;
        }
        let mut deeps = self.in_space(p, frame, size, &mut layers, &stands, &mut moving, deeps);
        self.compose(&mut layers, (&stacks, &adjusts, &mut matted, &mut panels), &mut moving, &mut turns, &mut deeps, size);
        self.full = layers.iter().any(|l| covers(l, &turns, canvas_px));
        ready
    }

    /// Draw these layers into `target`, the first one at the bottom.
    fn compose(
        &mut self,
        layers: &mut Vec<Layer>,
        (stacks, adjusts, matted, panels): (&[Stack], &[Adjust], &mut Vec<Matted>, &mut [Panel]),
        moving: &mut [Moving],
        turns: &mut [Turn],
        deeps: &mut [Deep],
        size: (u32, u32),
    ) {
        // nothing to see, nothing to do
        layers.retain(|l| l.u.more[0] > 0.0);
        let groups = turns.iter_mut().flat_map(|t| &mut t.sides).chain(deeps.iter_mut().flat_map(|d| &mut d.lists));
        groups.for_each(|s| s.retain(|l| l.u.more[0] > 0.0));

        let d = &self.gpu.device;
        if self.target.width() != size.0 || self.target.height() != size.1 {
            self.target = canvas(d, size.0, size.1, wgpu::TextureFormat::Rgba8Unorm);
            self.nv12 = None;
        }
        for l in layers.iter_mut() {
            l.u.fx[3] = l.blend as u32 as f32;
        }
        let parts = stacks.iter().flat_map(|s| &s.sheet.parts);
        let mut first = layers.len() + parts.clone().count();
        for m in moving.iter_mut() {
            m.at = first;
            first += m.samples.iter().map(|s| s.len()).sum::<usize>();
        }
        let samples = moving.iter().flat_map(|m| m.samples.iter().flatten());
        let mut all: Vec<&Uniform> = layers.iter().map(|l| &l.u).chain(parts).chain(samples).collect();
        let groups = matted.iter_mut().map(|m| (&m.layers[..], &mut m.at[..]));
        let groups = groups.chain(panels.iter_mut().map(|p| (&p.layers[..], &mut p.at[..])));
        let groups = groups.chain(turns.iter_mut().map(|t| (&t.sides[..], &mut t.at[..])));
        for (lists, at) in groups.chain(deeps.iter_mut().map(|d| (&d.lists[..], &mut d.at[..]))) {
            for (list, at) in lists.iter().zip(at) {
                *at = all.len();
                all.extend(list.iter().map(|l| &l.u));
            }
        }
        let mut bytes = vec![0u8; 256 * all.len().max(1)];
        for (i, u) in all.iter().enumerate() {
            bytes[i * 256..][..size_of::<Uniform>()].copy_from_slice(bytemuck::bytes_of(*u));
        }
        let buffer =
            d.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: &bytes, usage: wgpu::BufferUsages::UNIFORM });
        let uniforms = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layer.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: std::num::NonZeroU64::new(size_of::<Uniform>() as u64),
                }),
            }],
        });
        let mut enc = d.create_command_encoder(&Default::default());
        let made = self.stacks(&mut enc, &uniforms, layers.len(), stacks);
        let blurred: Vec<Option<Made>> =
            moving.iter().map(|m| (!m.alone).then(|| self.moving(&mut enc, &uniforms, m, &made, size))).collect();
        // Something that takes the place of the canvas, and one can see through that: laying it on top would make it thicker.
        let clear = self.inside != 0 || self.clear;
        let changes = |l: &Layer| clear && matches!(l.from, From::Below(_));
        let mixes = |l: &Layer| l.blend != Blend::Normal || changes(l);
        if layers.iter().any(mixes) {
            self.blender();
        }
        let view = self.target.create_view(&Default::default());
        let mut below = None;
        let mut i = 0;
        let mut load = wgpu::LoadOp::Clear(if clear { wgpu::Color::TRANSPARENT } else { wgpu::Color::BLACK });
        if layers.first().is_some_and(mixes) {
            begin(&mut enc, &view, load);
            load = wgpu::LoadOp::Load;
        }
        // One pass draws everything, up to a layer that has to see what is below it.
        let alone = |l: &Layer| l.blend != Blend::Normal || l.from.is_late();
        let ready = Ready { uniforms: &uniforms, stacks: &made, blurred: &blurred, moving, deeps, adjusts, matted, panels, turns, size };
        let mut adjusted: Vec<Made> = vec![];
        let mut last: Option<Made> = None;
        while i < layers.len() || load != wgpu::LoadOp::Load {
            if layers.get(i).is_some_and(mixes) {
                let t = below
                    .get_or_insert_with(|| self.chain.shelf.take(&self.gpu.device, size.0, size.1, wgpu::TextureFormat::Rgba8Unorm))
                    .clone();
                enc.copy_texture_to_texture(self.target.as_image_copy(), t.as_image_copy(), t.size());
            }
            if layers.get(i).is_some_and(alone) {
                if load != wgpu::LoadOp::Load {
                    begin(&mut enc, &view, std::mem::replace(&mut load, wgpu::LoadOp::Load));
                }
                last = self.late(&mut enc, &ready, layers[i].from);
            }
            let mut pass = begin(&mut enc, &view, load);
            load = wgpu::LoadOp::Load;
            let from = i;
            while let Some(l) = layers.get(i).filter(|l| i == from || !alone(l)) {
                pass.set_pipeline(&self.layer);
                if let (true, Some(t), Some(pipes)) = (mixes(l), &below, &self.blender) {
                    let pipe = &pipes[changes(l) as usize];
                    pass.set_pipeline(pipe);
                    pass.set_bind_group(2, &one(&self.gpu.device, &pipe.get_bind_group_layout(2), t), &[]);
                }
                pass.set_bind_group(0, &uniforms, &[i as u32 * 256]);
                pass.set_bind_group(1, self.look(l, &ready, last.as_ref()), &[]);
                pass.draw(0..4, 0..1);
                i += 1;
            }
            drop(pass);
            match last.take() {
                // there can be many, the next one takes the same textures
                Some(m) if matches!(layers[from].from, From::Deep(_)) => self.chain.shelf.give(m.0),
                m => adjusted.extend(m),
            }
        }
        self.gpu.queue.submit([enc.finish()]);
        let used = made.into_iter().chain(blurred.into_iter().flatten()).chain(adjusted).map(|m| m.0);
        used.chain(below).for_each(|t| self.chain.shelf.give(t));
        self.chain.shelf.tidy();
        self.drawn += 1;
        self.masks.iter_mut().for_each(|m| m.tidy());
    }

    /// Can these effects be drawn without making their shaders first? If not a thread begins to.
    pub fn warm(&mut self, kinds: impl Iterator<Item = &'static EffectKind>) -> bool {
        self.chain.warm(&self.gpu, kinds)
    }

    /// Drivers that make a shader when it is used first hold up everybody who draws. One at a time that is short.
    fn pause(&self, enc: &mut wgpu::CommandEncoder) {
        if self.polite {
            let done = std::mem::replace(enc, self.gpu.device.create_command_encoder(&Default::default()));
            self.gpu.queue.submit([done.finish()]);
            _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        }
    }

    /// The same for everything in space. The thread draws `scene` once, a small picture that needs all of it.
    pub fn warm_space(&mut self, scene: impl FnOnce() -> Project) -> bool {
        if self.lost[1] || self.stage.is_some() && self.lathe.is_some() && self.deep.is_some() && self.masks.is_some() {
            return true;
        }
        let building = self.building.take().unwrap_or_else(|| {
            let (gpu, p) = (self.gpu.clone(), scene());
            std::thread::spawn(move || {
                let mut r = Renderer::new(gpu);
                r.polite = true;
                // as large as a card, smaller nothing is out of focus by a whole pixel
                r.project_picture(&p, 0, (320, 180));
                (r.stage.take(), r.lathe.take(), r.deep.take(), r.masks.take(), r.chain.pipes())
            })
        });
        if !building.is_finished() {
            self.building = Some(building);
            return false;
        }
        if let Ok((stage, lathe, deep, masks, pipes)) = building.join() {
            self.chain.learn(pipes);
            self.stage = self.stage.take().or(stage);
            self.lathe = self.lathe.take().or(lathe);
            self.deep = self.deep.take().or(deep);
            self.masks = self.masks.take().or(masks);
        } else {
            self.lost[1] = true;
        }
        true
    }

    /// What these effects make of single colours. None when they change nothing.
    pub fn colours_through(&mut self, effects: &[EffectNow], all: &[[f32; 3]]) -> Option<Vec<[f32; 3]>> {
        let wide = all.len().min(64);
        if effects.is_empty() || wide == 0 {
            return None;
        }
        let mut raw: Vec<[u16; 4]> = all.iter().map(|&[r, g, b]| [r, g, b, 1.0].map(half)).collect();
        raw.resize(all.len().next_multiple_of(wide), [0; 4]);
        let out = through(&self.gpu, &mut self.chain, effects, &raw, wide).ok()?;
        Some(out[..all.len()].iter().map(|c| [c[0], c[1], c[2]].map(unhalf)).collect())
    }

    /// What effects make of a small picture, for the cards of the library.
    /// It is number `at` of `film`, a piece with `CARD_RATE` pictures a second.
    pub fn effect_picture(&mut self, film: &[Arc<Frame>], at: usize, effects: &[EffectNow], time: f32) -> Frame {
        let pic = &film[at];
        const CARD: Id = Id::MAX;
        let size = (pic.w as f32, pic.h as f32);
        let clip = Clip::new(CARD, Kind::Text(TextStyle::default()), 0, 1);
        let mut u = place(&clip, 0.0, &[], size, size);
        (u.more[1], u.texel) = (1.0, [size.0, size.1, 1.0, 0.0]);
        // a shadow falls on something, and an outline needs room
        let mut ground = u;
        ground.fill = [0.45, 0.45, 0.45, 1.0];
        let (behind, effects): (Vec<_>, Vec<_>) = effects.iter().cloned().partition(|e| e.kind.key == BACKDROP);
        let (back, effects): (Vec<_>, Vec<_>) = effects.into_iter().partition(|e| e.kind.looks_back());
        let effects: Vec<_> =
            effects.into_iter().filter(|e| !e.kind.knows_footage() && (!e.kind.finds_people() || e.people.is_some())).collect();
        let open = effects.iter().any(|e| matches!(e.kind.room, Room::Open(_)));
        let k = if open { 0.7 } else { 1.0 };
        u.shift(k, [size.0 * (1.0 - k) / 2.0, size.1 * (1.0 - k) / 2.0]);

        self.upload(CARD, pic.clone());
        let look = || Look { clip: CARD, seed: 1, solid: true, body: false, time, frame: (time * 30.0) as i32 };
        let layer = |u, from| Layer { clip: CARD, u, blend: Blend::Normal, from, space: None };
        let mut layers = vec![layer(ground, From::Clip), layer(u, From::Clip)];
        let mut stacks = vec![];
        let limit = self.gpu.device.limits().max_texture_dimension_2d;
        let time = back.into_iter().map(|e| {
            let ids = e.earlier(CARD_RATE).into_iter().map(|b| (at.saturating_sub(b as usize), OLDER | (b as u64) << SLOT | CARD_OLDER));
            let ids = ids.map(|(i, id)| {
                self.upload(id, film[i].clone());
                id
            });
            let ids = ids.collect();
            (e, ids)
        });
        let time: Vec<(EffectNow, Vec<Id>)> = time.collect();
        if let Some(mut stack) = Stack::new(&u, look(), (k, size), (vec![], effects), limit, |u| vec![u]) {
            stack.time = time;
            layers[1] = layer(stack.sheet.place(&u), From::Stack(0));
            stacks.push(stack);
        }
        if let Some(e) = behind.into_iter().next() {
            // a picture that stands upright, as from a phone
            (layers[1].u.crop[0], layers[1].u.crop[2]) = (0.34, 0.66);
            let mix = e.mix;
            if let Some((stack, mut u)) = behind_clip(u, layers[1].u.crop, size, e, look(), limit) {
                u.more[0] *= mix;
                layers[0] = layer(u, From::Stack(stacks.len()));
                stacks.push(stack);
            }
        }
        self.on_card(&mut layers, &stacks, &mut [], pic)
    }

    /// A transition between two small pictures of the same size, `x` of the way by the clock, for the same cards.
    pub fn turn_picture(&mut self, pics: [&Arc<Frame>; 2], t: &Trans, x: f32) -> Frame {
        let size = (pics[0].w, pics[0].h);
        let mut c = Clip::new(Id::MAX, Kind::Text(TextStyle::default()), 0, 1);
        c.trans = Some(t.clone());
        let look = c.trans_now().unwrap();
        let sides = [0, 1].map(|i| {
            let clip = Id::MAX - 1 - i as Id;
            self.upload(clip, pics[i].clone());
            let mut u = Uniform::sheet((size.0 as f32, size.1 as f32));
            u.more[1] = 1.0;
            vec![Layer { clip, u, blend: Blend::Normal, from: From::Clip, space: None }]
        });
        let [old, new] = sides;
        let sides = [old, new, vec![]];
        let u = Uniform::sheet((size.0 as f32, size.1 as f32));
        let mut layers = vec![Layer { clip: Id::MAX, u, blend: Blend::Normal, from: From::Turn(0), space: None }];
        let (time, frame) = (x, (x * 24.0) as i32);
        let scene = Scene { time, frame, seed: 1, ..Scene::of_turn(size, t.at(x), x) };
        self.on_card(&mut layers, &[], &mut [Turn { sides, at: [0; 3], look, scene }], pics[1])
    }

    /// A small picture of a whole project, for cards that show what something does. Only things without files are in it.
    pub fn project_picture(&mut self, p: &Project, frame: i64, (w, h): (u32, u32)) -> Frame {
        const CARD: u64 = NESTED - 1;
        let card = self.card.take().unwrap_or_else(|| canvas(&self.gpu.device, w, h, wgpu::TextureFormat::Rgba8Unorm));
        let mine = std::mem::replace(&mut self.target, card);
        let now = std::mem::replace(&mut self.now, frame);
        let was = self.enter(CARD, 1.0, true);
        self.films = (w, h);
        self.scene(p, frame, (w, h), true);
        self.leave(was);
        self.now = now;
        let gpu = self.gpu.clone();
        let data = self.grab(false).read(&gpu).unwrap_or_else(|_| vec![0; (w * h * 4) as usize]);
        self.card = Some(std::mem::replace(&mut self.target, mine));
        Frame { w, h, rgba: true, data }
    }

    /// Draw next to what the player shows and read it back. `pic` has the size and comes back when that fails.
    fn on_card(&mut self, layers: &mut Vec<Layer>, stacks: &[Stack], turns: &mut [Turn], pic: &Arc<Frame>) -> Frame {
        let card = self.card.take().unwrap_or_else(|| canvas(&self.gpu.device, pic.w, pic.h, wgpu::TextureFormat::Rgba8Unorm));
        let mine = std::mem::replace(&mut self.target, card);
        self.compose(layers, (stacks, &[], &mut vec![], &mut []), &mut [], turns, &mut [], (pic.w, pic.h));
        let gpu = self.gpu.clone();
        let data = self.grab(false).read(&gpu).unwrap_or_else(|_| pic.data.clone());
        self.card = Some(std::mem::replace(&mut self.target, mine));
        Frame { w: pic.w, h: pic.h, rgba: true, data }
    }

    /// Draw the clips that have effects into textures of their own and run the effects over them.
    /// Their uniforms begin at `first`.
    fn stacks(&mut self, enc: &mut wgpu::CommandEncoder, uniforms: &wgpu::BindGroup, first: usize, stacks: &[Stack]) -> Vec<Made> {
        let gpu = self.gpu.clone();
        let mut at = first as u32;
        let mut out = vec![];
        for s in stacks {
            let deep = self.deep();
            let mut t = self.chain.shelf.take(&gpu.device, s.sheet.size.0, s.sheet.size.1, DEEP);
            {
                let view = t.create_view(&Default::default());
                let mut pass = begin(enc, &view, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
                pass.set_pipeline(&deep);
                pass.set_bind_group(1, self.picture(s.clip), &[]);
                for _ in &s.sheet.parts {
                    pass.set_bind_group(0, uniforms, &[at * 256]);
                    pass.draw(0..4, 0..1);
                    at += 1;
                }
            }
            let effects = s.time.iter().map(|t| &t.0).chain(&s.effects).map(|e| (e.id, &e.masks));
            self.pause(enc);
            let masks = self.draw_masks(enc, [(0, &s.masks)].into_iter().chain(effects), &s.scene, s.sheet.size);
            self.pause(enc);
            for (e, older) in &s.time {
                let bands = self.chain.bands(e, &s.scene, older.len(), s.sheet.size);
                let draw = |(i, id): (usize, &Id)| {
                    let t = self.chain.shelf.take(&gpu.device, s.sheet.size.0, s.sheet.size.1, DEEP);
                    let view = t.create_view(&Default::default());
                    let mut pass = begin(enc, &view, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
                    if let Some([x, y, w, h]) = bands.as_ref().map(|b| b[i]) {
                        pass.set_scissor_rect(x, y, w, h);
                    }
                    pass.set_pipeline(&deep);
                    pass.set_bind_group(1, &self.pictures[id].bind, &[]);
                    for i in 0..s.sheet.parts.len() as u32 {
                        pass.set_bind_group(0, uniforms, &[(at - s.sheet.parts.len() as u32 + i) * 256]);
                        pass.draw(0..4, 0..1);
                    }
                    drop(pass);
                    t
                };
                let older: Vec<_> = older.iter().enumerate().map(draw).collect();
                if let Some(done) = self.chain.through_time(&gpu, enc, &t, &older, (e, s.scene), &masks) {
                    self.chain.shelf.give(std::mem::replace(&mut t, done));
                }
                older.into_iter().for_each(|t| self.chain.shelf.give(t));
            }
            if let Some(mask) = masks.get(&(s.clip, 0)) {
                t = self.chain.cut(&gpu, enc, t, s.scene, mask);
                self.pause(enc);
            }
            if let Some(done) = self.chain.run(&gpu, enc, &t, &s.effects, s.scene, &masks) {
                self.chain.shelf.give(std::mem::replace(&mut t, done));
            }
            let view = t.create_view(&Default::default());
            let bind = self.bind([&view, &self.chain.white]);
            out.push((t, bind));
        }
        out
    }

    /// The picture of a layer that can only be made when its turn has come, None for all others.
    fn late(&mut self, enc: &mut wgpu::CommandEncoder, r: &Ready, from: From) -> Option<Made> {
        let gpu = self.gpu.clone();
        let out = match from {
            From::Below(n) => return Some(self.adjust(enc, &r.adjusts[n])),
            From::Deep(n) => self.deep_picture(enc, r, &r.deeps[n]),
            From::Panel(n) => self.panel(enc, r, &r.panels[n]),
            From::Blur(n) if r.moving[n].alone => {
                let u = r.moving[n].samples[0][0];
                return Some(self.moving(enc, r.uniforms, &r.moving[n], r.stacks, (u.origin[2] as u32, u.origin[3] as u32)));
            }
            From::Matte(n) => {
                let m = &r.matted[n];
                let [own, by] = [0, 1].map(|i| self.flat(enc, r, &m.layers[i], m.at[i], r.size));
                self.chain.matte(&gpu, enc, own, by, m.how)
            }
            From::Turn(n) => {
                let t = &r.turns[n];
                let [old, new] = [0, 1].map(|i| self.flat(enc, r, &t.sides[i], t.at[i], r.size));
                let guide = (!t.sides[2].is_empty()).then(|| self.flat(enc, r, &t.sides[2], t.at[2], r.size));
                let scene = Scene { solid: guide.is_some(), ..t.scene };
                let done = self.chain.turn(&gpu, enc, [&old, &new], guide.as_ref(), (&t.look, scene));
                // a broken shader makes a plain cut
                let (done, rest) = done.map_or((new.clone(), None), |t| (t, Some(new)));
                [Some(old), guide, rest].into_iter().flatten().for_each(|t| self.chain.shelf.give(t));
                done
            }
            From::Clip | From::Stack(_) | From::Blur(_) => return None,
        };
        let bind = self.bind([&out.create_view(&Default::default()), &self.chain.white]);
        Some((out, bind))
    }

    /// These layers on a clear picture, with everything that is inside of them. Their uniforms begin at `at`.
    fn flat(&mut self, enc: &mut wgpu::CommandEncoder, r: &Ready, layers: &[Layer], at: usize, size: (u32, u32)) -> wgpu::Texture {
        let deep = self.deep();
        let t = self.chain.shelf.take(&self.gpu.device, size.0, size.1, DEEP);
        let view = t.create_view(&Default::default());
        let mut load = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        if layers.is_empty() {
            begin(enc, &view, load);
        }
        for (i, l) in layers.iter().enumerate() {
            let late = self.late(enc, r, l.from);
            let mut pass = begin(enc, &view, std::mem::replace(&mut load, wgpu::LoadOp::Load));
            pass.set_pipeline(&deep);
            pass.set_bind_group(0, r.uniforms, &[(at + i) as u32 * 256]);
            pass.set_bind_group(1, self.look(l, r, late.as_ref()), &[]);
            pass.draw(0..4, 0..1);
            drop(pass);
            self.pause(enc);
            late.into_iter().for_each(|t| self.chain.shelf.give(t.0));
        }
        t
    }

    /// What the effects of an adjustment layer make of the canvas as it is now, together with its mask.
    fn adjust(&mut self, enc: &mut wgpu::CommandEncoder, a: &Adjust) -> (wgpu::Texture, wgpu::BindGroup) {
        let (gpu, target) = (self.gpu.clone(), self.target.clone());
        let effects = a.effects.iter().map(|e| (e.id, &e.masks));
        let masks = self.draw_masks(enc, effects, &a.scene, (target.width(), target.height()));
        let out = self.chain.run(&gpu, enc, &target, &a.effects, a.scene, &masks).unwrap_or_else(|| {
            // nothing but a blend mode: the picture is laid on itself
            let t = self.chain.shelf.take(&gpu.device, target.width(), target.height(), wgpu::TextureFormat::Rgba8Unorm);
            enc.copy_texture_to_texture(target.as_image_copy(), t.as_image_copy(), t.size());
            t
        });
        // its own mask lies on the layer and turns with it
        let flat = Scene { rect: [0.0, 0.0, 1.0, 1.0], all: [0.0, 0.0, 1.0, 1.0], ..a.scene };
        let own = self.draw_masks(enc, [(0, &a.masks)].into_iter(), &flat, a.size);
        let mask = own.get(&(a.clip, 0)).unwrap_or(&self.chain.white);
        let bind = self.bind([&out.create_view(&Default::default()), mask]);
        (out, bind)
    }

    /// The masks of a clip, 0, and of its effects, as large as the texture `scene` is about.
    fn draw_masks<'a>(
        &mut self,
        enc: &mut wgpu::CommandEncoder,
        all: impl Iterator<Item = (Id, &'a Vec<MaskNow>)>,
        scene: &Scene,
        size: (u32, u32),
    ) -> Masks {
        let all = all.filter(|m| !m.1.is_empty());
        let d = &self.gpu.device;
        all.map(|(id, masks)| {
            let painter = self.masks.get_or_insert_with(|| MaskPainter::new(d, self.sampler.clone()));
            let whose = (scene.clip, id);
            (whose, painter.draw(d, enc, &mut self.chain.shelf, masks, (whose, scene), size))
        })
        .collect()
    }

    /// Add up what a moving clip looks like while the shutter is open.
    fn moving(
        &mut self,
        enc: &mut wgpu::CommandEncoder,
        uniforms: &wgpu::BindGroup,
        m: &Moving,
        stacks: &[Made],
        size: (u32, u32),
    ) -> Made {
        let d = self.gpu.device.clone();
        let mut at = m.at as u32;
        let deep = self.deep();
        let [one, sum] = [0, 1].map(|_| self.chain.shelf.take(&d, size.0, size.1, DEEP));
        for (i, boxes) in m.samples.iter().enumerate() {
            let view = one.create_view(&Default::default());
            let mut pass = begin(enc, &view, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
            pass.set_pipeline(&deep);
            let bind = if let From::Stack(i) = m.from { &stacks[i].1 } else { self.picture(m.clip) };
            pass.set_bind_group(1, bind, &[]);
            for _ in boxes {
                pass.set_bind_group(0, uniforms, &[at * 256]);
                pass.draw(0..4, 0..1);
                at += 1;
            }
            drop(pass);
            self.blur.get_or_insert_with(|| Blur::new(&d)).add(&d, enc, &one, &sum, i, m.samples.len());
        }
        self.chain.shelf.give(one);
        let bind = self.bind([&sum.create_view(&Default::default()), &self.chain.white]);
        (sum, bind)
    }

    fn deep(&mut self) -> wgpu::RenderPipeline {
        self.deep.get_or_insert_with(|| deep_pipe(&self.gpu.device, &self.layer)).clone()
    }

    fn blender(&mut self) {
        self.blender.get_or_insert_with(|| blend_pipes(&self.gpu.device, &self.layer, &self.luma));
    }

    /// the picture of a layer
    fn bind(&self, views: [&wgpu::TextureView; 2]) -> wgpu::BindGroup {
        self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layer.get_bind_group_layout(1),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(views[0]) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(views[1]) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        })
    }

    /// Draw what moves with the sound as the picture of a clip. The last one stays while the sound is decoded.
    fn visual(&mut self, p: &Project, id: Id, v: &Visual, frame: i64, size: (u32, u32), wait: bool) -> bool {
        let heights = heights(&self.sound, p, v, frame, wait);
        let ready = heights.is_ok();
        let heights = heights.unwrap_or_else(|_| vec![0.0; v.count as usize]);
        if !ready && self.pictures.contains_key(&id) {
            return false;
        }
        let old = self.pictures.remove(&id).map(|p| p.tex[0].clone());
        // a texture that came from a file can not be drawn on
        let old = old.filter(|t| t.usage().contains(wgpu::TextureUsages::RENDER_ATTACHMENT));
        let tex = self.visuals.draw(&self.gpu, v, &heights, p.fps.secs(frame), size, old);
        self.drawn(id, tex, true);
        ready
    }

    /// Draw a material as the picture of a clip. Without anything transparent it counts as a full one, like a video.
    fn material(&mut self, id: Id, e: &EffectNow, run: (f64, i64), size: (u32, u32)) {
        let old = self.pictures.remove(&id).map(|p| p.tex[0].clone());
        if let Some(tex) = material::draw(&self.gpu, &mut self.chain, e, run, size, old) {
            self.drawn(id, tex, see_through(e));
        }
    }

    /// this texture is what a clip shows
    fn drawn(&mut self, id: Id, tex: wgpu::Texture, rgba: bool) {
        let bind = self.bind([&tex.create_view(&Default::default()), &self.chain.white]);
        // `upload` leaves alone what is there already
        let frame = Arc::new(Frame { w: tex.width(), h: tex.height(), rgba, data: vec![] });
        self.pictures.insert(id, Picture { frame, tex: [tex.clone(), tex], bind });
    }

    /// A small picture of a material, for cards and the timeline. What one can see through lies on grey.
    pub fn material_picture(&mut self, e: &EffectNow, secs: f64, (w, h): (u32, u32)) -> Frame {
        const CARD: Id = Id::MAX;
        self.material(CARD, e, (secs, (secs * 30.0) as i64), (w, h));
        let mut layers = vec![];
        if self.pictures.contains_key(&CARD) {
            let u = Uniform::sheet((w as f32, h as f32));
            let ground = Uniform { fill: [0.3, 0.3, 0.3, 1.0], ..u };
            layers.extend([ground, u].map(|u| Layer { clip: CARD, u, blend: Blend::Normal, from: From::Clip, space: None }));
        }
        let card = self.card.take().unwrap_or_else(|| canvas(&self.gpu.device, w, h, wgpu::TextureFormat::Rgba8Unorm));
        let mine = std::mem::replace(&mut self.target, card);
        self.compose(&mut layers, (&[], &[], &mut vec![], &mut []), &mut [], &mut [], &mut [], (w, h));
        let gpu = self.gpu.clone();
        let data = self.grab(false).read(&gpu).unwrap_or_else(|_| vec![0; (w * h * 4) as usize]);
        self.card = Some(std::mem::replace(&mut self.target, mine));
        self.pictures.remove(&CARD);
        Frame { w, h, rgba: true, data }
    }

    /// What to draw for a layer. `late` is what was just made for it, if it is one that has to wait.
    fn look<'a>(&'a self, l: &Layer, r: &Ready<'a>, late: Option<&'a Made>) -> &'a wgpu::BindGroup {
        match l.from {
            From::Clip => self.picture(l.clip),
            From::Stack(i) => &r.stacks[i].1,
            From::Blur(i) if !r.moving[i].alone => &r.blurred[i].as_ref().expect("it is made before all others").1,
            From::Turn(_) | From::Below(_) | From::Matte(_) | From::Deep(_) | From::Panel(_) | From::Blur(_) => {
                &late.expect("it was just made").1
            }
        }
    }

    /// Takes the effects that need earlier pictures out of `effects`, and has those pictures ready. They are the frames of the
    /// clip with these numbers, so any frame looks the same, whatever was shown before it.
    #[allow(clippy::too_many_arguments)]
    fn older(
        &mut self,
        p: &Project,
        c: &Clip,
        key: u64,
        effects: &mut Vec<EffectNow>,
        frame: i64,
        size: (u32, u32),
        wait: bool,
        ready: &mut bool,
    ) -> Vec<(EffectNow, Vec<Id>)> {
        let mut out = vec![];
        let earlier = |e: &EffectNow| e.earlier(p.fps);
        if effects.iter().all(|e| earlier(e).is_empty()) {
            return out;
        }
        let (now, rest): (Vec<_>, Vec<_>) = std::mem::take(effects).into_iter().partition(|e| !earlier(e).is_empty());
        *effects = rest;
        // ponytail: echoes and the like do nothing on a 360° clip, their older pictures would have to be looked around in as well
        let Some(m) = p.media_of(c).filter(|m| m.video && !m.still && !c.freeze && !c.is_globe()) else { return out };
        for e in now {
            let back = earlier(&e);
            // as many textures as pictures lie between the oldest and now, so each is sent to the card once
            let round = back[0] + 1;
            let mut ids = vec![];
            for b in &back {
                // before the clip there is nothing, unless it is the second half of one that was split
                let k = (frame - c.start - b).max(-c.done.max(0));
                let id = OLDER | (k.rem_euclid(round.min(4096)) as u64) << SLOT | key;
                if m.is_line() {
                    // what lies in there was shown a moment ago
                    let tracks = m.line.as_ref().map_or(1, |l| l.0.tracks.len());
                    self.pool.keep = self.pool.keep.max(size.0 as usize * size.1 as usize * 4 * tracks * (round as usize + 16));
                    let right = self.nested(p, c, (key, id), k, (size.0 as f32, size.1 as f32), wait);
                    *ready &= right.unwrap_or(true);
                    ids.extend(right.map(|_| id));
                    continue;
                }
                let l = pick(p, c, m, self.films, k);
                let bytes = l.spec.w as usize * l.spec.h as usize * if l.spec.alpha { 4 } else { 2 };
                self.pool.keep = self.pool.keep.max(bytes * (round as usize + 16));
                self.pool.rate = Some(l.rate);
                let (f, right) = self.pool.get(key, &l.spec, l.k, wait);
                *ready &= right;
                if let Some(f) = f {
                    self.upload(id, f);
                }
                // nothing yet: the one before stands in for it
                if self.pictures.contains_key(&id) {
                    ids.push(id);
                }
            }
            if !ids.is_empty() {
                out.push((e, ids));
            }
        }
        out
    }

    /// The picture of a clip that is on the canvas right now, as it came out of its file.
    /// That of a compound clip was drawn, so it is read back.
    pub fn source_picture(&mut self, id: Id) -> Option<Arc<Frame>> {
        let p = self.pictures.get(&id)?;
        if !p.frame.data.is_empty() {
            return Some(p.frame.clone());
        }
        let (w, h, tex) = (p.frame.w, p.frame.h, p.tex[0].clone());
        if tex.format() != wgpu::TextureFormat::Rgba8Unorm {
            return None;
        }
        let mine = std::mem::replace(&mut self.target, tex);
        let grab = self.grab(false);
        self.target = mine;
        let gpu = self.gpu.clone();
        grab.read(&gpu).ok().map(|data| Arc::new(Frame { w, h, rgba: true, data }))
    }

    /// what a clip shows, before any effect
    fn picture(&self, id: Id) -> &wgpu::BindGroup {
        self.tweens.get(&id).map_or_else(|| &self.pictures[&id].bind, |t| &t.1)
    }

    /// have the picture of a clip ready, `between` when it is made out of two
    fn source(&mut self, id: Id, pic: Arc<Frame>, between: Option<([Arc<Frame>; 2], f32, Between)>) {
        match between {
            Some((pair, x, how)) => self.tween(id, pair, x, how),
            None => {
                self.tweens.remove(&id);
                self.upload(id, pic);
            }
        }
    }

    fn upload(&mut self, id: Id, f: Arc<Frame>) {
        if self.pictures.get(&id).is_some_and(|p| Arc::ptr_eq(&p.frame, &f)) {
            return;
        }
        let same = self.pictures.get(&id).is_some_and(|p| (p.frame.w, p.frame.h, p.frame.data.len()) == (f.w, f.h, f.data.len()));
        let d = &self.gpu.device;
        if !same {
            let tex = planes(d, &f);
            let views = [tex[0].create_view(&Default::default()), tex[1].create_view(&Default::default())];
            let bind = self.bind([&views[0], &views[1]]);
            self.pictures.insert(id, Picture { frame: f.clone(), tex, bind });
        }
        let p = self.pictures.get_mut(&id).unwrap();
        p.frame = f.clone();
        fill(&self.gpu.queue, &p.tex, &f);
    }

    /// The two pictures around a moment, the closer one before first. Err has what there is when they are not both there.
    #[allow(clippy::type_complexity)]
    fn pair(&mut self, id: Id, l: &Picked, next: i64, wait: bool) -> (Result<[Arc<Frame>; 2], Option<Arc<Frame>>>, bool) {
        let old = self.pairs.get(&id).filter(|p| (&p.0, p.1) == (&l.spec, self.pool.step)).cloned();
        let have = |k: i64| old.iter().flat_map(|p| &p.2).find(|f| f.0 == k).map(|f| f.1.clone());
        let mut got = vec![];
        // in the order the decoder brings them
        for k in [l.k.min(next), l.k.max(next)] {
            let (f, right) = have(k).map_or_else(|| self.pool.get(id, &l.spec, k, wait), |f| (Some(f), true));
            match f {
                Some(f) if right => got.push((k, f)),
                f => return (Err(got.pop().map(|g| g.1).or(f)), false),
            }
        }
        let pair: [(i64, Arc<Frame>); 2] = got.try_into().ok().unwrap();
        let kind = |f: &Frame| (f.w, f.h, f.rgba);
        if kind(&pair[0].1) != kind(&pair[1].1) {
            return (Err(Some(pair[0].1.clone())), false); // one of them is still a proxy
        }
        self.pairs.insert(id, (l.spec.clone(), self.pool.step, pair.clone()));
        let mut out = pair.map(|p| p.1);
        if next < l.k {
            out.swap(0, 1);
        }
        (Ok(out), true)
    }

    /// make the picture of a clip out of two
    fn tween(&mut self, id: Id, [a, b]: [Arc<Frame>; 2], x: f32, how: Between) {
        let Gpu { device: d, queue: q, .. } = &self.gpu;
        let Some(passes) = &self.passes else { return };
        let old = self.tweens.remove(&id);
        let was = old.as_ref().map(|t| t.0.out.clone());
        let bind = old.as_ref().map(|t| t.1.clone());
        let mut slot = old.map(|t| t.0);
        passes.make(d, q, &mut slot, [&a, &b], x, how);
        let t = slot.unwrap();
        let bind = bind
            .filter(|_| was.as_ref() == Some(&t.out))
            .unwrap_or_else(|| self.bind([&t.out.create_view(&Default::default()), &self.chain.white]));
        self.tweens.insert(id, (t, bind));
    }

    /// Queue a copy of `target` into a buffer the processor can read, as nv12 or rgba.
    pub fn grab(&mut self, nv12: bool) -> Grab {
        let d = &self.gpu.device;
        let (w, h) = (self.target.width(), self.target.height());
        let mut enc = d.create_command_encoder(&Default::default());
        let planes: Vec<(wgpu::Texture, u32)> = if nv12 {
            let out = self.nv12.get_or_insert_with(|| {
                [canvas(d, w, h, wgpu::TextureFormat::R8Unorm), canvas(d, w / 2, h / 2, wgpu::TextureFormat::Rg8Unorm)]
            });
            for (pipe, out) in [&self.luma, &self.chroma].into_iter().zip(out.iter()) {
                let bind = one(d, &pipe.get_bind_group_layout(0), &self.target);
                let view = out.create_view(&Default::default());
                let mut pass = begin(&mut enc, &view, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
                pass.set_pipeline(pipe);
                pass.set_bind_group(0, &bind, &[]);
                pass.draw(0..3, 0..1);
            }
            vec![(out[0].clone(), w), (out[1].clone(), w)]
        } else {
            vec![(self.target.clone(), w * 4)]
        };
        let row = |bytes: u32| bytes.next_multiple_of(256);
        let size: u32 = planes.iter().map(|(t, b)| row(*b) * t.height()).sum();
        let buffer = d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut parts = vec![];
        let mut offset = 0u64;
        for (t, bytes) in &planes {
            let layout = wgpu::TexelCopyBufferLayout { offset, bytes_per_row: Some(row(*bytes)), rows_per_image: None };
            enc.copy_texture_to_buffer(t.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, t.size());
            parts.push((offset as usize, *bytes as usize, row(*bytes) as usize, t.height() as usize));
            offset += (row(*bytes) * t.height()) as u64;
        }
        let at = self.gpu.queue.submit([enc.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r.is_ok());
        });
        Grab { buffer, parts, at, rx }
    }
}

/// textures for a picture: brightness and colour, or rgba and the map of the letters
pub(super) fn planes(d: &wgpu::Device, f: &Frame) -> [wgpu::Texture; 2] {
    use wgpu::TextureFormat::*;
    let make = |w, h, format| {
        d.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    };
    let two = if loses_two_channels() { Rgba8Unorm } else { Rg8Unorm };
    if f.rgba {
        // a text split into letters brings a map of them
        let map = f.data.len() as u32 > f.w * f.h * 4;
        [make(f.w, f.h, Rgba8Unorm), if map { make(f.w, f.h, two) } else { make(1, 1, two) }]
    } else {
        [make(f.w, f.h, R8Unorm), make(f.w / 2, f.h / 2, two)]
    }
}

pub(super) fn fill(q: &wgpu::Queue, tex: &[wgpu::Texture; 2], f: &Frame) {
    #[cfg(test)]
    work_tests::count(|w| w.sent += f.data.len());
    let write = |tex: &wgpu::Texture, data: &[u8], row: u32| {
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None };
        q.write_texture(tex.as_image_copy(), data, layout, tex.size());
    };
    let pairs = |tex: &wgpu::Texture, data: &[u8], row: u32| {
        if tex.format() == wgpu::TextureFormat::Rg8Unorm {
            return write(tex, data, row);
        }
        let four: Vec<u8> = data.chunks_exact(2).flat_map(|c| [c[0], c[1], 0, 255]).collect();
        write(tex, &four, row * 2);
    };
    if f.rgba {
        let (rgba, map) = f.data.split_at((f.w * f.h * 4) as usize);
        write(&tex[0], rgba, f.w * 4);
        if !map.is_empty() {
            pairs(&tex[1], map, f.w * 2);
        }
    } else {
        let y = (f.w * f.h) as usize;
        write(&tex[0], &f.data[..y], f.w);
        pairs(&tex[1], &f.data[y..], f.w);
    }
}

/// a bind group with only this texture
pub(super) fn one(d: &wgpu::Device, layout: &wgpu::BindGroupLayout, t: &wgpu::Texture) -> wgpu::BindGroup {
    d.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&t.create_view(&Default::default())) }],
    })
}

/// How much larger a layer in space is than its own numbers say, where it is closest. In few steps, as every size needs
/// textures of its own.
fn close(u: &Uniform, natural: (f32, f32), scale: f32) -> f32 {
    let seen = (u.ax[0].hypot(u.ax[1]) / natural.0).max(u.ax[2].hypot(u.ax[3]) / natural.1) / scale.max(1e-4);
    let far = |x: f32, y: f32| u.depth[0] * x + u.depth[1] * y + u.depth[2];
    let near = far(0.0, 0.0).min(far(1.0, 0.0)).min(far(0.0, 1.0)).min(far(1.0, 1.0)).max(0.25);
    let k = (seen / near).clamp(0.01, 100.0);
    if (k - 1.0).abs() < 1e-3 { 1.0 } else { 2f32.powf((k.log2() * 4.0).ceil() / 4.0) }
}

/// how large the picture of a clip is at 100 %
fn fit_of(p: &Project, c: &Clip, canvas: (f32, f32)) -> (f32, f32) {
    if c.is_globe() {
        return canvas;
    }
    p.media_of(c).map_or((1.0, 1.0), |m| fit(m.w as f32, m.h as f32, canvas))
}

/// Can nothing be seen behind this layer? Then blur and shadow treat the whole like a video, which keeps its edges.
fn covers(l: &Layer, turns: &[Turn], (w, h): (f32, f32)) -> bool {
    let (u, plain) = (&l.u, Uniform::sheet((w, h)));
    if l.blend != Blend::Normal || u.more[0] < 1.0 {
        return false;
    }
    if let From::Turn(n) = l.from {
        return turns[n].sides[..2].iter().all(|s| s.iter().any(|l| covers(l, turns, (w, h))));
    }
    let whole = u.more[1] == 0.0 || u.more[1] == 3.0;
    let straight = u.ax[1] == 0.0 && u.ax[2] == 0.0 && u.depth == plain.depth && u.window == plain.window;
    let open = u.mask == plain.mask && u.iris[2] >= plain.iris[2] && u.blur == plain.blur && u.fx[..3] == [0.0; 3] && u.fill[3] == 0.0;
    let ([l, t], [r, b]) = (u.at(u.crop[0], u.crop[1]), u.at(u.crop[2], u.crop[3]));
    whole && straight && open && l < 0.01 && t < 0.01 && r > w - 0.01 && b > h - 0.01
}

/// draws a layer into a texture for effects
fn deep_pipe(d: &wgpu::Device, layer: &wgpu::RenderPipeline) -> wgpu::RenderPipeline {
    let shader = d.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
    let groups = [0, 1].map(|i| layer.get_bind_group_layout(i));
    pipe(d, &shader, &groups.each_ref().map(Some), "layer_v", "layer_f", DEEP, true)
}

/// mix a layer with the picture below, and put one in its place
fn blend_pipes(d: &wgpu::Device, layer: &wgpu::RenderPipeline, luma: &wgpu::RenderPipeline) -> [wgpu::RenderPipeline; 2] {
    let text = concat!(include_str!("shader.wgsl"), include_str!("blend.wgsl"));
    let shader =
        d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("blend"), source: wgpu::ShaderSource::Wgsl(text.into()) });
    let groups = [layer.get_bind_group_layout(0), layer.get_bind_group_layout(1), luma.get_bind_group_layout(0)];
    let groups = groups.each_ref().map(Some);
    let make = |f, blend| pipeline(d, &shader, &groups, ["layer_v", f], wgpu::TextureFormat::Rgba8Unorm, true, blend);
    [make("blend_f", Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)), make("adjust_f", None)]
}

pub(super) fn pipe(
    d: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    groups: &[Option<&wgpu::BindGroupLayout>],
    v: &str,
    f: &str,
    format: wgpu::TextureFormat,
    strip: bool,
) -> wgpu::RenderPipeline {
    let blend = strip.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
    pipeline(d, shader, groups, [v, f], format, strip, blend)
}

fn pipeline(
    d: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    groups: &[Option<&wgpu::BindGroupLayout>],
    [v, f]: [&str; 2],
    format: wgpu::TextureFormat,
    strip: bool,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: groups, immediate_size: 0 });
    d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(f),
        layout: Some(&layout),
        vertex: wgpu::VertexState { module: shader, entry_point: Some(v), compilation_options: Default::default(), buffers: &[] },
        primitive: wgpu::PrimitiveState {
            topology: if strip { wgpu::PrimitiveTopology::TriangleStrip } else { wgpu::PrimitiveTopology::TriangleList },
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(f),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

pub(super) fn canvas(d: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
    #[cfg(test)]
    work_tests::count(|w| w.textures += 1);
    d.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

pub(super) fn begin<'a>(
    enc: &'a mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'a> {
    #[cfg(test)]
    work_tests::count(|w| {
        w.passes += 1;
        w.pixels += (view.texture().width() * view.texture().height()) as usize;
    });
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

#[test]
fn a_clip_inside_of_two_others_has_two_keys() {
    let mut r = Renderer::new(Gpu::headless().unwrap());
    assert_eq!(r.key(7), 7, "on the canvas it is the id");
    let mut at = |inside| {
        r.inside = inside;
        [r.key(7), r.key(8), r.key(7)]
    };
    let (a, b) = (at(1), at(2));
    assert_eq!((a[0], b[0]), (a[2], b[2]));
    let deeper = at(a[0]);
    let all: HashSet<u64> = [a, b, deeper].concat().into_iter().collect();
    assert_eq!(all.len(), 6);
    assert!(all.iter().all(|k| (NESTED..OLDER >> 13).contains(k)), "{all:?}");
}
