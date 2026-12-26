//! Where layers in space are and how a camera sees them, see model/space.rs. A flat thing seen by a camera is moved by the same
//! kind of matrix as one that a ready-made animation tilts, so everything that can draw a `Uniform` can draw it.
//!
//! The world is counted in canvas pixels, like the canvas itself: what stands at depth 0 is where it is without 3D.
use super::follow::{carry_in_space, stands_in_space};
use super::layout::Mat;
use crate::model::*;
use crate::render::Leads;

pub(super) type V3 = [f64; 3];

pub(super) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(super) fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub(super) fn less(a: V3, b: V3) -> V3 {
    [0, 1, 2].map(|i| a[i] - b[i])
}
pub(super) fn times(a: V3, k: f64) -> V3 {
    a.map(|x| x * k)
}
pub(super) fn long(a: V3) -> f64 {
    dot(a, a).sqrt()
}
pub(super) fn unit(a: V3) -> V3 {
    times(a, 1.0 / long(a).max(1e-12))
}

/// A thing moved, turned and scaled in space: three rows of four.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Aff(pub [[f64; 4]; 3]);

impl Aff {
    pub const ONE: Aff = Aff([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);

    pub fn moved([x, y, z]: V3) -> Aff {
        Aff([[1.0, 0.0, 0.0, x], [0.0, 1.0, 0.0, y], [0.0, 0.0, 1.0, z]])
    }
    pub fn scaled([x, y, z]: V3) -> Aff {
        Aff([[x, 0.0, 0.0, 0.0], [0.0, y, 0.0, 0.0], [0.0, 0.0, z, 0.0]])
    }
    /// In degrees: first on its own plane, then leaning back, then around the upright axis with the right side going away.
    pub fn turned(x: f64, y: f64, z: f64) -> Aff {
        let [(sx, cx), (sy, cy), (sz, cz)] = [x, y, z].map(|a| a.to_radians().sin_cos());
        let roll = Aff([[cz, -sz, 0.0, 0.0], [sz, cz, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);
        let lean = Aff([[1.0, 0.0, 0.0, 0.0], [0.0, cx, sx, 0.0], [0.0, -sx, cx, 0.0]]);
        let turn = Aff([[cy, 0.0, -sy, 0.0], [0.0, 1.0, 0.0, 0.0], [sy, 0.0, cy, 0.0]]);
        turn.of(lean).of(roll)
    }
    /// `b` first, then this
    pub fn of(self, b: Aff) -> Aff {
        Aff(std::array::from_fn(|r| {
            std::array::from_fn(|c| (0..3).map(|i| self.0[r][i] * b.0[i][c]).sum::<f64>() + if c == 3 { self.0[r][3] } else { 0.0 })
        }))
    }
    pub fn at(&self, p: V3) -> V3 {
        std::array::from_fn(|r| self.0[r][0] * p[0] + self.0[r][1] * p[1] + self.0[r][2] * p[2] + self.0[r][3])
    }
    /// where an axis points to, 3 for where the origin is
    pub fn axis(&self, i: usize) -> V3 {
        [0, 1, 2].map(|r| self.0[r][i])
    }
    pub fn undo(&self) -> Aff {
        let [a, b, c] = [0, 1, 2].map(|i| self.axis(i));
        let det = dot(a, cross(b, c));
        let k = if det.abs() < 1e-30 { 0.0 } else { 1.0 / det };
        let rows = [cross(b, c), cross(c, a), cross(a, b)].map(|r| times(r, k));
        let t = self.axis(3);
        Aff(rows.map(|r| [r[0], r[1], r[2], -dot(r, t)]))
    }
    /// how much larger things are, whatever way they are turned
    pub fn size(&self) -> f64 {
        let [a, b, c] = [0, 1, 2].map(|i| self.axis(i));
        dot(a, cross(b, c)).abs().cbrt()
    }
    /// the same without making anything larger
    pub fn rigid(&self) -> Aff {
        let k = 1.0 / self.size().max(1e-9);
        Aff(self.0.map(|r| [r[0] * k, r[1] * k, r[2] * k, r[3]]))
    }
    /// The same for a canvas `k` times as large.
    pub fn on(self, k: f64) -> Aff {
        Aff(self.0.map(|r| [r[0], r[1], r[2], r[3] * k]))
    }
    /// its angles, as `turned` takes them
    pub fn angles(&self) -> [f64; 3] {
        let r = self.rigid().0;
        // the third column is where depth points to: [-sin y cos x, sin x, cos y cos x]
        let x = r[1][2].clamp(-1.0, 1.0).asin();
        let (y, z) = if x.cos() > 1e-6 {
            ((-r[0][2]).atan2(r[2][2]), r[1][0].atan2(r[1][1]))
        } else {
            // straight up or down both turn around the same axis
            (0.0, (-r[0][1]).atan2(r[0][0]))
        };
        [x, y, z].map(f64::to_degrees)
    }
}

/// How a camera sees the world.
#[derive(Clone, Copy, Debug)]
pub struct Eye {
    /// From the world to canvas pixels, with the distance in the last row. It is 1 where things are as large as without 3D.
    pub m: [[f64; 4]; 3],
    pub at: V3,
    /// the distance of what is sharp, and how fast it gets blurred away from there, in pixels
    pub focus: f64,
    pub blur: f64,
}

/// a lens of so many mm shows things as large as they are without 3D, from its usual distance
pub const LENS: f64 = 50.0;
/// the longer side of the picture on the film, as everybody counts it
const FILM: f64 = 36.0;

impl Eye {
    /// A camera that looks at the middle of `rig` from `far` in front of it.
    fn new(rig: Aff, lens: f64, far: f64, (w, h): (f32, f32)) -> Eye {
        let (w, h) = (w as f64, h as f64);
        let f = w.max(h) * lens / FILM;
        let d = w.max(h) * LENS / FILM * far;
        // it stands still and the world is moved
        let world = rig.undo().0;
        let [cx, cy] = [w / 2.0, h / 2.0];
        let deep: [f64; 4] = std::array::from_fn(|i| world[2][i] / f + if i == 3 { d / f } else { 0.0 });
        let row = |r: usize, c: f64| std::array::from_fn(|i| world[r][i] + c * deep[i]);
        Eye { m: [row(0, cx), row(1, cy), deep], at: rig.at([0.0, 0.0, -d]), focus: 1.0, blur: 0.0 }
    }
    /// looks at the middle of `rig` with a usual lens, for small drawings
    pub fn around(rig: Aff, canvas: (f32, f32)) -> Eye {
        Eye::new(rig, LENS, 1.0, canvas)
    }
    /// straight on, as everything is without 3D
    pub fn plain(canvas: (f32, f32)) -> Eye {
        Eye::new(Aff::moved([canvas.0 as f64 / 2.0, canvas.1 as f64 / 2.0, 0.0]), LENS, 1.0, canvas)
    }
    /// canvas pixel of a point, and how far away it is. Behind the camera that is below 0.
    pub fn see(&self, p: V3) -> ([f64; 2], f64) {
        let [x, y, w] = self.m.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3]);
        ([x / w, y / w], w)
    }
    /// the same for everything that lies on the plane of `world`, from uv
    pub fn flat(&self, world: &Aff) -> [[f64; 3]; 3] {
        self.m.map(|r| [0, 1, 3].map(|c| dot([r[0], r[1], r[2]], world.axis(c)) + if c == 3 { r[3] } else { 0.0 }))
    }
    /// For drawing: as `flat`, but 1 is the distance of the middle, so lengths in pixels are what they look like.
    /// None when all of it is behind the camera. Also how much closer than without 3D it is.
    pub(super) fn place(&self, world: &Aff) -> Option<(Mat, f64)> {
        let m = self.flat(world);
        let far = |u: f64, v: f64| m[2][0] * u + m[2][1] * v + m[2][2];
        let mid = far(0.5, 0.5);
        let most = [far(0.0, 0.0), far(1.0, 0.0), far(0.0, 1.0), far(1.0, 1.0)].into_iter().fold(mid, f64::max);
        let k = if mid > 1e-3 { mid } else { most };
        (k > 1e-3).then(|| (m.map(|r| r.map(|x| (x / k) as f32)), 1.0 / k))
    }
    /// Less than 1 for something that is about to go through the camera, which would fill the picture with a few of its pixels.
    pub(super) fn in_front(&self, world: &Aff) -> f32 {
        let m = self.flat(world);
        let far = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]].map(|[u, v]| m[2][0] * u + m[2][1] * v + m[2][2]);
        ((far.into_iter().fold(f64::MIN, f64::max) - 0.03) / 0.1).clamp(0.0, 1.0) as f32
    }
    /// The direction that is seen at a canvas pixel. `at` plus this times a distance as in `see` is the point there.
    pub fn ray(&self) -> [V3; 3] {
        let m = Aff(self.m.map(|r| [r[0], r[1], r[2], 0.0])).undo().0;
        m.map(|r| [r[0], r[1], r[2]])
    }
    pub fn look(&self, [x, y]: [f64; 2]) -> V3 {
        self.ray().map(|r| dot(r, [x, y, 1.0]))
    }
    /// where the line of sight at a pixel meets a plane through `on`, None when it goes along it or away from it
    pub fn meet(&self, px: [f64; 2], on: V3, normal: V3) -> Option<V3> {
        let way = self.look(px);
        let down = dot(normal, way);
        let t = dot(normal, less(on, self.at)) / down;
        (down.abs() > 1e-6 * long(way) && t > 0.0).then(|| std::array::from_fn(|i| self.at[i] + way[i] * t))
    }
}

