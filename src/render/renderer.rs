use crate::media::{Frame, Pool, Spec};
use crate::model::*;
use crate::render::between::{Passes, Tween};
use crate::render::blur::{Blur, samples};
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

/// the last two pictures of a clip that shows what is between them, by decoder and number
type Pair = (Spec, [(i64, Arc<Frame>); 2]);

/// a clip on the screen: the boxes to draw, once for every sample of its motion blur
struct Layer {
    id: Id,
    samples: Vec<Vec<Uniform>>,
}

pub struct Renderer {
    pub gpu: Gpu,
    pub pool: Pool,
    text: Text,
    /// by clip and canvas size, the preview and `natural` ask for different ones
    texts: HashMap<(Id, u32, u32), (TextStyle, Arc<Frame>)>,
    /// texts that move letter by letter right now, with the boxes of the letters and the font size
    letters: HashMap<Id, (TextStyle, u32, u32, Arc<Frame>, Vec<[f32; 4]>, f32)>,
    pictures: HashMap<Id, Picture>,
    pairs: HashMap<Id, Pair>,
    /// made when the first clip wants pictures between its frames
    passes: Option<Passes>,
    tweens: HashMap<Id, (Tween, wgpu::BindGroup)>,
    /// made when the first layer is blurred
    blur: Option<Blur>,
    layer: wgpu::RenderPipeline,
    luma: wgpu::RenderPipeline,
    chroma: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    pub target: wgpu::Texture,
    nv12: Option<[wgpu::Texture; 2]>,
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
        let pipe = |groups: &[Option<&wgpu::BindGroupLayout>], v: &str, f: &str, format, strip: bool| {
            let layout =
                d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: groups, immediate_size: 0 });
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(f),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some(v), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState {
                    topology: if strip { wgpu::PrimitiveTopology::TriangleStrip } else { wgpu::PrimitiveTopology::TriangleList },
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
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
        };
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
            text: Text::default(),
            texts: HashMap::new(),
            letters: HashMap::new(),
            pictures: HashMap::new(),
            pairs: HashMap::new(),
            passes: None,
            tweens: HashMap::new(),
            blur: None,
            layer,
            luma,
            chroma,
            sampler,
            target,
            nv12: None,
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
            Kind::Text(s) => {
                let k = p.h as f32 / 540.0;
                let f = self.text_frame(c, s, ((p.w as f32 / k) as u32, 540), 1.0);
                (f.w as f32 * k, f.h as f32 * k)
            }
        }
    }

    /// Draw one frame of the project into `target`. False when some pictures were not ready.
    pub fn draw(&mut self, p: &Project, frame: i64, size: (u32, u32), wait: bool) -> bool {
        let canvas_px = (size.0 as f32, size.1 as f32);
        let mut ready = true;
        let mut layers: Vec<Layer> = vec![];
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
                let l = look(p, n, m, size, k);
                self.pool.rate = Some(l.rate);
                self.pool.prepare(n.id, &l.spec, l.k);
            }
            let Some(i) = track.at(frame) else { continue };
            let c = &track.clips[i];
            let trans = c.trans.filter(|t| frame - c.start < t.len);
            let before = trans.and_then(|_| track.before(i));
            let x = trans.map_or(1.0, |t| ((frame - c.start) as f32 + 0.5) / t.len as f32);

            for (c, i, leaving) in before.map(|b| (b, i - 1, true)).into_iter().chain([(c, i, false)]) {
                let t = (frame - c.start) as f64;
                let tail = track.tail(i);
                let mut between = None;
                let (pic, natural) = match &c.kind {
                    Kind::Text(s) => {
                        let sharp = detail(c).clamp(0.5, 4.0);
                        let f = self.text_frame(c, s, size, sharp);
                        let n = (f.w as f32 / sharp, f.h as f32 / sharp);
                        (Some(f), n)
                    }
                    Kind::Media(_) => {
                        let Some(m) = p.media_of(c).filter(|m| m.video) else { continue };
                        let l = look(p, c, m, size, frame - c.start);
                        self.pool.rate = Some(l.rate);
                        let (f, right) = match l.mix {
                            None => self.pool.get(c.id, &l.spec, l.k, wait),
                            Some((x, next)) => {
                                let (pair, right) = self.pair(c.id, &l, next, wait);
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
                let sharp = detail(c).clamp(0.5, 4.0);
                if let Kind::Text(s) = &c.kind
                    && c.moves_letters(t, tail)
                {
                    let (w, h) = ((size.0 as f32 * sharp) as u32, (size.1 as f32 * sharp) as u32);
                    if self.letters.get(&c.id).is_none_or(|l| (&l.0, l.1, l.2) != (s, w, h)) {
                        let l = self.text.letters(s, w, h);
                        self.letters.insert(c.id, (s.clone(), w, h, Arc::new(l.frame), l.boxes, l.size));
                    }
                }
                let letters = self.letters.get(&c.id).filter(|_| c.moves_letters(t, tail));
                // all boxes of the clip at a moment, which can be a part of a frame away for motion blur
                let boxes = |t: f64| {
                    let mut u = place(c, t, &c.poses(t, tail, p.fps), natural, canvas_px);
                    u.more[0] *= if leaving && t >= c.len as f64 { 1.0 } else { c.fade(t + 0.5) };
                    u.more[1] = if between.is_some() { 2.0 } else { pic.rgba as u8 as f32 };
                    let across = (u.ax[0].hypot(u.ax[1]), u.ax[2].hypot(u.ax[3]));
                    let shrink = (pic.w as f32 / across.0).max(pic.h as f32 / across.1);
                    u.texel = [pic.w as f32, pic.h as f32, shrink.ceil().clamp(1.0, 8.0), 0.0];
                    if let Some(tr) = trans {
                        cross(&mut u, tr.kind, x, leaving, canvas_px);
                    }
                    let (Kind::Text(s), Some(l)) = (&c.kind, letters) else { return vec![u] };
                    let mut out = vec![];
                    if let Some(back) = s.back {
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
                let samples = samples(c.shutter.unwrap_or(p.shutter), t, (c.len + tail) as f64, boxes);
                let pic = letters.map_or(pic, |l| l.3.clone());
                layers.push(Layer { id: c.id, samples });
                match between {
                    Some((pair, x, how)) => self.tween(c.id, pair, x, how),
                    None => {
                        self.tweens.remove(&c.id);
                        self.upload(c.id, pic);
                    }
                }
            }
        }

        let d = &self.gpu.device;
        if self.target.width() != size.0 || self.target.height() != size.1 {
            self.target = canvas(d, size.0, size.1, wgpu::TextureFormat::Rgba8Unorm);
            self.nv12 = None;
        }
        if self.blur.as_ref().is_some_and(|b| (b.one.width(), b.one.height()) != size) {
            self.blur = None;
        }
        if self.blur.is_none() && layers.iter().any(|l| l.samples.len() > 1) {
            self.blur = Some(Blur::new(d, size.0, size.1));
        }
        let all: Vec<&Uniform> = layers.iter().flat_map(|l| l.samples.iter().flatten()).collect();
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
        let black = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        let draw = |enc: &mut wgpu::CommandEncoder, on: &wgpu::Texture, load, what: &[(Id, usize, &Vec<Uniform>)]| {
            let view = on.create_view(&Default::default());
            let mut pass = begin(enc, &view, load);
            pass.set_pipeline(&self.layer);
            for (id, first, boxes) in what {
                let bind = self.tweens.get(id).map_or_else(|| &self.pictures[id].bind, |t| &t.1);
                for i in (0..boxes.len()).filter(|i| boxes[*i].more[0] > 0.0) {
                    pass.set_bind_group(0, &uniforms, &[(first + i) as u32 * 256]);
                    pass.set_bind_group(1, bind, &[]);
                    pass.draw(0..4, 0..1);
                }
            }
        };
        // sharp layers go straight onto the picture, blurred ones are added up next to it first
        draw(&mut enc, &self.target, black, &[]);
        let (mut first, mut sharp) = (0, vec![]);
        for l in &layers {
            let n = l.samples.len();
            if n > 1 {
                draw(&mut enc, &self.target, wgpu::LoadOp::Load, &std::mem::take(&mut sharp));
            }
            for (i, boxes) in l.samples.iter().enumerate() {
                if let Some(b) = self.blur.as_ref().filter(|_| n > 1) {
                    draw(&mut enc, &b.one, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), &[(l.id, first, boxes)]);
                    b.add(d, &mut enc, i, n);
                } else {
                    sharp.push((l.id, first, boxes));
                }
                first += boxes.len();
            }
            if let Some(b) = self.blur.as_ref().filter(|_| n > 1) {
                b.lay(d, &mut enc, &self.target);
            }
        }
        draw(&mut enc, &self.target, wgpu::LoadOp::Load, &sharp);
        self.gpu.queue.submit([enc.finish()]);

        // textures and text of clips that left the screen
        let seen = |id: &Id| layers.iter().any(|l| l.id == *id);
        self.pictures.retain(|id, _| seen(id));
        self.letters.retain(|id, _| seen(id));
        self.pairs.retain(|id, _| seen(id));
        self.tweens.retain(|id, _| seen(id));
        if self.texts.len() > 200 {
            self.texts.retain(|t, _| seen(&t.0));
        }
        ready
    }

    fn upload(&mut self, id: Id, f: Arc<Frame>) {
        if self.pictures.get(&id).is_some_and(|p| Arc::ptr_eq(&p.frame, &f)) {
            return;
        }
        let same = self.pictures.get(&id).is_some_and(|p| (p.frame.w, p.frame.h, p.frame.data.len()) == (f.w, f.h, f.data.len()));
        let d = &self.gpu.device;
        if !same {
            let tex = planes(d, &f);
            let bind = self.bind(&tex);
            self.pictures.insert(id, Picture { frame: f.clone(), tex, bind });
        }
        let p = self.pictures.get_mut(&id).unwrap();
        p.frame = f.clone();
        fill(&self.gpu.queue, &p.tex, &f);
    }

    fn bind(&self, tex: &[wgpu::Texture; 2]) -> wgpu::BindGroup {
        let views = [tex[0].create_view(&Default::default()), tex[1].create_view(&Default::default())];
        self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layer.get_bind_group_layout(1),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&views[0]) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&views[1]) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        })
    }

    /// The two pictures around a moment, the closer one before first. Err has what there is when they are not both there.
    #[allow(clippy::type_complexity)]
    fn pair(&mut self, id: Id, l: &Look, next: i64, wait: bool) -> (Result<[Arc<Frame>; 2], Option<Arc<Frame>>>, bool) {
        let old = self.pairs.get(&id).filter(|p| p.0 == l.spec).cloned();
        let have = |k: i64| old.iter().flat_map(|p| &p.1).find(|f| f.0 == k).map(|f| f.1.clone());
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
        self.pairs.insert(id, (l.spec.clone(), pair.clone()));
        let mut out = pair.map(|p| p.1);
        if next < l.k {
            out.swap(0, 1);
        }
        (Ok(out), true)
    }

    /// make the picture of a clip out of two
    fn tween(&mut self, id: Id, [a, b]: [Arc<Frame>; 2], x: f32, how: Between) {
        let Gpu { device: d, queue: q, .. } = &self.gpu;
        let passes = self.passes.get_or_insert_with(|| Passes::new(d));
        let old = self.tweens.remove(&id);
        let was = old.as_ref().map(|t| t.0.out.clone());
        let bind = old.as_ref().map(|t| t.1.clone());
        let mut slot = old.map(|t| t.0);
        passes.make(d, q, &mut slot, [&a, &b], x, how);
        let t = slot.unwrap();
        let bind = bind.filter(|_| was.as_ref() == Some(&t.out)).unwrap_or_else(|| self.bind(&[t.out.clone(), t.out.clone()]));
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
            let src = self.target.create_view(&Default::default());
            for (pipe, out) in [&self.luma, &self.chroma].into_iter().zip(out.iter()) {
                let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &pipe.get_bind_group_layout(0),
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&src) }],
                });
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

/// one side of a transition that is `x` of the way through
fn cross(u: &mut Uniform, kind: TransKind, x: f32, leaving: bool, canvas: (f32, f32)) {
    let (w, h) = canvas;
    let ease = x * x * (3.0 - 2.0 * x);
    let mut push = |dx: f32, dy: f32| {
        let k = if leaving { ease } else { ease - 1.0 };
        u.shift(1.0, [dx * k * w, dy * k * h]);
    };
    match kind {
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

pub(super) fn canvas(d: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
    d.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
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
