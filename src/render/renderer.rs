use super::visual::{Visuals, heights};
use crate::audio::Bank;
use crate::media::{Frame, Pool};
use crate::model::*;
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
struct Layer {
    clip: Id,
    u: Uniform,
    blend: Blend,
    /// comes out of this one of the stacks, not straight from the clip
    stack: Option<usize>,
}

/// a clip on its way through its effects
struct Stack {
    clip: Id,
    sheet: Sheet,
    effects: Vec<EffectNow>,
    scene: Scene,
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
    /// `u` is where the clip goes, drawn at `scale` times `natural`. Gives where the finished texture goes instead.
    fn new(
        u: &Uniform,
        look: Look,
        (scale, natural): (f32, (f32, f32)),
        effects: Vec<EffectNow>,
        limit: u32,
        split: impl FnOnce(Uniform) -> Vec<Uniform>,
    ) -> Option<(Uniform, Stack)> {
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
        Some((sheet.placed, Stack { clip: look.clip, sheet, effects, scene }))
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
    layer: wgpu::RenderPipeline,
    /// the same into a texture for effects, and one that mixes with the picture below. Made when first needed.
    deep: Option<wgpu::RenderPipeline>,
    blender: Option<wgpu::RenderPipeline>,
    pub chain: Chain,
    /// Cut a picture or one of its effects to a shape: by clip and effect, effect 0 is the picture itself, before any effect.
    /// A mask covers the whole picture before cropping, its red says how much is seen. Whoever makes masks puts them here
    /// before `draw`.
    pub masks: Masks,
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
            layer,
            deep: None,
            blender: None,
            chain: Chain::new(&gpu, sampler.clone()),
            masks: Masks::new(),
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
        self.now = frame;
        let video: Vec<_> = p.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hide).collect();

