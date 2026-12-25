use crate::render::{Uniform, begin, canvas};
use eframe::wgpu::{self, BlendFactor, TextureFormat};

/// a moving corner leaves gaps of about this many pixels at most, until there are too many samples
const GAP: f32 = 1.5;
const MOST: f32 = 64.0;

/// What a layer looks like while the shutter is open: one list of boxes for every sample, a single one when it hardly
/// moves. `at` gives the boxes at a moment, `angle` is how much of a frame the shutter is open, in degrees.
pub(super) fn samples(angle: f32, t: f64, end: f64, at: impl Fn(f64) -> Vec<Uniform>) -> Vec<Vec<Uniform>> {
    let half = angle.clamp(0.0, 360.0) as f64 / 720.0;
    let (from, to) = ((t - half).max(0.0), (t + half).min(end));
    if from >= to {
        return vec![at(t)];
    }
    let [a, b, c] = [from, (from + to) / 2.0, to].map(|t| at(t).iter().map(|u| u.corners()).collect::<Vec<_>>());
    let far = |a: &[[[f32; 2]; 4]], b: &[[[f32; 2]; 4]]| {
        let pairs = a.iter().flatten().zip(b.iter().flatten());
        pairs.map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).fold(0.0, f32::max)
    };
    let way = far(&a, &b) + far(&b, &c);
    // no difference one could see, and a layer that stands still has to look exactly like without blur
    if way.is_nan() || way < 0.5 {
        return vec![at(t)];
    }
    let n = (way / GAP).ceil().clamp(2.0, MOST) as usize;
    (0..n).map(|i| at(from + (to - from) * (i as f64 + 0.5) / n as f64)).collect()
}

/// adds up the samples of a layer and lays the average on the picture
pub(super) struct Blur {
    add: wgpu::RenderPipeline,
    lay: wgpu::RenderPipeline,
    /// one sample, and the sum of them
    pub one: wgpu::Texture,
    sum: wgpu::Texture,
}

impl Blur {
    pub fn new(d: &wgpu::Device, w: u32, h: u32) -> Blur {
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
        let pipe = |format, src_factor, dst_factor| {
            let part = wgpu::BlendComponent { src_factor, dst_factor, operation: wgpu::BlendOperation::Add };
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("v"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("f"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState { color: part, alpha: part }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Blur {
            add: pipe(TextureFormat::Rgba16Float, BlendFactor::Constant, BlendFactor::One),
            lay: pipe(TextureFormat::Rgba8Unorm, BlendFactor::One, BlendFactor::OneMinusSrcAlpha),
            one: canvas(d, w, h, TextureFormat::Rgba8Unorm),
            sum: canvas(d, w, h, TextureFormat::Rgba16Float),
        }
    }

    /// take `one` as sample `i` of `n`
    pub fn add(&self, d: &wgpu::Device, enc: &mut wgpu::CommandEncoder, i: usize, n: usize) {
        let load = if i == 0 { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load };
        self.pass(d, enc, &self.add, &self.one, &self.sum, load, 1.0 / n as f64);
    }

    pub fn lay(&self, d: &wgpu::Device, enc: &mut wgpu::CommandEncoder, on: &wgpu::Texture) {
        self.pass(d, enc, &self.lay, &self.sum, on, wgpu::LoadOp::Load, 1.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn pass(
        &self,
        d: &wgpu::Device,
        enc: &mut wgpu::CommandEncoder,
        pipe: &wgpu::RenderPipeline,
        from: &wgpu::Texture,
        to: &wgpu::Texture,
        load: wgpu::LoadOp<wgpu::Color>,
        share: f64,
    ) {
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipe.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&from.create_view(&Default::default())),
            }],
        });
        let view = to.create_view(&Default::default());
        let mut pass = begin(enc, &view, load);
        pass.set_pipeline(pipe);
        pass.set_blend_constant(wgpu::Color { r: share, g: share, b: share, a: share });
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }
}
