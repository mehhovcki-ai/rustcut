//! Where a clip goes that follows another one, see model/follow.rs. Everything here is in pixels of the project.
use super::layout::{Mat, moved, mul, place, place_in, turned};
use super::space::{self, Aff, Eye, eye};
use crate::audio::Bank;
use crate::model::*;
use crate::render::{Renderer, Uniform};
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::BTreeSet;

/// What one has to know about the rest of the project to say where a clip is: the sizes at 100 % of all clips it follows,
/// over others too, and a way to hear.
pub struct Leads {
    sizes: Vec<(Id, (f32, f32))>,
    /// clips whose shaking is taken away, and how at this frame: a thing in the picture is moved by that too
    calm: Vec<(Id, [f32; 4])>,
    bank: Bank,
    /// for sounds that are not decoded yet, in exports
    wait: bool,
    deaf: Cell<bool>,
    /// the frame that is drawn, moments around it are filmed by its camera also when the next frame has another one
    now: i64,
    /// Where the camera is being worked out right now. It may follow a clip that is only where it is because of the camera.
    filming: Cell<bool>,
}

impl Leads {
    /// for places without sizes and sounds
    pub(super) fn deaf() -> Leads {
        Leads { sizes: vec![], calm: vec![], bank: Bank::default(), wait: false, deaf: Cell::new(false), now: 0, filming: Cell::new(true) }
    }
    /// the frame of the project a moment belongs to
    pub(super) fn moment(&self, frame: f64) -> i64 {
        if (frame - self.now as f64).abs() < 1.0 { self.now } else { frame.floor() as i64 }
    }
    /// Where a point of the picture of a clip is once its shaking is taken away, both with 0 in the middle and 0.5 at the edge. The
    /// way back of what steady.wgsl does.
    pub fn steadied(&self, clip: Id, [x, y]: [f32; 2], (w, h): (f32, f32)) -> [f32; 2] {
        let Some((_, [dx, dy, turn, grow])) = self.calm.iter().find(|c| c.0 == clip) else { return [x, y] };
        let ((s, c), k, [x, y]) = (turn.sin_cos(), (-grow).exp(), [x * w, y * h]);
        [(k * (x * c - y * s) + dx * h) / w, (k * (x * s + y * c) + dy * h) / h]
    }
    /// and from there to the picture as it is
    pub fn shaken(&self, clip: Id, [x, y]: [f32; 2], (w, h): (f32, f32)) -> [f32; 2] {
        let Some((_, [dx, dy, turn, grow])) = self.calm.iter().find(|c| c.0 == clip) else { return [x, y] };
        let ((s, c), k, [x, y]) = (turn.sin_cos(), grow.exp(), [x * w - dx * h, y * h - dy * h]);
        [k * (x * c + y * s) / w, k * (y * c - x * s) / h]
    }
    pub fn waiting(self, wait: bool) -> Leads {
        Leads { wait, ..self }
    }
    /// every sound was there, or the picture is not final
    pub fn heard(&self) -> bool {
        !self.deaf.get()
    }
    /// `Project::live` with these ears
    pub fn live<'a>(&self, p: &Project, c: &'a Clip, t: f64) -> Cow<'a, Clip> {
        p.live(c, t, &|what, t| {
            // from the middle of the frame, like the pictures that move with the sound
            let v = self.bank.ask(p, what, t + 0.5, self.wait).ok();
            self.deaf.set(self.deaf.get() || v.is_none());
            v
        })
    }
}

impl Renderer {
    pub fn leads(&mut self, p: &Project, c: &Clip) -> Leads {
        self.leads_with(p, c, None)
    }
    /// the same and the sizes of another family
    pub fn leads_with(&mut self, p: &Project, c: &Clip, more: Option<Id>) -> Leads {
        let (now, filming) = (self.frame(), Cell::new(false));
        let mut out = Leads { sizes: vec![], calm: vec![], bank: self.sound.clone(), wait: false, deaf: Cell::new(false), now, filming };
        let cameras = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.camera().is_some());
        let stage = cameras.flat_map(|c| c.follow.map(|f| f.to).into_iter().chain(c.space.map(|s| s.focus)));
        let (mut seen, mut todo) = (BTreeSet::new(), c.follow.map(|f| f.to).into_iter().chain(stage).chain(more).collect::<Vec<_>>());
        while let Some(of) = todo.pop() {
            if seen.insert(of) && seen.len() <= DEEPEST {
                for l in p.family(of) {
                    out.sizes.push((l.id, self.natural(p, l)));
                    out.calm.extend(self.calmed(p, l).map(|by| (l.id, by)));
                    todo.extend(l.follow.map(|f| f.to));
                }
            }
        }
        out
    }
}

