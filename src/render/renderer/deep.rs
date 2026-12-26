//! Layers that stand in space. Neighbours among them are one group: it is sorted by depth, and where two go through each other
//! they are cut into pieces. Nothing else is needed for most of them, they are drawn like any layer.
//!
//! One that is cut, lit, out of focus or blurred by movement gets a picture of its own first, as large as it is seen. What
//! happens to it then only depends on the pixel and on the plane it lies on. A shadow is the layer itself, drawn once more
//! as it falls from the light onto the plane of another one, so it has the exact shape of letters and holes.
use super::solid::{Body, Solid};
use super::*;
use crate::render::follow::carry_in_space;
use crate::render::layout::{Mat, mul};
use crate::render::space::{Cut, Piece, V3, cross, dot, less, order, own, times, unit};

/// where a clip stands at the moment that is drawn
pub(super) struct Stand {
    /// from its uv to the world
    pub world: Aff,
    pub space: Standing,
    pub clip: Id,
    pub from: From,
    /// its picture or letters, as places in its uv
    pub boxes: Vec<Uniform>,
    /// the other one of a transition, which throws a shadow too
    pub other: Option<Id>,
    /// when it is thick
    pub solid: Option<Arc<Solid>>,
}

#[derive(Clone, Copy)]
struct Lamp {
    /// where it is, for a sun the way to it
    at: V3,
    far: bool,
    soft_light: bool,
    colour: [f32; 3],
    reach: f64,
    /// how wide it is: in pixels, or for a sun as part of its distance
    wide: f64,
    dark: f32,
    fill: f32,
    /// which colour of the shadow picture is about it
    channel: Option<usize>,
}

/// a piece of a layer that gets a picture of its own
pub(super) struct Deep {
    /// the layer, and shadows of others on it
    pub lists: [Vec<Layer>; 2],
    /// where the uniforms of both begin
    pub at: [usize; 2],
    /// the thing itself when it is thick, there is no layer to draw then
    pub solid: Option<(Arc<Solid>, Body)>,
    /// shadows of thick ones on it
    casts: Vec<(Arc<Solid>, Body)>,
    how: How,
    /// what a blurred one needs beyond the canvas, or its edges would get dark
    room: u32,
    /// the part of the canvas it is seen in: left, top, width, height
    pub area: Area,
}

pub(super) type Area = [u32; 4];

const STEP: u32 = 64;
pub(super) const LIGHTS: usize = 8;
const CUTS: usize = 8;
/// shadows of all layers on all others in one frame, a file could ask for millions
const SHADOWS: usize = 3000;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct LampNow {
    at: [f32; 4],
    colour: [f32; 4],
    more: [f32; 4],
}

/// see space.wgsl
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct How {
    ray: [[f32; 4]; 3],
    line: [f32; 4],
    normal: [f32; 4],
    more: [f32; 4],
    lens: [f32; 4],
    place: [f32; 4],
    cuts: [[f32; 4]; CUTS],
    lights: [LampNow; LIGHTS],
}

/// the pipelines, made when the first layer needs them
pub(super) struct Stage {
    layout: wgpu::BindGroupLayout,
    finish: wgpu::RenderPipeline,
    small: wgpu::RenderPipeline,
    gather: wgpu::RenderPipeline,
    shade: wgpu::RenderPipeline,
}

/// layers of one clip in space, that is one thing to sort
struct Unit {
    layers: Vec<Layer>,
    key: Id,
    points: Vec<V3>,
    solid: Option<Arc<Solid>>,
}

