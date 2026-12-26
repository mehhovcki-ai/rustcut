//! Tables of LUTs on the graphics card, and the way from a grade back to a table.
use super::*;
use crate::render::{Grab, canvas};
use std::sync::Arc;

/// Tables that were used last, by their number.
pub(super) struct Tables {
    pub layout: wgpu::BindGroupLayout,
    recent: Vec<(u64, wgpu::BindGroup)>,
    /// where people are in the pictures that were drawn last
    people: Vec<(Arc<People>, wgpu::TextureView)>,
}

/// the largest ones take 2 MB each
const KEPT: usize = 16;

impl Tables {
    pub fn new(d: &wgpu::Device) -> Tables {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let table = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D3,
            multisampled: false,
        };
        let ends = wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None };
        let entries = [entry(0, table), entry(1, ends)];
        Tables {
            layout: d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &entries }),
            recent: vec![],
            people: vec![],
        }
    }

    /// without a table one that does nothing
    pub fn get(&mut self, gpu: &Gpu, cube: Option<&Cube>) -> wgpu::BindGroup {
        let id = cube.map_or(0, |c| c.id());
        if let Some(i) = self.recent.iter().position(|t| t.0 == id) {
            let last = self.recent.remove(i);
            self.recent.push(last);
        } else {
            let made = cube.map_or_else(|| self.upload(gpu, &Cube::plain(2)), |c| self.upload(gpu, c));
            if self.recent.len() == KEPT {
                self.recent.remove(0);
            }
            self.recent.push((id, made));
        }
        self.recent.last().unwrap().1.clone()
    }

    pub fn lines(&mut self, gpu: &Gpu, of: &Arc<People>) -> wgpu::TextureView {
        if let Some((_, view)) = self.people.iter().find(|p| Arc::ptr_eq(&p.0, of)) {
            return view.clone();
        }
        // some drivers show nothing of textures with two channels
        let four: Vec<[u16; 4]> = of.at.iter().map(|&[a, b]| [a, b, 0, 0]).collect();
        let texture = gpu.device.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: of.w, height: of.h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEEP,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytemuck::cast_slice(&four),
        );
        // both sides of a transition, and a clip that lies there twice
        if self.people.len() == 4 {
            self.people.remove(0);
        }
        self.people.push((of.clone(), texture.create_view(&Default::default())));
        self.people.last().unwrap().1.clone()
    }

    fn upload(&self, gpu: &Gpu, c: &Cube) -> wgpu::BindGroup {
        let d = &gpu.device;
        let side = c.side as u32;
        let data: Vec<[u16; 4]> = c.data.iter().map(|&[r, g, b]| [r, g, b, 0]).collect();
        let texture = d.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: side },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: DEEP,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytemuck::cast_slice(&data),
        );
        let ends = c.ends.map(|[r, g, b]| [r, g, b, 0.0]);
        let ends =
            wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::bytes_of(&ends), usage: wgpu::BufferUsages::UNIFORM };
        let (view, ends) = (texture.create_view(&Default::default()), d.create_buffer_init(&ends));
        let entries = [
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: ends.as_entire_binding() },
        ];
        d.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.layout, entries: &entries })
    }
}

/// What these effects make of every colour, as a table with `side` colours on each side.
pub fn grade_to_lut(gpu: &Gpu, effects: &[EffectNow], name: &str, side: usize) -> Result<Cube, String> {
    let one = half(1.0);
    let all: Vec<[u16; 4]> = Cube::plain(side).data.iter().map(|&[r, g, b]| [r, g, b, one]).collect();
    // slices of the table next to each other would be wider than some cards allow, below each other they fit
    let mut chain = Chain::new(gpu, gpu.device.create_sampler(&Default::default()));
    let out = through(gpu, &mut chain, effects, &all, side)?;
    Cube::new(name.into(), side, [[0.0; 3], [1.0; 3]], out.iter().map(|&[r, g, b, _]| [r, g, b]).collect())
}

/// Colours in rows of `wide`, as half floats, and what effects make of them. As exact as over a video.
pub(in crate::render) fn through(
    gpu: &Gpu,
    chain: &mut Chain,
    effects: &[EffectNow],
    all: &[[u16; 4]],
    wide: usize,
) -> Result<Vec<[u16; 4]>, String> {
    let d = &gpu.device;
    let (w, h) = (wide as u32, (all.len() / wide) as u32);
    let input = canvas(d, w, h, DEEP);
    let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 8), rows_per_image: None };
    gpu.queue.write_texture(input.as_image_copy(), bytemuck::cast_slice(all), layout, input.size());
    let mut enc = d.create_command_encoder(&Default::default());
    let scene = Scene { solid: true, turn: [1.0; 4], ..Scene::of_turn((w, h), 1.0, 1.0) };
    let out = chain.run(gpu, &mut enc, &input, effects, scene, &Masks::new()).ok_or("nothing changes the colours of this clip")?;
    let row = (w * 8).next_multiple_of(256);
    let buffer = d.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let layout = wgpu::TexelCopyBufferLayout { bytes_per_row: Some(row), ..layout };
    enc.copy_texture_to_buffer(out.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, out.size());
    let at = gpu.queue.submit([enc.finish()]);
    let (tx, rx) = channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |r| _ = tx.send(r.is_ok()));
    let raw = Grab { buffer, parts: vec![(0, w as usize * 8, row as usize, h as usize)], at, rx }.read(gpu)?;
    Ok(raw.chunks_exact(8).map(|p| [0, 2, 4, 6].map(|i| u16::from_le_bytes([p[i], p[i + 1]]))).collect())
}