impl Renderer {
    /// what shake reduction does to a clip in which something was followed
    fn calmed(&mut self, p: &Project, c: &Clip) -> Option<[f32; 4]> {
        if !c.effects.iter().any(|e| e.kind == "steady" && !e.off) || p.media_of(c)?.traces.is_empty() {
            return None;
        }
        let (track, i) = p.find(c.id)?;
        let t = (self.frame() - c.start).clamp(0, c.len - 1) as f64;
        let mut effects = c.effects_at(t);
        effects.retain(|e| e.kind.key == "steady");
        self.steady.tell(p, &p.tracks[track], i, t, &mut effects, false);
        effects.first().map(|e| e.turn)
    }
}

fn scaled(k: f32) -> Mat {
    [[k, 0.0, 0.0], [0.0, k, 0.0], [0.0, 0.0, 1.0]]
}

fn point(m: &Mat, [x, y]: [f32; 2]) -> [f32; 2] {
    let [a, b, d] = [0, 1, 2].map(|i| m[i][0] * x + m[i][1] * y + m[i][2]);
    [a / d, b / d]
}

/// where the point `at` goes, how much larger things are there, and how far they are turned
fn around(m: &Mat, at: [f32; 2]) -> ([f32; 2], f32, f32) {
    let to = point(m, at);
    let d = m[2][0] * at[0] + m[2][1] * at[1] + m[2][2];
    let way = |i: usize| [0, 1].map(|r| (m[r][i] - to[r] * m[2][i]) / d);
    let (x, y) = (way(0), way(1));
    (to, (x[0] * y[1] - x[1] * y[0]).abs().sqrt(), x[1].atan2(x[0]).to_degrees())
}

/// what following does to a clip, nothing for one that does not
#[derive(Clone, Copy)]
pub struct Carry(Mat);

impl Carry {
    pub fn apply(&self, at: [f32; 2]) -> [f32; 2] {
        point(&self.0, at)
    }
    /// from the canvas to where it would be without following
    pub fn back(&self, at: [f32; 2]) -> [f32; 2] {
        let m = &self.0;
        let c = |a: usize, b: usize, i: usize, j: usize| m[a][i] * m[b][j] - m[a][j] * m[b][i];
        // the rows of the inverse, its size does not matter for a point
        let inv = [
            [c(1, 2, 1, 2), -c(0, 2, 1, 2), c(0, 1, 1, 2)],
            [-c(1, 2, 0, 2), c(0, 2, 0, 2), -c(0, 1, 0, 2)],
            [c(1, 2, 0, 1), -c(0, 2, 0, 1), c(0, 1, 0, 1)],
        ];
        point(&inv, at)
    }
    /// How much larger things get, in few steps as every size needs textures of its own.
    pub fn size(&self) -> f32 {
        let k = around(&self.0, [0.0; 2]).1.clamp(0.01, 100.0);
        if (k - 1.0).abs() < 1e-3 { 1.0 } else { 2f32.powf((k.log2() * 4.0).ceil() / 4.0) }
    }
    /// The same for a canvas of another size.
    pub fn put(&self, u: &mut Uniform, k: f32) {
        u.carry(mul(scaled(k), mul(self.0, scaled(1.0 / k))));
    }
}

/// what following does to `c` at a frame of the project, also between two
pub fn carry(p: &Project, c: &Clip, natural: (f32, f32), frame: f64, leads: &Leads) -> Option<Carry> {
    carried(p, c, natural, frame, leads, 0).map(Carry)
}