/// Where a clip stands by its own numbers, from pixels around its anchor as they are at 100 % and without its scale.
pub fn own(c: &Clip, t: f64, natural: (f32, f32), canvas: (f32, f32)) -> Aff {
    let g = |p| c.get(p, t) as f64;
    let x = canvas.0 as f64 * (0.5 + g(Param::X)) + g(Param::AnchorX) * 0.5 * natural.0 as f64;
    let y = canvas.1 as f64 * (0.5 + g(Param::Y)) + g(Param::AnchorY) * 0.5 * natural.1 as f64;
    let turn = Aff::turned(g(Param::TurnX), g(Param::TurnY), g(Param::Rotation));
    Aff::moved([x, y, g(Param::Z) * canvas.1 as f64]).of(turn)
}

/// what `bend` in layout.rs does with a pose, but really in space
pub(super) fn posed(p: &Pose, at: [f64; 2]) -> Aff {
    let [x, y] = at;
    let scale = Aff::scaled([p.scale[0] as f64, p.scale[1] as f64, ((p.scale[0] + p.scale[1]) / 2.0) as f64]);
    // those lean the other way: their lower side goes back first
    let tilt = Aff::turned(-p.tilt[1] as f64, 0.0, 0.0).of(Aff::turned(0.0, p.tilt[0] as f64, 0.0));
    let turn = Aff::turned(0.0, 0.0, p.turn as f64);
    Aff::moved([x, y, 0.0]).of(turn).of(tilt).of(scale).of(Aff::moved([-x, -y, 0.0]))
}

