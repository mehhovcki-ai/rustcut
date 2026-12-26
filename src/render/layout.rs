use crate::media::Spec;
use crate::model::*;
use crate::render::space::{self, Aff, Eye};
use crate::render::{Leads, carry, carry_in_space, eye};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniform {
    pub ax: [f32; 4],
    pub origin: [f32; 4],
    pub crop: [f32; 4],
    pub window: [f32; 4],
    pub more: [f32; 4],
    pub texel: [f32; 4],
    pub depth: [f32; 4],
    pub mask: [f32; 4],
    pub iris: [f32; 4],
    pub fx: [f32; 4],
    pub blur: [f32; 4],
    pub fill: [f32; 4],
}

impl Uniform {
    /// a finished picture that covers the canvas
    pub(super) fn sheet((w, h): (f32, f32)) -> Uniform {
        let all = [0.0, 0.0, w, h];
        Uniform { ax: [w, 0.0, 0.0, h], origin: all, window: all, more: [1.0, 2.0, 0.0, 0.0], texel: [w, h, 1.0, 0.0], ..Uniform::PLAIN }
    }

    const PLAIN: Uniform = Uniform {
        ax: [0.0; 4],
        origin: [0.0; 4],
        crop: [0.0, 0.0, 1.0, 1.0],
        window: [0.0; 4],
        more: [1.0, 0.0, 0.0, 0.0],
        texel: [1.0; 4],
        depth: [0.0, 0.0, 1.0, 0.0],
        mask: [-9.0, -9.0, 9.0, 9.0],
        iris: [0.5, 0.5, 1e9, 1.0],
        fx: [0.0; 4],
        blur: [0.0; 4],
        fill: [0.0; 4],
    };

    /// scale on the canvas, then move by pixels
    pub fn shift(&mut self, k: f32, by: [f32; 2]) {
        let [du, dv, d, _] = self.depth;
        let [ux, uy, vx, vy] = self.ax;
        self.ax = [ux * k + by[0] * du, uy * k + by[1] * du, vx * k + by[0] * dv, vy * k + by[1] * dv];
        self.origin[0] = self.origin[0] * k + by[0] * d;
        self.origin[1] = self.origin[1] * k + by[1] * d;
    }

    /// canvas pixel of a point of the picture
    pub fn at(&self, u: f32, v: f32) -> [f32; 2] {
        let d = self.depth[0] * u + self.depth[1] * v + self.depth[2];
        [0, 1].map(|i| (self.origin[i] + u * self.ax[i] + v * self.ax[i + 2]) / d)
    }

    /// the point of the picture at a canvas pixel, None when it is seen from the side
    pub fn find(&self, x: f32, y: f32) -> Option<[f32; 2]> {
        // x * d = o + u * a + v * b for both axes, with d = du * u + dv * v + d0
        let row = |i: usize, at: f32| {
            let [a, b] = [self.ax[i] - at * self.depth[0], self.ax[i + 2] - at * self.depth[1]];
            [a, b, at * self.depth[2] - self.origin[i]]
        };
        let ([a, b, e], [c, d, f]) = (row(0, x), row(1, y));
        let det = a * d - b * c;
        (det.abs() > 1e-6).then(|| [(e * d - b * f) / det, (a * f - e * c) / det])
    }

    /// how visible the mask and the round opening leave a point, the same as in the shader
    pub fn open(&self, u: f32, v: f32) -> f32 {
        let px = [self.ax[0].hypot(self.ax[1]), self.ax[2].hypot(self.ax[3])];
        let [l, t, r, b] = self.mask;
        let straight = ((u - l).min(r - u) * px[0]).min((v - t).min(b - v) * px[1]);
        let ring = self.iris[2] - ((u - self.iris[0]) * px[0]).hypot((v - self.iris[1]) * px[1]);
        Ease::InOut.at(straight.min(ring) / self.iris[3] + 0.5)
    }

    /// corners of the visible part in canvas pixels
    pub fn corners(&self) -> [[f32; 2]; 4] {
        let [l, t, r, b] = self.crop;
        [self.at(l, t), self.at(r, t), self.at(r, b), self.at(l, b)]
    }
}

/// a flat transform with perspective, rows first
pub(super) type Mat = [[f32; 3]; 3];

