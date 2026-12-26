//! 360° pictures, see model/globe.rs: what is seen of one, and flat things in a timeline that is 360° itself.
use super::*;

/// The picture of a 360° clip as it came out of its file. Its own number has what is seen of it.
pub(super) const RAW: u64 = 1 << 60;

/// A flat layer that stands somewhere around in a 360° timeline.
pub(super) struct Panel {
    /// drawn in the middle of the canvas
    pub layers: [Vec<Layer>; 1],
    pub at: [usize; 1],
    /// where it stands, from the world to it
    turn: Turned,
}

type Turned = [[f32; 3]; 3];

/// Around to the right, then up, then the picture clockwise, in degrees. From what one sees to the world.
fn turned(turn: f32, up: f32, roll: f32) -> Turned {
    let [(sy, cy), (sx, cx), (sz, cz)] = [turn, up, roll].map(|a| a.to_radians().sin_cos());
    // y goes down, so looking up turns z towards -y
    let around = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let lift = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let level = [[cz, sz, 0.0], [-sz, cz, 0.0], [0.0, 0.0, 1.0]];
    crate::render::layout::mul(around, crate::render::layout::mul(lift, level))
}

impl Panel {
    /// `mid` is where its middle is on the canvas
    pub fn new(mut layers: Vec<Layer>, mid: [f32; 2], (w, h): (f32, f32)) -> Panel {
        layers.iter_mut().for_each(|l| {
            l.u.shift(1.0, [w / 2.0 - mid[0], h / 2.0 - mid[1]]);
            l.blend = Blend::Normal;
        });
        let m = turned((mid[0] / w - 0.5) * 360.0, (0.5 - mid[1] / h) * 180.0, 0.0);
        // the way back is the same matrix the other way around
        let turn = [0, 1, 2].map(|r| [0, 1, 2].map(|c| m[c][r]));
        Panel { layers: [layers], at: [0], turn }
    }
}

/// How many pixels the whole picture around has to have so that what is seen of it is sharp on this canvas.
pub(in crate::render) fn wide_enough(c: &Clip, canvas: (f32, f32)) -> f32 {
    let long = canvas.0.max(canvas.1);
    let view = c.globe_at(0.0).map_or(0.0, |g| g.get("view"));
    match view {
        0.0 => std::f32::consts::PI * long / (c.narrowest().to_radians() / 2.0).tan(),
        WHOLE => canvas.0,
        _ => 2.0 * long,
    }
}

