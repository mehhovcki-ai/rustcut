//! Uploaded once per table. Keep a small set for alternating clips, with weak
//! references so loading a new project doesn't keep the old tables alive.
use super::{Chain, Cube, DEEP, DeviceExt, EffectNow, Gpu, Scene, wgpu};
use crate::render::Grab;
use std::sync::{Arc, Weak};

impl Chain {
    /// Run the grade on a 33³ identity table. Use the same half-float pipeline as
    /// video, without making an 8-bit screenshot or disturbing the player's textures.
    pub fn grade_lut(gpu: &Gpu, steps: &[EffectNow]) -> Result<Cube, String> {
        if steps.is_empty() || steps.iter().any(|e| e.kind.group != "Colour" || !e.masks.is_empty()) {
            return Err("A LUT needs colour effects without masks".into());
        }
        let d = &gpu.device;
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let mut chain = Chain::new(gpu, sampler);
        for e in steps {
            if chain.pipe(gpu, e.kind, 0).is_none() {
                return Err(format!("Could not render {}", e.kind.name));
            }
        }
        const N: u32 = 33;
        let (w, h) = (N * N, N);
        // All nonzero multiples of 1/32 are exact normal binary16 numbers.
        // Drop 13 mantissa bits and change the exponent bias from 127 to 15.
        let level = |i: u32| {
            if i == 0 { 0u16 } else { (((i as f32 / (N - 1) as f32).to_bits() >> 13) - (112 << 10)) as u16 }
        };
        let data: Vec<_> = (0..w * h).map(|i| [i % N, i / N % N, i / (N * N), N - 1].map(level)).collect();
        let input = crate::render::canvas(d, w, h, DEEP);
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 8), rows_per_image: None };
        gpu.queue.write_texture(input.as_image_copy(), bytemuck::cast_slice(&data), layout, input.size());
        let mut enc = d.create_command_encoder(&Default::default());
        let scene = Scene { solid: true, turn: [1.0; 4], ..Scene::of_turn((w, h), 1.0, 1.0) };
        let out = chain.run(gpu, &mut enc, &input, steps, scene, &Default::default()).ok_or("Could not render the grade")?;
        let stride = (w * 8).next_multiple_of(256);
        let buffer = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Graded LUT"),
            size: (stride * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let layout = wgpu::TexelCopyBufferLayout { bytes_per_row: Some(stride), ..layout };
        enc.copy_texture_to_buffer(out.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, out.size());
        let at = gpu.queue.submit([enc.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r.is_ok());
        });
        let parts = vec![(0, (w * 8) as usize, stride as usize, h as usize)];
        let raw = Grab { buffer, parts, at, rx }.read(gpu)?;
        let rows = raw
            .chunks_exact(8)
            .map(|p| {
                [0, 2, 4].map(|i| {
                    // Colour effects return 0..1. Handle tiny subnormal results near black.
                    let bits = u16::from_le_bytes([p[i], p[i + 1]]) as u32;
                    match bits {
                        0..1024 => bits as f32 / 16777216.0,
                        1024..=0x3c00 => f32::from_bits((bits << 13) + (112 << 23)),
                        0x8000 => 0.0,
                        _ => f32::NAN,
                    }
                })
            })
            .collect();
        Cube::new(N as usize, rows)
    }
}

pub(super) struct Tables {
    pub layout: wgpu::BindGroupLayout,
    recent: Vec<(Weak<Cube>, wgpu::BindGroup)>,
}

impl Tables {
    pub fn new(device: &wgpu::Device) -> Self {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let table = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D3,
            multisampled: false,
        };
        let limits = wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("3D LUT"),
            entries: &[entry(0, table), entry(1, limits)],
        });
        Self { layout, recent: vec![] }
    }

    pub fn get(&mut self, gpu: &Gpu, cube: &Arc<Cube>) -> wgpu::BindGroup {
        let key = Arc::downgrade(cube);
        if let Some(i) = self.recent.iter().position(|(id, _)| id.ptr_eq(&key)) {
            let item = self.recent.remove(i);
            let group = item.1.clone();
            self.recent.push(item);
            return group;
        }
        self.recent.retain(|(id, _)| id.strong_count() > 0);
        // At most four 65^3 textures (17 MiB) even for a long grading session.
        if self.recent.len() >= 4 {
            self.recent.remove(0);
        }
        let d = &gpu.device;
        let n = cube.size();
        let data: Vec<_> = cube.rows().iter().map(|&[r, g, b]| [r, g, b, 1.0]).collect();
        let texture = d.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("LUT"),
                size: wgpu::Extent3d { width: n, height: n, depth_or_array_layers: n },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: wgpu::TextureFormat::Rgba32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytemuck::cast_slice(&data),
        );
        let view = texture.create_view(&Default::default());
        let domain = cube.domain().map(|[r, g, b]| [r, g, b, 0.0]);
        let limits = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("LUT input range"),
            contents: bytemuck::bytes_of(&domain),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("3D LUT"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: limits.as_entire_binding() },
            ],
        });
        self.recent.push((key, group.clone()));
        group
    }
}