const ONE: Mat = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// `b` first, then `a`
pub(super) fn mul(a: Mat, b: Mat) -> Mat {
    [0, 1, 2].map(|r| [0, 1, 2].map(|c| (0..3).map(|i| a[r][i] * b[i][c]).sum()))
}

pub(super) fn moved(x: f32, y: f32) -> Mat {
    [[1.0, 0.0, x], [0.0, 1.0, y], [0.0, 0.0, 1.0]]
}

pub(super) fn turned(degrees: f32) -> Mat {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [[cos, -sin, 0.0], [sin, cos, 0.0], [0.0, 0.0, 1.0]]
}

/// scale, tilt and turn of a pose around the point `at`. `size` is the longer side, it sets how strong the perspective is.
fn bend(p: &Pose, at: [f32; 2], size: f32) -> Mat {
    let mut m = [[p.scale[0], 0.0, 0.0], [0.0, p.scale[1], 0.0], [0.0, 0.0, 1.0]];
    let far = 1.6 * size;
    for (axis, angle) in p.tilt.iter().enumerate().filter(|a| *a.1 != 0.0) {
        let (sin, cos) = angle.to_radians().sin_cos();
        let mut t = ONE;
        // seen exactly from the side there is nothing left to draw
        t[axis][axis] = if cos.abs() < 0.001 { 0.001 } else { cos };
        t[2][axis] = sin / far;
        m = mul(t, m);
    }
    mul(moved(at[0], at[1]), mul(turned(p.turn), mul(m, moved(-at[0], -at[1]))))
}

/// corners of a layer on the canvas, as fractions of the canvas, for the handles in the preview
pub fn outline(p: &Project, c: &Clip, frame: i64, natural: (f32, f32), leads: &Leads) -> [[f32; 2]; 4] {
    let (w, h) = (p.w as f32, p.h as f32);
    placed(p, c, frame, natural, leads).corners().map(|[x, y]| [x / w, y / h])
}

/// where a clip is at a frame of the project, in canvas pixels
pub fn placed(p: &Project, c: &Clip, frame: i64, natural: (f32, f32), leads: &Leads) -> Uniform {
    let t = (frame - c.start) as f64;
    let tail = p.find(c.id).map_or(0, |(t, i)| p.tracks[t].tail(i));
    let now = &*leads.live(p, c, t);
    let canvas = (p.w as f32, p.h as f32);
    if c.space.is_some() {
        let to = (eye(p, frame as f64, canvas, leads), carry_in_space(p, c, natural, frame as f64, leads));
        return place_in(now, t, &now.poses(t, tail, p.fps), natural, canvas, Some(&to)).0;
    }
    let mut u = place(now, t, &now.poses(t, tail, p.fps), natural, canvas);
    if let Some(m) = carry(p, c, natural, frame as f64, leads) {
        m.put(&mut u, 1.0);
    }
    u
}

/// size of a picture at 100% scale: as big as fits on the canvas
pub fn fit(w: f32, h: f32, canvas: (f32, f32)) -> (f32, f32) {
    let s = (canvas.0 / w).min(canvas.1 / h);
    (w * s, h * s)
}

/// Where a clip ends up on the canvas: its own numbers first, the ready-made animations on top. One that stands in space is laid
/// flat on the canvas, `place_in` knows the way it is seen.
pub fn place(c: &Clip, t: f64, poses: &[Pose], natural: (f32, f32), canvas: (f32, f32)) -> Uniform {
    place_in(c, t, poses, natural, canvas, None).0
}

