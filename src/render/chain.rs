//! Runs a picture through a stack of effects. It knows nothing about clips, any texture can go in.
use crate::model::*;
use crate::render::Gpu;
use eframe::wgpu;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use wgpu::util::DeviceExt;

mod lut;
pub use lut::grade_to_lut;
pub(super) use lut::through;

pub(super) const DEEP: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Finished masks by clip and effect, effect 0 is the picture itself. Each is as large as the texture that goes in, its red
/// says how much is seen.
pub type Masks = HashMap<(Id, Id), wgpu::TextureView>;

/// What effects have to know about the picture they work on.
#[derive(Clone, Copy)]
pub struct Scene {
    /// the visible picture inside the texture, l t r b from 0 to 1. Around it is room to draw on.
    pub rect: [f32; 4],
    /// the whole picture, also what was cropped away. Points and masks are placed on it.
    pub all: [f32; 4],
    /// pixels in one canvas height
    pub unit: f32,
    /// a full rectangle without anything transparent
    pub solid: bool,
    /// seconds and frames since the clip began
    pub time: f32,
    pub frame: i32,
    /// where randomness comes from
    pub seed: u32,
    /// whose masks count
    pub clip: Id,
    /// How far a transition is, eased and by the clock, and how close to its middle. An effect is always in the middle.
    pub turn: [f32; 4],
}

impl Scene {
    /// a transition `x` of the way, `clock` without its easing
    pub(super) fn of_turn(size: (u32, u32), x: f32, clock: f32) -> Scene {
        let all = [0.0, 0.0, 1.0, 1.0];
        let near = x.clamp(0.0, 1.0);
        let turn = [x, clock, 4.0 * near * (1.0 - near), 0.0];
        Scene { rect: all, all, unit: size.1 as f32, solid: false, time: 0.0, frame: 0, seed: 0, clip: 0, turn }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Env {
    rect: [f32; 4],
    all: [f32; 4],
    size: [f32; 2],
    unit: f32,
    time: f32,
    frame: i32,
    seed: u32,
    solid: u32,
    last: u32,
    mix: f32,
    _pad: [f32; 3],
    turn: [f32; 4],
}

/// Textures that are used again. What nobody took for some pictures is let go.
#[derive(Default)]
pub(super) struct Shelf {
    free: Vec<(wgpu::Texture, u64)>,
    now: u64,
}

impl Shelf {
    pub fn take(&mut self, d: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
        let fits = |t: &wgpu::Texture| (t.width(), t.height(), t.format()) == (w, h, format);
        if let Some(i) = self.free.iter().position(|t| fits(&t.0)) {
            return self.free.swap_remove(i).0;
        }
        super::canvas(d, w, h, format)
    }
    pub fn give(&mut self, t: wgpu::Texture) {
        self.free.push((t, self.now));
    }
    /// once per picture
    pub fn tidy(&mut self) {
        self.now += 1;
        self.free.retain(|t| t.1 + 8 > self.now);
    }
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.free.len()
    }
}

/// Tests take the file as it is now, so a shader can be tried without building anything: run the test program again.
fn shader_of(kind: &EffectKind) -> std::borrow::Cow<'static, str> {
    if cfg!(test) {
        let root = std::path::Path::new("src/render");
        let file = kind.key.strip_prefix("to_").map_or(format!("effects/{}.wgsl", kind.key), |k| format!("transitions/{k}.wgsl"));
        if let Ok(text) = std::fs::read_to_string(root.join(file)) {
            return text.into();
        }
    }
    kind.shader.into()
}

/// the passes the chain needs for itself
static OWN: EffectKind = EffectKind {
    key: "",
    name: "",
    group: "",
    search: "",
    values: &[],
    passes: &[
        Pass { run: "halve", size: PassSize::Full },
        Pass { run: "cut", size: PassSize::Full },
        Pass { run: "matte", size: PassSize::Full },
    ],
    room: Room::No,
    shader: include_str!("effects/own.wgsl"),
};
const HALF: usize = 0;
const CUT: usize = 1;
const MATTE: usize = 2;

/// None when the shader is broken
pub(super) type Pipes = Option<Vec<wgpu::RenderPipeline>>;