/// The camera at a moment of the project, also between two frames, for a canvas of this size.
pub fn eye(p: &Project, frame: f64, canvas: (f32, f32), leads: &Leads) -> Eye {
    let Some(c) = p.camera_at(leads.moment(frame)) else { return Eye::plain(canvas) };
    let t = frame - c.start as f64;
    let now = &*leads.live(p, c, t);
    let tail = p.find(c.id).map_or(0, |(t, i)| p.tracks[t].tail(i));
    let g = |key| now.stage_at(key, 0, t) as f64;
    let (w, h) = (canvas.0 as f64, canvas.1 as f64);
    let k = h / p.h as f64;
    let mut rig = own(now, t, (0.0, 0.0), canvas);
    if let Some(m) = carry_in_space(p, c, (1.0, 1.0), frame, leads) {
        rig = m.on(k).of(rig).rigid();
    }
    let mut lens = g("lens").max(1.0);
    for q in now.poses(t, tail, p.fps).iter().filter(|q| **q != Pose::REST) {
        let turn = Aff::turned(-q.tilt[1] as f64, q.tilt[0] as f64, q.turn as f64);
        rig = rig.of(Aff::moved([q.shift[0] as f64 * w, q.shift[1] as f64 * h, 0.0])).of(turn);
        lens *= ((q.scale[0] * q.scale[1]).abs() as f64).sqrt().clamp(0.05, 20.0);
    }
    let mut eye = Eye::new(rig, lens, g("distance").max(0.001), canvas);
    let sharp = c.space.map_or(0, |s| s.focus);
    let on = p.lead(sharp, frame).filter(|_| sharp != 0).and_then(|l| stands_in_space(p, l, frame, leads));
    let at = on.map_or(rig.axis(3), |m| m.on(k).axis(3));
    let f = w.max(h) * lens / FILM;
    eye.focus = (eye.see(at).1 + g("focus") * h / f).max(0.02);
    // the same opening makes more of it with a longer lens
    eye.blur = g("blur") * h * 0.06 * lens / LENS;
    eye
}