fn carried(p: &Project, c: &Clip, natural: (f32, f32), frame: f64, leads: &Leads, deep: usize) -> Option<Mat> {
    let f = c.follow.filter(|_| deep < DEEPEST)?;
    let l = p.lead(f.to, frame)?;
    let canvas = [p.w as f32, p.h as f32];
    if let Some(id) = f.trace.filter(|_| f.fill) {
        // where it would be at 100 % in the middle covers the thing
        let live = leads.live(p, c, frame - c.start as f64);
        let [cl, ct, cr, cb] = [Param::CropL, Param::CropT, Param::CropR, Param::CropB].map(|v| live.get(v, frame - c.start as f64));
        let size = [natural.0 * (1.0 - cl - cr).max(0.01), natural.1 * (1.0 - ct - cb).max(0.01)];
        let mid = [canvas[0] / 2.0 + natural.0 * (cl - cr) / 2.0, canvas[1] / 2.0 + natural.1 * (ct - cb) / 2.0];
        let own = [[canvas[1] / size[0], 0.0, -mid[0] * canvas[1] / size[0]], [0.0, canvas[1] / size[1], -mid[1] * canvas[1] / size[1]]];
        let now = stands(p, l, Some((id, true)), frame, leads, deep + 1)?;
        return Some(mul(now, [own[0], own[1], [0.0, 0.0, 1.0]]));
    }
    let whole = f.quad.filter(|_| f.place && f.size && f.turn && l.space.is_none());
    let now = stands(p, l, f.trace.map(|id| (id, whole.is_some())), frame, leads, deep + 1)?;
    if let Some(q) = whole {
        return Some(mul(now, surface(&q.map(|c| [c[0] * canvas[0], c[1] * canvas[1]]), canvas[1])?.inverse()));
    }
    let ([x, y], size, turn) = ([f.rest[0] * canvas[0], f.rest[1] * canvas[1]], f.rest[2].max(1e-4), f.rest[3]);
    // Who follows is not stretched along, or its letters would be. But the spot of the leader it was put on is somewhere else now.
    let wide = stretch_of(p, l, frame, leads);
    let aside = if f.trace.is_some() || !f.place || l.space.is_some() || wide == f.wide {
        [0.0; 2]
    } else {
        let own = anchor(p, &leads.live(p, c, frame - c.start as f64), natural, frame);
        let on = point(&mul(scaled(1.0 / size), mul(turned(-turn), moved(-x, -y))), own);
        let (was, is) = (point(&now, on), point(&now, [0, 1].map(|i| on[i] * wide[i] / f.wide[i].max(1e-4))));
        [is[0] - was[0], is[1] - was[1]]
    };
    // a flat one does not lean when what it follows leans in space
    if f.place && f.size && f.turn && l.space.is_none() {
        // all of it, perspective too
        return Some(mul(moved(aside[0], aside[1]), mul(now, mul(scaled(1.0 / size), mul(turned(-turn), moved(-x, -y))))));
    }
    let (to, k, a) = around(&now, [0.0; 2]);
    let bend = mul(turned(if f.turn { a - turn } else { 0.0 }), scaled(if f.size { k / size } else { 1.0 }));
    if f.trace.is_some() && f.place && !f.size {
        // A name over a head stays over it when the head comes closer, only the letters do not grow
        let own = anchor(p, &leads.live(p, c, frame - c.start as f64), natural, frame);
        let away = mul(turned(if f.turn { a - turn } else { 0.0 }), scaled(k / size));
        let there = point(&mul(moved(to[0], to[1]), mul(away, moved(-x, -y))), own);
        return Some(mul(moved(there[0], there[1]), mul(bend, moved(-own[0], -own[1]))));
    }
    // without its place it stays and turns around its own anchor
    let (from, to) = if f.place { ([x, y], to) } else { [anchor(p, &leads.live(p, c, frame - c.start as f64), natural, frame); 2].into() };
    Some(mul(moved(to[0] + aside[0], to[1] + aside[1]), mul(bend, moved(-from[0], -from[1]))))
}

/// how much a clip is stretched for those who follow it, before and after its time as at its ends
fn stretch_of(p: &Project, l: &Clip, frame: f64, leads: &Leads) -> [f32; 2] {
    let (from, to) = p.find(l.id).map_or((l.start, l.end()), |(t, i)| (p.tracks[t].seen(i).0, p.tracks[t].seen(i).1));
    let t = frame.clamp(from as f64, to as f64) - l.start as f64;
    leads.live(p, l, t).ratio(t)
}

/// where the anchor of a clip is without following
fn anchor(p: &Project, c: &Clip, natural: (f32, f32), frame: f64) -> [f32; 2] {
    let g = |v| c.get(v, frame - c.start as f64);
    let x = p.w as f32 * (0.5 + g(Param::X)) + natural.0 * g(Param::AnchorX) / 2.0;
    [x, p.h as f32 * (0.5 + g(Param::Y)) + natural.1 * g(Param::AnchorY) / 2.0]
}