/// The same for a clip in space as a camera sees it, and where it stands: from uv to the world, with a pixel of depth as the
/// third. `to` has the camera and what following does to the clip.
pub(super) fn place_in(
    c: &Clip,
    t: f64,
    poses: &[Pose],
    natural: (f32, f32),
    canvas: (f32, f32),
    to: Option<&(Eye, Option<Aff>)>,
) -> (Uniform, Option<Aff>) {
    let at = t;
    let g = |p| c.get(p, t);
    let scale = g(Param::Scale).max(0.0001);
    let [wide, high] = c.ratio(t);
    let (w, h) = (natural.0 * scale * wide, natural.1 * scale * high);
    let (px, py) = (g(Param::AnchorX) * 0.5, g(Param::AnchorY) * 0.5);
    let (u0, v0) = (0.5 + px, 0.5 + py);
    let (l, t) = (g(Param::CropL), g(Param::CropT));
    let crop = [l, t, (1.0 - g(Param::CropR)).max(l), (1.0 - g(Param::CropB)).max(t)];

    // the anchor stays where it is, the picture turns and scales around it
    let own = mul(
        moved(canvas.0 * (0.5 + g(Param::X)) + px * natural.0, canvas.1 * (0.5 + g(Param::Y)) + py * natural.1),
        turned(g(Param::Rotation)),
    );
    // from uv to pixels around the anchor
    let local = [[w, 0.0, -u0 * w], [0.0, h, -v0 * h], [0.0, 0.0, 1.0]];
    let mut u = Uniform {
        origin: [0.0, 0.0, canvas.0, canvas.1],
        crop,
        window: [0.0, 0.0, canvas.0, canvas.1],
        more: [g(Param::Opacity), 0.0, c.flip_h as u8 as f32, c.flip_v as u8 as f32],
        ..Uniform::PLAIN
    };
    u.put(mul(own, local));
    let deep = to.map(|to| {
        let flat = Aff([[w as f64, 0.0, 0.0, (-u0 * w) as f64], [0.0, h as f64, 0.0, (-v0 * h) as f64], [0.0, 0.0, scale as f64, 0.0]]);
        let own = space::own(c, at, natural, canvas);
        let before = move |by: [f64; 2]| {
            let own = Aff::moved([by[0], by[1], 0.0]).of(own);
            to.1.map_or(own, |m| m.of(own))
        };
        (to.0, before, flat)
    });
    // how much larger it looks than its own numbers say
    let mut seen = 1.0;
    let mut world = deep.as_ref().map(|(_, before, flat)| before([0.0; 2]).of(*flat));
    if let (Some((eye, ..)), Some(world)) = (&deep, &world)
        && let Some((m, k)) = eye.place(world)
    {
        u.put(m);
        seen = k as f32;
    }

    let (cw, ch) = (crop[2] - crop[0], crop[3] - crop[1]);
    let rest = u.corners();
    let mut all = ONE;
    let mut round = Aff::ONE;
    let mut by = [0.0; 2];
    for p in poses.iter().filter(|p| **p != Pose::REST) {
        let at = p.pivot.map_or([0.0; 2], |[x, y]| [(crop[0] + x * cw - u0) * w, (crop[1] + y * ch - v0) * h]);
        if deep.is_some() {
            round = space::posed(p, at.map(f64::from)).of(round);
        } else {
            all = mul(bend(p, at, w.max(h)), all);
        }
        // how far it is from its place to just outside the canvas
        let axis = (p.side.vec()[1] != 0.0) as usize;
        let ends = rest.map(|c| c[axis]);
        let (low, high) = (ends.iter().copied().fold(f32::MAX, f32::min), ends.iter().copied().fold(f32::MIN, f32::max));
        let size = [canvas.0, canvas.1][axis];
        let out = if p.side.vec()[axis] < 0.0 { -high.max(0.0) } else { (size - low).max(0.0) };
        by[axis] += p.travel * out * 1.02;
        by = [by[0] + p.shift[0] * canvas.0, by[1] + p.shift[1] * canvas.1];

        u.more[0] *= p.alpha.clamp(0.0, 1.0);
        let m = [p.mask[0] * cw + crop[0], p.mask[1] * ch + crop[1], p.mask[2] * cw + crop[0], p.mask[3] * ch + crop[1]];
        u.mask = [u.mask[0].max(m[0]), u.mask[1].max(m[1]), u.mask[2].min(m[2]), u.mask[3].min(m[3])];
        let reach = (cw * w).hypot(ch * h) / 2.0 * seen;
        u.iris = [crop[0] + cw / 2.0, crop[1] + ch / 2.0, u.iris[2].min(p.iris * reach), u.iris[3].max(p.soft * reach)];
        if p.iris >= 9.0 && p.soft > 0.0 {
            // a straight edge is soft along its own side, not along the diagonal
            u.iris[3] = p.soft * seen * if p.mask[0] > -9.0 || p.mask[2] < 9.0 { cw * w } else { ch * h };
        }
        u.fx = [u.fx[0].max(p.block * canvas.1), u.fx[1] + p.slice * canvas.1, u.fx[2] + p.seed, 0.0];
        let more = [p.blur[0], p.blur[1], p.split[0], p.split[1]];
        u.blur = std::array::from_fn(|i| u.blur[i] + more[i] * canvas.1);
    }
    if all != ONE {
        u.put(mul(own, mul(all, local)));
    }
    if let Some((eye, before, flat)) = &deep {
        // as far in space as it looks on the canvas
        let now = before(by.map(|x| (x / seen) as f64)).of(round).of(*flat);
        match eye.place(&now) {
            Some((m, _)) => u.put(m),
            // the camera has passed it
            None => u.more[0] = 0.0,
        }
        u.more[0] *= eye.in_front(&now);
        world = Some(now);
    } else if by != [0.0; 2] {
        u.shift(1.0, by);
    }
    (u, world)
}

