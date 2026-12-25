//! Bars, waves and circles that move with a sound. Each is drawn into a texture of its own and then goes
//! through transform, effects and blending like any picture.
use super::renderer::{begin, canvas, pipe};
use crate::audio::{BANDS, Bank, Wait};
use crate::model::*;
use crate::render::Gpu;
use eframe::wgpu;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Values {
    size: [f32; 2],
    count: f32,
    shown: u32,
    thick: f32,
    both: f32,
    time: f32,
    none: f32,
    one: [f32; 4],
    two: [f32; 4],
    at: [f32; Visual::MOST as usize],
}

/// What it shows at a frame of the project, bars from 0 to 1 and a wave from -1 to 1.
pub(super) fn heights(bank: &Bank, p: &Project, v: &Visual, frame: i64, wait: bool) -> Result<Vec<f32>, Wait> {
    let (t, n) = (frame as f64 + 0.5, v.count.clamp(4, Visual::MOST) as usize);
    if v.shown == Shown::Wave {
        let all = bank.wave(p, v.hear, t, 0.04, n, wait)?;
        // calm at both ends, so it does not look cut off
        let ends = |i: usize| (std::f32::consts::PI * i as f32 / (n - 1) as f32).sin().powf(0.4);
        return Ok(all.iter().enumerate().map(|(i, x)| (x * v.strength * 1.5 * ends(i)).clamp(-1.0, 1.0)).collect());
    }
    let bands = bank.levels(p, v.hear, v.smooth, t, wait)?;
    let band = |hz: f32| (hz / Tones::LOWEST).ln() / (Tones::HIGHEST / Tones::LOWEST).ln() * BANDS as f32 - 0.5;
    let (from, to) = (band(v.from), band(v.to));
    let own = if v.sides { n.div_ceil(2) } else { n };
    let at = |i: usize| {
        let x = (from + (to - from) * (i as f32 + 0.5) / own as f32).clamp(0.0, BANDS as f32 - 1.001);
        let (k, f) = (x as usize, x.fract());
        // the quiet half of what is heard would only be a carpet
        ((bands[k] * (1.0 - f) + bands[k + 1] * f).powf(1.6) * v.strength).clamp(0.0, 1.0)
    };
    let mut all: Vec<f32> = (0..own).map(at).collect();
    if v.sides {
        // the deepest ones meet in the middle, for a circle at the top
        let right = all.clone();
        all.reverse();
        all.extend(&right[own * 2 - n..]);
        if v.shown == Shown::Circle {
            all.rotate_left(own);
        }
    }
    Ok(all)
}

/// the pipeline, made when the first one is drawn
#[derive(Default)]
pub(super) struct Visuals(Option<wgpu::RenderPipeline>);

impl Visuals {
    /// A picture of `size` pixels. `old` is used again when it fits.
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        v: &Visual,
        heights: &[f32],
        secs: f64,
        size: (u32, u32),
        old: Option<wgpu::Texture>,
    ) -> wgpu::Texture {
        let d = &gpu.device;
        let pipe = self.0.get_or_insert_with(|| {
            let shader = d.create_shader_module(wgpu::include_wgsl!("visual.wgsl"));
            let group = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: None,
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
            pipe(d, &shader, &[Some(&group)], "visual_v", "visual_f", wgpu::TextureFormat::Rgba8Unorm, false)
        });
        let mut at = [0.0; Visual::MOST as usize];
        at.iter_mut().zip(heights).for_each(|(a, h)| *a = *h);
        let color = |c: [u8; 4]| c.map(|c| c as f32 / 255.0);
        let values = Values {
            size: [size.0 as f32, size.1 as f32],
            count: heights.len() as f32,
            shown: v.shown as u32,
            thick: v.thick,
            both: v.both as u8 as f32,
            // dots move in circles of an hour, large numbers get coarse
            time: (secs % 3600.0) as f32,
            none: 0.0,
            one: color(v.color),
            two: color(v.color2),
            at,
        };
        let buffer = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::bytes_of(&values),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipe.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
        });
        let out = old.filter(|t| (t.width(), t.height()) == size);
        let out = out.unwrap_or_else(|| canvas(d, size.0, size.1, wgpu::TextureFormat::Rgba8Unorm));
        let mut enc = d.create_command_encoder(&Default::default());
        {
            let view = out.create_view(&Default::default());
            let mut pass = begin(&mut enc, &view, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.queue.submit([enc.finish()]);
        out
    }
}
