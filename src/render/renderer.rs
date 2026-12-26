use super::visual::{Visuals, heights};
use crate::audio::Bank;
use crate::media::{Frame, Pool, Spec};
use crate::model::*;
use crate::render::between::{Passes, Tween};
use crate::render::blur::{Blur, samples};
use crate::render::mask::MaskPainter;
use crate::render::*;
use eframe::wgpu;
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::util::DeviceExt;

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
}

/// the picture of a layer: straight from its clip, out of one of the stacks, or all that a blurred clip was during the frame
#[derive(Clone, Copy)]
enum From {
    Clip,
    Stack(usize),
    Blur(usize),
    /// what effects make of all that is drawn so far
    Below(usize),
    /// a clip cut out by another track
    Matte(usize),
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
    stacks: &'a [(wgpu::Texture, wgpu::BindGroup)],
    blurred: &'a [(wgpu::Texture, wgpu::BindGroup)],
    adjusts: &'a [Adjust],
    matted: &'a [Matted],
    size: (u32, u32),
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
}

/// The last two pictures of a clip that shows what is between them, by decoder, pace of playing and number. While it
/// plays they can be proxies, which must not stay when it stops.
type Pair = (Spec, i64, [(i64, Arc<Frame>); 2]);

/// a clip on its way through its effects
struct Stack {
    clip: Id,
    sheet: Sheet,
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
        let (mut full, mut room) = (look.solid, 0.0);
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
        };
        Some(Stack { clip: look.clip, sheet, masks, effects, scene })
    }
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
            let Some(i) = track.at(frame) else { continue };
            for c in track.before(i).into_iter().chain([&track.clips[i]]) {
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
        from == to || self.0.iter().any(|m| m.0 == from && self.leads(m.2, to))
    }
    /// The layers of a track, with one instead of all those of a clip that is cut.
    fn resolve<'a>(&self, t: usize, of: &impl Fn(usize) -> &'a [Layer], canvas: (f32, f32), out: &mut Vec<Matted>) -> Vec<Layer> {
        let mut all = vec![];
        for own in of(t).chunk_by(|a, b| a.clip == b.clip) {
            let Some(i) = self.0.iter().position(|m| m.1 == own[0].clip) else {
                all.extend_from_slice(own);
                continue;
            };
            let mut by = self.resolve(self.0[i].2, of, canvas, out);
            // a layer that only changes others has no shape
            by.retain(|l| !matches!(l.from, From::Below(_)));
            let own_blend = own[0].blend;
            let layers = [own.to_vec(), by].map(|l| l.into_iter().map(|l| Layer { blend: Blend::Normal, ..l }).collect());
            out.push(Matted { layers, how: self.1[i], at: [0; 2] });
            all.push(Layer { clip: own[0].clip, u: Uniform::sheet(canvas), blend: own_blend, from: From::Matte(out.len() - 1) });
        }
        all
    }
}