impl Renderer {
    /// one pass of globe.wgsl
    fn around(&mut self, enc: &mut wgpu::CommandEncoder, u: &Uniform, from: &wgpu::BindGroup, to: &wgpu::TextureView, panel: bool) {
        let d = self.gpu.device.clone();
        let pipes = self.globes.get_or_insert_with(|| {
            let text = concat!(include_str!("../shader.wgsl"), include_str!("../globe.wgsl"));
            let shader = d
                .create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("globe"), source: wgpu::ShaderSource::Wgsl(text.into()) });
            let groups = [0, 1].map(|i| self.layer.get_bind_group_layout(i));
            let groups = groups.each_ref().map(Some);
            let make = |f, format| pipe(&d, &shader, &groups, "full_v", f, format, false);
            [make("globe_f", wgpu::TextureFormat::Rgba8Unorm), make("panel_f", DEEP)]
        });
        let buffer = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::bytes_of(u),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let size = std::num::NonZeroU64::new(size_of::<Uniform>() as u64);
        let how = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layer.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &buffer, offset: 0, size }),
            }],
        });
        let mut pass = begin(enc, to, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
        pass.set_pipeline(&pipes[panel as usize]);
        pass.set_bind_group(0, &how, &[0]);
        pass.set_bind_group(1, from, &[]);
        pass.draw(0..3, 0..1);
    }

    /// What is seen of the picture `key | RAW` becomes the one of `key`. `kind` and `wide` are those of the whole one.
    pub(super) fn globe(&mut self, key: u64, g: &EffectNow, (kind, wide): (f32, (u32, u32)), size: (u32, u32)) {
        let old = self.pictures.remove(&key).map(|p| p.tex[0].clone());
        let fits = |t: &wgpu::Texture| (t.width(), t.height()) == size && t.usage().contains(wgpu::TextureUsages::RENDER_ATTACHMENT);
        let tex = old.filter(fits).unwrap_or_else(|| canvas(&self.gpu.device, size.0, size.1, wgpu::TextureFormat::Rgba8Unorm));
        let u = seen(g, kind, wide, size);
        let from = self.picture(key | RAW).clone();
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.around(&mut enc, &u, &from, &tex.create_view(&Default::default()), false);
        self.gpu.queue.submit([enc.finish()]);
        self.drawn(key, tex, false);
    }

    /// The finished picture of a 360° timeline as somebody sees it who looks around in it. For the player, an export has all of it.
    /// It is what `shown` has then, true when that is another texture than before.
    pub fn look_around(&mut self, g: &EffectNow, size: (u32, u32)) -> bool {
        let wide = (self.target.width(), self.target.height());
        let from = self.bind([&self.target.create_view(&Default::default()), &self.chain.white]);
        let old = self.seen_around.take().filter(|t| (t.width(), t.height()) == size);
        let new = old.is_none();
        let tex = old.unwrap_or_else(|| canvas(&self.gpu.device, size.0, size.1, wgpu::TextureFormat::Rgba8Unorm));
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.around(&mut enc, &seen(g, 3.0, wide, size), &from, &tex.create_view(&Default::default()), false);
        self.gpu.queue.submit([enc.finish()]);
        self.seen_around = Some(tex);
        new
    }
    /// the finished picture, or what is seen of it
    pub fn shown(&self, around: bool) -> &wgpu::Texture {
        self.seen_around.as_ref().filter(|_| around).unwrap_or(&self.target)
    }

    /// a flat layer as it stands around
    pub(super) fn panel(&mut self, enc: &mut wgpu::CommandEncoder, r: &Ready, p: &Panel) -> wgpu::Texture {
        let flat = self.flat(enc, r, &p.layers[0], p.at[0], r.size);
        let out = self.chain.shelf.take(&self.gpu.device, r.size.0, r.size.1, DEEP);
        let mut u = Uniform::sheet((r.size.0 as f32, r.size.1 as f32));
        put(&mut u, p.turn);
        let from = self.bind([&flat.create_view(&Default::default()), &self.chain.white]);
        self.around(enc, &u, &from, &out.create_view(&Default::default()), true);
        self.chain.shelf.give(flat);
        out
    }
}

fn put(u: &mut Uniform, m: Turned) {
    let row = |r: [f32; 3]| [r[0], r[1], r[2], 0.0];
    (u.ax, u.depth, u.mask) = (row(m[0]), row(m[1]), row(m[2]));
}

fn seen(g: &EffectNow, kind: f32, wide: (u32, u32), size: (u32, u32)) -> Uniform {
    let mut u = Uniform::sheet((size.0 as f32, size.1 as f32));
    let view = g.get("view");
    // a planet is seen from above, a tunnel from below
    let up = g.get("tilt") + [0.0, -90.0, 90.0, 0.0][(view as usize).min(3)];
    put(&mut u, turned(g.get("turn"), up, g.get("roll")));
    let long = size.0.max(size.1) as f32 / 2.0;
    // a planet has some sky around it, whatever shape the picture has
    let short = size.0.min(size.1) as f32 / 2.0;
    let k = if view == 0.0 { (g.get("angle").to_radians() / 2.0).tan() } else { 1.35 * long / short / g.get("size").max(0.05) };
    // pixels of the picture for one of the canvas where they are closest together
    let around = wide.0 as f32 / std::f32::consts::TAU;
    let dense = match view {
        WHOLE => wide.0 as f32 / size.0 as f32,
        0.0 => around * k / long,
        _ => around * 2.0 * k / long,
    };
    u.iris = [view, k, (dense - 0.01).ceil().clamp(1.0, 4.0), 0.0];
    u.more[1] = kind;
    u.texel = [wide.0 as f32, wide.1 as f32, 1.0, 0.0];
    u
}
