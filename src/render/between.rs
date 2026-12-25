use crate::media::Frame;
use crate::model::*;
use crate::render::{canvas, fill, planes};
use eframe::wgpu::{self, TextureFormat::*, util::DeviceExt};
use std::sync::Arc;

/// Movement is looked for in a picture with this many lines at most. Finer than that costs a lot and shows little.
const LINES: f32 = 360.0;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Job {
    size: [f32; 2],
    x: f32,
    flow: f32,
    rgba: f32,
    top: f32,
}

/// the passes that make a picture between two others
pub(super) struct Passes {
    gray: wgpu::RenderPipeline,
    half: wgpu::RenderPipeline,
    search: wgpu::RenderPipeline,
    refine: wgpu::RenderPipeline,
    calm: wgpu::RenderPipeline,
    mix: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
}

/// the two pictures of one clip and what was found out about them
pub(super) struct Tween {
    a: Arc<Frame>,
    b: Arc<Frame>,
    tex: [[wgpu::Texture; 2]; 2],
    /// from the first to the second and back
    flow: Option<[wgpu::Texture; 2]>,
    /// they belong to two different scenes
    cut: bool,
    now: Option<(f32, Between)>,
    pub out: wgpu::Texture,
}

impl Passes {
    pub fn new(d: &wgpu::Device) -> Passes {
        let shader = d.create_shader_module(wgpu::include_wgsl!("flow.wgsl"));
        let pipe = |f: &str, format: wgpu::TextureFormat| {
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(f),
                layout: None,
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
                    entry_point: Some(f),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Passes {
            gray: pipe("gray_f", R16Float),
            half: pipe("half_f", R16Float),
            search: pipe("search_f", Rgba16Float),
            refine: pipe("refine_f", Rgba16Float),
            calm: pipe("calm_f", Rgba16Float),
            mix: pipe("mix_f", Rgba8Unorm),
            sampler: d.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
        }
    }

    /// Have the picture `x` of the way from `a` to `b` in `slot`.
    pub fn make(&self, d: &wgpu::Device, q: &wgpu::Queue, slot: &mut Option<Tween>, [a, b]: [&Arc<Frame>; 2], x: f32, how: Between) {
        let fits = |t: &Tween| (t.a.w, t.a.h, t.a.rgba) == (a.w, a.h, a.rgba);
        if !slot.as_ref().is_some_and(fits) {
            let tex = [planes(d, a), planes(d, b)];
            fill(q, &tex[0], a);
            fill(q, &tex[1], b);
            let out = canvas(d, a.w, a.h, Rgba8Unorm);
            *slot = Some(Tween { a: a.clone(), b: b.clone(), tex, flow: None, cut: cut(a, b), now: None, out });
        }
        let t = slot.as_mut().unwrap();
        if !Arc::ptr_eq(&t.a, a) || !Arc::ptr_eq(&t.b, b) {
            // one of them is usually there already, on the other side
            if Arc::ptr_eq(&t.b, a) || Arc::ptr_eq(&t.a, b) {
                t.tex.swap(0, 1);
                std::mem::swap(&mut t.a, &mut t.b);
            }
            for (i, (old, new)) in [(&mut t.a, a), (&mut t.b, b)].into_iter().enumerate() {
                if !Arc::ptr_eq(old, new) {
                    fill(q, &t.tex[i], new);
                    *old = new.clone();
                }
            }
            (t.flow, t.now, t.cut) = (None, None, cut(a, b));
        }
        // nothing moves from one scene into the next
        let x = if t.cut { x.round() } else { x };
        if t.now == Some((x, how)) {
            return;
        }
        t.now = Some((x, how));
        let mut enc = d.create_command_encoder(&Default::default());
        let flow = how == Between::Flow && !t.cut;
        if flow && t.flow.is_none() {
            t.flow = Some(self.flow(d, &mut enc, &t.tex, a));
        }
        let none = canvas(d, 1, 1, Rgba16Float);
        let [there, back] = t.flow.as_ref().filter(|_| flow).map_or([&none, &none], |f| [&f[0], &f[1]]);
        let job = Job { size: [a.w as f32, a.h as f32], x, flow: flow as u8 as f32, rgba: a.rgba as u8 as f32, top: 0.0 };
        let [[a0, a1], [b0, b1]] = &t.tex;
        self.pass(d, &mut enc, &self.mix, job, &[(2, a0), (3, a1), (4, b0), (5, b1), (6, there), (7, back)], &t.out);
        q.submit([enc.finish()]);
    }

    fn flow(&self, d: &wgpu::Device, enc: &mut wgpu::CommandEncoder, tex: &[[wgpu::Texture; 2]; 2], f: &Frame) -> [wgpu::Texture; 2] {
        let k = (LINES / f.w.min(f.h) as f32).min(1.0);
        let mut sizes = vec![((f.w as f32 * k).round().max(1.0) as u32, (f.h as f32 * k).round().max(1.0) as u32)];
        while let Some(&(w, h)) = sizes.last().filter(|s| s.0.min(s.1) > 24) {
            sizes.push((w.div_ceil(2), h.div_ceil(2)));
        }
        let job = |(w, h): (u32, u32)| Job { size: [w as f32, h as f32], x: 0.0, flow: 0.0, rgba: f.rgba as u8 as f32, top: 0.0 };
        let small = [0, 1].map(|i| {
            let mut all: Vec<wgpu::Texture> = vec![];
            for &s in &sizes {
                let to = canvas(d, s.0, s.1, R16Float);
                let (pipe, from) = all.last().map_or((&self.gray, &tex[i][0]), |t| (&self.half, t));
                self.pass(d, enc, pipe, job(s), &[(2, from)], &to);
                all.push(to);
            }
            all
        });
        [(0, 1), (1, 0)].map(|(from, to)| {
            let mut found = canvas(d, 1, 1, Rgba16Float);
            for (i, &s) in sizes.iter().enumerate().rev() {
                let (a, b) = (&small[from][i], &small[to][i]);
                let top = (i + 1 == sizes.len()) as u8 as f32;
                for pipe in [&self.search, &self.calm, &self.refine, &self.calm] {
                    let out = canvas(d, s.0, s.1, Rgba16Float);
                    let both = [(2, a), (3, b), (6, &found)];
                    let one = [(2, a), (6, &found)];
                    let job = Job { top, ..job(s) };
                    self.pass(d, enc, pipe, job, if std::ptr::eq(pipe, &self.calm) { &one } else { &both }, &out);
                    found = out;
                }
            }
            found
        })
    }

    fn pass(
        &self,
        d: &wgpu::Device,
        enc: &mut wgpu::CommandEncoder,
        pipe: &wgpu::RenderPipeline,
        job: Job,
        from: &[(u32, &wgpu::Texture)],
        to: &wgpu::Texture,
    ) {
        let job = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &[bytemuck::bytes_of(&job), &[0; 8]].concat(),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let views: Vec<_> = from.iter().map(|(i, t)| (*i, t.create_view(&Default::default()))).collect();
        let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: job.as_entire_binding() }];
        // the median only looks at whole pixels
        if !std::ptr::eq(pipe, &self.calm) {
            entries.push(wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) });
        }
        entries.extend(views.iter().map(|(i, v)| wgpu::BindGroupEntry { binding: *i, resource: wgpu::BindingResource::TextureView(v) }));
        let bind =
            d.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &pipe.get_bind_group_layout(0), entries: &entries });
        let view = to.create_view(&Default::default());
        let mut pass = super::begin(enc, &view, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// Do two pictures come from different scenes? Compares how much there is of each brightness in sixteen fields:
/// something that moves changes a few of them, a cut nearly all.
fn cut(a: &Frame, b: &Frame) -> bool {
    let count = |f: &Frame| {
        let mut fields = [[0f32; 16]; 16];
        let step = if f.rgba { 4 } else { 1 };
        const N: usize = 96;
        for (y, x) in (0..N).flat_map(|y| (0..N).map(move |x| (y, x))) {
            let at = (y * f.h as usize / N * f.w as usize + x * f.w as usize / N) * step;
            let v = if f.rgba { (f.data[at] as u32 + 2 * f.data[at + 1] as u32 + f.data[at + 2] as u32) / 4 } else { f.data[at] as u32 };
            // shared between two steps, so a little more light does not move everything into the next one
            let v = v as f32 / 16.0 - 0.5;
            let (low, part) = (v.floor(), v - v.floor());
            let field = &mut fields[y * 4 / N * 4 + x * 4 / N];
            field[low.max(0.0) as usize] += 1.0 - part;
            field[((low + 1.0) as usize).min(15)] += part;
        }
        fields
    };
    let (a, b) = (count(a), count(b));
    let far = |a: &[f32; 16], b: &[f32; 16]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f32>() / (2.0 * 576.0);
    let mut all: Vec<f32> = a.iter().zip(&b).map(|(a, b)| far(a, b)).collect();
    all.sort_by(f32::total_cmp);
    // the calmest quarter has changed as well
    all[4] > 0.25 && all.iter().sum::<f32>() / 16.0 > 0.4
}