pub struct Renderer {
    pub gpu: Gpu,
    pub pool: Pool,
    /// playing goes around between these frames, so the other end has to be ready in time
    pub round: Option<(i64, i64)>,
    text: Text,
    /// by clip and canvas size, the preview and `natural` ask for different ones
    texts: HashMap<(Id, u32, u32), (TextStyle, Arc<Frame>)>,
    /// texts that move letter by letter right now, with the boxes of the letters and the font size
    letters: HashMap<Id, (TextStyle, u32, u32, Arc<Frame>, Vec<[f32; 4]>, f32)>,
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
    blender: Option<wgpu::RenderPipeline>,
    pub chain: Chain,
    /// made when the first mask is drawn
    masks: Option<MaskPainter>,
    /// the frame drawn last, `natural` means that moment
    now: i64,
    luma: wgpu::RenderPipeline,
    chroma: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    pub target: wgpu::Texture,
    /// takes the place of `target` for `effect_picture`
    card: Option<wgpu::Texture>,
    nv12: Option<[wgpu::Texture; 2]>,
    /// where pictures that move with the sound listen, the one of the player and the export
    pub sound: Bank,
    visuals: Visuals,
}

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
        Renderer {
            pool: Pool::default(),
            round: None,
            text: Text::default(),
            texts: HashMap::new(),
            letters: HashMap::new(),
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
            luma,
            chroma,
            sampler,
            target,
            card: None,
            nv12: None,
            sound: Bank::default(),
            visuals: Visuals::default(),
            gpu,
        }
    }

    pub fn fonts(&self) -> Vec<String> {
        self.text.fonts()
    }

    /// what a style looks like on a canvas of `w` by `h`, for the list of ready ones
    pub fn text_picture(&mut self, s: &TextStyle, w: u32, h: u32) -> Frame {
        self.text.draw(s, w, h)
    }

    fn text_frame(&mut self, c: &Clip, s: &TextStyle, size: (u32, u32), sharp: f32) -> Arc<Frame> {
        let h = (size.1 as f32 * sharp) as u32;
        let w = (size.0 as f32 * sharp) as u32;
        if let Some(t) = self.texts.get(&(c.id, w, h)).filter(|t| t.0 == *s) {
            return t.1.clone();
        }
        let f = Arc::new(self.text.draw(s, w, h));
        self.texts.insert((c.id, w, h), (s.clone(), f.clone()));
        f
    }

    /// size at 100% scale on the project canvas
    pub fn natural(&mut self, p: &Project, c: &Clip) -> (f32, f32) {
        match &c.kind {
            Kind::Media(m) => p.media(*m).map_or((1.0, 1.0), |m| fit(m.w as f32, m.h as f32, (p.w as f32, p.h as f32))),
            Kind::Visual(v) => v.size((p.w as f32, p.h as f32)),
            Kind::Adjust => (p.w as f32, p.h as f32),
            Kind::Text(_) => {
                let k = p.h as f32 / 540.0;
                let Some(s) = c.style((self.now - c.start) as f64) else { return (1.0, 1.0) };
                let f = self.text_frame(c, &s, ((p.w as f32 / k) as u32, 540), 1.0);
                (f.w as f32 * k, f.h as f32 * k)
            }
        }
    }

    /// Draw one frame of the project into `target`. False when some pictures were not ready.
    pub fn draw(&mut self, p: &Project, frame: i64, size: (u32, u32), wait: bool) -> bool {
        let canvas_px = (size.0 as f32, size.1 as f32);
        let mut ready = true;
        let mut layers: Vec<Layer> = vec![];
        let mut stacks: Vec<Stack> = vec![];
        let mut moving: Vec<Moving> = vec![];
        let mut adjusts: Vec<Adjust> = vec![];
        self.now = frame;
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
        let mattes = Mattes::new(p, frame);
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
                    let after = track.clips.get(i + 1).filter(|n| n.start == c.end() && !n.off).and_then(|n| n.trans);
                    let end = c.end() + after.map_or(0, |t| t.len);
                    (end <= frame && !c.off).then_some((c, frame - end, end - 1 - c.start))
                })
            } else {
                track.clips.iter().find(|c| c.start > frame && !c.off).map(|c| (c, c.start - frame, 0))
            };
            if (wait || step != 0)
                && let Some((n, away, k)) = next
                && away < p.fps.f64() as i64 * step.abs().max(1)
                && let Some(m) = p.media_of(n).filter(|m| m.video)
            {
                let l = pick(p, n, m, size, k);
                self.pool.rate = Some(l.rate);
                self.pool.prepare(n.id, &l.spec, l.k);
            }
            // the last frame before it goes around, and the first one after
            let jump = self.round.map(|(from, to)| if step < 0 { (frame - from, to - 1) } else { (to - 1 - frame, from) });
            if let Some((_, to)) = jump.filter(|(away, _)| step != 0 && (0..p.fps.f64() as i64 * step.abs()).contains(away))
                && let Some(i) = track.at(to)
            {
                let c = &track.clips[i];
                let under = c.trans.filter(|t| to - c.start < t.len).and_then(|_| track.before(i));
                for c in under.into_iter().chain([c]) {
                    if let Some(m) = p.media_of(c).filter(|m| m.video) {
                        self.pool.prepare_again(c.id, &spec(p, c, m, size), to - c.start);
                    }
                }
            }
            let Some(i) = track.at(frame).filter(|&i| !track.clips[i].off) else { continue };
            let c = &track.clips[i];
            let trans = c.trans.filter(|t| frame - c.start < t.len);
            let before = trans.and_then(|_| track.before(i)).filter(|b| !b.off);
            let x = trans.map_or(1.0, |t| ((frame - c.start) as f32 + 0.5) / t.len as f32);

            for (c, i, leaving) in before.map(|b| (b, i - 1, true)).into_iter().chain([(c, i, false)]) {
                let t = (frame - c.start) as f64;
                let tail = track.tail(i);
                // ponytail: a text whose size or colour moves is painted anew for every frame, on the processor
                let style = c.style(t);
                let mut between = None;
                let (pic, natural) = match &c.kind {
                    Kind::Text(s) => {
                        let s = style.as_deref().unwrap_or(s);
                        let sharp = detail(c).clamp(0.5, 4.0);
                        let f = self.text_frame(c, s, size, sharp);
                        let n = (f.w as f32 / sharp, f.h as f32 / sharp);
                        (Some(f), n)
                    }
                    Kind::Visual(v) => {
                        let natural = v.size(canvas_px);
                        let px = |x: f32| ((x * detail(c).clamp(0.25, 4.0)) as u32).clamp(4, limit);
                        ready &= self.visual(p, c.id, v, frame, (px(natural.0), px(natural.1)), wait);
                        (self.pictures.get(&c.id).map(|p| p.frame.clone()), natural)
                    }
                    Kind::Adjust => (Some(Arc::new(Frame { w: size.0, h: size.1, rgba: true, data: vec![] })), canvas_px),
                    Kind::Media(_) => {
                        let Some(m) = p.media_of(c).filter(|m| m.video) else { continue };
                        let l = pick(p, c, m, size, frame - c.start);
                        self.pool.rate = Some(l.rate);
                        let (f, right) = match l.mix {
                            None => self.pool.get(c.id, &l.spec, l.k, wait),
                            Some((x, next)) => {
                                let (mut pair, mut right) = self.pair(c.id, &l, next, wait);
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
                        (f, fit(m.w as f32, m.h as f32, canvas_px))
                    }
                };
                let Some(pic) = pic else { continue };
                let kind = match () {
                    _ if c.kind == Kind::Adjust => 4.0,
                    _ if pic.rgba => 1.0,
                    // what was made of two video pictures has nothing transparent either
                    _ if between.is_some() => 3.0,
                    _ => 0.0,
                };
                let texels = [pic.w as f32, pic.h as f32, 1.0, 0.0];
                // where it is at a moment, for motion blur also between two frames
                let whole = |t: f64| {
                    let mut u = place(c, t, &c.poses(t, tail, p.fps), natural, canvas_px);
                    u.more[0] *= if leaving && t >= c.len as f64 { 1.0 } else { c.fade(t + 0.5) };
                    u.more[1] = kind;
                    u.texel = texels;
                    u.texel[2] = u.shrink();

                    if let Some(tr) = trans {
                        let (w, h) = canvas_px;
                        let ease = x * x * (3.0 - 2.0 * x);
                        let mut push = |dx: f32, dy: f32| {
                            let k = if leaving { ease } else { ease - 1.0 };
                            u.shift(1.0, [dx * k * w, dy * k * h]);
                        };
                        match tr.kind {
                            TransKind::PushLeft => push(-1.0, 0.0),
                            TransKind::PushRight => push(1.0, 0.0),
                            TransKind::PushUp => push(0.0, -1.0),
                            TransKind::PushDown => push(0.0, 1.0),
                            TransKind::Black => u.more[0] *= if leaving { 1.0 - 2.0 * x } else { 2.0 * x - 1.0 }.max(0.0),
                            TransKind::Zoom => {
                                let k = if leaving { 1.0 + ease } else { 0.5 + ease * 0.5 };
                                u.shift(k, [w / 2.0 * (1.0 - k), h / 2.0 * (1.0 - k)]);
                                u.more[0] *= if leaving { 1.0 } else { ease };
                            }
                            // or both would be at work half way
                            TransKind::Dissolve if leaving && c.kind == Kind::Adjust => u.more[0] *= 1.0 - x,
                            _ if leaving => {}
                            TransKind::Dissolve => u.more[0] *= x,
                            TransKind::WipeLeft => u.window[0] = w * (1.0 - x),
                            TransKind::WipeRight => u.window[2] = w * x,
                            TransKind::WipeUp => u.window[1] = h * (1.0 - x),
                            TransKind::WipeDown => u.window[3] = h * x,
                        }
                    }
                    u
                };
                let mut pic = pic;
                let mut letters = None;
                if let Some(s) = style.as_deref().filter(|_| c.moves_letters(t, tail)) {
                    let sharp = detail(c).clamp(0.5, 4.0);
                    let (w, h) = ((size.0 as f32 * sharp) as u32, (size.1 as f32 * sharp) as u32);
                    if self.letters.get(&c.id).is_none_or(|l| (&l.0, l.1, l.2) != (s, w, h)) {
                        let l = self.text.letters(s, w, h);
                        self.letters.insert(c.id, (s.clone(), w, h, Arc::new(l.frame), l.boxes, l.size));
                    }
                    pic = self.letters[&c.id].3.clone();
                    letters = Some((s.back, &self.letters[&c.id]));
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

                let run = t as i64 + c.done;
                let look = Look {
                    clip: c.id,
                    seed: if c.seed == 0 { c.id } else { c.seed },
                    solid: !pic.rgba && c.masks_at(t).is_empty(),
                    time: p.fps.secs(run) as f32,
                    frame: run as i32,
                };
                if c.kind == Kind::Adjust {
                    let (u, effects) = (whole(t), c.effects_at(t));
                    if effects.is_empty() && c.blend == Blend::Normal {
                        continue; // the picture over itself
                    }
                    layers.push(Layer { clip: c.id, u, blend: c.blend, from: From::Below(adjusts.len()) });
                    adjusts.push(Adjust::new(&u, c.masks_at(t), effects, look, limit));
                    continue;
                }
                let (shutter, end) = (c.shutter.unwrap_or(p.shutter), (c.len + tail) as f64);
                let mut show = |from: From, mut samples: Vec<Vec<Uniform>>| {
                    let (boxes, from) = if samples.len() == 1 {
                        (samples.remove(0), from)
                    } else {
                        moving.push(Moving { clip: c.id, from, samples });
                        (vec![Uniform::sheet(canvas_px)], From::Blur(moving.len() - 1))
                    };
                    layers.extend(boxes.into_iter().map(|u| Layer { clip: c.id, u, blend: c.blend, from }));
                };

                let effects = c.effects_at(t);
                let masks = c.masks_at(t);
                // letters that mix with the picture below have to become one picture first, they overlap
                if effects.is_empty() && masks.is_empty() && (letters.is_none() || c.blend == Blend::Normal) {
                    show(From::Clip, samples(shutter, t, end, |t| split(whole(t), t)));
                    self.source(c.id, pic, between);
                    continue;
                }
                let Some(stack) = Stack::new(&whole(t), look, (sharpness(c, t), natural), (masks, effects), limit, |u| split(u, t)) else {
                    continue;
                };
                show(From::Stack(stacks.len()), samples(shutter, t, end, |t| vec![stack.sheet.place(&whole(t))]));
                stacks.push(stack);
                self.source(c.id, pic, between);
            }
        }
        let mut matted = vec![];
        let drawn: std::collections::HashSet<Id> = layers.iter().map(|l| l.clip).collect();
        if !mattes.0.is_empty() {
            let of = |i: usize| spans.iter().position(|s| s.0 == i).map(|s| spans[s].1..spans.get(s + 1).map_or(layers.len(), |s| s.1));
            let of = |i: usize| of(i).map_or(&[][..], |r| &layers[r]);
            let main = video.iter().filter(|t| !used(t.0));
            layers = main.flat_map(|t| mattes.resolve(t.0, &of, canvas_px, &mut matted)).collect();
        }
        self.compose(&mut layers, (&stacks, &adjusts, &mut matted), &moving, size);

        // textures and text of clips that left the screen
        let seen = |id: &Id| drawn.contains(id);
        self.pictures.retain(|id, _| seen(id));
        self.letters.retain(|id, _| seen(id));
        self.pairs.retain(|id, _| seen(id));
        self.tweens.retain(|id, _| seen(id));
        if self.texts.len() > 200 {
            self.texts.retain(|t, _| seen(&t.0));
        }
        ready
    }

    /// Draw these layers into `target`, the first one at the bottom.
    fn compose(
        &mut self,
        layers: &mut Vec<Layer>,
        (stacks, adjusts, matted): (&[Stack], &[Adjust], &mut Vec<Matted>),
        moving: &[Moving],
        size: (u32, u32),
    ) {
        // nothing to see, nothing to do
        layers.retain(|l| l.u.more[0] > 0.0);

        let d = &self.gpu.device;
        if self.target.width() != size.0 || self.target.height() != size.1 {
            self.target = canvas(d, size.0, size.1, wgpu::TextureFormat::Rgba8Unorm);
            self.nv12 = None;
        }
        for l in layers.iter_mut() {
            l.u.fx[3] = l.blend as u32 as f32;
        }
        let parts = stacks.iter().flat_map(|s| &s.sheet.parts);
        let mut all: Vec<&Uniform> =
            layers.iter().map(|l| &l.u).chain(parts).chain(moving.iter().flat_map(|m| m.samples.iter().flatten())).collect();
        for m in matted.iter_mut() {
            m.at = [all.len(), all.len() + m.layers[0].len()];
            all.extend(m.layers.iter().flatten().map(|l| &l.u));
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
        let first = layers.len() + stacks.iter().map(|s| s.sheet.parts.len()).sum::<usize>();
        let blurred = self.moving(&mut enc, &uniforms, first, moving, &made, size);
        if layers.iter().any(|l| l.blend != Blend::Normal) {
            self.blender();
        }
        let view = self.target.create_view(&Default::default());
        let mut below = None;
        let mut i = 0;
        let mut load = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        if layers.first().is_some_and(|l| l.blend != Blend::Normal) {
            begin(&mut enc, &view, load);
            load = wgpu::LoadOp::Load;
        }
        // One pass draws everything, up to a layer that has to see what is below it.
        let alone = |l: &Layer| l.blend != Blend::Normal || matches!(l.from, From::Below(_) | From::Matte(_));
        let ready = Ready { uniforms: &uniforms, stacks: &made, blurred: &blurred, adjusts, matted, size };
        let mut adjusted: Vec<(wgpu::Texture, wgpu::BindGroup)> = vec![];
        while i < layers.len() || load != wgpu::LoadOp::Load {
            if layers.get(i).is_some_and(|l| l.blend != Blend::Normal) {
                let t = below
                    .get_or_insert_with(|| self.chain.shelf.take(&self.gpu.device, size.0, size.1, wgpu::TextureFormat::Rgba8Unorm))
                    .clone();
                enc.copy_texture_to_texture(self.target.as_image_copy(), t.as_image_copy(), t.size());
            }
            if layers.get(i).is_some_and(alone) {
                if load != wgpu::LoadOp::Load {
                    begin(&mut enc, &view, std::mem::replace(&mut load, wgpu::LoadOp::Load));
                }
                adjusted.extend(self.late(&mut enc, &ready, layers[i].from));
            }
            let mut pass = begin(&mut enc, &view, load);
            load = wgpu::LoadOp::Load;
            let from = i;
            while let Some(l) = layers.get(i).filter(|l| i == from || !alone(l)) {
                pass.set_pipeline(&self.layer);
                if let (true, Some(t), Some(pipe)) = (l.blend != Blend::Normal, &below, &self.blender) {
                    pass.set_pipeline(pipe);
                    pass.set_bind_group(2, &one(&self.gpu.device, &pipe.get_bind_group_layout(2), t), &[]);
                }
                pass.set_bind_group(0, &uniforms, &[i as u32 * 256]);
                let bind = match l.from {
                    From::Clip => self.picture(l.clip),
                    From::Stack(i) => &made[i].1,
                    From::Blur(i) => &blurred[i].1,
                    From::Below(_) | From::Matte(_) => &adjusted.last().expect("it was just made").1,
                };
                pass.set_bind_group(1, bind, &[]);
                pass.draw(0..4, 0..1);
                i += 1;
            }
        }
        self.gpu.queue.submit([enc.finish()]);
        made.into_iter().chain(blurred).chain(adjusted).map(|m| m.0).chain(below).for_each(|t| self.chain.shelf.give(t));
        self.chain.shelf.tidy();
        self.masks.iter_mut().for_each(|m| m.tidy());
    }

    /// What effects make of a small picture, for the cards of the library.
    pub fn effect_picture(&mut self, pic: &Arc<Frame>, effects: &[EffectNow], time: f32) -> Frame {
        const CARD: Id = Id::MAX;
        let size = (pic.w as f32, pic.h as f32);
        let clip = Clip::new(CARD, Kind::Text(TextStyle::default()), 0, 1);
        let mut u = place(&clip, 0.0, &[], size, size);
        (u.more[1], u.texel) = (1.0, [size.0, size.1, 1.0, 0.0]);
        // a shadow falls on something, and an outline needs room
        let mut ground = u;
        ground.fill = [0.45, 0.45, 0.45, 1.0];
        let open = effects.iter().any(|e| matches!(e.kind.room, Room::Open(_)));
        let k = if open { 0.7 } else { 1.0 };
        u.shift(k, [size.0 * (1.0 - k) / 2.0, size.1 * (1.0 - k) / 2.0]);

        self.upload(CARD, pic.clone());
        let look = Look { clip: CARD, seed: 1, solid: true, time, frame: (time * 30.0) as i32 };
        let layer = |u, from| Layer { clip: CARD, u, blend: Blend::Normal, from };
        let mut layers = vec![layer(ground, From::Clip), layer(u, From::Clip)];
        let mut stacks = vec![];
        let limit = self.gpu.device.limits().max_texture_dimension_2d;
        if let Some(stack) = Stack::new(&u, look, (k, size), (vec![], effects.to_vec()), limit, |u| vec![u]) {
            layers[1] = layer(stack.sheet.place(&u), From::Stack(0));
            stacks.push(stack);
        }
        let card = self.card.take().unwrap_or_else(|| canvas(&self.gpu.device, pic.w, pic.h, wgpu::TextureFormat::Rgba8Unorm));
        let mine = std::mem::replace(&mut self.target, card);
        self.compose(&mut layers, (&stacks, &[], &mut vec![]), &[], (pic.w, pic.h));
        let gpu = self.gpu.clone();
        let data = self.grab(false).read(&gpu).unwrap_or_else(|_| pic.data.clone());
        self.card = Some(std::mem::replace(&mut self.target, mine));
        Frame { w: pic.w, h: pic.h, rgba: true, data }
    }

    /// Draw the clips that have effects into textures of their own and run the effects over them.
    /// Their uniforms begin at `first`.
    fn stacks(
        &mut self,
        enc: &mut wgpu::CommandEncoder,
        uniforms: &wgpu::BindGroup,
        first: usize,
        stacks: &[Stack],
    ) -> Vec<(wgpu::Texture, wgpu::BindGroup)> {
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
            let all = [(0, &s.masks)].into_iter().chain(s.effects.iter().map(|e| (e.id, &e.masks)));
            let masks = self.draw_masks(enc, all, &s.scene, s.sheet.size);
            if let Some(mask) = masks.get(&(s.clip, 0)) {
                t = self.chain.cut(&gpu, enc, t, s.scene, mask);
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

    /// The picture of a layer that can only be made when its turn has come.
    fn late(&mut self, enc: &mut wgpu::CommandEncoder, r: &Ready, from: From) -> Option<(wgpu::Texture, wgpu::BindGroup)> {
        let m = match from {
            From::Below(n) => return Some(self.adjust(enc, &r.adjusts[n])),
            From::Matte(n) => &r.matted[n],
            _ => return None,
        };
        let deep = self.deep();
        let [own, by] = [0, 1].map(|side| {
            let t = self.chain.shelf.take(&self.gpu.device, r.size.0, r.size.1, DEEP);
            let view = t.create_view(&Default::default());
            begin(enc, &view, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
            for (i, l) in m.layers[side].iter().enumerate() {
                let late = self.late(enc, r, l.from);
                let bind = match l.from {
                    From::Clip => self.picture(l.clip),
                    From::Stack(i) => &r.stacks[i].1,
                    From::Blur(i) => &r.blurred[i].1,
                    From::Below(_) | From::Matte(_) => &late.as_ref()?.1,
                };
                let mut pass = begin(enc, &view, wgpu::LoadOp::Load);
                pass.set_pipeline(&deep);
                pass.set_bind_group(0, r.uniforms, &[(m.at[side] + i) as u32 * 256]);
                pass.set_bind_group(1, bind, &[]);
                pass.draw(0..4, 0..1);
                drop(pass);
                late.into_iter().for_each(|t| self.chain.shelf.give(t.0));
            }
            Some(t)
        });
        let gpu = self.gpu.clone();
        let out = self.chain.matte(&gpu, enc, own?, by?, m.how);
        let bind = self.bind([&out.create_view(&Default::default()), &self.chain.white]);
        Some((out, bind))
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

    /// Add up what moving clips look like while the shutter is open. Their uniforms begin at `first`.
    fn moving(
        &mut self,
        enc: &mut wgpu::CommandEncoder,
        uniforms: &wgpu::BindGroup,
        first: usize,
        moving: &[Moving],
        stacks: &[(wgpu::Texture, wgpu::BindGroup)],
        size: (u32, u32),
    ) -> Vec<(wgpu::Texture, wgpu::BindGroup)> {
        let d = self.gpu.device.clone();
        let mut at = first as u32;
        let mut out = vec![];
        for m in moving {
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
            out.push((sum, bind));
        }
        out
    }

    fn deep(&mut self) -> wgpu::RenderPipeline {
        let make = || {
            let d = &self.gpu.device;
            let shader = d.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
            let groups = [0, 1].map(|i| self.layer.get_bind_group_layout(i));
            pipe(d, &shader, &groups.each_ref().map(Some), "layer_v", "layer_f", DEEP, true)
        };
        self.deep.get_or_insert_with(make).clone()
    }

    fn blender(&mut self) {
        let d = &self.gpu.device;
        self.blender.get_or_insert_with(|| {
            let text = concat!(include_str!("shader.wgsl"), include_str!("blend.wgsl"));
            let shader = d
                .create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("blend"), source: wgpu::ShaderSource::Wgsl(text.into()) });
            let groups = [self.layer.get_bind_group_layout(0), self.layer.get_bind_group_layout(1), self.luma.get_bind_group_layout(0)];
            pipe(d, &shader, &groups.each_ref().map(Some), "layer_v", "blend_f", wgpu::TextureFormat::Rgba8Unorm, true)
        });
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
        let bind = self.bind([&tex.create_view(&Default::default()), &self.chain.white]);
        // `upload` leaves alone what is there already
        let frame = Arc::new(Frame { w: size.0, h: size.1, rgba: true, data: vec![] });
        self.pictures.insert(id, Picture { frame, tex: [tex.clone(), tex], bind });
        ready
    }

    /// The picture of a clip that is on the canvas right now, as it came out of its file.
    pub fn source_picture(&self, id: Id) -> Option<Arc<Frame>> {
        self.pictures.get(&id).map(|p| p.frame.clone()).filter(|f| !f.data.is_empty())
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
    if f.rgba {
        // a text split into letters brings a map of them
        let map = f.data.len() as u32 > f.w * f.h * 4;
        [make(f.w, f.h, Rgba8Unorm), if map { make(f.w, f.h, Rg8Unorm) } else { make(1, 1, Rg8Unorm) }]
    } else {
        [make(f.w, f.h, R8Unorm), make(f.w / 2, f.h / 2, Rg8Unorm)]
    }
}

pub(super) fn fill(q: &wgpu::Queue, tex: &[wgpu::Texture; 2], f: &Frame) {
    let write = |tex: &wgpu::Texture, data: &[u8], row: u32| {
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None };
        q.write_texture(tex.as_image_copy(), data, layout, tex.size());
    };
    if f.rgba {
        let (rgba, map) = f.data.split_at((f.w * f.h * 4) as usize);
        write(&tex[0], rgba, f.w * 4);
        if !map.is_empty() {
            write(&tex[1], map, f.w * 2);
        }
    } else {
        let y = (f.w * f.h) as usize;
        write(&tex[0], &f.data[..y], f.w);
        write(&tex[1], &f.data[y..], f.w);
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

pub(super) fn pipe(
    d: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    groups: &[Option<&wgpu::BindGroupLayout>],
    v: &str,
    f: &str,
    format: wgpu::TextureFormat,
    strip: bool,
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
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: strip.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

pub(super) fn canvas(d: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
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