impl Deep {
    /// A thick layer by itself: nothing goes through it, and there is only the light that every thick thing has.
    pub fn alone(solid: &Arc<Solid>, size: (u32, u32), quick: bool) -> Deep {
        let more = 3.0 + solid.halo() * size.1 as f64;
        let area = part_of(&solid.seen(), more, size);
        let body = solid.draw(&solid.eye(), &[], 0.0, &[], area, 0, size, quick);
        let how = bytemuck::Zeroable::zeroed();
        Deep { lists: [vec![], vec![]], at: [0; 2], solid: Some((solid.clone(), body)), casts: vec![], how, room: 0, area }
    }
    /// where the picture of it lies on the canvas
    pub fn sheet(&self, canvas: (f32, f32)) -> Uniform {
        let [x, y, w, h] = self.area.map(|v| v as f32);
        Uniform { window: [0.0, 0.0, canvas.0, canvas.1], origin: [x, y, canvas.0, canvas.1], ..Uniform::sheet((w, h)) }
    }
    /// how many canvas pixels one of its blurred picture is wide
    fn coarse(&self, quick: bool) -> u32 {
        let [x, y, w, h] = self.area;
        let How { line, lens, more, .. } = &self.how;
        let r = [[x, y], [x + w, y], [x, y + h], [x + w, y + h]]
            .map(|[x, y]| lens[0] + lens[1] * (line[0] * x as f32 + line[1] * y as f32 + line[2]));
        // where it changes its sign it is sharp somewhere
        let least = if r.iter().any(|v| *v * r[0] <= 0.0) { 0.0 } else { r.iter().fold(lens[2], |a, v| a.min(v.abs())) };
        let k = if quick { 2.5 } else { 1.0 };
        // a cut is as sharp as ever
        let most = if more[2] > 0.0 {
            1
        } else if least * k > 24.0 {
            4
        } else if least * k > 10.0 {
            2
        } else {
            1
        };
        [4, 2].into_iter().find(|n| *n <= most && w % n == 0 && h % n == 0).unwrap_or(1)
    }
}

impl Stage {
    fn new(d: &wgpu::Device, layer: &wgpu::RenderPipeline) -> Stage {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let uniform = wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let smp = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[entry(0, uniform), entry(1, texture), entry(2, texture), entry(3, texture), entry(4, smp)],
        });
        let shader = d.create_shader_module(wgpu::include_wgsl!("../space.wgsl"));
        let make = |f| pipeline(d, &shader, &[Some(&layout)], ["full_v", f], DEEP, false, None);
        let text = concat!(include_str!("../shader.wgsl"), include_str!("../shade.wgsl"));
        let shader =
            d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("shade"), source: wgpu::ShaderSource::Wgsl(text.into()) });
        let groups = [0, 1].map(|i| layer.get_bind_group_layout(i));
        let blend = takes_away();
        let groups = groups.each_ref().map(Some);
        let shade = pipeline(d, &shader, &groups, ["shade_v", "shade_f"], wgpu::TextureFormat::Rgba8Unorm, true, Some(blend));
        Stage { finish: make("finish_f"), small: make("small_f"), gather: make("gather_f"), shade, layout }
    }
}

/// each shadow takes away a part of what light is left
pub(super) fn takes_away() -> wgpu::BlendState {
    let part = |src_factor| wgpu::BlendComponent { src_factor, dst_factor: wgpu::BlendFactor::Zero, operation: wgpu::BlendOperation::Add };
    wgpu::BlendState { color: part(wgpu::BlendFactor::Dst), alpha: part(wgpu::BlendFactor::DstAlpha) }
}

fn apply(u: &mut Uniform, m: Mat) {
    u.put(mul(m, u.mat()));
}

/// How large the picture of a part of the canvas is with room around it. The smaller ones a blur looks at are a quarter and a
/// sixteenth of that, and would not lie where they should with half a pixel at the end.
fn outer([_, _, w, h]: Area, room: u32) -> (u32, u32) {
    if room == 0 { (w, h) } else { ((w + 2 * room).next_multiple_of(16), (h + 2 * room).next_multiple_of(16)) }
}

