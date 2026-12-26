//! Live scopes use a separate output texture. The encoder reads the finished
//! preview and the UI samples this chart directly, without a CPU readback.
use super::{Gpu, wgpu};

/// Keep these in sync with effects/scopes.wgsl.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
#[repr(u32)]
pub enum Scope {
    #[default]
    Waveform,
    Parade,
    Vector,
    Histogram,
    FalseColour,
    Clipping,
    Legal,
}

pub struct Scopes {
    pub output: wgpu::Texture,
    layout: wgpu::BindGroupLayout,
    count: wgpu::ComputePipeline,
    paint: wgpu::ComputePipeline,
    bins: wgpu::Buffer,
    params: wgpu::Buffer,
}

const W: u32 = 512;
const H: u32 = 256;

impl Scopes {
    pub fn new(d: &wgpu::Device) -> Result<Self, String> {
        let limits = d.limits();
        if limits.max_storage_buffers_per_shader_stage < 1
            || limits.max_storage_textures_per_shader_stage < 1
            || limits.max_compute_invocations_per_workgroup < 64
        {
            return Err("Colour scopes need compute shaders on the graphics card.".into());
        }
        let validation = d.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = d.create_shader_module(wgpu::include_wgsl!("../effects/scopes.wgsl"));
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::COMPUTE, ty, count: None };
        let read = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let write = wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format,
            view_dimension: wgpu::TextureViewDimension::D2,
        };
        let buffer = |ty| wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None };
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Scopes"),
            entries: &[
                entry(0, read),
                entry(1, buffer(wgpu::BufferBindingType::Storage { read_only: false })),
                entry(2, buffer(wgpu::BufferBindingType::Uniform)),
                entry(3, write),
            ],
        });
        let both = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Scopes"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |name| {
            d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: Some(&both),
                module: &module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let count = pipeline("count");
        let paint = pipeline("paint");
        if let Some(e) = pollster::block_on(validation.pop()) {
            return Err(e.to_string());
        }
        let output = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("Scope view"),
            size: wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let allocate = |size, usage| {
            d.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Scopes"),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let bins = allocate(u64::from(W * H * 4), wgpu::BufferUsages::STORAGE);
        let params = allocate(16, wgpu::BufferUsages::UNIFORM);
        Ok(Self { output, layout, count, paint, bins, params })
    }

    pub fn draw(&self, gpu: &Gpu, source: &wgpu::Texture, scope: Scope) {
        let d = &gpu.device;
        // Bound the density plots independently of preview resolution. The
        // warning views inspect every source pixel in the paint pass instead.
        let w = source.width().clamp(W, 1024);
        let h = source.height().min(576);
        gpu.queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&[scope as u32, w, h, 0]));
        let view = source.create_view(&Default::default());
        let target = self.output.create_view(&Default::default());
        let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Scopes"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: self.bins.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: self.params.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&target) },
            ],
        });
        let mut enc = d.create_command_encoder(&Default::default());
        let dispatch = |enc: &mut wgpu::CommandEncoder, pipe: &wgpu::ComputePipeline, w: u32, h: u32| {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        };
        if matches!(scope, Scope::Waveform | Scope::Parade | Scope::Vector | Scope::Histogram) {
            enc.clear_buffer(&self.bins, 0, None);
            dispatch(&mut enc, &self.count, w, h);
        }
        dispatch(&mut enc, &self.paint, W, H);
        gpu.queue.submit([enc.finish()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Renderer;

    fn upload(gpu: &Gpu, w: u32, h: u32, rgb: impl Fn(u32, u32) -> [u8; 3]) -> wgpu::Texture {
        let texture = crate::render::canvas(&gpu.device, w, h, wgpu::TextureFormat::Rgba8Unorm);
        let data: Vec<_> = (0..w * h)
            .map(|i| {
                let [r, g, b] = rgb(i % w, i / w);
                [r, g, b, 255]
            })
            .collect();
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None };
        gpu.queue.write_texture(texture.as_image_copy(), bytemuck::cast_slice(&data), layout, texture.size());
        texture
    }

    fn pixel(chart: &[u8], x: usize, y: usize) -> [u8; 3] {
        let i = (y * W as usize + x) * 4;
        chart[i..i + 3].try_into().unwrap()
    }

    #[test]
    fn scopes_measure_the_preview_and_reset_when_the_frame_changes() {
        let gpu = Gpu::headless().unwrap();
        let scopes = Scopes::new(&gpu.device).unwrap();
        let mut r = Renderer::new(gpu.clone());
        r.target = scopes.output.clone();
        let bars = upload(&gpu, 1024, 512, |x, _| [[0; 3], [255; 3], [255, 0, 0], [110; 3]][(x / 256) as usize]);
        let mut plot = |frame, mode| {
            scopes.draw(&gpu, frame, mode);
            r.grab(false).read(&gpu).unwrap()
        };
        let wave = plot(&bars, Scope::Waveform);
        for (x, y) in [(64, 252), (192, 3), (320, 199), (448, 145)] {
            assert!(pixel(&wave, x, y)[1] > 220, "{x}, {y}");
            assert!(pixel(&wave, x, 90)[1] < 60);
        }
        let parade = plot(&bars, Scope::Parade);
        for (i, (x, y)) in [(106, 3), (276, 252), (446, 252)].into_iter().enumerate() {
            assert!(pixel(&parade, x, y)[i] > 220);
            assert!(pixel(&parade, x, 255 - y)[i] < 60);
        }
        let vector = plot(&bars, Scope::Vector);
        for (x, y) in [(256, 128), (203, 12)] {
            assert!(pixel(&vector, x, y)[1] > 220);
        }
        let hist = plot(&bars, Scope::Histogram);
        assert!(pixel(&hist, 511, 20)[0] > 220 && pixel(&hist, 511, 20)[1] < 60);
        assert!(pixel(&hist, 0, 20)[1] > 220 && pixel(&hist, 0, 20)[0] < 60);
        assert!(pixel(&hist, 220, 180).into_iter().all(|v| v > 220));
        let exposure = plot(&bars, Scope::FalseColour);
        assert!(pixel(&exposure, 64, 128)[2] > 150);
        assert!(pixel(&exposure, 192, 128)[0] > 220);
        assert!(pixel(&exposure, 448, 128)[1] > 210);
        let neutral = upload(&gpu, 21, 17, |_, _| [128; 3]);
        let vector = plot(&neutral, Scope::Vector);
        assert!(pixel(&vector, 203, 12)[1] < 60);
        assert!(pixel(&vector, 256, 128)[1] > 220);
        assert!(wave == plot(&bars, Scope::Waveform));
    }

    #[test]
    fn scopes_keep_legal_limits_and_warn_on_single_edge_pixels() {
        let gpu = Gpu::headless().unwrap();
        let scopes = Scopes::new(&gpu.device).unwrap();
        let mut r = Renderer::new(gpu.clone());
        r.target = scopes.output.clone();
        let frame = upload(&gpu, 1027, 579, |x, y| match (x, y) {
            (0, 0) => [120, 0, 115],
            (1026, 578) => [255, 120, 115],
            _ => [[15; 3], [16; 3], [235; 3], [236; 3]][(x / 257) as usize],
        });
        scopes.draw(&gpu, &frame, Scope::Clipping);
        let clip = r.grab(false).read(&gpu).unwrap();
        let blue = |[r, _, b]: [u8; 3]| b > r + 40;
        let orange = |[r, _, b]: [u8; 3]| r > b + 40;
        let grey = |[r, g, b]: [u8; 3]| r == g && g == b;
        assert!(blue(pixel(&clip, 0, 0)));
        assert!(orange(pixel(&clip, 511, 255)));
        for x in [64, 192, 320, 448] {
            assert!(grey(pixel(&clip, x, 64)));
        }
        scopes.draw(&gpu, &frame, Scope::Legal);
        let legal = r.grab(false).read(&gpu).unwrap();
        assert!(blue(pixel(&legal, 64, 64)));
        assert!(grey(pixel(&legal, 192, 64)));
        assert!(grey(pixel(&legal, 320, 64)));
        assert!(orange(pixel(&legal, 448, 64)));
    }
}