/// From pixels around the anchor of `l`, at 100 %, to the canvas. It is where the clip itself is, whatever a transition
/// does to the picture. While nobody sees it, before and after its time, it stands still.
///
/// With `thing` it is not the clip but something in its picture, as large at 100 % as the canvas is high, and with `true` as a
/// surface with four corners.
fn stands(p: &Project, l: &Clip, thing: Option<(Id, bool)>, frame: f64, leads: &Leads, deep: usize) -> Option<Mat> {
    let natural = leads.sizes.iter().find(|x| x.0 == l.id)?.1;
    let t = frame - l.start as f64;
    // under a transition it is seen before its start and after its end
    let (from, to, tail) =
        p.find(l.id).map_or((l.start, l.end(), 0), |(t, i)| (p.tracks[t].seen(i).0, p.tracks[t].seen(i).1, p.tracks[t].tail(i)));
    let there = (from as f64..to as f64).contains(&frame);
    let t = t.clamp((from - l.start) as f64, (to - l.start) as f64);
    let now = leads.live(p, l, t);
    let poses = if there { now.poses(t, tail, p.fps) } else { vec![] };
    let canvas = (p.w as f32, p.h as f32);
    let within = match thing {
        Some(thing) => in_picture(p, l, thing, t, natural, leads)?,
        None => around_anchor(&now, t, natural),
    };
    if l.space.is_some() {
        // as it is seen, so a label on the canvas can go with something in space
        let to = (eye(p, frame, canvas, leads), carried_in_space(p, l, natural, l.start as f64 + t, leads, deep));
        let u = place_in(&now, t, &poses, natural, canvas, Some(&to)).0;
        return Some(mul(u.mat(), within));
    }
    let u = place(&now, t, &poses, natural, canvas);
    let own = mul(u.mat(), within);
    Some(match carried(p, l, natural, l.start as f64 + t, leads, deep) {
        Some(m) => mul(m, own),
        None => own,
    })
}

/// The surface with these corners in pixels: from a square around 0 with sides of `side`.
fn surface(q: &Quad, side: f32) -> Option<Flat> {
    let m = plane::onto(&q.map(|c| c.map(f64::from)))?;
    Some(Flat(mul(m.map(|r| r.map(|v| v as f32)), scaled(1.0 / side))))
}
struct Flat(Mat);
impl Flat {
    fn inverse(&self) -> Mat {
        plane::undo(&self.0.map(|r| r.map(f64::from))).map_or(scaled(1.0), |m| m.map(|r| r.map(|v| v as f32)))
    }
}

/// from pixels around a thing in the picture of `l` to uv, see `stands`
fn in_picture(p: &Project, l: &Clip, (id, whole): (Id, bool), t: f64, natural: (f32, f32), leads: &Leads) -> Option<Mat> {
    let q = p.traced(l, id, t)?.map(|c| leads.steadied(l.id, c, natural)).map(|[x, y]| [x * natural.0, y * natural.1]);
    // in pixels as it is seen, so what follows is not stretched along
    let [wide, high] = leads.live(p, l, t).ratio(t);
    let (q, natural) = (q.map(|[x, y]| [x * wide, y * high]), (natural.0 * wide, natural.1 * high));
    let side = p.h as f32;
    let m = if whole {
        surface(&q, side)?.0
    } else {
        let ([x, y], size, turn) = about_quad(&q);
        mul(moved(x, y), mul(turned(turn), scaled((size / side).max(1e-4))))
    };
    Some(mul([[1.0 / natural.0, 0.0, 0.5], [0.0, 1.0 / natural.1, 0.5], [0.0, 0.0, 1.0]], m))
}

/// from pixels around its anchor, at 100 % and not stretched, to uv
fn around_anchor(c: &Clip, t: f64, natural: (f32, f32)) -> Mat {
    let [ax, ay] = [Param::AnchorX, Param::AnchorY].map(|v| 0.5 + c.get(v, t) / 2.0);
    let [wide, high] = c.ratio(t);
    [[1.0 / (natural.0 * wide), 0.0, ax], [0.0, 1.0 / (natural.1 * high), ay], [0.0, 0.0, 1.0]]
}

