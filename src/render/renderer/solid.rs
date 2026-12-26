//! Layers in space that are thick, see model/solid.rs. The picture of the layer is drawn upright once, together with how far each
//! place is from its outline (`Skin`), and render/solid.wgsl finds the solid thing in that. What comes out is a `Deep` like that of any
//! other layer in space, so order, shadows, focus, transitions and mattes need to know nothing about it.
use super::deep::{Area, LIGHTS, LampNow};
use super::*;
use crate::render::layout::Sheet;
use crate::render::space::{Aff, Eye, V3, cross, dot, less, times, unit};

/// as many moments of a movement as the shader can have
const MOMENTS: usize = 16;

pub(super) struct Solid {
    /// whose
    pub key: u64,
    stack: usize,
    /// The one its shape is taken from. It has no effects that only draw something around it: light is no thing
    shape: usize,
    /// how the picture of the stack is drawn upright, with what animations hide of it
    skin: Uniform,
    size: (u32, u32),
    /// pixels of that in a canvas height
    unit: f32,
    /// the camera, and the way from the sheet to the world. Several while the shutter is open
    moments: Vec<(Eye, Aff)>,
    /// the part of the sheet that is not empty: left, top, right, bottom
    full: [f64; 4],
    half: f64,
    now: EffectNow,
    pub shine: f32,
    /// what the picture is made of, None when it can be another one every time
    print: Option<Print>,
}

#[derive(Clone, PartialEq)]
struct Print(usize, Vec<u8>, (u32, u32));

/// what is kept of a solid between two pictures
pub(super) struct Skin {
    /// keeps the address in `print` from being used again
    _pic: Arc<Frame>,
    print: Option<Print>,
    drawn: u64,
    /// pixels of the picture in one of the distances
    step: u32,
    tex: [wgpu::Texture; 2],
}

/// see solid.wgsl
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Body {
    ray: [[f32; 4]; 3],
    round: [[f32; 4]; 3],
    size: [f32; 4],
    form: [f32; 4],
    place: [f32; 4],
    front: [f32; 4],
    side: [f32; 4],
    more: [f32; 4],
    rest: [f32; 4],
    line: [f32; 4],
    cuts: [[f32; 4]; 8],
    lights: [LampNow; LIGHTS],
    moments: [[f32; 4]; 48],
}

pub(super) struct Lathe {
    layout: wgpu::BindGroupLayout,
    seed: wgpu::RenderPipeline,
    jump: wgpu::RenderPipeline,
    far: wgpu::RenderPipeline,
    soft: wgpu::RenderPipeline,
    solid: wgpu::RenderPipeline,
    cast: wgpu::RenderPipeline,
}

impl Lathe {
    fn new(d: &wgpu::Device) -> Lathe {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let uniform = wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let smp = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let entries = [entry(0, uniform), entry(1, texture), entry(2, texture), entry(3, texture), entry(4, texture), entry(5, smp)];
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &entries });
        let shader = d.create_shader_module(wgpu::include_wgsl!("../solid.wgsl"));
        let make = |f, format, blend| pipeline(d, &shader, &[Some(&layout)], ["full_v", f], format, false, blend);
        Lathe {
            seed: make("seed_f", DEEP, None),
            jump: make("jump_f", DEEP, None),
            far: make("far_f", DEEP, None),
            soft: make("soft_f", DEEP, None),
            solid: make("solid_f", DEEP, None),
            cast: make("cast_f", wgpu::TextureFormat::Rgba8Unorm, Some(super::deep::takes_away())),
            layout,
        }
    }
}

/// three rows of a way through the world, for the shader
fn rows(m: &Aff) -> [[f32; 4]; 3] {
    m.0.map(|r| r.map(|x| x as f32))
}