impl Uniform {
    /// Samples per axis so that nothing of the picture is skipped when it is drawn smaller.
    /// A rounding error must not turn 1 into 2, that would soften the picture.
    pub fn shrink(&self) -> f32 {
        let mut across = (self.ax[0].hypot(self.ax[1]), self.ax[2].hypot(self.ax[3]));
        if self.texel[3] > 0.0 {
            // in space the far end of it is what counts
            let [l, t, r, b] = self.crop;
            let far = |u: f32, v: f32| self.depth[0] * u + self.depth[1] * v + self.depth[2];
            let most = far(l, t).max(far(r, t)).max(far(l, b)).max(far(r, b)).max(1.0);
            across = (across.0 / most, across.1 / most);
        }
        ((self.texel[0] / across.0).max(self.texel[1] / across.1) - 0.001).ceil().clamp(1.0, 8.0)
    }

    /// The same place for another picture, which covers the part l t r b of the one that is there now.
    fn part(&self, [l, t, r, b]: [f32; 4]) -> Uniform {
        let (w, h) = (r - l, b - t);
        let mut u = *self;
        let me = [[u.ax[0], u.ax[2], u.origin[0]], [u.ax[1], u.ax[3], u.origin[1]], [u.depth[0], u.depth[1], u.depth[2]]];
        u.put(mul(me, [[w, 0.0, l], [0.0, h, t], [0.0, 0.0, 1.0]]));
        u.crop = [0.0, 0.0, 1.0, 1.0];
        let [ml, mt, mr, mb] = u.mask;
        // an open mask stays open, however much room there is around
        let far = |x: f32, from: f32, size: f32| if x.abs() >= 9.0 { x.signum() * 1e6 } else { (x - from) / size };
        u.mask = [far(ml, l, w), far(mt, t, h), far(mr, l, w), far(mb, t, h)];
        (u.iris[0], u.iris[1]) = ((u.iris[0] - l) / w, (u.iris[1] - t) / h);
        u
    }

    /// from uv to canvas pixels
    pub(super) fn mat(&self) -> Mat {
        let (a, o, d) = (self.ax, self.origin, self.depth);
        [[a[0], a[2], o[0]], [a[1], a[3], o[1]], [d[0], d[1], d[2]]]
    }
    /// something more happens to it on the canvas
    pub(super) fn carry(&mut self, m: Mat) {
        self.put(mul(m, self.mat()));
    }

    /// `m` goes from uv to canvas pixels
    pub(super) fn put(&mut self, m: Mat) {
        self.ax = [m[0][0], m[1][0], m[0][1], m[1][1]];
        (self.origin[0], self.origin[1]) = (m[0][2], m[1][2]);
        (self.depth[0], self.depth[1], self.depth[2]) = (m[2][0], m[2][1], m[2][2]);
    }

