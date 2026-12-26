//! Where a clip goes that follows another one, see model/follow.rs. Everything here is in pixels of the project.
use super::layout::{Mat, moved, mul, place, turned};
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
    bank: Bank,
    /// for sounds that are not decoded yet, in exports
    wait: bool,
    deaf: Cell<bool>,
}

impl Leads {
    pub fn waiting(self, wait: bool) -> Leads {
        Leads { wait, ..self }
    }
    /// every sound was there, or the picture is not final
    pub fn heard(&self) -> bool {
        !self.deaf.get()
    }
    /// `Project::live` with these ears
    pub fn live<'a>(&self, p: &Project, c: &'a Clip, t: f64) -> Cow<'a, Clip> {
        p.live(c, t, &|hear, tones, smooth, t| {
            // from the middle of the frame, like the pictures that move with the sound
            let v = self.bank.level(p, hear, tones, smooth, t + 0.5, self.wait).ok();
            self.deaf.set(self.deaf.get() || v.is_none());
            v
        })
    }
}

impl Renderer {
    pub fn leads(&mut self, p: &Project, c: &Clip) -> Leads {
        let mut out = Leads { sizes: vec![], bank: self.sound.clone(), wait: false, deaf: Cell::new(false) };
        let (mut seen, mut todo) = (BTreeSet::new(), c.follow.map(|f| f.to).into_iter().collect::<Vec<_>>());
        while let Some(of) = todo.pop() {
            if seen.insert(of) && seen.len() <= DEEPEST {
                for l in p.family(of) {
                    out.sizes.push((l.id, self.natural(p, l)));
                    todo.extend(l.follow.map(|f| f.to));
                }
            }
        }
        out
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
    let now = stands(p, l, frame, leads, deep + 1)?;
    let canvas = [p.w as f32, p.h as f32];
    let ([x, y], size, turn) = ([f.rest[0] * canvas[0], f.rest[1] * canvas[1]], f.rest[2].max(1e-4), f.rest[3]);
    if f.place && f.size && f.turn {
        // all of it, perspective too
        return Some(mul(now, mul(scaled(1.0 / size), mul(turned(-turn), moved(-x, -y)))));
    }
    let (to, k, a) = around(&now, [0.0; 2]);
    let bend = mul(turned(if f.turn { a - turn } else { 0.0 }), scaled(if f.size { k / size } else { 1.0 }));
    // without its place it stays and turns around its own anchor
    let (from, to) = if f.place { ([x, y], to) } else { [anchor(p, &leads.live(p, c, frame - c.start as f64), natural, frame); 2].into() };
    Some(mul(moved(to[0], to[1]), mul(bend, moved(-from[0], -from[1]))))
}

/// where the anchor of a clip is without following
fn anchor(p: &Project, c: &Clip, natural: (f32, f32), frame: f64) -> [f32; 2] {
    let g = |v| c.get(v, frame - c.start as f64);
    let x = p.w as f32 * (0.5 + g(Param::X)) + natural.0 * g(Param::AnchorX) / 2.0;
    [x, p.h as f32 * (0.5 + g(Param::Y)) + natural.1 * g(Param::AnchorY) / 2.0]
}

/// From pixels around the anchor of `l`, at 100 %, to the canvas. It is where the clip itself is, whatever a transition
/// does to the picture. While nobody sees it, before and after its time, it stands still.
fn stands(p: &Project, l: &Clip, frame: f64, leads: &Leads, deep: usize) -> Option<Mat> {
    let natural = leads.sizes.iter().find(|x| x.0 == l.id)?.1;
    let t = frame - l.start as f64;
    // under a transition it is seen before its start and after its end
    let (from, to, tail) =
        p.find(l.id).map_or((l.start, l.end(), 0), |(t, i)| (p.tracks[t].seen(i).0, p.tracks[t].seen(i).1, p.tracks[t].tail(i)));
    let there = (from as f64..to as f64).contains(&frame);
    let t = t.clamp((from - l.start) as f64, (to - l.start) as f64);
    let now = leads.live(p, l, t);
    let poses = if there { now.poses(t, tail, p.fps) } else { vec![] };
    let u = place(&now, t, &poses, natural, (p.w as f32, p.h as f32));
    let [ax, ay] = [Param::AnchorX, Param::AnchorY].map(|v| 0.5 + now.get(v, t) / 2.0);
    let own = mul(u.mat(), [[1.0 / natural.0, 0.0, ax], [0.0, 1.0 / natural.1, ay], [0.0, 0.0, 1.0]]);
    Some(match carried(p, l, natural, l.start as f64 + t, leads, deep) {
        Some(m) => mul(m, own),
        None => own,
    })
}

impl Renderer {
    /// Let clip `id` follow the family `to` from now on, None for nobody. It stays where it is seen at `frame`.
    pub fn follow(&mut self, p: &mut Project, id: Id, to: Option<Id>, frame: i64) {
        if to.is_some_and(|to| !p.can_follow(id, to)) {
            return;
        }
        let before = p.clone();
        self.absorb(&before, p, id, frame);
        let Some(to) = to else { return };
        let Some(l) = p.lead(to, frame as f64) else { return };
        // as if somebody followed the one in front, to know the sizes of everything before it
        let probe = Clip { follow: Some(Follow { to, place: true, size: true, turn: true, rest: [0.0; 4] }), ..l.clone() };
        let leads = self.leads(p, &probe);
        let Some(m) = stands(p, l, frame as f64, &leads, 0) else { return };
        let ([x, y], size, turn) = around(&m, [0.0; 2]);
        let rest = [x / p.w as f32, y / p.h as f32, size, turn];
        if let Some(c) = p.clip_mut(id) {
            c.follow = Some(Follow { to, place: true, size: true, turn: true, rest });
        }
    }

