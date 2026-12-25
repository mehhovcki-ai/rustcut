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

pub struct Renderer {
    pub gpu: Gpu,
    pub pool: Pool,
    text: Text,
    /// by clip and canvas size, the preview and `natural` ask for different ones
    texts: HashMap<(Id, u32, u32), (TextStyle, Arc<Frame>)>,
    /// texts that move letter by letter right now, with the boxes of the letters and the font size
    letters: HashMap<Id, (TextStyle, u32, u32, Arc<Frame>, Vec<[f32; 4]>, f32)>,
    pictures: HashMap<Id, Picture>,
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
        let mut layers: Vec<(Id, Uniform)> = vec![];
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
            let Some(i) = track.at(frame) else { continue };
            let c = &track.clips[i];
            let trans = c.trans.filter(|t| frame - c.start < t.len);
            let before = trans.and_then(|_| track.before(i));
            let x = trans.map_or(1.0, |t| ((frame - c.start) as f32 + 0.5) / t.len as f32);

            for (c, i, leaving) in before.map(|b| (b, i - 1, true)).into_iter().chain([(c, i, false)]) {
                let t = (frame - c.start) as f64;
                let tail = track.tail(i);
                let (pic, natural) = match &c.kind {
                    Kind::Text(s) => {
                        let sharp = detail(c).clamp(0.5, 4.0);
                        let f = self.text_frame(c, s, size, sharp);
                        let n = (f.w as f32 / sharp, f.h as f32 / sharp);
                        (Some(f), n)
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
                let across = (u.ax[0].hypot(u.ax[1]), u.ax[2].hypot(u.ax[3]));
                let shrink = (pic.w as f32 / across.0).max(pic.h as f32 / across.1);
                u.texel = [pic.w as f32, pic.h as f32, shrink.ceil().clamp(1.0, 8.0), 0.0];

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
                if let Kind::Text(s) = &c.kind
                    && c.moves_letters(t, tail)
                {
                    if let Some(back) = s.back {
                        let a = back[3] as f32 / 255.0;
                        let fill = [0, 1, 2].map(|i| back[i] as f32 / 255.0 * a);
                        // it has to be there before the letters are
                        let x = ((t as f32 + 0.5) / (p.fps.f64() as f32 * 0.2))
                            .min((c.len as f32 + tail as f32 - t as f32 - 0.5) / (p.fps.f64() as f32 * 0.2));
                        let mut b = u;
                        b.more[0] *= x.clamp(0.0, 1.0);
                        b.fill = [fill[0], fill[1], fill[2], a];
                        layers.push((c.id, b));
                    }
                    let sharp = detail(c).clamp(0.5, 4.0);
                    let (w, h) = ((size.0 as f32 * sharp) as u32, (size.1 as f32 * sharp) as u32);
                    if self.letters.get(&c.id).is_none_or(|l| (&l.0, l.1, l.2) != (s, w, h)) {
                        let l = self.text.letters(s, w, h);
                        self.letters.insert(c.id, (s.clone(), w, h, Arc::new(l.frame), l.boxes, l.size));
                    }
                    let l = &self.letters[&c.id];
                    let pic = l.3.clone();
                    for (i, part) in l.4.iter().enumerate().filter(|(_, b)| b[0] < b[2]) {
                        let poses = c.letter(t, tail, p.fps, i, l.4.len());
                        layers.push((c.id, u.letter(i, *part, &poses, (pic.w as f32, pic.h as f32), l.5)));
                    }
                    self.upload(c.id, pic);
                    continue;
                }
                self.upload(c.id, pic);
                layers.push((c.id, u));
            }
        }

        let d = &self.gpu.device;
        if self.target.width() != size.0 || self.target.height() != size.1 {
            self.target = canvas(d, size.0, size.1, wgpu::TextureFormat::Rgba8Unorm);
            self.nv12 = None;
        }
        let mut bytes = vec![0u8; 256 * layers.len().max(1)];
        for (i, (_, u)) in layers.iter().enumerate() {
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
        {
            let view = self.target.create_view(&Default::default());
            let mut pass = begin(&mut enc, &view);
            pass.set_pipeline(&self.layer);
            for (i, (id, _)) in layers.iter().enumerate().filter(|(_, l)| l.1.more[0] > 0.0) {
                pass.set_bind_group(0, &uniforms, &[i as u32 * 256]);
                pass.set_bind_group(1, &self.pictures[id].bind, &[]);
                pass.draw(0..4, 0..1);
            }
        }
        self.gpu.queue.submit([enc.finish()]);

        // textures and text of clips that left the screen
        self.pictures.retain(|id, _| layers.iter().any(|l| l.0 == *id));
        self.letters.retain(|id, _| layers.iter().any(|l| l.0 == *id));
        if self.texts.len() > 200 {
            self.texts.retain(|t, _| layers.iter().any(|l| l.0 == t.0));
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
            let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.layer.get_bind_group_layout(1),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&views[0]) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&views[1]) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            });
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
            let src = self.target.create_view(&Default::default());
            for (pipe, out) in [&self.luma, &self.chroma].into_iter().zip(out.iter()) {
                let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &pipe.get_bind_group_layout(0),
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&src) }],
                });
                let view = out.create_view(&Default::default());
                let mut pass = begin(&mut enc, &view);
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

fn canvas(d: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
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

fn begin<'a>(enc: &'a mut wgpu::CommandEncoder, view: &wgpu::TextureView) -> wgpu::RenderPass<'a> {
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}