/// How much closer to the camera than without 3D a clip gets, for how sharp its picture has to be. Looks at every key and
/// some moments between them.
pub(super) fn closest(p: &Project, c: &Clip) -> f32 {
    if c.space.is_none() {
        return 1.0;
    }
    let canvas = (p.w as f32, p.h as f32);
    let cameras = || p.tracks.iter().flat_map(|t| &t.clips).filter(|x| x.camera().is_some() && x.start < c.end() && c.start < x.end());
    let keys = |x: &Clip| x.anims().flat_map(|a| &a.keys).map(|k| k.t + x.start).take(200).collect::<Vec<_>>();
    let even = (0..=16).map(|i| c.start + (c.len - 1) * i / 16);
    let at: Vec<i64> = even.chain(keys(c)).chain(cameras().flat_map(keys)).filter(|t| (c.start..c.end()).contains(t)).collect();
    let leads = Leads::deaf();
    let near = at.into_iter().map(|t| {
        let e = eye(p, t as f64, canvas, &leads);
        let w = e.see(own(c, (t - c.start) as f64, (0.0, 0.0), canvas).axis(3)).1;
        // what goes past the camera is not looked at there
        if w > 0.12 { 1.0 / w } else { 1.0 }
    });
    // somebody else may move it closer still
    let more = if c.follow.is_some() || c.drives.len() + cameras().map(|c| c.drives.len()).sum::<usize>() > 0 { 2.0 } else { 1.0 };
    (near.fold(0.05, f64::max) * more) as f32
}

/// A flat piece of something in space, for the order in which to draw.
#[derive(Clone, Debug)]
pub(super) struct Piece {
    /// which layer it is a part of
    pub of: usize,
    /// its corners in the world
    pub points: Vec<V3>,
    pub cuts: Vec<Cut>,
}

/// A layer ends at a line where another one goes through it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Cut {
    /// x, y and 1 of a canvas pixel times this is how far inside it is
    pub line: V3,
    /// for something thick: a place in the world times this, and the last one added, is how far inside it is
    pub plane: [f64; 4],
    /// The other half is drawn later. Where both have the same pixel of the edge this one fills what that leaves.
    pub under: bool,
}

/// more pieces than any picture needs, a file could hold thousands of layers that all cross
const MOST: usize = 600;

