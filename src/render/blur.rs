use crate::render::{DEEP, Uniform, begin, one};
use eframe::wgpu;

/// a moving corner leaves gaps of about this many pixels at most, until there are too many samples
const GAP: f32 = 1.5;
const MOST: f32 = 64.0;

/// What a layer looks like while the shutter is open: one list of boxes for every sample, a single one when it hardly
/// moves. `at` gives the boxes at a moment, `angle` is how much of a frame the shutter is open, in degrees.
pub(super) fn samples(angle: f32, t: f64, end: f64, at: impl Fn(f64) -> Vec<Uniform>) -> Vec<Vec<Uniform>> {
    times(angle, t, end, &at).into_iter().map(at).collect()
}

/// the moments of it
pub(super) fn times(angle: f32, t: f64, end: f64, at: &impl Fn(f64) -> Vec<Uniform>) -> Vec<f64> {
    let half = angle.clamp(0.0, 360.0) as f64 / 720.0;
    let (from, to) = ((t - half).max(t.min(0.0)), (t + half).min(end));
    if from >= to {
        return vec![t];
    }
    let [a, b, c] = [from, (from + to) / 2.0, to].map(|t| at(t).iter().map(|u| u.corners()).collect::<Vec<_>>());
    let far = |a: &[[[f32; 2]; 4]], b: &[[[f32; 2]; 4]]| {
        let pairs = a.iter().flatten().zip(b.iter().flatten());
        pairs.map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).fold(0.0, f32::max)
    };
    let way = far(&a, &b) + far(&b, &c);
    // no difference one could see, and a layer that stands still has to look exactly like without blur
    if way.is_nan() || way < 0.5 {
        return vec![t];
    }
    let n = (way / GAP).ceil().clamp(2.0, MOST) as usize;
    (0..n).map(|i| from + (to - from) * (i as f64 + 0.5) / n as f64).collect()
}

/// adds up samples
pub(super) struct Blur(wgpu::RenderPipeline);

impl Blur {
    pub fn new(d: &wgpu::Device) -> Blur {
        let shader = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(
                "@group(0) @binding(0) var one: texture_2d<f32>;
                @vertex fn v(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
                    return vec4f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
                }
                @fragment fn f(@builtin(position) p: vec4f) -> @location(0) vec4f { return textureLoad(one, vec2i(p.xy), 0); }"
                    .into(),
            ),
        });
        let part = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Constant,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        Blur(d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("v"), compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("f"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: DEEP,
                    blend: Some(wgpu::BlendState { color: part, alpha: part }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        }))
    }

    /// add `sample` to `sum` as sample `i` of `n`
    pub fn add(&self, d: &wgpu::Device, enc: &mut wgpu::CommandEncoder, sample: &wgpu::Texture, sum: &wgpu::Texture, i: usize, n: usize) {
        let load = if i == 0 { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load };
        let view = sum.create_view(&Default::default());
        let bind = one(d, &self.0.get_bind_group_layout(0), sample);
        let mut pass = begin(enc, &view, load);
        let share = 1.0 / n as f64;
        pass.set_pipeline(&self.0);
        pass.set_blend_constant(wgpu::Color { r: share, g: share, b: share, a: share });
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }
}