/// what following does to a clip in space at a frame of the project, in its pixels
pub fn carry_in_space(p: &Project, c: &Clip, natural: (f32, f32), frame: f64, leads: &Leads) -> Option<Aff> {
    if c.camera().is_none() {
        return carried_in_space(p, c, natural, frame, leads, 0);
    }
    if leads.filming.replace(true) {
        return None;
    }
    let out = carried_in_space(p, c, natural, frame, leads, 0);
    leads.filming.set(false);
    out
}

fn carried_in_space(p: &Project, c: &Clip, natural: (f32, f32), frame: f64, leads: &Leads, deep: usize) -> Option<Aff> {
    let f = c.follow.filter(|_| deep < DEEPEST)?;
    let l = p.lead(f.to, frame)?;
    let now = deep_stands(p, l, f.trace, frame, leads, deep + 1)?;
    let (w, h) = (p.w as f64, p.h as f64);
    let rest = match f.deep {
        // it is kept in canvas heights around the middle
        Some(m) => Aff::moved([w / 2.0, h / 2.0, 0.0])
            .of(Aff(std::array::from_fn(|r| std::array::from_fn(|c| m[r * 4 + c] as f64 * if c == 3 { h } else { 1.0 })))),
        // it began while both were flat
        None => {
            let [x, y, size, turn] = f.rest.map(f64::from);
            Aff::moved([x * w, y * h, 0.0]).of(Aff::turned(0.0, 0.0, turn)).of(Aff::scaled([size.max(1e-4); 3]))
        }
    };
    let m = now.of(rest.undo());
    if f.place && f.size && f.turn {
        return Some(m);
    }
    let size = m.size();
    let turn = if f.turn { Aff(m.rigid().0.map(|r| [r[0], r[1], r[2], 0.0])) } else { Aff::ONE };
    let bend = turn.of(Aff::scaled([if f.size { size } else { 1.0 }; 3]));
    // without its place it stays and turns around its own anchor
    let live = leads.live(p, c, frame - c.start as f64);
    let own = space::own(&live, frame - c.start as f64, natural, (p.w as f32, p.h as f32)).axis(3);
    let (from, to) = if f.place { (rest.axis(3), now.axis(3)) } else { (own, own) };
    Some(Aff::moved(to).of(bend).of(Aff::moved(from.map(|x| -x))))
}

/// From pixels around the anchor of `l`, at 100 %, to the world. One that is flat lies in the world at depth 0.
pub fn stands_in_space(p: &Project, l: &Clip, frame: f64, leads: &Leads) -> Option<Aff> {
    deep_stands(p, l, None, frame, leads, 1)
}

/// a flat transform as one in space, right for what is close to 0
fn laid(m: Mat) -> Aff {
    let m = m.map(|r| r.map(f64::from));
    let at = [0, 1].map(|r| m[r][2] / m[2][2]);
    let way = |c: usize| [0, 1].map(|r| (m[r][c] - at[r] * m[2][c]) / m[2][2]);
    let (a, b) = (way(0), way(1));
    let k = (a[0] * b[1] - a[1] * b[0]).abs().sqrt();
    Aff([[a[0], b[0], 0.0, at[0]], [a[1], b[1], 0.0, at[1]], [0.0, 0.0, k, 0.0]])
}

fn deep_stands(p: &Project, l: &Clip, thing: Option<Id>, frame: f64, leads: &Leads, deep: usize) -> Option<Aff> {
    if l.space.is_none() {
        return stands(p, l, thing.map(|id| (id, false)), frame, leads, deep).map(laid);
    }
    let natural = leads.sizes.iter().find(|x| x.0 == l.id)?.1;
    let t = frame - l.start as f64;
    let (from, to, tail) =
        p.find(l.id).map_or((l.start, l.end(), 0), |(t, i)| (p.tracks[t].seen(i).0, p.tracks[t].seen(i).1, p.tracks[t].tail(i)));
    let there = (from as f64..to as f64).contains(&frame);
    let t = t.clamp((from - l.start) as f64, (to - l.start) as f64);
    let now = leads.live(p, l, t);
    let poses = if there { now.poses(t, tail, p.fps) } else { vec![] };
    let canvas = (p.w as f32, p.h as f32);
    // the camera does not matter for where it is
    let to = (Eye::plain(canvas), carried_in_space(p, l, natural, l.start as f64 + t, leads, deep));
    let world = place_in(&now, t, &poses, natural, canvas, Some(&to)).1?;
    if let Some(id) = thing {
        let m = laid(in_picture(p, l, (id, false), t, natural, leads)?);
        // depth counts in the pixels of the picture there
        let [wide, high] = now.ratio(t);
        return Some(world.of(Aff([m.0[0], m.0[1], [0.0, 0.0, m.0[2][2] * (natural.0 * wide * natural.1 * high).sqrt() as f64, 0.0]])));
    }
    let [wide, high] = now.ratio(t);
    let (w, h) = ((natural.0 * wide) as f64, (natural.1 * high) as f64);
    let [ax, ay] = [Param::AnchorX, Param::AnchorY].map(|v| 0.5 + now.get(v, t) as f64 / 2.0);
    Some(world.of(Aff([[1.0 / w, 0.0, 0.0, ax], [0.0, 1.0 / h, 0.0, ay], [0.0, 0.0, 1.0, 0.0]])))
}

