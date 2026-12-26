//! Masks to textures. The outline is made of lines on the processor, everything else happens on the graphics card.
use super::chain::{Scene, Shelf};
use super::{begin, canvas};
use crate::model::*;
use eframe::wgpu;
use wgpu::util::DeviceExt;

const RAW: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const SEEN: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;
/// a soft edge wider than this many pixels is drawn smaller
const REACH: f32 = 16.0;

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Job {
    size: [f32; 2],
    none: [f32; 2],
    part: [f32; 4],
    way: [f32; 2],
    reach: f32,
    expand: f32,
    opacity: f32,
    invert: f32,
    raw: f32,
    last: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    at: [f32; 2],
    a: [f32; 2],
    b: [f32; 2],
    line: f32,
}

/// what a finished mask was made from
type Made = (Vec<MaskNow>, [f32; 4], f32, (u32, u32));

pub(super) struct MaskPainter {
    shape: wgpu::RenderPipeline,
    soft: wgpu::RenderPipeline,
    /// one for every `Join`
    join: [wgpu::RenderPipeline; 3],
    group: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    nothing: wgpu::TextureView,
    /// a mask that stands still is drawn once
    ready: std::collections::HashMap<(Id, Id), (Made, wgpu::Texture, bool)>,
}

impl MaskPainter {
    pub fn new(d: &wgpu::Device, sampler: wgpu::Sampler) -> MaskPainter {
        let shader = d.create_shader_module(wgpu::include_wgsl!("mask.wgsl"));
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty, count: None };
        let group = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            ],
        });
        let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&group)],
            immediate_size: 0,
        });
        let vertices = [Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32],
        })];
        let pipe = |v: &str, f: &str, format, blend: Option<[wgpu::BlendComponent; 2]>| {
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(f),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(v),
                    compilation_options: Default::default(),
                    buffers: if v == "shape_v" { &vertices } else { &[] },
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(f),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: blend.map(|[color, alpha]| wgpu::BlendState { color, alpha }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        use wgpu::{BlendFactor::*, BlendOperation as Op};
        let blend = |src_factor, dst_factor, operation| wgpu::BlendComponent { src_factor, dst_factor, operation };
        MaskPainter {
            shape: pipe("shape_v", "shape_f", RAW, Some([blend(One, One, Op::Add), blend(One, One, Op::Min)])),
            soft: pipe("full_v", "soft_f", SEEN, None),
            join: Join::ALL.map(|j| {
                let how = match j.0 {
                    Join::Add => blend(OneMinusDst, One, Op::Add),
                    Join::TakeAway => blend(Zero, OneMinusSrc, Op::Add),
                    Join::Overlap => blend(Zero, Src, Op::Add),
                };
                pipe("full_v", "join_f", SEEN, Some([how, blend(One, Zero, Op::Add)]))
            }),
            group,
            sampler,
            nothing: canvas(d, 1, 1, SEEN).create_view(&Default::default()),
            ready: Default::default(),
        }
    }

    /// let go of what the last picture did not need
    pub fn tidy(&mut self) {
        self.ready.retain(|_, r| std::mem::take(&mut r.2));
    }

    /// The picture of these masks, as large as the texture `scene` is about and lying on it pixel by pixel.
    pub fn draw(
        &mut self,
        d: &wgpu::Device,
        enc: &mut wgpu::CommandEncoder,
        shelf: &mut Shelf,
        masks: &[MaskNow],
        (whose, scene): ((Id, Id), &Scene),
        size: (u32, u32),
    ) -> wgpu::TextureView {
        let made = (masks.to_vec(), scene.all, scene.unit, size);
        if let Some(r) = self.ready.get_mut(&whose).filter(|r| r.0 == made) {
            r.2 = true;
            return r.1.create_view(&Default::default());
        }
        let old = self.ready.remove(&whose).map(|r| r.1).filter(|t| (t.width(), t.height()) == size);
        let out = old.unwrap_or_else(|| canvas(d, size.0, size.1, SEEN));
        let view = out.create_view(&Default::default());
        // the first one adds to nothing, or takes away from everything
        let from = if masks.first().is_some_and(|m| m.join == Join::Add) { 0.0 } else { 1.0 };
        let mut load = wgpu::LoadOp::Clear(wgpu::Color { r: from, g: from, b: from, a: from });
        for m in masks {
            self.one(d, enc, shelf, m, scene, (&view, size), std::mem::replace(&mut load, wgpu::LoadOp::Load));
        }
        self.ready.insert(whose, (made, out, true));
        view
    }

    #[allow(clippy::too_many_arguments)]
    fn one(
        &self,
        d: &wgpu::Device,
        enc: &mut wgpu::CommandEncoder,
        shelf: &mut Shelf,
        m: &MaskNow,
        scene: &Scene,
        (out, size): (&wgpu::TextureView, (u32, u32)),
        load: wgpu::LoadOp<wgpu::Color>,
    ) {
        let full = [size.0 as f32, size.1 as f32];
        let mut reach = m.feather / 2.0 * scene.unit;
        // and one that would not fit with the space around it
        let most = d.limits().max_texture_dimension_2d as f32 - 2.0 * (REACH + 1.0);
        let least = if full[0].max(full[1]) > most { 2.0 } else { 1.0 };
        let small = (reach / REACH).max(least).log2().ceil().exp2();
        reach /= small;
        let unit = scene.unit / small;
        // a soft edge at the border has to know what is behind it
        let pad = if reach > 0.0 { REACH + 1.0 } else { 0.0 };
        let on = full.map(|x| (x / small).ceil() + 2.0 * pad);
        let [l, t, r, b] = scene.all;
        let picture = [(r - l) * full[0], (b - t) * full[1]];
        let middle = [(l + r) / 2.0 * full[0], (t + b) / 2.0 * full[1]].map(|x| x / small + pad);
        let mut line = m.outline(picture.map(|x| x / scene.unit), unit);
        line.iter_mut().for_each(|p| *p = [p[0] + middle[0], p[1] + middle[1]]);
        line.dedup();

        let expand = m.expand * unit;
        let vertices = triangles(&line, expand.abs() + 1.5);
        let job = Job { size: on, expand, reach, raw: 1.0, ..Default::default() };
        let take = |shelf: &mut Shelf, format| shelf.take(d, on[0] as u32, on[1] as u32, format);
        let mut now = take(shelf, RAW);
        {
            let far = wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 10000.0 };
            let bind = self.bind(d, &job, &self.nothing);
            let mut pass = begin(enc, &now.create_view(&Default::default()), wgpu::LoadOp::Clear(far));
            if !vertices.is_empty() {
                let buffer = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: None,
                    contents: bytemuck::cast_slice(&vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                pass.set_pipeline(&self.shape);
                pass.set_bind_group(0, &bind, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..vertices.len() as u32, 0..1);
            }
        }
        if reach > 0.0 {
            for (way, raw) in [([1.0, 0.0], 1.0), ([0.0, 1.0], 0.0)] {
                let next = take(shelf, SEEN);
                let bind = self.bind(d, &Job { way, raw, ..job }, &now.create_view(&Default::default()));
                full_pass(enc, &next.create_view(&Default::default()), wgpu::LoadOp::Clear(wgpu::Color::BLACK), &self.soft, &bind);
                shelf.give(std::mem::replace(&mut now, next));
            }
        }
        let part = [pad / on[0], pad / on[1], full[0] / small / on[0], full[1] / small / on[1]];
        let job = Job { size: full, part, opacity: m.opacity, invert: m.invert as u8 as f32, raw: (reach <= 0.0) as u8 as f32, ..job };
        let bind = self.bind(d, &job, &now.create_view(&Default::default()));
        full_pass(enc, out, load, &self.join[m.join as usize], &bind);
        shelf.give(now);
    }

    fn bind(&self, d: &wgpu::Device, job: &Job, before: &wgpu::TextureView) -> wgpu::BindGroup {
        let buffer = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::bytes_of(job),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.group,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(before) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        })
    }
}