/// from the canvas onto a picture of a part of it, with room around that
fn part(u: &mut Uniform, [x, y, w, h]: Area, room: u32) {
    if [x, y, room] != [0; 3] || (w as f32, h as f32) != (u.origin[2], u.origin[3]) {
        u.shift(1.0, [room as f32 - x as f32, room as f32 - y as f32]);
        let size = outer([x, y, w, h], room);
        (u.origin[2], u.origin[3]) = (size.0 as f32, size.1 as f32);
        u.window = [0.0, 0.0, u.origin[2], u.origin[3]];
    }
}

/// what a shadow on the plane `(on, n)` needs to know, None when there can not be one
fn shadow(l: &Lamp, (on, n): (V3, V3), eye: &Eye, s: &Stand, b: &Uniform, channel: usize) -> Option<Uniform> {
    // a place `h` above the plane throws its shadow to itself - way * h, for a lamp divided by 1 - near * h
    let up = if l.far { dot(n, l.at) } else { dot(n, less(l.at, on)) };
    if up <= 1e-6 {
        return None;
    }
    let (way, near) = if l.far { (times(l.at, 1.0 / up), 0.0) } else { (times(l.at, 1.0 / up), 1.0 / up) };
    let high = [n[0], n[1], n[2], -dot(n, on)];
    let fall: [[f64; 4]; 4] = std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            let same = (r == c) as u8 as f64;
            if r == 3 { same - near * high[c] } else { same - way[r] * high[c] }
        })
    });
    let to = eye.m.map(|r| std::array::from_fn::<f64, 4, _>(|c| (0..4).map(|i| r[i] * fall[i][c]).sum()));
    let flat = Eye { m: to, ..*eye }.flat(&s.world);
    let (a, b3) = (flat, b.mat().map(|r| r.map(f64::from)));
    let m: [[f64; 3]; 3] = [0, 1, 2].map(|r| [0, 1, 2].map(|c| (0..3).map(|i| a[r][i] * b3[i][c]).sum()));
    let above = [0, 1, 3].map(|c| dot(n, s.world.axis(c)) + if c == 3 { high[3] } else { 0.0 });
    let above = [0, 1, 2].map(|c| (0..3).map(|i| above[i] * b3[i][c]).sum::<f64>());
    // is any of it above the plane, and below the lamp
    let [l0, t0, r0, b0] = b.crop.map(f64::from);
    let corner = |u: f64, v: f64| {
        let w = b3[2][0] * u + b3[2][1] * v + b3[2][2];
        (above[0] * u + above[1] * v + above[2]) / w
    };
    let all = [corner(l0, t0), corner(r0, t0), corner(l0, b0), corner(r0, b0)];
    let edge = 0.05;
    if all.iter().all(|h| *h < edge) || near > 0.0 && all.iter().all(|h| *h * near > 0.999) {
        return None;
    }
    let mut u = *b;
    u.put(m.map(|r| r.map(|x| x as f32)));
    // how far the light reaches around an edge, for each pixel of height, in uv of the box
    let size = [0, 1].map(|c| {
        let way = |i: usize| s.world.axis(i);
        let v: V3 = std::array::from_fn(|r| way(0)[r] * b3[0][c] + way(1)[r] * b3[1][c]);
        dot(v, v).sqrt().max(1e-6)
    });
    let wide = l.wide / up;
    u.blur = [(wide / size[0]) as f32, (wide / size[1]) as f32, near as f32, channel as f32];
    u.fill = [above[0] as f32, above[1] as f32, above[2] as f32, 0.0];
    u.iris = [b3[2][0] as f32, b3[2][1] as f32, b3[2][2] as f32, 0.0];
    Some(u)
}

impl Lamp {
    /// for the shaders
    fn now(&self) -> LampNow {
        let kind = if self.soft_light { 2.0 } else { self.far as u8 as f32 };
        LampNow {
            at: [self.at[0] as f32, self.at[1] as f32, self.at[2] as f32, kind],
            colour: [self.colour[0], self.colour[1], self.colour[2], self.reach as f32],
            more: [self.dark, self.channel.map_or(-1.0, |c| c as f32), self.wide as f32, 0.0],
        }
    }
}