/// The planes of layers with their corners, `near` is how close together two of them lie in one plane. Returned are the pieces
/// from the back to the front, cut where they go through each other. Those in one plane keep their order. One with eight corners is
/// a box: it is cut by others, but cuts none itself.
pub(super) fn order(layers: &[Vec<V3>], eye: &Eye, near: f64) -> Vec<Piece> {
    let planes: Vec<(V3, V3)> = layers.iter().map(|q| (q[0], unit(cross(less(q[1], q[0]), less(q[3], q[0]))))).collect();
    let all = layers.iter().enumerate().map(|(of, q)| Piece { of, points: q.clone(), cuts: vec![] }).collect();
    let mut out = vec![];
    // what to do next is at the end: things to sort, or ones that are done
    let mut todo: Vec<(Vec<Piece>, bool)> = vec![(all, false)];
    let mut count = layers.len();
    while let Some((all, done)) = todo.pop() {
        if done || all.len() < 2 {
            out.extend(all);
            continue;
        }
        let side = |by: usize, p: V3| {
            let (on, n) = planes[by];
            let to = dot(n, less(eye.at, on));
            dot(n, less(p, on)) * if to < 0.0 { -1.0 } else { 1.0 }
        };
        let sides = |by: usize, piece: &Piece| {
            let d = piece.points.iter().map(|p| side(by, *p));
            d.fold((f64::MAX, f64::MIN), |a, d| (a.0.min(d), a.1.max(d)))
        };
        let thick = |q: &Piece| layers[q.of].len() == 8;
        if all.iter().all(thick) {
            // two that touch each other have no right order, the closer one is as good as any
            let far = |q: &Piece| eye.see([0, 1, 2].map(|i| layers[q.of].iter().map(|p| p[i]).sum::<f64>() / 8.0)).1;
            let mut all = all;
            all.sort_by(|a, b| far(b).total_cmp(&far(a)));
            out.extend(all);
            continue;
        }
        // the one that cuts the fewest others
        let cost = |by: &usize| all.iter().filter(|q| Some(sides(all[*by].of, q)).is_some_and(|s| s.0 < -near && s.1 > near)).count();
        let by = all[(0..all.len()).filter(|i| !thick(&all[*i])).take(24).min_by_key(cost).unwrap()].of;
        let (mut back, mut same, mut front) = (vec![], vec![], vec![]);
        for q in all {
            let (low, high) = sides(by, &q);
            match () {
                _ if q.of == by || low >= -near && high <= near => same.push(q),
                _ if low >= -near => front.push(q),
                _ if high <= near => back.push(q),
                _ if count >= MOST => {
                    if low + high > 0.0 {
                        front.push(q)
                    } else {
                        back.push(q)
                    }
                }
                _ => {
                    count += 1;
                    if thick(&q) {
                        let (on, n) = planes[by];
                        let k = if dot(n, less(eye.at, on)) < 0.0 { -1.0 } else { 1.0 };
                        for (keep, under, to) in [(-k, true, &mut back), (k, false, &mut front)] {
                            let mut q = q.clone();
                            let plane = [n[0] * keep, n[1] * keep, n[2] * keep, -dot(n, on) * keep];
                            q.cuts.push(Cut { line: [0.0; 3], plane, under });
                            to.push(q);
                        }
                        continue;
                    }
                    let line = crossing(planes[q.of], |p| side(by, p), eye);
                    for (keep, under, to) in [(-1.0, true, &mut back), (1.0, false, &mut front)] {
                        let points = clipped(&q.points, |p| side(by, p) * keep);
                        let mut cuts = q.cuts.clone();
                        cuts.extend(line.map(|l| Cut { line: times(l, keep), plane: [0.0; 4], under }));
                        to.push(Piece { of: q.of, points, cuts });
                    }
                }
            }
        }
        todo.extend([(front, false), (same, true), (back, false)]);
    }
    out
}

/// The part of a convex shape where `side` is above 0.
fn clipped(points: &[V3], side: impl Fn(V3) -> f64) -> Vec<V3> {
    let mut out = vec![];
    for (i, &a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let (x, y) = (side(a), side(b));
        if x >= 0.0 {
            out.push(a);
        }
        if (x < 0.0) != (y < 0.0) {
            out.push([0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * x / (x - y)));
        }
    }
    out
}