impl Renderer {
    /// Let clip `id` follow the family `to` from now on, None for nobody. It stays where it is seen at `frame`.
    pub fn follow(&mut self, p: &mut Project, id: Id, to: Option<Id>, frame: i64) {
        self.follow_thing(p, id, to, None, frame);
    }
    /// The same for `thing`, something in the picture of `to`.
    pub fn follow_thing(&mut self, p: &mut Project, id: Id, to: Option<Id>, thing: Option<Id>, frame: i64) {
        if to.is_some_and(|to| !p.can_follow(id, to)) {
            return;
        }
        let before = p.clone();
        self.absorb(&before, p, id, frame);
        let Some(to) = to else { return };
        let Some(l) = p.lead(to, frame as f64) else { return };
        // as if somebody followed the one in front, to know the sizes of everything before it
        let probe = Clip { follow: Some(Follow::all(to)), ..l.clone() };
        let leads = self.leads(p, &probe);
        let Some(m) = stands(p, l, thing.map(|t| (t, false)), frame as f64, &leads, 0) else { return };
        let ([x, y], size, turn) = around(&m, [0.0; 2]);
        let rest = [x / p.w as f32, y / p.h as f32, size, turn];
        let wide = stretch_of(p, l, frame as f64, &leads);
        let mut deep = None;
        if l.space.is_some() || before.clip(id).is_some_and(|c| c.space.is_some()) {
            let (w, h) = (p.w as f64, p.h as f64);
            let Some(m) = deep_stands(p, l, thing, frame as f64, &leads, 0) else { return };
            let m = Aff::moved([-w / 2.0, -h / 2.0, 0.0]).of(m).on(1.0 / h);
            deep = Some(std::array::from_fn(|i| m.0[i / 4][i % 4] as f32));
        }
        let flat = thing.and_then(|t| p.trace(t)).is_some_and(|t| t.1.flat);
        let whole = stands(p, l, thing.filter(|_| flat).map(|t| (t, true)), frame as f64, &leads, 0).filter(|_| flat);
        let side = p.h as f32 / 2.0;
        let quad = whole.map(|m| {
            [[-side, -side], [side, -side], [side, side], [-side, side]].map(|c| {
                let [x, y] = point(&m, c);
                [x / p.w as f32, y / p.h as f32]
            })
        });
        // a head that looks aside seems to lean, and a name over it must not
        let turn = thing.is_none() || flat;
        if let Some(c) = p.clip_mut(id) {
            c.follow = Some(Follow { turn, rest, deep, trace: thing, quad, wide, ..Follow::all(to) });
        }
    }

    /// `id` stops following. What it was carried by at `frame` goes into its own numbers.
    fn absorb(&mut self, before: &Project, p: &mut Project, id: Id, frame: i64) {
        let Some(was) = before.clip(id).filter(|c| c.follow.is_some()) else { return };
        let frame = frame.clamp(was.start, was.end() - 1) as f64;
        let (natural, leads) = (self.natural(before, was), self.leads(before, was));
        if was.space.is_some() {
            let m = carry_in_space(before, was, natural, frame, &leads);
            let Some(c) = p.clip_mut(id) else { return };
            c.follow = None;
            m.into_iter().for_each(|m| settled_in_space(c, m, (natural, (before.w as f32, before.h as f32)), frame - was.start as f64));
            return;
        }
        let m = carried(before, was, natural, frame, &leads, 0);
        let canvas = [p.w as f32, p.h as f32];
        let Some(c) = p.clip_mut(id) else { return };
        c.follow = None;
        let Some(m) = m else { return };
        let (_, size, turn) = around(&m, anchor(before, was, natural, frame));
        let old = c.clone();
        let to = |t: f64| {
            let g = |v| old.get(v, t);
            let off = [natural.0 * g(Param::AnchorX) / 2.0, natural.1 * g(Param::AnchorY) / 2.0];
            let at = [g(Param::X), g(Param::Y)];
            let new = point(&m, [0, 1].map(|i| canvas[i] * (0.5 + at[i]) + off[i]));
            [0, 1].map(|i| (new[i] - off[i]) / canvas[i] - 0.5)
        };
        together(c, [Param::X, Param::Y], to);
        if (size - 1.0).abs() > 1e-4 {
            change(c.anim(Param::Scale), &|v| v * size);
        }
        if turn.abs() > 1e-3 {
            change(c.anim(Param::Rotation), &|v| v + turn);
        }
    }