    /// The same layer showing only letter `n`, moved by its poses. `frame` is the size of the text picture, `font` that of its letters.
    pub fn letter(&self, n: usize, [l, t, r, b]: [f32; 4], poses: &[Pose], frame: (f32, f32), font: f32) -> Uniform {
        let mut u = *self;
        // in a flipped text the letter is on the other side
        let turn = |a: f32, b: f32, on: f32| if on > 0.5 { (1.0 - b, 1.0 - a) } else { (a, b) };
        let ((l, r), (t, b)) = (turn(l, r, u.more[2]), turn(t, b, u.more[3]));
        let part = [l, t, r, b];
        // to pixels of the text picture and back
        let mut all = ONE;
        let at = [(part[0] + part[2]) / 2.0 * frame.0, (part[1] + part[3]) / 2.0 * frame.1];
        for p in poses.iter().filter(|p| **p != Pose::REST) {
            all = mul(moved(p.shift[0] * font, p.shift[1] * font), mul(bend(p, at, font), all));
            u.more[0] *= p.alpha.clamp(0.0, 1.0);
        }
        let px = [[frame.0, 0.0, 0.0], [0.0, frame.1, 0.0], [0.0, 0.0, 1.0]];
        let uv = [[1.0 / frame.0, 0.0, 0.0], [0.0, 1.0 / frame.1, 0.0], [0.0, 0.0, 1.0]];
        if all != ONE {
            let me = [[u.ax[0], u.ax[2], u.origin[0]], [u.ax[1], u.ax[3], u.origin[1]], [u.depth[0], u.depth[1], u.depth[2]]];
            u.put(mul(me, mul(uv, mul(all, px))));
        }
        // two more pixels, the edge of the box must not show
        let pad = [2.0 / frame.0, 2.0 / frame.1];
        u.crop = [
            u.crop[0].max(part[0] - pad[0]),
            u.crop[1].max(part[1] - pad[1]),
            u.crop[2].min(part[2] + pad[0]),
            u.crop[3].min(part[3] + pad[1]),
        ];
        u.depth[3] = n as f32 + 1.0;
        u
    }
}

/// A clip with effects is drawn flat into a texture of its own first, this is where in there.
/// It lies upright, cropped, and at the size it has on the canvas. Everything else happens to the finished texture.
#[derive(Clone)]
pub struct Sheet {
    pub size: (u32, u32),
    /// the picture, or its letters
    pub parts: Vec<Uniform>,
    /// how much of the picture the texture covers, l t r b, and how to look at it
    part: [f32; 4],
    kind: f32,
    pub rect: [f32; 4],
    pub all: [f32; 4],
    /// pixels in one canvas height
    pub unit: f32,
}

impl Sheet {
    /// a part of the picture of the clip as one of this
    pub(super) fn inside(&self, of: [f32; 4]) -> [f32; 4] {
        let [l, t, r, b] = self.part;
        let (px, py) = (2.0 / self.size.0 as f32, 2.0 / self.size.1 as f32);
        let at = |v: f32, a: f32, b: f32| (v - a) / (b - a);
        [at(of[0], l, r) - px, at(of[1], t, b) - py, at(of[2], l, r) + px, at(of[3], t, b) + py].map(|v| v.clamp(0.0, 1.0))
    }
    pub(super) fn part(&self) -> [f32; 4] {
        self.part
    }
    /// What is left to draw on the canvas: the whole texture, where the clip would be without effects.
    pub fn place(&self, u: &Uniform) -> Uniform {
        let mut placed = u.part(self.part);
        placed.more = [u.more[0], self.kind, 0.0, 0.0];
        placed.texel = [self.size.0 as f32, self.size.1 as f32, 1.0, u.texel[3]];
        placed.texel[2] = placed.shrink();
        placed
    }
}