impl Solid {
    /// `u` is where its picture would lie, `ways` are the camera and the way from uv of the clip to the world.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        key: u64,
        ([stack, shape], sheet): ([usize; 2], &Sheet),
        u: &Uniform,
        ways: Vec<(Eye, Aff)>,
        full: [f32; 4],
        now: EffectNow,
        space: Standing,
        print: Option<(usize, Vec<u8>)>,
    ) -> Solid {
        let (w, h) = (sheet.size.0 as f32, sheet.size.1 as f32);
        let on = sheet.place(u);
        // from the canvas to the sheet
        let k = [w / on.ax[0].hypot(on.ax[1]).max(1e-3), h / on.ax[2].hypot(on.ax[3]).max(1e-3)];
        let blur = [on.blur[0] * k[0], on.blur[1] * k[1], on.blur[2] * k[0], on.blur[3] * k[1]];
        let skin = Uniform {
            crop: on.crop,
            mask: on.mask,
            // where nothing is hidden these numbers do nothing, and stay the same so that nothing is made anew
            iris: if on.iris[2] < 1e8 || on.mask.iter().any(|v| v.abs() < 9.0) {
                [on.iris[0], on.iris[1], on.iris[2] * k[0], (on.iris[3] * k[0]).max(1.0)]
            } else {
                [0.5, 0.5, 1e9, 1.0]
            },
            fx: [on.fx[0] * k[0], on.fx[1] * k[0], on.fx[2], 0.0],
            blur,
            ..Uniform::sheet((w, h))
        };
        let step = ways.len().div_ceil(MOMENTS);
        let ways = ways.into_iter().step_by(step);
        let moments = ways.map(|(eye, world)| (eye, sheet.stand(&world))).collect();
        let part = |v: f32, i: usize| (v as f64).clamp(0.0, 1.0) * [w, h][i % 2] as f64;
        let full = [0, 1, 2, 3].map(|i| part(full[i], i));
        let bytes = |b: Vec<u8>| [b, bytemuck::bytes_of(&skin).to_vec()].concat();
        let print = print.map(|(pic, b)| Print(pic, bytes(b), sheet.size));
        let half = now.get("thick") as f64 * sheet.unit as f64 / 2.0;
        Solid { key, stack, shape, skin, size: sheet.size, unit: sheet.unit, moments, full, half, now, shine: space.shine, print }
    }
    fn mid(&self) -> &(Eye, Aff) {
        &self.moments[self.moments.len() / 2]
    }
    pub fn eye(&self) -> Eye {
        self.mid().0
    }
    /// the box around it
    pub fn corners(&self) -> Vec<V3> {
        self.box_at(self.mid())
    }
    fn box_at(&self, (_, m): &(Eye, Aff)) -> Vec<V3> {
        let [l, t, r, b] = self.full;
        let all = [[l, t], [r, t], [r, b], [l, b]];
        [-self.half, self.half].into_iter().flat_map(|z| all.map(|[x, y]| m.at([x, y, z]))).collect()
    }
    /// The plane of the side one looks at. Seen from its edge that is no plane one could count on, then one across the view.
    pub fn face(&self, eye: &Eye) -> (V3, V3) {
        let m = &self.mid().1;
        let n = unit(cross(m.axis(0), m.axis(1)));
        let [l, t, r, b] = self.full;
        let mid = m.at([(l + r) / 2.0, (t + b) / 2.0, 0.0]);
        let to = less(eye.at, mid);
        let n = if dot(n, to) < 0.0 { times(n, -1.0) } else { n };
        if dot(n, unit(to)) < 0.05 {
            return (mid, unit(to));
        }
        let deep = m.axis(2).map(|x| x * self.half);
        let deep = dot(deep, deep).sqrt();
        ([0, 1, 2].map(|i| mid[i] + n[i] * deep), n)
    }
    /// how far its light goes around it, in canvas heights
    pub fn halo(&self) -> f64 {
        if self.now.get("glow") > 0.0 { 0.25 } else { 0.0 }
    }
    /// everything of it on the canvas at all moments: places and distances
    pub fn seen(&self) -> Vec<([f64; 2], f64)> {
        self.moments.iter().flat_map(|m| self.box_at(m).into_iter().map(|p| m.0.see(p))).collect()
    }
    fn sees_through(&self) -> bool {
        self.now.get("stuff") == 3.0
    }

    fn body(&self) -> Body {
        let mut b: Body = bytemuck::Zeroable::zeroed();
        let get = |key: &str| self.now.get(key);
        let colour = |key: &str, on: &str| {
            let i = SOLID.values.iter().position(|v| v.key == key).expect("it is in the table");
            let [r, g, b, _] = self.now.values[i];
            [r, g, b, get(on)]
        };
        b.size = [self.size.0 as f32, self.size.1 as f32, self.unit, 1.0];
        // an edge can not be deeper than the thing is, and letters would get holes from a sharp corner of nothing
        let edge = (get("edge") * self.unit).min(self.half as f32 * 0.98).max(0.0);
        b.form = [self.half as f32, edge, get("cut"), 0.0];
        b.place[3] = get("stuff");
        (b.front, b.side) = (colour("front_colour", "front"), colour("side_colour", "side"));
        b.more = [get("polish"), self.shine, 0.0, 0.0];
        b.rest[0] = get("glow");
        b
    }
    /// all the shader has to know to draw it
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        eye: &Eye,
        lights: &[LampNow],
        fill: f32,
        cuts: &[[f64; 4]],
        area: Area,
        room: u32,
        size: (u32, u32),
        quick: bool,
    ) -> Body {
        let mut b = self.body();
        let ray = eye.ray();
        b.ray = [0, 1, 2].map(|i| [ray[i][0] as f32, ray[i][1] as f32, ray[i][2] as f32, eye.at[i] as f32]);
        // directions that stand on a plane keep standing on it
        let m = self.mid().1;
        b.round = [0, 1, 2].map(|r| [0, 1, 2, 3].map(|c| if c < 3 { m.axis(c)[r] as f32 } else { 0.0 }));
        for (to, (eye, m)) in b.moments.chunks_exact_mut(3).zip(&self.moments) {
            let back = m.undo();
            let (at, ray) = (back.at(eye.at), eye.ray());
            for r in 0..3 {
                let way = |c: usize| (0..3).map(|i| back.0[r][i] * ray[i][c]).sum::<f64>() as f32;
                to[r] = [way(0), way(1), way(2), at[r] as f32];
            }
        }
        b.place[0] = area[0] as f32 - room as f32;
        b.place[1] = area[1] as f32 - room as f32;
        b.place[2] = self.moments.len() as f32;
        b.form[3] = match (quick, self.moments.len() > 1) {
            (true, false) => 2.0,
            (false, false) => 4.0,
            (true, true) => 5.0,
            (false, true) => 16.0,
        };
        (b.more[2], b.more[3]) = (fill, lights.len() as f32);
        (b.rest[1], b.rest[2], b.rest[3]) = (cuts.len().min(8) as f32, size.0 as f32, size.1 as f32);
        b.line[3] = 1.0 + quick as u8 as f32;
        b.cuts.iter_mut().zip(cuts).for_each(|(to, c)| *to = c.map(|x| x as f32));
        b.lights.iter_mut().zip(lights).for_each(|(to, l)| *to = *l);
        b
    }
    /// its shadow from one light on a plane that is seen at 1 / `line`
    #[allow(clippy::too_many_arguments)]
    pub fn cast(&self, eye: &Eye, light: LampNow, line: V3, dark: f32, area: Area, room: u32, wide: u32) -> Body {
        let mut b = self.draw(eye, &[light], 0.0, &[], area, room, (1, wide), false);
        let back = self.mid().1.undo();
        b.moments[..3].copy_from_slice(&rows(&back));
        b.line = [line[0] as f32, line[1] as f32, line[2] as f32, dark];
        b
    }
}