/// The part of the canvas around these places, wider by `more`. All of it when some of them are behind the camera.
fn part_of(seen: &[([f64; 2], f64)], more: f64, size: (u32, u32)) -> Area {
    if seen.iter().any(|q| q.1 < 0.03) {
        return [0, 0, size.0, size.1];
    }
    let side = |i: usize, most: u32| {
        let all = seen.iter().map(|q| q.0[i]);
        let (low, high) = all.fold((f64::MAX, f64::MIN), |a, x| (a.0.min(x), a.1.max(x)));
        let low = (low - more).floor().clamp(0.0, most as f64 - 1.0);
        let long = (high + more).ceil().clamp(low + 1.0, most as f64) - low;
        // in steps, or every picture of a movement would need textures of a new size
        let from = low as u32 / STEP * STEP;
        (from, (low as u32 + long as u32).next_multiple_of(STEP).min(most) - from)
    };
    let ((x, wide), (y, high)) = (side(0, size.0), side(1, size.1));
    [x, y, wide, high]
}

impl Renderer {
    fn lamps(&mut self, p: &Project, frame: i64, canvas: (f32, f32)) -> Vec<Lamp> {
        let (w, h) = (canvas.0 as f64, canvas.1 as f64);
        let mut channels = 0..4;
        let all: Vec<&Clip> = p.lights_at(frame).take(LIGHTS).collect();
        let one = |c: &Clip| {
            let leads = self.leads(p, c);
            let t = (frame - c.start) as f64;
            let now = leads.live(p, c, t);
            let g = |key, part| now.stage_at(key, part, t);
            let mut m = own(&now, t, (0.0, 0.0), canvas);
            if let Some(by) = carry_in_space(p, c, (1.0, 1.0), frame as f64, &leads) {
                m = by.on(h / p.h as f64).of(m);
            }
            let kind = &now.light()?.kind;
            let far = kind != "light_point";
            // a sun shines onto the middle of the canvas, only the way there counts
            let at = if far { unit(less(m.axis(3), [w / 2.0, h / 2.0, 0.0])) } else { m.axis(3) };
            let fade = now.fade((t + 0.5).min(c.len as f64 - 0.5));
            let strength = g("strength", 0) * fade;
            let dark = g("dark", 0);
            Some(Lamp {
                at,
                far,
                soft_light: kind == "light_soft",
                colour: [0, 1, 2].map(|i| g("colour", i) * strength),
                reach: (g("reach", 0) as f64 * h).max(1.0),
                wide: g("soft", 0) as f64 * if far { 0.5 } else { 0.3 * h },
                dark,
                // it comes and goes together with what it takes away elsewhere
                fill: 1.0 - (1.0 - g("fill", 0)) * fade,
                channel: channels.next().filter(|_| dark > 0.0),
            })
        };
        all.into_iter().filter_map(one).collect()
    }