/// The line on the canvas where the plane `(on, n)` changes its side, in pixels and above 0 on that of the camera.
/// `side` is even everywhere, so three places on the plane are enough to know it all.
fn crossing((on, n): (V3, V3), side: impl Fn(V3) -> f64, eye: &Eye) -> Option<V3> {
    let u = unit(cross(n, if n[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }));
    let v = cross(n, u);
    let k = 100.0;
    let (zero, a, b) = (side(on), side([0, 1, 2].map(|i| on[i] + u[i] * k)), side([0, 1, 2].map(|i| on[i] + v[i] * k)));
    // from the canvas back onto the plane
    let m = eye.flat(&Aff([0, 1, 2].map(|i| [u[i] * k, v[i] * k, 0.0, on[i]])));
    let back = Aff(m.map(|r| [r[0], r[1], r[2], 0.0])).undo().0;
    let line = [0, 1, 2].map(|i| (a - zero) * back[0][i] + (b - zero) * back[1][i] + zero * back[2][i]);
    let l = line[0].hypot(line[1]);
    (l > 1e-12 && l.is_finite()).then(|| times(line, 1.0 / l))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD: (f32, f32) = (1920.0, 1080.0);
    fn near(a: &[f64], b: &[f64], by: f64) {
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < by), "{a:?} instead of {b:?}");
    }

    #[test]
    fn turns_go_the_way_they_say_and_back() {
        let t = |x, y, z, p| Aff::turned(x, y, z).at(p);
        near(&t(0.0, 90.0, 0.0, [1.0, 0.0, 0.0]), &[0.0, 0.0, 1.0], 1e-12); // the right side goes away
        near(&t(90.0, 0.0, 0.0, [0.0, -1.0, 0.0]), &[0.0, 0.0, 1.0], 1e-12); // the top goes away
        near(&t(0.0, 0.0, 90.0, [1.0, 0.0, 0.0]), &[0.0, 1.0, 0.0], 1e-12); // clockwise
        // what stands upright turns on the spot, whatever way it leans on its own plane
        near(&t(0.0, 70.0, 90.0, [1.0, 0.0, 0.0]), &[0.0, 1.0, 0.0], 1e-12);
        for [x, y, z] in [[20.0, 130.0, -70.0], [-80.0, 0.0, 10.0], [0.0, -179.0, 3.0]] {
            let a = Aff::moved([3.0, 4.0, 5.0]).of(Aff::turned(x, y, z)).of(Aff::scaled([2.5; 3]));
            near(&a.angles(), &[x, y, z], 1e-9);
            near(&[a.size()], &[2.5], 1e-9);
            near(&a.undo().at(a.at([7.0, -8.0, 9.0])), &[7.0, -8.0, 9.0], 1e-9);
        }
        // lying flat it still is the same turn, only told another way
        let a = Aff::turned(90.0, 25.0, 10.0);
        let [x, y, z] = a.angles();
        near(&Aff::turned(x, y, z).0.concat(), &a.0.concat(), 1e-6);
    }

    #[test]
    fn a_lens_shows_what_a_real_one_does() {
        let e = Eye::plain(HD);
        // at depth 0 nothing changes, to the last bit
        assert_eq!(e.see([123.0, 77.0, 0.0]), ([123.0, 77.0], 1.0));
        // 50 mm on a film 36 mm wide: a wall as wide as the picture is 50/36 of that away, and at twice the way half as large
        let d = 1920.0 * 50.0 / 36.0;
        near(&e.at, &[960.0, 540.0, -d], 1e-9);
        near(&e.see([1920.0, 540.0, d]).0, &[1440.0, 540.0], 1e-9);
        // a wide lens of 18 mm sees 90 degrees
        let wide = Eye::new(Aff::moved([960.0, 540.0, 0.0]), 18.0, 1.0, HD);
        near(&wide.see([960.0 + d, 540.0, 0.0]).0, &[1920.0, 540.0], 1e-9);
        // a tall picture has its film upright
        assert_eq!(Eye::plain((1080.0, 1920.0)).at[2], -d);
        // from the right and above, still looking at the middle
        let e = Eye::new(Aff::moved([960.0, 540.0, 0.0]).of(Aff::turned(30.0, 40.0, 0.0)), 50.0, 1.0, HD);
        assert!(e.at[0] > 960.0 && e.at[1] < 540.0 && e.at[2] < 0.0, "{:?}", e.at);
        near(&e.see([960.0, 540.0, 0.0]).0, &[960.0, 540.0], 1e-6);
        // the way back from the canvas
        let p = [700.0, 900.0, 0.0];
        near(&e.meet(e.see(p).0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap(), &p, 1e-6);
    }

    /// a sheet of 2 x `size`, turned around the upright axis
    fn sheet(at: V3, turn: f64, size: f64) -> Vec<V3> {
        let m = Aff::moved(at).of(Aff::turned(0.0, turn, 0.0));
        [[-size, -size], [size, -size], [size, size], [-size, size]].map(|[x, y]| m.at([x, y, 0.0])).into()
    }

    #[test]
    fn the_far_one_is_drawn_first() {
        let e = Eye::plain(HD);
        let of = |all: &[Vec<V3>]| order(all, &e, 0.2).iter().map(|p| p.of).collect::<Vec<_>>();
        let c = |z: f64| sheet([960.0, 540.0, z], 0.0, 200.0);
        assert_eq!(of(&[c(-100.0), c(300.0), c(0.0)]), [1, 2, 0]);
        // on one plane the tracks count, as in 2D
        assert_eq!(of(&[c(5.0), c(5.1), c(5.0)]), [0, 1, 2]);
        // seen from behind it is the other way around
        let back = Eye::new(Aff::moved([960.0, 540.0, 0.0]).of(Aff::turned(0.0, 180.0, 0.0)), 50.0, 1.0, HD);
        assert_eq!(order(&[c(-100.0), c(300.0), c(0.0)], &back, 0.2).iter().map(|p| p.of).collect::<Vec<_>>(), [0, 2, 1]);
        // thousands that all cross are not cut into millions
        let many: Vec<_> = (0..200).map(|i| sheet([960.0, 540.0, 0.0], i as f64 * 0.9 - 89.0, 300.0)).collect();
        assert!(order(&many, &e, 0.2).len() <= MOST + 1);
    }

    #[test]
    fn two_that_cross_are_cut_along_the_line_where_they_meet() {
        let e = Eye::plain(HD);
        let all = [sheet([1060.0, 540.0, 0.0], 0.0, 300.0), sheet([1060.0, 540.0, 0.0], 50.0, 300.0)];
        let out = order(&all, &e, 0.2);
        // one of them is whole, the other one is behind it and in front of it
        assert_eq!(out.len(), 3);
        assert!(out[0].of == out[2].of && out[1].of != out[0].of && out[1].cuts.is_empty());
        let (back, front) = (out[0].cuts[0], out[2].cuts[0]);
        assert!(back.under && !front.under);
        near(&back.line, &times(front.line, -1.0), 1e-9);
        // they meet at x 1060, upright, at depth 0. The left of the turned one is closer.
        near(&[front.line[1], -front.line[2] / front.line[0]], &[0.0, 1060.0], 1e-6);
        let on = |c: &Cut, x: f64| dot(c.line, [x, 300.0, 1.0]);
        if out[0].of == 1 {
            near(&[on(&front, 1050.0), on(&back, 1050.0)], &[10.0, -10.0], 1e-6);
        }
        // nothing got lost
        let area =
            |p: &[V3]| long([0, 1, 2].map(|i| (1..p.len() - 1).map(|k| cross(less(p[k], p[0]), less(p[k + 1], p[0]))[i]).sum())) / 2.0;
        near(&[area(&out[0].points) + area(&out[2].points)], &[600.0 * 600.0], 1e-3);
    }
}
