use crate::media::{Frame, Pool, Spec};
use crate::project::{Clip, Id, Kind, Media, Param, Project, TextStyle, TrackKind, TransKind};
use crate::text::Text;
use eframe::wgpu;
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::util::DeviceExt;

#[derive(Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub name: String,
}

impl Gpu {
    /// for the command line and tests, the window brings its own
    pub fn headless() -> Result<Gpu, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let options = wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() };
        let adapter = pollster::block_on(instance.request_adapter(&options)).map_err(|e| format!("no usable graphics driver: {e}"))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&Gpu::wants(&adapter))).map_err(|e| e.to_string())?;
        let i = adapter.get_info();
        Ok(Gpu { device, queue, name: format!("{} ({:?})", i.name, i.backend) })
    }
    pub fn wants(adapter: &wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> {
        let max = adapter.limits().max_texture_dimension_2d;
        wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits { max_texture_dimension_2d: max, ..wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()) },
            ..Default::default()
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    ax: [f32; 4],
    origin: [f32; 4],
    crop: [f32; 4],
    window: [f32; 4],
    more: [f32; 4],
    texel: [f32; 4],
}

struct Picture {
    frame: Arc<Frame>,
    tex: [wgpu::Texture; 2],
    bind: wgpu::BindGroup,
}

pub struct Renderer {
    pub gpu: Gpu,
    pub pool: Pool,
    text: Text,
    texts: HashMap<Id, (TextStyle, u32, u32, Arc<Frame>)>,
    pictures: HashMap<Id, Picture>,
    layer: wgpu::RenderPipeline,
    luma: wgpu::RenderPipeline,
    chroma: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    pub target: wgpu::Texture,
    nv12: Option<[wgpu::Texture; 2]>,
}

/// corners of a layer on the canvas, as fractions of the canvas, for the handles in the preview
pub fn outline(p: &Project, c: &Clip, frame: i64, natural: (f32, f32)) -> [[f32; 2]; 4] {
    let (w, h) = (p.w as f32, p.h as f32);
    let u = place(c, (frame - c.start) as f64, natural, (w, h));
    let at = |x: f32, y: f32| [(u.origin[0] + x * u.ax[0] + y * u.ax[2]) / w, (u.origin[1] + x * u.ax[1] + y * u.ax[3]) / h];
    let [l, t, r, b] = u.crop;
    [at(l, t), at(r, t), at(r, b), at(l, b)]
}

/// size of a picture at 100% scale: as big as fits on the canvas
pub fn fit(w: f32, h: f32, canvas: (f32, f32)) -> (f32, f32) {
    let s = (canvas.0 / w).min(canvas.1 / h);
    (w * s, h * s)
}

fn place(c: &Clip, t: f64, natural: (f32, f32), canvas: (f32, f32)) -> Uniform {
    let g = |p| c.get(p, t);
    let scale = g(Param::Scale).max(0.0001);
    let (w, h) = (natural.0 * scale, natural.1 * scale);
    let (sin, cos) = g(Param::Rotation).to_radians().sin_cos();
    let (px, py) = (g(Param::AnchorX) * 0.5, g(Param::AnchorY) * 0.5);
    let ax = [cos * w, sin * w, -sin * h, cos * h];
    // the anchor stays where it is, the picture turns and scales around it
    let cx = canvas.0 * (0.5 + g(Param::X)) + px * natural.0;
    let cy = canvas.1 * (0.5 + g(Param::Y)) + py * natural.1;
    let (u, v) = (0.5 + px, 0.5 + py);
    let crop = [g(Param::CropL), g(Param::CropT), 1.0 - g(Param::CropR), 1.0 - g(Param::CropB)];
    Uniform {
        ax,
        origin: [cx - u * ax[0] - v * ax[2], cy - u * ax[1] - v * ax[3], canvas.0, canvas.1],
        crop: [crop[0], crop[1], crop[2].max(crop[0]), crop[3].max(crop[1])],
        window: [0.0, 0.0, canvas.0, canvas.1],
        more: [g(Param::Opacity).clamp(0.0, 1.0), 0.0, c.flip_h as u8 as f32, c.flip_v as u8 as f32],
        texel: [1.0; 4],
    }
}

/// biggest scale the clip reaches, rounded up to a power of two so dragging does not restart decoders
fn detail(c: &Clip) -> f32 {
    let top = c.params.get(&Param::Scale).map_or(1.0, |a| a.keys.iter().map(|k| k.v).fold(if a.keys.is_empty() { a.v } else { 0.0 }, f32::max));
    2f32.powf(top.max(0.05).log2().ceil())
}