fn full_pass(
    enc: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
    pipe: &wgpu::RenderPipeline,
    bind: &wgpu::BindGroup,
) {
    let mut pass = begin(enc, view, load);
    pass.set_pipeline(pipe);
    pass.set_bind_group(0, bind, &[]);
    pass.draw(0..3, 0..1);
}

/// The surface of a closed line as a fan, and a strip along every part of it that is `wide` to all sides.
fn triangles(line: &[[f32; 2]], wide: f32) -> Vec<Vertex> {
    let n = line.len();
    if n < 3 {
        return vec![];
    }
    let mut out = Vec::with_capacity(n * 9);
    let fill = |at| Vertex { at, a: [0.0; 2], b: [0.0; 2], line: 0.0 };
    (1..n - 1).for_each(|i| out.extend([line[0], line[i], line[i + 1]].map(fill)));
    for (i, &a) in line.iter().enumerate() {
        let b = line[(i + 1) % n];
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]);
        if len == 0.0 {
            continue;
        }
        let [x, y] = d.map(|v| v / len * wide);
        let corners =
            [[a[0] - x - y, a[1] - y + x], [a[0] - x + y, a[1] - y - x], [b[0] + x - y, b[1] + y + x], [b[0] + x + y, b[1] + y - x]];
        out.extend([0, 1, 2, 2, 1, 3].map(|i| Vertex { at: corners[i], a, b, line: 1.0 }));
    }
    out
}