/// `u` is where the clip would be without effects, `room` the space effects need around it in canvas heights.
/// `split` turns the flat picture into letters. None when nothing of the clip is left.
pub fn sheet(
    u: &Uniform,
    scale: f32,
    natural: (f32, f32),
    (room, solid): (f32, bool),
    limit: u32,
    split: impl FnOnce(Uniform) -> Vec<Uniform>,
) -> Option<Sheet> {
    let canvas = [u.origin[2], u.origin[3]];
    let [l, t, r, b] = u.crop;
    let part = [r - l, b - t];
    let mut px = [natural.0 * scale, natural.1 * scale];
    let mut unit = canvas[1] * scale;
    // ponytail: a clip zoomed in far gets softer here, cut away what is off the canvas if that ever matters
    let wide = [0, 1].map(|i| px[i] * part[i] + 2.0 * room * unit);
    let most = 2.5 * canvas[0] * canvas[1];
    let k = (most / (wide[0] * wide[1])).sqrt().min((limit as f32 - 8.0) / wide[0].max(wide[1])).min(1.0);
    px = px.map(|x| x * k);
    unit *= k;
    if !(0..2).all(|i| px[i] * part[i] >= 0.5) {
        return None;
    }
    // whole pixels, so the edges stay sharp
    px = [0, 1].map(|i| (px[i] * part[i]).round().max(1.0) / part[i]);
    let pad = if room > 0.0 { (room * unit).ceil() + 2.0 } else { 0.0 };
    let flat = Uniform { crop: u.crop, more: [1.0, u.more[1], u.more[2], u.more[3]], texel: u.texel, ..Uniform::PLAIN };
    let mut parts = split(Uniform { ax: [px[0], 0.0, 0.0, px[1]], ..flat });
    let mut low = [l * px[0], t * px[1]];
    let mut high = [r * px[0], b * px[1]];
    if parts.len() != 1 {
        // letters fly about. In steps, or every picture would need a texture of a new size
        for (i, v) in parts.iter().flat_map(|p| p.corners()).flat_map(|c| [(0, c[0]), (1, c[1])]).filter(|c| c.1.is_finite()) {
            low[i] = low[i].min(((v - low[i]) / 64.0).floor() * 64.0 + low[i]).max(-unit);
            high[i] = high[i].max(((v - high[i]) / 64.0).ceil() * 64.0 + high[i]).min(px[i] + unit);
        }
    }
    let size = [0, 1].map(|i| ((high[i] - low[i]).round() + 2.0 * pad).clamp(1.0, limit as f32));
    let at = [pad - low[0], pad - low[1]];
    for p in &mut parts {
        p.shift(1.0, at);
        (p.origin[2], p.origin[3]) = (size[0], size[1]);
        p.window = [0.0, 0.0, size[0], size[1]];
        p.texel[2] = p.shrink();
    }
    let uv = |x: f32, i: usize| (x * px[i] + at[i]) / size[i];
    Some(Sheet {
        size: (size[0] as u32, size[1] as u32),
        parts,
        part: [0, 1, 2, 3].map(|i| (if i < 2 { 0.0 } else { size[i % 2] } - at[i % 2]) / px[i % 2]),
        kind: if solid { 3.0 } else { 2.0 },
        rect: [uv(l, 0), uv(t, 1), uv(r, 0), uv(b, 1)],
        all: [uv(0.0, 0), uv(0.0, 1), uv(1.0, 0), uv(1.0, 1)],
        unit,
    })
}

const SIZES: [Param; 3] = [Param::Scale, Param::Width, Param::Height];

/// Scale to draw a clip with effects at. A growing one takes few steps, each size needs textures of its own.
/// `now` is the clip as it is at that moment.
pub(super) fn sharpness(c: &Clip, now: &Clip, t: f64) -> f32 {
    // ponytail: one that is stretched has more pixels than it needs in the other direction
    let [wide, high] = now.scales(t);
    let now = wide.max(high).max(0.0001);
    let moves = |p: Param| c.drive(p.into()).is_some() || c.anim_at(p).is_some_and(|a| !a.keys.is_empty());
    let still = !SIZES.into_iter().any(moves);
    if still { now } else { 2f32.powf((now.log2() * 4.0).ceil() / 4.0) }
}

/// biggest scale the clip reaches, rounded up to a power of two so dragging does not restart decoders
pub(super) fn detail(p: &Project, c: &Clip) -> f32 {
    let most = |c: &Clip| {
        let of =
            |p: Param| c.anim_at(p).map_or(1.0, |a| a.keys.iter().map(|k| k.v).fold(if a.keys.is_empty() { a.v } else { 0.0 }, f32::max));
        of(Param::Scale) * of(Param::Width).max(of(Param::Height))
    };
    // nobody knows how far something else moves it, twice as large is still sharp
    let more = if SIZES.into_iter().any(|p| c.drive(p.into()).is_some()) { 2.0 } else { 1.0 };
    let (mut top, mut follow) = (most(c) * more, c.follow);
    // the ones in front may grow too
    for _ in 0..DEEPEST {
        let Some(f) = follow.filter(|f| f.size) else { break };
        let thing = |l: &Clip| {
            let trail = |id| p.trace(id).filter(|_| !f.fill).map(|t| t.1.trail.largest(p.picture_size(l)));
            f.trace.map_or(1.0, |id| trail(id).unwrap_or(f.rest[2]))
        };
        top *= p.family(f.to).map(|l| most(l) * thing(l)).fold(0.0, f32::max) / f.rest[2].max(0.01);
        follow = p.family(f.to).find_map(|l| l.follow);
    }
    let top = top * space::closest(p, c);
    2f32.powf(top.clamp(0.05, 16.0).log2().ceil())
}