impl Sheet {
    /// From its pixels to the world, when `world` is the way from uv of the clip. Depth is counted in the same pixels.
    fn stand(&self, world: &Aff) -> Aff {
        let [l, t, r, b] = self.part();
        let (w, h) = (self.size.0 as f64, self.size.1 as f64);
        let (x, y) = (world.axis(0).map(|v| v * (r - l) as f64 / w), world.axis(1).map(|v| v * (b - t) as f64 / h));
        let long = dot(x, x).sqrt();
        let z = unit(world.axis(2)).map(|v| v * long);
        let o = world.at([l as f64, t as f64, 0.0]);
        Aff([0, 1, 2].map(|i| [x[i], y[i], z[i], o[i]]))
    }
}

/// The part of a picture that is not empty, in uv.
pub(super) fn full_part(f: &Frame) -> [f32; 4] {
    let (w, h) = (f.w as usize, f.h as usize);
    if !f.rgba || f.data.len() < w * h * 4 || w * h == 0 {
        return [0.0, 0.0, 1.0, 1.0];
    }
    let (mut l, mut r, mut t, mut b) = (w, 0, h, 0);
    for (y, line) in f.data[..w * h * 4].chunks_exact(w * 4).enumerate() {
        let some = |p: &[u8]| p[3] > 0;
        if let Some(x) = line.chunks_exact(4).position(some) {
            l = l.min(x);
            r = r.max(line.chunks_exact(4).rposition(some).unwrap_or(0) + 1);
            (t, b) = (t.min(y), y + 1);
        }
    }
    if r <= l { [0.0, 0.0, 1.0, 1.0] } else { [l as f32 / w as f32, t as f32 / h as f32, r as f32 / w as f32, b as f32 / h as f32] }
}