        for track in &video {
            // open the next clip early, so the cut to it does not wait for a decoder
            let step = self.pool.step;
            let next = if step < 0 {
                // backwards a clip shows up first where the transition out of it ends
                track.clips.iter().enumerate().rev().find_map(|(i, c)| {
                    let after = track.clips.get(i + 1).filter(|n| n.start == c.end()).and_then(|n| n.trans);
                    let end = c.end() + after.map_or(0, |t| t.len);
                    (end <= frame).then_some((c, frame - end, end - 1 - c.start))
                })
            } else {
                track.clips.iter().find(|c| c.start > frame).map(|c| (c, c.start - frame, 0))
            };
            if (wait || step != 0)
                && let Some((n, away, k)) = next
                && away < p.fps.f64() as i64 * step.abs().max(1)
                && let Some(m) = p.media_of(n).filter(|m| m.video)
            {
                let s = spec(p, n, m, size);
                self.pool.prepare(n.id, &s, k);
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
            let Some(i) = track.at(frame) else { continue };
            let c = &track.clips[i];
            let trans = c.trans.filter(|t| frame - c.start < t.len);
            let before = trans.and_then(|_| track.before(i));
            let x = trans.map_or(1.0, |t| ((frame - c.start) as f32 + 0.5) / t.len as f32);

            for (c, i, leaving) in before.map(|b| (b, i - 1, true)).into_iter().chain([(c, i, false)]) {
                let t = (frame - c.start) as f64;
                let tail = track.tail(i);
                // ponytail: a text whose size or colour moves is painted anew for every frame, on the processor
                let style = c.style(t);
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
                        let limit = self.gpu.device.limits().max_texture_dimension_2d;
                        let px = |x: f32| ((x * detail(c).clamp(0.25, 4.0)) as u32).clamp(4, limit);
                        ready &= self.visual(p, c.id, v, frame, (px(natural.0), px(natural.1)), wait);
                        (self.pictures.get(&c.id).map(|p| p.frame.clone()), natural)
                    }
                    Kind::Media(_) => {
                        let Some(m) = p.media_of(c).filter(|m| m.video) else { continue };
                        let (f, right) = self.pool.get(c.id, &spec(p, c, m, size), frame - c.start, wait);
                        ready &= right;
                        (f, fit(m.w as f32, m.h as f32, canvas_px))
                    }
                };
                let Some(pic) = pic else { continue };
                let mut u = place(c, t, &c.poses(t, tail, p.fps), natural, canvas_px);
                u.more[0] *= if leaving && t >= c.len as f64 { 1.0 } else { c.fade(t + 0.5) };
                u.more[1] = pic.rgba as u8 as f32;
                u.texel = [pic.w as f32, pic.h as f32, 1.0, 0.0];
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
                        _ if leaving => {}
                        TransKind::Dissolve => u.more[0] *= x,
                        TransKind::WipeLeft => u.window[0] = w * (1.0 - x),
                        TransKind::WipeRight => u.window[2] = w * x,
                        TransKind::WipeUp => u.window[1] = h * (1.0 - x),
                        TransKind::WipeDown => u.window[3] = h * x,
                    }
                }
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
                let split = |u: Uniform| {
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

                let effects = c.effects_at(t);
                let masked = self.masks.contains_key(&(c.id, 0));
                // letters that mix with the picture below have to become one picture first, they overlap
                if effects.is_empty() && !masked && (letters.is_none() || c.blend == Blend::Normal) {
                    layers.extend(split(u).into_iter().map(|u| Layer { clip: c.id, u, blend: c.blend, stack: None }));
                    self.upload(c.id, pic);
                    continue;
                }
                let limit = self.gpu.device.limits().max_texture_dimension_2d;
                let run = t as i64 + c.done;
                let look = Look {
                    clip: c.id,
                    seed: if c.seed == 0 { c.id } else { c.seed },
                    solid: !pic.rgba && !masked,
                    time: p.fps.secs(run) as f32,
                    frame: run as i32,
                };
                let Some((u, stack)) = Stack::new(&u, look, (sharpness(c, t), natural), effects, limit, split) else { continue };
                layers.push(Layer { clip: c.id, u, blend: c.blend, stack: Some(stacks.len()) });
                stacks.push(stack);
                self.upload(c.id, pic);
            }
        }
        self.compose(&mut layers, &stacks, size);

        // textures and text of clips that left the screen
        self.pictures.retain(|id, _| layers.iter().any(|l| l.clip == *id));
        self.letters.retain(|id, _| layers.iter().any(|l| l.clip == *id));
        if self.texts.len() > 200 {
            self.texts.retain(|t, _| layers.iter().any(|l| l.clip == t.0));
        }
        ready
    }

    /// Draw these layers into `target`, the first one at the bottom.
    fn compose(&mut self, layers: &mut Vec<Layer>, stacks: &[Stack], size: (u32, u32)) {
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
        let all: Vec<&Uniform> = layers.iter().map(|l| &l.u).chain(stacks.iter().flat_map(|s| &s.sheet.parts)).collect();
        let mut bytes = vec![0u8; 256 * all.len().max(1)];
        for (i, u) in all.into_iter().enumerate() {
            bytes[i * 256..][..size_of::<Uniform>()].copy_from_slice(bytemuck::bytes_of(u));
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
        // Something that changes the finished picture so far, like an adjustment layer, belongs between two passes too.
        while i < layers.len() || load != wgpu::LoadOp::Load {
            if layers.get(i).is_some_and(|l| l.blend != Blend::Normal) {
                let t = below
                    .get_or_insert_with(|| self.chain.shelf.take(&self.gpu.device, size.0, size.1, wgpu::TextureFormat::Rgba8Unorm))
                    .clone();
                enc.copy_texture_to_texture(self.target.as_image_copy(), t.as_image_copy(), t.size());
            }
            let mut pass = begin(&mut enc, &view, load);
            load = wgpu::LoadOp::Load;
            let from = i;
            while let Some(l) = layers.get(i).filter(|l| i == from || l.blend == Blend::Normal) {
                pass.set_pipeline(&self.layer);
                if let (true, Some(t), Some(pipe)) = (l.blend != Blend::Normal, &below, &self.blender) {
                    pass.set_pipeline(pipe);
                    pass.set_bind_group(2, &one(&self.gpu.device, &pipe.get_bind_group_layout(2), t), &[]);
                }
                pass.set_bind_group(0, &uniforms, &[i as u32 * 256]);
                let bind = l.stack.map_or(&self.pictures[&l.clip].bind, |s| &made[s].1);
                pass.set_bind_group(1, bind, &[]);
                pass.draw(0..4, 0..1);
                i += 1;
            }
        }
        self.gpu.queue.submit([enc.finish()]);
        made.into_iter().map(|m| m.0).chain(below).for_each(|t| self.chain.shelf.give(t));
        self.chain.shelf.tidy();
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
        let layer = |u, stack| Layer { clip: CARD, u, blend: Blend::Normal, stack };
        let mut layers = vec![layer(ground, None), layer(u, None)];
        let mut stacks = vec![];
        let limit = self.gpu.device.limits().max_texture_dimension_2d;
        if let Some((u, stack)) = Stack::new(&u, look, (k, size), effects.to_vec(), limit, |u| vec![u]) {
            layers[1] = layer(u, Some(0));
            stacks.push(stack);
        }
        let card = self.card.take().unwrap_or_else(|| canvas(&self.gpu.device, pic.w, pic.h, wgpu::TextureFormat::Rgba8Unorm));
        let mine = std::mem::replace(&mut self.target, card);
        self.compose(&mut layers, &stacks, (pic.w, pic.h));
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
            let deep = self.deep.get_or_insert_with(|| {
                let d = &gpu.device;
                let shader = d.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
                let groups = [0, 1].map(|i| self.layer.get_bind_group_layout(i));
                pipe(d, &shader, &groups.each_ref().map(Some), "layer_v", "layer_f", DEEP, true)
            });
            let mut t = self.chain.shelf.take(&gpu.device, s.sheet.size.0, s.sheet.size.1, DEEP);
            {
                let view = t.create_view(&Default::default());
                let mut pass = begin(enc, &view, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
                pass.set_pipeline(deep);
                pass.set_bind_group(1, &self.pictures[&s.clip].bind, &[]);
                for _ in &s.sheet.parts {
                    pass.set_bind_group(0, uniforms, &[at * 256]);
                    pass.draw(0..4, 0..1);
                    at += 1;
                }
            }
            if let Some(mask) = self.masks.get(&(s.clip, 0)) {
                t = self.chain.cut(&gpu, enc, t, s.scene, mask);
            }
            if let Some(done) = self.chain.run(&gpu, enc, &t, &s.effects, s.scene, &self.masks) {
                self.chain.shelf.give(std::mem::replace(&mut t, done));
            }
            let view = t.create_view(&Default::default());
            let bind = self.bind([&view, &self.chain.white]);
            out.push((t, bind));
        }
        out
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

    fn upload(&mut self, id: Id, f: Arc<Frame>) {
        if self.pictures.get(&id).is_some_and(|p| Arc::ptr_eq(&p.frame, &f)) {
            return;
        }
        let same = self.pictures.get(&id).is_some_and(|p| (p.frame.w, p.frame.h, p.frame.data.len()) == (f.w, f.h, f.data.len()));
        let d = &self.gpu.device;
        if !same {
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
            let tex = if f.rgba {
                // a text split into letters brings a map of them
                let map = f.data.len() as u32 > f.w * f.h * 4;
                [make(f.w, f.h, Rgba8Unorm), if map { make(f.w, f.h, Rg8Unorm) } else { make(1, 1, Rg8Unorm) }]
            } else {
                [make(f.w, f.h, R8Unorm), make(f.w / 2, f.h / 2, Rg8Unorm)]
            };
            let views = [tex[0].create_view(&Default::default()), tex[1].create_view(&Default::default())];
            let bind = self.bind([&views[0], &views[1]]);
            self.pictures.insert(id, Picture { frame: f.clone(), tex, bind });
        }
        let p = self.pictures.get_mut(&id).unwrap();
        p.frame = f.clone();
        let write = |tex: &wgpu::Texture, data: &[u8], row: u32| {
            let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None };
            self.gpu.queue.write_texture(tex.as_image_copy(), data, layout, tex.size());
        };
        if f.rgba {
            let (rgba, map) = f.data.split_at((f.w * f.h * 4) as usize);
            write(&p.tex[0], rgba, f.w * 4);
            if !map.is_empty() {
                write(&p.tex[1], map, f.w * 2);
            }
        } else {
            let y = (f.w * f.h) as usize;
            write(&p.tex[0], &f.data[..y], f.w);
            write(&p.tex[1], &f.data[y..], f.w);
        }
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

/// a bind group with only this texture
fn one(d: &wgpu::Device, layout: &wgpu::BindGroupLayout, t: &wgpu::Texture) -> wgpu::BindGroup {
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