/// What a clip shows at a moment: which decoder, and which of its pictures.
pub struct Picked {
    pub spec: Spec,
    pub k: i64,
    /// pictures the decoder goes on by for one on the timeline, in the next moment
    pub rate: f64,
    /// How far the moment is from picture `k` on the way to the one behind it in the source, and the number of that.
    pub mix: Option<(f32, i64)>,
}

/// Clips with a steady speed get a decoder that puts out exactly their frames. When the speed changes, or pictures
/// between the frames are wanted, it puts out every frame of the source and the right one is picked here.
pub fn pick(p: &Project, c: &Clip, m: &Media, canvas: (u32, u32), k: i64, limit: u32) -> Picked {
    let s = spec(p, c, m, canvas, limit);
    if m.still || c.freeze || !(c.bent() || c.between != Between::Repeat || m.loops) {
        return Picked { spec: s, k, rate: 1.0, mix: None };
    }
    let near = Fps::nearest(m.fps);
    let fps = if (m.fps / near.f64() - 1.0).abs() < 0.002 {
        near
    } else {
        // Such a rate often is the average of one that changes. Smaller steps lose nothing, but neighbours would be the same picture.
        let own = m.fps.clamp(1.0, 1000.0);
        let times = if c.between == Between::Repeat { (120.0 / own).ceil() } else { 1.0 };
        Fps { num: (own * times * 1000.0).round() as u32, den: 1000 }
    };
    let (now, next) = (c.source_at(k as f64, p.fps), c.source_at(k as f64 + 1.0, p.fps));
    let (back, step, real) = (next < now, (next - now).abs(), now);
    let now = if m.loops && m.dur > 0.0 { now.rem_euclid(m.dur) } else { now };
    // a frame counts one millisecond early, as in `Spec`
    let n = ((now + 0.001) * fps.f64()).floor().max(0.0);
    let number = |n: i64| if back { FAR - 1 - n } else { n };
    let rate = step * fps.f64();
    let x = (now * fps.f64() - n) as f32;
    // faster than every second frame nobody sees what is in between, and a held picture should be a real one
    let smooth = c.between != Between::Repeat && rate > 0.0 && rate < 2.0;
    // as good as there
    let (n, x) = if smooth && x >= 0.98 { (n + 1.0, 0.0) } else { (n, x) };
    let mix = smooth && x > 0.02;
    // about as long as it takes to start a decoder
    let soon = p.fps.f64() * 0.3;
    let ahead = (c.source_at(k as f64 + soon, p.fps) - real).abs() * fps.f64() / soon;
    Picked {
        spec: Spec { src_in: 0.0, speed: 1.0, fps, reverse: back.then_some(FAR), ..s },
        k: number(n as i64),
        rate: ahead,
        mix: mix.then_some((x, number(n as i64 + 1))),
    }
}

/// more frames than any file has, backwards they are counted down from here
const FAR: i64 = 1 << 40;

/// `limit` is how many pixels a side may have on the graphics card.
pub fn spec(p: &Project, c: &Clip, m: &Media, canvas: (u32, u32), limit: u32) -> Spec {
    let (fw, fh) = fit(m.w as f32, m.h as f32, (canvas.0 as f32, canvas.1 as f32));
    let mut s = (fw * detail(p, c) / m.w as f32).min(1.0);
    if c.is_globe() {
        // a part of it fills the canvas. In halves, or every bit of zoom would need another decoder
        let want = crate::render::renderer::wide_enough(c, (canvas.0 as f32, canvas.1 as f32)) * detail(p, c);
        s = 2f32.powf((want / m.w as f32).log2().ceil()).clamp(0.0625, 1.0);
    }
    let s = s.min(limit as f32 / m.w.max(m.h) as f32);
    let even = |x: f32| ((x / 2.0).round() as u32 * 2).max(2);
    let _ = fh;
    Spec {
        path: m.path.clone(),
        src_in: if m.still { 0.0 } else { c.src_in },
        speed: if m.still { 1.0 } else { c.speed },
        fps: p.fps,
        reverse: (c.reverse && !m.still && !c.freeze).then_some(c.len),
        hold: m.still || c.freeze,
        still: m.still,
        w: even(m.w as f32 * s),
        h: even(m.h as f32 * s),
        alpha: m.alpha,
        hdr: m.hdr,
        matrix: m.matrix.clone(),
        vcodec: m.vcodec.clone(),
        dur: m.dur,
    }
}