    /// `id` stops following. What it was carried by at `frame` goes into its own numbers.
    fn absorb(&mut self, before: &Project, p: &mut Project, id: Id, frame: i64) {
        let Some(was) = before.clip(id).filter(|c| c.follow.is_some()) else { return };
        let frame = frame.clamp(was.start, was.end() - 1) as f64;
        let (natural, leads) = (self.natural(before, was), self.leads(before, was));
        let m = carried(before, was, natural, frame, &leads, 0);
        let canvas = [p.w as f32, p.h as f32];
        let Some(c) = p.clip_mut(id) else { return };
        c.follow = None;
        let Some(m) = m else { return };
        let (_, size, turn) = around(&m, anchor(before, was, natural, frame));
        // x and y mix when it is turned, so both need a value wherever one has a key
        let mut t: BTreeSet<i64> = BTreeSet::new();
        for v in [Param::X, Param::Y] {
            t.extend(c.anim_at(v).iter().flat_map(|a| &a.keys).map(|k| k.t));
        }
        let old = c.clone();
        let to = |t: f64| {
            let g = |v| old.get(v, t);
            let off = [natural.0 * g(Param::AnchorX) / 2.0, natural.1 * g(Param::AnchorY) / 2.0];
            let at = [g(Param::X), g(Param::Y)];
            let new = point(&m, [0, 1].map(|i| canvas[i] * (0.5 + at[i]) + off[i]));
            [0, 1].map(|i| (new[i] - off[i]) / canvas[i] - 0.5)
        };
        for (i, v) in [Param::X, Param::Y].into_iter().enumerate() {
            let other = [Param::Y, Param::X][i];
            let ease = |t: i64| {
                let of = |v| old.anim_at(v).and_then(|a| a.keys.iter().find(|k| k.t == t)).map(|k| k.ease);
                of(v).or_else(|| of(other)).unwrap_or(Ease::Linear)
            };
            let a = c.anim(v);
            a.v = to(0.0)[i];
            a.keys = t.iter().map(|&t| Key { t, v: to(t as f64)[i], ease: ease(t) }).collect();
        }
        let change = |a: &mut Anim, f: &dyn Fn(f32) -> f32| {
            a.v = f(a.v);
            a.keys.iter_mut().for_each(|k| k.v = f(k.v));
        };
        if (size - 1.0).abs() > 1e-4 {
            change(c.anim(Param::Scale), &|v| v * size);
        }
        if turn.abs() > 1e-3 {
            change(c.anim(Param::Rotation), &|v| v + turn);
        }
    }

    /// Clips whose leader is gone stay where they were seen at `frame`.
    pub fn orphans(&mut self, before: &Project, p: &mut Project, frame: i64) {
        let alone = |c: &&Clip| c.follow.is_some_and(|f| p.family(f.to).next().is_none());
        let all: Vec<Id> = p.tracks.iter().flat_map(|t| &t.clips).filter(alone).map(|c| c.id).collect();
        for id in all {
            self.absorb(before, p, id, frame);
            // one that came in the same step has no place to remember
            p.clip_mut(id).into_iter().for_each(|c| c.follow = None);
        }
    }
}