pub struct Chain {
    pub(super) shelf: Shelf,
    /// made when first used, or before by `warm`
    pipes: HashMap<&'static str, Pipes>,
    /// the thread of `warm`, and what it was asked for
    maker: Option<(Sender<&'static EffectKind>, Receiver<(&'static str, Pipes)>)>,
    asked: HashSet<&'static str>,
    values: wgpu::BindGroupLayout,
    pictures: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    tables: lut::Tables,
    /// one white pixel, the mask of everything without one
    pub(super) white: wgpu::TextureView,
    /// as `Renderer::quick`
    pub(super) quick: bool,
}

impl Chain {
    pub(super) fn new(gpu: &Gpu, sampler: wgpu::Sampler) -> Chain {
        let d = &gpu.device;
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let uniform = wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let smp = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let group = |entries: &[_]| d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries });
        let white = d.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255; 4],
        );
        Chain {
            shelf: Shelf::default(),
            pipes: HashMap::new(),
            maker: None,
            asked: HashSet::new(),
            values: group(&[entry(0, uniform), entry(1, uniform)]),
            pictures: group(&[entry(0, texture), entry(1, texture), entry(2, smp), entry(3, texture)]),
            sampler,
            tables: lut::Tables::new(d),
            white: white.create_view(&Default::default()),
            quick: false,
        }
    }

    /// The pipelines of an effect. A shader with a mistake in it is reported and skipped, it may come from a file.
    fn pipe(&mut self, gpu: &Gpu, kind: &EffectKind, pass: usize) -> Option<wgpu::RenderPipeline> {
        if !self.pipes.contains_key(kind.key) {
            let made = self.load(gpu, kind);
            if let Err(e) = &made {
                eprintln!("the effect {} does not work: {e}", kind.key);
            }
            // plugins have keys that live as long as the program too
            let key = EffectKind::find(kind.key).or(TransKind::find(kind.key).map(|t| &t.look)).map_or(OWN.key, |k| k.key);
            self.pipes.insert(key, made.ok());
        }
        self.pipes.get(kind.key)?.as_ref()?.get(pass).cloned()
    }

    /// Make the shaders of these effects on a thread of their own. True when all are there. The first cards of a tab
    /// took more than a second, and the window stood still for as long.
    pub fn warm(&mut self, gpu: &Gpu, kinds: impl Iterator<Item = &'static EffectKind>) -> bool {
        let (ask, done) = self.maker.get_or_insert_with(|| {
            let ((ask, asked), (give, done)) = (channel::<&EffectKind>(), channel());
            let (gpu, mut own) = (gpu.clone(), Chain::new(gpu, self.sampler.clone()));
            std::thread::spawn(move || {
                for kind in asked {
                    own.try_out(&gpu, kind);
                    if give.send((kind.key, own.pipes.get(kind.key).cloned().flatten())).is_err() {
                        break;
                    }
                }
            });
            (ask, done)
        });
        let gone = loop {
            match done.try_recv() {
                Ok((key, pipes)) => _ = self.pipes.entry(key).or_insert(pipes),
                Err(e) => break e == TryRecvError::Disconnected,
            }
        };
        let mut all = true;
        for k in kinds.filter(|k| !self.pipes.contains_key(k.key)) {
            all = false;
            if self.asked.insert(k.key) {
                _ = ask.send(k);
            }
        }
        // without the thread they are made where they are used
        all || gone
    }

    /// have the passes ready that the chain needs for itself
    pub(super) fn own(&mut self, gpu: &Gpu) {
        self.pipe(gpu, &OWN, 0);
    }

    /// What was made in here for somebody else, and take it over there.
    pub(super) fn pipes(self) -> HashMap<&'static str, Pipes> {
        self.pipes
    }
    pub(super) fn learn(&mut self, pipes: HashMap<&'static str, Pipes>) {
        pipes.into_iter().for_each(|(key, p)| _ = self.pipes.entry(key).or_insert(p));
    }

    /// Draw a few pixels with an effect and wait for them. Some drivers do the long work only then.
    fn try_out(&mut self, gpu: &Gpu, kind: &'static EffectKind) {
        let input = super::canvas(&gpu.device, 8, 8, DEEP);
        let e = EffectNow::plain(kind);
        let all = [0.0, 0.0, 1.0, 1.0];
        let scene = Scene { rect: all, all, unit: 8.0, solid: true, time: 0.0, frame: 0, seed: 0, clip: 0, turn: [1.0; 4] };
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        if let Some(t) = self.run(gpu, &mut enc, &input, &[e], scene, &Masks::new()) {
            self.shelf.give(t);
        }
        self.shelf.tidy();
        gpu.queue.submit([enc.finish()]);
        _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }

    #[cfg(test)]
    pub(super) fn made(&self, key: &str) -> bool {
        matches!(self.pipes.get(key), Some(Some(_)))
    }

    pub(super) fn load(&self, gpu: &Gpu, kind: &EffectKind) -> Result<Vec<wgpu::RenderPipeline>, String> {
        let mut text = String::from(include_str!("effects/header.wgsl"));
        if TransKind::find(kind.key).is_some() {
            text += include_str!("transitions/header.wgsl");
        }
        text += "struct Values {\n";
        for v in kind.values {
            let ty = match v.kind {
                ValueKind::Number | ValueKind::Angle => "f32",
                ValueKind::Point | ValueKind::Tint => "vec2f",
                // a vec4f has the numbers of four places
                ValueKind::Curve => "array<vec4f, 64>",
                ValueKind::Colour => "vec4f",
                ValueKind::Switch | ValueKind::Choice(_) | ValueKind::Path => "u32",
            };
            text += &format!("    @align(16) {}: {ty},\n", v.key);
        }
        text += "    @align(16) none: f32,\n}\n";
        for v in kind.values.iter().filter(|v| v.kind == ValueKind::Curve) {
            let key = v.key;
            text += &format!(
                "fn curve_{key}(x: f32) -> f32 {{\n    let at = clamp(x, 0.0, 1.0) * 255.0;\n    let i = min(u32(at), 254u);\n    \
                    return mix(v.{key}[i / 4u][i % 4u], v.{key}[(i + 1u) / 4u][(i + 1u) % 4u], at - f32(i));\n}}\n"
            );
        }
        text += &shader_of(kind);
        for p in kind.passes {
            let run = p.run;
            text += &format!(
                "\n@fragment fn {run}_f(@builtin(position) p: vec4f) -> @location(0) vec4f {{\n\
                    let uv = p.xy / e.size;\n    return finish({run}(uv), uv);\n}}\n"
            );
        }
        let d = &gpu.device;
        let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader =
            d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(kind.key), source: wgpu::ShaderSource::Wgsl(text.into()) });
        let groups = [Some(&self.values), Some(&self.pictures), Some(&self.tables.layout)];
        let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &groups[..if kind.key == LUT { 3 } else { 2 }],
            immediate_size: 0,
        });
        let pipe = |p: &Pass| {
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(kind.key),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("full_v"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(&format!("{}_f", p.run)),
                    compilation_options: Default::default(),
                    targets: &[Some(DEEP.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipes = kind.passes.iter().map(pipe).collect();
        match pollster::block_on(scope.pop()) {
            Some(e) => Err(e.to_string()),
            None => Ok(pipes),
        }
    }

    /// Run `effects` over `input`, which is left alone. Give the result back to `shelf` after use.
    /// None when there was nothing to do.
    pub fn run(
        &mut self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        input: &wgpu::Texture,
        effects: &[EffectNow],
        scene: Scene,
        masks: &Masks,
    ) -> Option<wgpu::Texture> {
        let mut done: Option<wgpu::Texture> = None;
        let mut solid = scene.solid;
        let white = self.white.clone();
        for e in effects {
            if self.pipe(gpu, e.kind, 0).is_none() {
                continue;
            }
            let orig = done.take().unwrap_or_else(|| input.clone());
            solid &= !matches!(e.kind.room, Room::Open(_));
            let mask = masks.get(&(scene.clip, e.id)).unwrap_or(&white);
            let known = e.people.as_ref().map(|l| self.tables.lines(gpu, l));
            let masks = [known.as_ref().unwrap_or(mask), mask];
            done = Some(self.passes(gpu, enc, [&orig, &orig], masks, (e, Scene { solid, turn: e.turn, ..scene })));
            if orig != *input {
                self.shelf.give(orig);
            }
        }
        done
    }

    /// Where each of `many` earlier pictures shows, the oldest first, as x, y, width and height: time slices that lie in rows or
    /// columns. None when they can be anywhere.
    /// Only while something moves: the sum goes through fewer roundings then, and is off by up to 3 of 255 in a few places. slit_scan.wgsl says how old the picture is at a place.
    pub(super) fn bands(&self, e: &EffectNow, scene: &Scene, many: usize, (w, h): (u32, u32)) -> Option<Vec<[u32; 4]>> {
        let kind = e.get("kind").round() as u32;
        if !self.quick || e.kind.key != "slit_scan" || kind > 3 {
            return None;
        }
        let (across, turned) = (kind >= 2, kind % 2 == 1);
        let (size, from, to) = if across { (w, scene.rect[0], scene.rect[2]) } else { (h, scene.rect[1], scene.rect[3]) };
        let one = |n: usize| {
            let ages = [n as f32 - 1.0, n as f32 + 1.0].map(|n| n / many as f32);
            let [a, b] = if turned { [1.0 - ages[1], 1.0 - ages[0]] } else { ages };
            // what lies beside the picture counts as its edge, and two pixels more hurt nobody
            let at = |x: f32| (from + x * (to - from)) * size as f32;
            let low = if a <= 0.0 { 0 } else { (at(a).floor() as i64 - 2).clamp(0, size as i64 - 1) as u32 };
            let high = if b >= 1.0 { size } else { (at(b).ceil() as i64 + 2).clamp(low as i64 + 1, size as i64) as u32 };
            if across { [low, 0, high - low, h] } else { [0, low, w, high - low] }
        };
        Some((1..=many).rev().map(one).collect())
    }

    /// An effect that needs earlier pictures: `older` are all of them, the oldest first, as large as `now`.
    pub(super) fn through_time(
        &mut self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        now: &wgpu::Texture,
        older: &[wgpu::Texture],
        (e, scene): (&EffectNow, Scene),
        masks: &Masks,
    ) -> Option<wgpu::Texture> {
        let (one, done) = (self.pipe(gpu, e.kind, 0)?, self.pipe(gpu, e.kind, 1)?);
        let size = (now.width(), now.height());
        let mut sum = now.clone();
        // Each shows in a band only: draw that beside the sum and put it in
        if let Some(bands) = self.bands(e, &scene, older.len(), size) {
            sum = self.shelf.take(&gpu.device, size.0, size.1, DEEP);
            super::begin(enc, &sum.create_view(&Default::default()), wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
            let next = self.shelf.take(&gpu.device, size.0, size.1, DEEP);
            for (i, (t, band)) in older.iter().zip(bands).enumerate() {
                let turn = [(older.len() - i) as f32, older.len() as f32, 0.0, 0.0];
                let picture = t.create_view(&Default::default());
                self.pass_on(gpu, enc, &one, [&sum, now], &picture, (e, Scene { turn, ..scene }, false), &next, Some(band));
                let [x, y, width, height] = band;
                let at = |t| wgpu::TexelCopyTextureInfo { origin: wgpu::Origin3d { x, y, z: 0 }, ..wgpu::Texture::as_image_copy(t) };
                enc.copy_texture_to_texture(at(&next), at(&sum), wgpu::Extent3d { width, height, depth_or_array_layers: 1 });
            }
            self.shelf.give(next);
            return Some(self.sum_up(gpu, enc, &done, [sum, now.clone()], older.len(), (e, scene), masks));
        }
        for (i, t) in older.iter().enumerate() {
            let turn = [(older.len() - i) as f32, older.len() as f32, 0.0, 0.0];
            let picture = t.create_view(&Default::default());
            let scene = Scene { turn, ..scene };
            let next = self.pass(gpu, enc, &one, [&sum, now], &picture, (e, scene, false), size);
            let old = std::mem::replace(&mut sum, next);
            if old != *now {
                self.shelf.give(old);
            }
        }
        Some(self.sum_up(gpu, enc, &done, [sum, now.clone()], older.len(), (e, scene), masks))
    }

    #[allow(clippy::too_many_arguments)]
    fn sum_up(
        &mut self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        done: &wgpu::RenderPipeline,
        [sum, now]: [wgpu::Texture; 2],
        many: usize,
        (e, scene): (&EffectNow, Scene),
        masks: &Masks,
    ) -> wgpu::Texture {
        let white = self.white.clone();
        let mask = masks.get(&(scene.clip, e.id)).unwrap_or(&white);
        let turn = [0.0, many as f32, 0.0, 0.0];
        let out = self.pass(gpu, enc, done, [&sum, &now], mask, (e, Scene { turn, ..scene }, true), (now.width(), now.height()));
        self.shelf.give(sum);
        out
    }

    /// Turn the picture `old` into `new`, both as big as the canvas. `picture` is a third one for the first pass.
    /// None when the shader does not work.
    pub(super) fn turn(
        &mut self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        [old, new]: [&wgpu::Texture; 2],
        picture: Option<&wgpu::Texture>,
        now: (&EffectNow, Scene),
    ) -> Option<wgpu::Texture> {
        self.pipe(gpu, now.0.kind, 0)?;
        let new = new.create_view(&Default::default());
        Some(self.passes(gpu, enc, [picture.unwrap_or(old), old], [&new, &new], now))
    }

    /// All passes of one effect, the first one gets `first`. The second mask is for the last pass, the first one for all before.
    fn passes(
        &mut self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        [first, orig]: [&wgpu::Texture; 2],
        masks: [&wgpu::TextureView; 2],
        (e, scene): (&EffectNow, Scene),
    ) -> wgpu::Texture {
        // the picture so far and how often it was halved
        let (mut src, mut small) = (first.clone(), 0);
        for (i, p) in e.kind.passes.iter().enumerate() {
            let last = i + 1 == e.kind.passes.len();
            let want = match p.size {
                _ if last => 0,
                PassSize::Full => 0,
                PassSize::Half => 1,
                PassSize::By(length) => (e.get(length) * scene.turn[2] * scene.unit / 16.0).max(1.0).log2().ceil() as u32,
            };
            // step by step, or fine details would flicker
            let steps = (small + 1..want).map(|n| (&OWN, HALF, n)).chain([(e.kind, i, want)]);
            for (kind, pass, n) in steps {
                let Some(pipe) = self.pipe(gpu, kind, pass) else { continue };
                // a transition has nothing to mix with
                let last = last && pass == i && kind.key == e.kind.key && e.id != TRANS;
                let size = (orig.width().div_ceil(1 << n), orig.height().div_ceil(1 << n));
                let mask = masks[(i + 1 == e.kind.passes.len()) as usize];
                let now = self.pass(gpu, enc, &pipe, [&src, orig], mask, (e, scene, last), size);
                let old = std::mem::replace(&mut src, now);
                if old != *first {
                    self.shelf.give(old);
                }
            }
            small = want;
        }
        src
    }

    /// A picture out of nothing, the first pass of `e`. In `scene` one canvas height is as many times the picture as `unit` says.
    pub(super) fn paint(
        &mut self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        e: &EffectNow,
        scene: Scene,
        size: (u32, u32),
    ) -> Option<wgpu::Texture> {
        let pipe = self.pipe(gpu, e.kind, 0)?;
        let white = self.white.clone();
        let none = self.shelf.take(&gpu.device, 1, 1, DEEP);
        let out = self.pass(gpu, enc, &pipe, [&none, &none], &white, (e, scene, false), size);
        self.shelf.give(none);
        Some(out)
    }

    /// Multiply a picture with the mask of its clip.
    pub(super) fn cut(
        &mut self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        input: wgpu::Texture,
        scene: Scene,
        mask: &wgpu::TextureView,
    ) -> wgpu::Texture {
        let Some(pipe) = self.pipe(gpu, &OWN, CUT) else { return input };
        let none = EffectNow::plain(&OWN);
        let size = (input.width(), input.height());
        let out = self.pass(gpu, enc, &pipe, [&input, &input], mask, (&none, scene, false), size);
        self.shelf.give(input);
        out
    }

    /// Cut `input` with the shape or the brightness of `by`, both as large as the canvas.
    pub(super) fn matte(
        &mut self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        input: wgpu::Texture,
        by: wgpu::Texture,
        m: Matte,
    ) -> wgpu::Texture {
        let Some(pipe) = self.pipe(gpu, &OWN, MATTE) else { return input };
        // the mix is of no use here, it says which way
        let how = EffectNow { mix: m.luma as u8 as f32 + 2.0 * m.invert as u8 as f32, ..EffectNow::plain(&OWN) };
        let size = (input.width(), input.height());
        let all = [0.0, 0.0, 1.0, 1.0];
        let scene = Scene { rect: all, all, unit: size.1 as f32, solid: false, time: 0.0, frame: 0, seed: 0, clip: 0, turn: [1.0; 4] };
        let mask = by.create_view(&Default::default());
        let out = self.pass(gpu, enc, &pipe, [&input, &input], &mask, (&how, scene, false), size);
        self.shelf.give(input);
        self.shelf.give(by);
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn pass(
        &mut self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        pipe: &wgpu::RenderPipeline,
        [src, orig]: [&wgpu::Texture; 2],
        mask: &wgpu::TextureView,
        now: (&EffectNow, Scene, bool),
        size: (u32, u32),
    ) -> wgpu::Texture {
        let out = self.shelf.take(&gpu.device, size.0, size.1, DEEP);
        self.pass_on(gpu, enc, pipe, [src, orig], mask, now, &out, None);
        out
    }

    /// Draw on `out`, and with `part` only on that much of it: x, y, width and height. What else is there is of no use then.
    #[allow(clippy::too_many_arguments)]
    fn pass_on(
        &mut self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        pipe: &wgpu::RenderPipeline,
        [src, orig]: [&wgpu::Texture; 2],
        mask: &wgpu::TextureView,
        (e, scene, last): (&EffectNow, Scene, bool),
        out: &wgpu::Texture,
        part: Option<[u32; 4]>,
    ) {
        let d = &gpu.device;
        let size = (out.width(), out.height());
        let env = Env {
            rect: scene.rect,
            all: scene.all,
            size: [size.0 as f32, size.1 as f32],
            unit: scene.unit * size.1 as f32 / orig.height() as f32,
            time: scene.time,
            frame: scene.frame,
            seed: scene.seed,
            solid: scene.solid as u32,
            last: last as u32,
            mix: e.mix,
            _pad: [0.0; 3],
            turn: scene.turn,
        };
        let mut bytes = vec![0u8; 256];
        bytes[..size_of::<Env>()].copy_from_slice(bytemuck::bytes_of(&env));
        let mut curves = e.curves.iter();
        for (v, now) in e.kind.values.iter().zip(&e.values) {
            if v.kind == ValueKind::Curve
                && let Some(all) = curves.next()
            {
                // every tone of a common video lies on one of them
                bytes.extend_from_slice(bytemuck::cast_slice(&heights(&bends(all), (0..256).map(|i| i as f32 / 255.0))));
                continue;
            }
            let whole = matches!(v.kind, ValueKind::Switch | ValueKind::Choice(_));
            let raw = if whole { [now[0].round() as u32, 0, 0, 0] } else { now.map(f32::to_bits) };
            bytes.extend_from_slice(bytemuck::bytes_of(&raw));
        }
        bytes.extend([0; 16]);
        let buffer =
            d.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: &bytes, usage: wgpu::BufferUsages::UNIFORM });
        let piece = |offset, size| {
            let size = std::num::NonZeroU64::new(size);
            wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &buffer, offset, size })
        };
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let values = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.values,
            entries: &[entry(0, piece(0, size_of::<Env>() as u64)), entry(1, piece(256, bytes.len() as u64 - 256))],
        });
        let views = [src, orig].map(|t| t.create_view(&Default::default()));
        let pictures = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pictures,
            entries: &[
                entry(0, wgpu::BindingResource::TextureView(&views[0])),
                entry(1, wgpu::BindingResource::TextureView(&views[1])),
                entry(2, wgpu::BindingResource::Sampler(&self.sampler)),
                entry(3, wgpu::BindingResource::TextureView(mask)),
            ],
        });
        let view = out.create_view(&Default::default());
        let load = if part.is_some() { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) };
        let mut pass = super::begin(enc, &view, load);
        if let Some([x, y, w, h]) = part {
            pass.set_scissor_rect(x, y, w, h);
        }
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, &values, &[]);
        pass.set_bind_group(1, &pictures, &[]);
        if e.kind.key == LUT {
            pass.set_bind_group(2, &self.tables.get(gpu, e.lut.as_deref()), &[]);
        }
        pass.draw(0..3, 0..1);
    }
}