    /// Put what stands in space into its order. What can not be drawn as it is becomes a `Deep`.
    pub(super) fn in_space(
        &mut self,
        p: &Project,
        frame: i64,
        size: (u32, u32),
        layers: &mut Vec<Layer>,
        stands: &HashMap<Id, Stand>,
        moving: &mut [Moving],
        mut deeps: Vec<Deep>,
    ) -> Vec<Deep> {
        if layers.iter().all(|l| l.space.is_none()) {
            return deeps;
        }
        let canvas = (size.0 as f32, size.1 as f32);
        let eye = match p.camera_at(frame) {
            Some(c) => eye(p, frame as f64, canvas, &self.leads(p, c)),
            None => Eye::plain(canvas),
        };
        let lamps = self.lamps(p, frame, canvas);
        let mut out: Vec<Layer> = vec![];
        for group in std::mem::take(layers).chunk_by(|a, b| a.space.is_some() == b.space.is_some()) {
            if group[0].space.is_none() {
                out.extend(group);
                continue;
            }
            let units = group.chunk_by(|a, b| a.space == b.space).filter_map(|l| {
                let s = stands.get(&l[0].space?)?;
                if let (From::Deep(_), Some(solid)) = (l[0].from, &s.solid) {
                    return Some(Unit { layers: l.to_vec(), key: l[0].space?, points: solid.corners(), solid: Some(solid.clone()) });
                }
                // all that is seen of it, with the room around it that effects draw on
                let corners = s.boxes.iter().flat_map(|b| b.corners()).filter(|c| c.iter().all(|x| x.is_finite()));
                let r = corners
                    .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |r, [x, y]| [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)]);
                let points = [[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]];
                let points: Vec<V3> = points.iter().map(|[u, v]| s.world.at([*u as f64, *v as f64, 0.0])).collect();
                (r[2] > r[0] && r[3] > r[1]).then(|| Unit { layers: l.to_vec(), key: l[0].space.unwrap(), points, solid: None })
            });
            let units: Vec<Unit> = units.collect();
            let points: Vec<_> = units.iter().map(|u| u.points.clone()).collect();
            for piece in order(&points, &eye, 2e-4 * canvas.1 as f64) {
                let unit = &units[piece.of];
                if unit.layers.iter().all(|l| l.u.more[0] <= 0.0) {
                    continue;
                }
                let shadows = deeps.iter().map(|d: &Deep| d.lists[1].len() + d.casts.len()).sum::<usize>();
                let lamps = if shadows < SHADOWS { &lamps[..] } else { &[] };
                match self.deepen(unit, &units, &piece, (&eye, lamps), size, stands, moving) {
                    Some(d) => {
                        let l = unit.layers[0];
                        let mut u = d.sheet(canvas);
                        if d.solid.is_some() {
                            u.more[0] = l.u.more[0];
                        }
                        out.push(Layer { u, from: From::Deep(deeps.len()), ..l });
                        deeps.push(d);
                    }
                    None => out.extend(&unit.layers),
                }
            }
        }
        *layers = out;
        deeps
    }

    /// How many pixels one of the picture of shadows is wide. They are soft, and while something moves nobody counts them.
    fn shady(&self) -> u32 {
        1 + self.quick as u32
    }

    #[allow(clippy::too_many_arguments)]
    fn deepen(
        &self,
        me: &Unit,
        units: &[Unit],
        piece: &Piece,
        (eye, lamps): (&Eye, &[Lamp]),
        size: (u32, u32),
        stands: &HashMap<Id, Stand>,
        moving: &mut [Moving],
    ) -> Option<Deep> {
        let s = &stands[&me.key];
        let lamps = if s.space.takes == Takes::Nothing { &[] } else { lamps };
        if lamps.is_empty() && s.space.takes == Takes::Shadows && me.solid.is_none() {
            // there are no shadows without a light, so there is nothing to see of it
            return Some(Deep {
                lists: [vec![], vec![]],
                at: [0; 2],
                solid: None,
                casts: vec![],
                how: bytemuck::Zeroable::zeroed(),
                room: 0,
                area: [0, 0, 1, 1],
            });
        }
        let (on, mut n) =
            me.solid.as_ref().map_or_else(|| (s.world.axis(3), unit(cross(s.world.axis(0), s.world.axis(1)))), |s| s.face(eye));
        let to = dot(n, less(eye.at, on));
        if to < 0.0 {
            n = times(n, -1.0);
        }
        let ray = eye.ray();
        // one over the distance at a pixel
        let line = [0, 1, 2].map(|c| (0..3).map(|r| ray[r][c] * n[r]).sum::<f64>() / dot(n, less(on, eye.at)));
        if !line.iter().all(|x| x.is_finite()) {
            return None; // seen exactly from the side
        }
        // out of focus by as much as 1 / distance differs
        let (w, h) = (size.0 as f64, size.1 as f64);
        let most = 0.1 * h;
        let mut blurred = 0.0f64;
        if eye.blur > 0.0 {
            for q in &piece.points {
                let far = eye.see(*q).1;
                blurred = blurred.max(if far < 0.05 { most } else { eye.blur * (eye.focus / far - 1.0).abs() });
            }
        }
        let blurred = if blurred < 0.5 { 0.0 } else { blurred.min(most) };
        let moves = me.layers.iter().any(|l| matches!(l.from, From::Blur(_)));
        let cuts: Vec<Cut> = piece.cuts.iter().copied().take(CUTS).collect();
        if lamps.is_empty() && blurred == 0.0 && cuts.is_empty() && !moves && me.solid.is_none() {
            return None;
        }

        let room = if blurred > 0.0 { blurred.ceil() as u32 + 2 } else { 0 };
        // nothing outside of it has to be worked out, most layers are much smaller than the canvas
        let spread = me.layers.iter().map(|l| l.u.blur.iter().fold(l.u.fx[1], |a, b| a + b.abs())).fold(0.0, f32::max) as f64;
        let late = me.solid.is_none() && me.layers.iter().any(|l| l.from.is_late());
        let area = match &me.solid {
            Some(solid) => part_of(&solid.seen(), 3.0 + solid.halo() * h + room as f64, size),
            None if moves || late => [0, 0, size.0, size.1],
            None => part_of(&piece.points.iter().map(|q| eye.see(*q)).collect::<Vec<_>>(), 3.0 + spread + room as f64, size),
        };
        let mut own = if me.solid.is_some() { vec![] } else { me.layers.clone() };
        for l in &mut own {
            if room > 0 && !l.from.is_late() && super::covers(l, &[], (w as f32, h as f32)) {
                // a video that fills the canvas goes on beyond it, or it would have dark borders
                let by = [0, 2].map(|i| 1.0 + room as f32 / l.u.ax[i].hypot(l.u.ax[i + 1]));
                let [a, b, c, d] = l.u.crop;
                l.u.crop = [a - by[0], b - by[1], c + by[0], d + by[1]];
            }
            l.blend = Blend::Normal;
            if let From::Blur(i) = l.from {
                // it is made when its turn has come: when the camera moves all of them are blurred, and nobody has the memory
                let m = &mut moving[i];
                if !m.alone {
                    m.alone = true;
                    m.samples.iter_mut().flatten().for_each(|u| part(u, area, room));
                }
            }
            part(&mut l.u, area, room);
            if l.from.is_late() && room > 0 {
                // a finished picture ends with the canvas, its last pixels have to do for what is beyond
                let [x, y] = [w, h].map(|v| room as f32 / v as f32);
                let (wide, high) = outer(area, room);
                l.u.crop = [-x, -y, wide as f32 / w as f32 - x, high as f32 / h as f32 - y];
                (l.u.mask, l.u.iris[2]) = ([-9.0, -9.0, 9.0, 9.0], 1e9);
            } else if matches!(l.from, From::Blur(_)) {
                // that one is made with the room around it
                l.u = Uniform::sheet((l.u.origin[2], l.u.origin[3]));
            }
        }

        let (mut shades, mut casts) = (vec![], vec![]);
        for (i, l) in lamps.iter().enumerate() {
            let Some(channel) = l.channel.filter(|_| i < LIGHTS) else { continue };
            for other in units.iter().filter(|o| o.key != me.key) {
                let caster = &stands[&other.key];
                for c in [Some(caster), caster.other.and_then(|o| stands.get(&o))].into_iter().flatten().filter(|c| c.space.throws) {
                    if let Some(solid) = &c.solid {
                        let up = if l.far { dot(n, l.at) } else { dot(n, less(l.at, on)) };
                        let dark = c.boxes.iter().map(|b| b.more[0]).fold(0.0, f32::max);
                        // it is above the plane, or some of it at least
                        let above = solid.corners().iter().any(|p| dot(n, less(*p, on)) > 0.05);
                        if up > 1e-6 && above && dark > 0.0 {
                            casts.push((solid.clone(), solid.cast(eye, l.now(), line, dark, area, room, self.shady())));
                        }
                        continue;
                    }
                    // one that another track cuts is only known as it is seen
                    let cut = other.layers.iter().find(|l| matches!(l.from, From::Matte(_))).and_then(|l| {
                        let m = eye.flat(&c.world);
                        let back = Aff(m.map(|r| [r[0], r[1], r[2], 0.0])).undo().0;
                        let mut u = Uniform::sheet((w as f32, h as f32));
                        apply(&mut u, back.map(|r| [r[0] as f32, r[1] as f32, r[2] as f32]));
                        u.mat().iter().flatten().all(|x| x.is_finite()).then_some((l.from, u))
                    });
                    let boxes: Vec<(From, Uniform)> = cut.map_or_else(|| c.boxes.iter().map(|b| (c.from, *b)).collect(), |one| vec![one]);
                    for (from, b) in boxes.into_iter().filter(|b| b.1.more[0] > 0.0) {
                        if let Some(mut u) = shadow(l, (on, n), eye, c, &b, channel) {
                            part(&mut u, area, room);
                            u.iris[3] = if self.quick { 12.0 } else { 64.0 };
                            shades.push(Layer { clip: c.clip, u, blend: Blend::Normal, from, space: None });
                        }
                    }
                }
            }
        }

        let f = |v: V3, w: f64| [v[0] as f32, v[1] as f32, v[2] as f32, w as f32];
        let mut how: How = bytemuck::Zeroable::zeroed();
        how.ray = [0, 1, 2].map(|i| f(ray[i], eye.at[i]));
        how.line = f(line, lamps.iter().map(|l| l.fill).fold(0.0, f32::max) as f64);
        how.normal = f(n, s.space.shine as f64);
        how.place = [area[0] as f32 - room as f32, area[1] as f32 - room as f32, if self.quick { 32.0 } else { 96.0 }, 1.0];
        how.more = [room as f32, lamps.len() as f32, cuts.len() as f32, (s.space.takes == Takes::Shadows) as u8 as f32];
        how.lens = [-eye.blur as f32, (eye.blur * eye.focus) as f32, blurred as f32, self.shady() as f32];
        for (to, c) in how.cuts.iter_mut().zip(&cuts) {
            *to = f(c.line, c.under as u8 as f64);
        }
        for (to, l) in how.lights.iter_mut().zip(lamps) {
            *to = l.now();
        }
        let solid = me.solid.as_ref().map(|solid| {
            let planes: Vec<[f64; 4]> = cuts
                .iter()
                .map(|c| {
                    let [x, y, z, w] = c.plane;
                    // the one behind goes on a little, what is in front of it covers that
                    [x, y, z, w + if c.under { 1.5 } else { 0.0 }]
                })
                .collect();
            how.more[2] = 0.0;
            let lights: Vec<LampNow> = lamps.iter().take(LIGHTS).map(|l| l.now()).collect();
            (solid.clone(), solid.draw(eye, &lights, how.line[3], &planes, area, room, size, self.quick))
        });
        Some(Deep { lists: [own, shades], at: [0; 2], solid, casts, how, room, area })
    }

    /// The picture of the part of the canvas where a `Deep` is seen.
    pub(super) fn deep_picture(&mut self, enc: &mut wgpu::CommandEncoder, r: &Ready, d: &Deep) -> wgpu::Texture {
        let gpu = self.gpu.clone();
        let g = &gpu.device;
        let stage = self.stage.take().unwrap_or_else(|| Stage::new(g, &self.layer));
        let done = (d.area[2], d.area[3]);
        // what is blurred comes from around it
        let size = outer(d.area, d.room);
        let small = (size.0.div_ceil(self.shady()), size.1.div_ceil(self.shady()));
        let mask = (!d.lists[1].is_empty() || !d.casts.is_empty()).then(|| {
            // those that only are there once everything around them is drawn
            let made: Vec<Option<Made>> = d.lists[1].iter().map(|l| self.late(enc, r, l.from)).collect();
            let t = self.chain.shelf.take(g, small.0, small.1, wgpu::TextureFormat::Rgba8Unorm);
            let view = t.create_view(&Default::default());
            let mut pass = begin(enc, &view, wgpu::LoadOp::Clear(wgpu::Color::WHITE));
            pass.set_pipeline(&stage.shade);
            for (i, (l, made)) in d.lists[1].iter().zip(&made).enumerate() {
                pass.set_bind_group(0, r.uniforms, &[(d.at[1] + i) as u32 * 256]);
                pass.set_bind_group(1, self.look(l, r, made.as_ref()), &[]);
                pass.draw(0..4, 0..1);
            }
            drop(pass);
            self.pause(enc);
            for (s, b) in &d.casts {
                self.cast(enc, r, s, b, &view);
            }
            made.into_iter().flatten().for_each(|m| self.chain.shelf.give(m.0));
            t
        });
        let mut t = match &d.solid {
            Some((s, b)) => {
                let shades = mask.as_ref().map(|t| t.create_view(&Default::default()));
                self.turned(enc, r, (s, b), shades.as_ref(), size)
            }
            None => self.flat(enc, r, &d.lists[0], d.at[0], size),
        };
        let blurs = d.room > 0;
        let run = |me: &mut Renderer,
                   enc: &mut wgpu::CommandEncoder,
                   pipe: &wgpu::RenderPipeline,
                   how: &How,
                   of: [&wgpu::TextureView; 3],
                   size: (u32, u32)| {
            let buffer = g.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: bytemuck::bytes_of(how),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
            let view = |i: usize| wgpu::BindingResource::TextureView(of[i]);
            let bind = g.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &stage.layout,
                entries: &[
                    entry(0, buffer.as_entire_binding()),
                    entry(1, view(0)),
                    entry(2, view(1)),
                    entry(3, view(2)),
                    entry(4, wgpu::BindingResource::Sampler(&me.sampler)),
                ],
            });
            let out = me.chain.shelf.take(g, size.0, size.1, DEEP);
            let to = out.create_view(&Default::default());
            let mut pass = begin(enc, &to, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            me.pause(enc);
            out
        };
        let white = self.chain.white.clone();
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        let lit = d.how.more[1] > 0.0 && d.solid.is_none();
        if lit || !blurs && d.how.more[2] > 0.0 && d.solid.is_none() {
            // halves that are blurred first would leave a gap between them, so there the cut comes last
            let mut how = d.how;
            how.more[2] = if blurs { 0.0 } else { how.more[2] };
            let shadows = mask.as_ref().map_or(white.clone(), view);
            let done = run(self, enc, &stage.finish, &how, [&view(&t), &shadows, &white], size);
            self.chain.shelf.give(std::mem::replace(&mut t, done));
        }
        if blurs {
            let quarter = |n: u32| (size.0.div_ceil(n), size.1.div_ceil(n));
            let one = run(self, enc, &stage.small, &d.how, [&view(&t), &white, &white], quarter(4));
            let two = run(self, enc, &stage.small, &d.how, [&view(&one), &white, &white], quarter(16));
            // What is far out of focus has nothing small in it. The layer is drawn from fewer pixels then, and nobody can tell.
            let n = d.coarse(self.quick);
            let mut how = d.how;
            how.place[3] = n as f32;
            let done = run(self, enc, &stage.gather, &how, [&view(&t), &view(&one), &view(&two)], (done.0 / n, done.1 / n));
            [std::mem::replace(&mut t, done), one, two].into_iter().for_each(|t| self.chain.shelf.give(t));
        }
        mask.into_iter().for_each(|t| self.chain.shelf.give(t));
        self.stage = Some(stage);
        t
    }
}