pub fn spec(p: &Project, c: &Clip, m: &Media, canvas: (u32, u32)) -> Spec {
    let (fw, fh) = fit(m.w as f32, m.h as f32, (canvas.0 as f32, canvas.1 as f32));
    let s = (fw * detail(c) / m.w as f32).min(1.0);
    let even = |x: f32| ((x / 2.0).round() as u32 * 2).max(2);
    let _ = fh;
    Spec {
        path: m.path.clone(),
        src_in: if m.still { 0.0 } else { c.src_in },
        speed: if m.still { 1.0 } else { c.speed },
        fps: p.fps,
        reverse: (c.reverse && !m.still && !c.freeze).then_some(c.len),
        hold: m.still || c.freeze,
        still: m.still,
        w: even(m.w as f32 * s),
        h: even(m.h as f32 * s),
        alpha: m.alpha,
        hdr: m.hdr,
        matrix: m.matrix.clone(),
        vcodec: m.vcodec.clone(),
        dur: m.dur,
    }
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
            let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: groups, immediate_size: 0 });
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
        Renderer { pool: Pool::default(), text: Text::default(), texts: HashMap::new(), pictures: HashMap::new(), layer, luma, chroma, sampler, target, nv12: None, gpu }
    }

    pub fn fonts(&self) -> Vec<String> {
        self.text.fonts()
    }

    fn text_frame(&mut self, c: &Clip, s: &TextStyle, size: (u32, u32), sharp: f32) -> Arc<Frame> {
        let h = (size.1 as f32 * sharp) as u32;
        let w = (size.0 as f32 * sharp) as u32;
        if let Some(t) = self.texts.get(&c.id).filter(|t| t.0 == *s && t.1 == w && t.2 == h) {
            return t.3.clone();
        }
        let f = Arc::new(self.text.draw(s, w, h));
        self.texts.insert(c.id, (s.clone(), w, h, f.clone()));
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
            if let Some(n) = track.clips.iter().find(|c| c.start > frame && c.start - frame < p.fps.f64() as i64)
                && let Some(m) = p.media_of(n).filter(|m| m.video)
            {
                let s = spec(p, n, m, size);
                self.pool.prepare(n.id, &s, 0);
            }
            let Some(i) = track.at(frame) else { continue };
            let c = &track.clips[i];
            let trans = c.trans.filter(|t| frame - c.start < t.len);
            let before = trans.and_then(|_| track.before(i));
            let x = trans.map_or(1.0, |t| ((frame - c.start) as f32 + 0.5) / t.len as f32);

            for (c, leaving) in before.map(|b| (b, true)).into_iter().chain([(c, false)]) {
                let t = (frame - c.start) as f64;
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
                let mut u = place(c, t, natural, canvas_px);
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
                        u.origin[0] += dx * k * w;
                        u.origin[1] += dy * k * h;
                    };
                    match tr.kind {
                        TransKind::PushLeft => push(-1.0, 0.0),
                        TransKind::PushRight => push(1.0, 0.0),
                        TransKind::PushUp => push(0.0, -1.0),
                        TransKind::PushDown => push(0.0, 1.0),
                        TransKind::Black => u.more[0] *= if leaving { 1.0 - 2.0 * x } else { 2.0 * x - 1.0 }.max(0.0),
                        TransKind::Zoom => {
                            let k = if leaving { 1.0 + ease } else { 0.5 + ease * 0.5 };
                            u.ax = u.ax.map(|a| a * k);
                            u.origin[0] = w / 2.0 + (u.origin[0] - w / 2.0) * k;
                            u.origin[1] = h / 2.0 + (u.origin[1] - h / 2.0) * k;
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
        let buffer = d.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: &bytes, usage: wgpu::BufferUsages::UNIFORM });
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
            for (i, (id, u)) in layers.iter().enumerate().filter(|(_, l)| l.1.more[0] > 0.0) {
                let _ = u;
                pass.set_bind_group(0, &uniforms, &[i as u32 * 256]);
                pass.set_bind_group(1, &self.pictures[id].bind, &[]);
                pass.draw(0..4, 0..1);
            }
        }
        self.gpu.queue.submit([enc.finish()]);

        // textures and text of clips that left the screen
        self.pictures.retain(|id, _| layers.iter().any(|l| l.0 == *id));
        if self.texts.len() > 200 {
            self.texts.retain(|id, _| layers.iter().any(|l| l.0 == *id));
        }
        ready
    }

    fn upload(&mut self, id: Id, f: Arc<Frame>) {
        if self.pictures.get(&id).is_some_and(|p| Arc::ptr_eq(&p.frame, &f)) {
            return;
        }
        let same = self.pictures.get(&id).is_some_and(|p| (p.frame.w, p.frame.h, p.frame.rgba) == (f.w, f.h, f.rgba));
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
            let tex = if f.rgba { [make(f.w, f.h, Rgba8Unorm), make(1, 1, Rg8Unorm)] } else { [make(f.w, f.h, R8Unorm), make(f.w / 2, f.h / 2, Rg8Unorm)] };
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
            write(&p.tex[0], &f.data, f.w * 4);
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
            let out = self.nv12.get_or_insert_with(|| [canvas(d, w, h, wgpu::TextureFormat::R8Unorm), canvas(d, w / 2, h / 2, wgpu::TextureFormat::Rg8Unorm)]);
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
        buffer.map_async(wgpu::MapMode::Read, .., move |r| drop(tx.send(r.is_ok())));
        Grab { buffer, parts, at, rx }
    }
}

pub struct Grab {
    buffer: wgpu::Buffer,
    parts: Vec<(usize, usize, usize, usize)>,
    at: wgpu::SubmissionIndex,
    rx: std::sync::mpsc::Receiver<bool>,
}

impl Grab {
    pub fn read(self, gpu: &Gpu) -> Result<Vec<u8>, String> {
        let lost = |_| "the graphics driver stopped responding".to_string();
        gpu.device.poll(wgpu::PollType::Wait { submission_index: Some(self.at), timeout: None }).map_err(|e| lost(e.to_string()))?;
        if !self.rx.recv().unwrap_or(false) {
            return Err(lost(String::new()));
        }
        let view = self.buffer.get_mapped_range(..).map_err(|e| lost(e.to_string()))?;
        let mut out = Vec::with_capacity(self.parts.iter().map(|p| p.1 * p.3).sum());
        for (offset, bytes, row, rows) in self.parts {
            for y in 0..rows {
                out.extend_from_slice(&view[offset + y * row..][..bytes]);
            }
        }
        Ok(out)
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