impl Renderer {
    /// The picture of a solid and the distances in it, made anew when something changed.
    fn skin(&mut self, enc: &mut wgpu::CommandEncoder, r: &Ready, s: &Solid) -> [wgpu::TextureView; 2] {
        // half of the pixels are enough for distances, between them they are even
        let want = s.size.0.max(s.size.1).div_ceil(1200).max(1) * if self.quick && s.print.is_none() { 2 } else { 1 };
        let old = self.skins.remove(&s.key);
        let same = old.as_ref().is_some_and(|o| {
            o.drawn == self.drawn && o.step == want && o.print == s.print || o.print.is_some() && o.print == s.print && o.step == want
        });
        if let (true, Some(mut old)) = (same, old) {
            old.drawn = self.drawn;
            let views = old.tex.each_ref().map(|t| t.create_view(&Default::default()));
            self.skins.insert(s.key, old);
            return views;
        }
        let gpu = self.gpu.clone();
        let d = &gpu.device;
        let lathe = self.lathe.take().unwrap_or_else(|| Lathe::new(d));
        let pic = canvas(d, s.size.0, s.size.1, DEEP);
        let deep = self.deep();
        let buffer = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::bytes_of(&s.skin),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let size = std::num::NonZeroU64::new(size_of::<Uniform>() as u64);
        let place = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layer.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &buffer, offset: 0, size }),
            }],
        });
        let view = pic.create_view(&Default::default());
        let mut upright = |to: &wgpu::TextureView, stack: usize| {
            let mut pass = begin(enc, to, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
            pass.set_pipeline(&deep);
            pass.set_bind_group(0, &place, &[0]);
            pass.set_bind_group(1, &r.stacks[stack].1, &[]);
            pass.draw(0..4, 0..1);
        };
        upright(&view, s.stack);
        let shape = (s.shape != s.stack).then(|| self.chain.shelf.take(d, s.size.0, s.size.1, DEEP));
        let shaped = shape.as_ref().map_or(view.clone(), |t| t.create_view(&Default::default()));
        if shape.is_some() {
            upright(&shaped, s.shape);
        }

        let (w, h) = (s.size.0.div_ceil(want), s.size.1.div_ceil(want));
        let white = self.chain.white.clone();
        let mut run = |me: &mut Renderer, pipe: &wgpu::RenderPipeline, from: &wgpu::TextureView, step: u32, out: wgpu::Texture| {
            let how = [step as f32, want as f32, 0.0, 0.0];
            let to = out.create_view(&Default::default());
            me.lathed(
                enc,
                &lathe,
                pipe,
                (bytemuck::bytes_of(&how), [from, &white, &white, &white]),
                &to,
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            );
            out
        };
        let mut t = self.chain.shelf.take(d, w, h, DEEP);
        t = run(self, &lathe.seed, &shaped, 0, t);
        shape.into_iter().for_each(|t| self.chain.shelf.give(t));
        // a first look at the neighbours makes the few mistakes of this way of doing it fewer
        let mut step = w.max(h).next_power_of_two() / 2;
        let mut steps = vec![1];
        while step > 0 {
            steps.push(step);
            step /= 2;
        }
        for step in steps {
            let next = self.chain.shelf.take(d, w, h, DEEP);
            let next = run(self, &lathe.jump, &t.create_view(&Default::default()), step, next);
            self.chain.shelf.give(std::mem::replace(&mut t, next));
        }
        let far = self.chain.shelf.take(d, w, h, DEEP);
        let far = run(self, &lathe.far, &t.create_view(&Default::default()), 0, far);
        self.chain.shelf.give(std::mem::replace(&mut t, far));
        let far = run(self, &lathe.soft, &t.create_view(&Default::default()), 0, canvas(d, w, h, DEEP));
        self.chain.shelf.give(t);
        self.lathe = Some(lathe);
        let tex = [pic, far];
        let views = tex.each_ref().map(|t| t.create_view(&Default::default()));
        let _pic = self.pictures.get(&s.key).map_or_else(|| Arc::new(Frame { w: 0, h: 0, rgba: true, data: vec![] }), |p| p.frame.clone());
        self.skins.insert(s.key, Skin { _pic, print: s.print.clone(), drawn: self.drawn, step: want, tex });
        views
    }

    /// one pass of solid.wgsl over all of `to`
    fn lathed(
        &self,
        enc: &mut wgpu::CommandEncoder,
        lathe: &Lathe,
        pipe: &wgpu::RenderPipeline,
        (how, of): (&[u8], [&wgpu::TextureView; 4]),
        to: &wgpu::TextureView,
        load: wgpu::LoadOp<wgpu::Color>,
    ) {
        let d = &self.gpu.device;
        let buffer =
            d.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: how, usage: wgpu::BufferUsages::UNIFORM });
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let view = |i: usize| wgpu::BindingResource::TextureView(of[i]);
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &lathe.layout,
            entries: &[
                entry(0, buffer.as_entire_binding()),
                entry(1, view(0)),
                entry(2, view(1)),
                entry(3, view(2)),
                entry(4, view(3)),
                entry(5, wgpu::BindingResource::Sampler(&self.sampler)),
            ],
        });
        let mut pass = begin(enc, to, load);
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.pause(enc);
    }

    /// add its shadow to those that are there
    pub(super) fn cast(&mut self, enc: &mut wgpu::CommandEncoder, r: &Ready, s: &Solid, b: &Body, to: &wgpu::TextureView) {
        let [skin, far] = self.skin(enc, r, s);
        let lathe = self.lathe.take().unwrap_or_else(|| Lathe::new(&self.gpu.device));
        let white = self.chain.white.clone();
        let mut b = *b;
        b.size[3] = self.skins[&s.key].step as f32;
        self.lathed(enc, &lathe, &lathe.cast, (bytemuck::bytes_of(&b), [&skin, &white, &far, &white]), to, wgpu::LoadOp::Load);
        self.lathe = Some(lathe);
    }

    /// the solid itself, with the shadows that fall on it
    pub(super) fn turned(
        &mut self,
        enc: &mut wgpu::CommandEncoder,
        r: &Ready,
        (s, b): (&Solid, &Body),
        shades: Option<&wgpu::TextureView>,
        size: (u32, u32),
    ) -> wgpu::Texture {
        let [skin, far] = self.skin(enc, r, s);
        let lathe = self.lathe.take().unwrap_or_else(|| Lathe::new(&self.gpu.device));
        let white = self.chain.white.clone();
        let gpu = self.gpu.clone();
        let out = self.chain.shelf.take(&gpu.device, size.0, size.1, DEEP);
        let to = out.create_view(&Default::default());
        let below = if s.sees_through() { self.target.create_view(&Default::default()) } else { white.clone() };
        let mut b = *b;
        b.size[3] = self.skins[&s.key].step as f32;
        let of = [&skin, shades.unwrap_or(&white), &far, &below];
        self.lathed(enc, &lathe, &lathe.solid, (bytemuck::bytes_of(&b), of), &to, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
        self.lathe = Some(lathe);
        out
    }
}