    /// Clips whose leader is gone, or the thing in its picture, stay where they were seen at `frame`.
    pub fn orphans(&mut self, before: &Project, p: &mut Project, frame: i64) {
        let there = |f: Follow| {
            let shows = |c: &Clip, id| p.media_of(c).is_some_and(|m| m.traces.iter().any(|t| t.id == id));
            p.family(f.to).any(|c| f.trace.is_none_or(|id| shows(c, id)))
        };
        let alone = |c: &&Clip| c.follow.is_some_and(|f| !there(f));
        let all: Vec<Id> = p.tracks.iter().flat_map(|t| &t.clips).filter(alone).map(|c| c.id).collect();
        for id in all {
            self.absorb(before, p, id, frame);
            // one that came in the same step has no place to remember
            p.clip_mut(id).into_iter().for_each(|c| c.follow = None);
        }
        p.tidy_sticks(before, frame);
    }
}

fn change(a: &mut Anim, f: &dyn Fn(f32) -> f32) {
    a.v = f(a.v);
    a.keys.iter_mut().for_each(|k| k.v = f(k.v));
}

/// New values for some that mix when they are turned: all of them need one wherever one has a key.
fn together<const N: usize>(c: &mut Clip, all: [Param; N], to: impl Fn(f64) -> [f32; N]) {
    let t: BTreeSet<i64> = all.iter().filter_map(|v| c.anim_at(*v)).flat_map(|a| &a.keys).map(|k| k.t).collect();
    let old = c.clone();
    for (i, v) in all.into_iter().enumerate() {
        let ease = |t: i64| {
            let of = |v: Param| old.anim_at(v).and_then(|a| a.keys.iter().find(|k| k.t == t)).map(|k| k.ease);
            of(v).or_else(|| all.into_iter().find_map(of)).unwrap_or(Ease::Linear)
        };
        let a = c.anim(v);
        a.v = to(0.0)[i];
        a.keys = t.iter().map(|&t| Key { t, v: to(t as f64)[i], ease: ease(t) }).collect();
    }
}

/// `m` goes into the numbers of a clip in space, turned as it is at its frame `at`.
fn settled_in_space(c: &mut Clip, m: Aff, (natural, canvas): ((f32, f32), (f32, f32)), at: f64) {
    let old = c.clone();
    let off = |t: f64| [(Param::AnchorX, natural.0), (Param::AnchorY, natural.1)].map(|(v, size)| size as f64 * old.get(v, t) as f64 / 2.0);
    together(c, [Param::X, Param::Y, Param::Z], |t| {
        let [x, y, z] = m.at(space::own(&old, t, natural, canvas).axis(3));
        let [ax, ay] = off(t);
        let (w, h) = (canvas.0 as f64, canvas.1 as f64);
        [((x - ax) / w - 0.5) as f32, ((y - ay) / h - 0.5) as f32, (z / h) as f32]
    });
    let size = m.size() as f32;
    if (size - 1.0).abs() > 1e-4 {
        change(c.anim(Param::Scale), &|v| v * size);
    }
    let was = [Param::TurnX, Param::TurnY, Param::Rotation];
    let now = m.of(space::own(&old, at, natural, canvas)).angles();
    for (v, now) in was.into_iter().zip(now) {
        let before = old.get(v, at);
        // the short way there
        let by = (now as f32 - before + 180.0).rem_euclid(360.0) - 180.0;
        if by.abs() > 1e-3 {
            change(c.anim(v), &|v| v + by);
        }
    }
}
