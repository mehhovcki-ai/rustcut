//! Something in the pictures of a file that was followed through them, and what goes along with it. How it is found is in
//! media/trace.rs. It belongs to the file and counts in its pictures, so cuts, speed and copies of a clip change nothing about it.
use super::match_frame::EARLY;
use super::plane::{self, Mat};
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The four corners of a thing in its picture, clockwise from its own top left one. As for masks 0 is the middle of the
/// picture and 0.5 its edge.
pub type Quad = [[f32; 2]; 4];

/// where the thing is in one picture
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sight {
    pub at: Quad,
    /// from 0 to 1, how well it was recognised. At 0 it was not seen, `at` is on the way between where it was before and after.
    pub sure: f32,
}

/// under this it is worth a look whether it is right
pub const DOUBTFUL: f32 = 0.5;

/// Where it is in every picture from the first to the last one that somebody looked at.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(try_from = "Packed", into = "Packed")]
pub struct Trail {
    pub fps: Fps,
    /// number of the first picture
    pub first: i64,
    pub spots: Vec<Sight>,
}

#[derive(Serialize, Deserialize)]
struct Packed {
    fps: Fps,
    first: i64,
    /// base64 of nine numbers for each picture
    spots: String,
}

/// as many pictures as ten hours have at most
const MOST: usize = 5_000_000;

impl From<Trail> for Packed {
    fn from(t: Trail) -> Packed {
        let bytes = |s: &Sight| s.at.iter().flatten().chain([&s.sure]).flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        Packed { fps: t.fps, first: t.first, spots: to_base64(&t.spots.iter().flat_map(bytes).collect::<Vec<u8>>()) }
    }
}
impl TryFrom<Packed> for Trail {
    type Error = String;
    fn try_from(p: Packed) -> Result<Trail, String> {
        let bad = || "this trail is damaged".to_string();
        let bytes = from_base64(&p.spots).ok_or_else(bad)?;
        let sane = p.fps.den > 0 && (0.5..=1000.0).contains(&p.fps.f64()) && (0..1 << 40).contains(&p.first);
        if !sane || bytes.len() % 36 != 0 || bytes.len() / 36 > MOST {
            return Err(bad());
        }
        let spot = |b: &[u8]| {
            let v: [f32; 9] = std::array::from_fn(|i| f32::from_le_bytes([0, 1, 2, 3].map(|k| b[i * 4 + k])));
            v.iter()
                .all(|v| v.is_finite() && v.abs() < 100.0)
                .then(|| Sight { at: std::array::from_fn(|i| [v[i * 2], v[i * 2 + 1]]), sure: v[8].clamp(0.0, 1.0) })
        };
        let spots: Option<Vec<Sight>> = bytes.chunks_exact(36).map(spot).collect();
        Ok(Trail { fps: p.fps, first: p.first, spots: spots.ok_or_else(bad)? })
    }
}

/// Traces of a file. A damaged one is left out and does not take the project with it.
pub(super) fn sound_ones<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Trace>, D::Error> {
    let all = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(all.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

/// A thing in a file that somebody marked, with a name.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Trace {
    pub id: Id,
    pub name: String,
    /// a surface seen in perspective: each corner goes its own way
    #[serde(default)]
    pub flat: bool,
    /// from 0 for as it was found to 1 for very calm
    #[serde(default)]
    pub smooth: f32,
    /// pictures in which somebody put it right by hand
    #[serde(default)]
    pub hand: BTreeSet<i64>,
    pub trail: Arc<Trail>,
}

impl PartialEq for Trace {
    fn eq(&self, o: &Trace) -> bool {
        let same = |t: &Trace| (t.id, t.flat, t.smooth, t.hand.clone(), t.name.clone());
        // looked at after every click, and trails can be long
        (Arc::ptr_eq(&self.trail, &o.trail) || self.trail == o.trail) && same(self) == same(o)
    }
}

fn halfway(a: &Quad, b: &Quad, x: f32) -> Quad {
    std::array::from_fn(|i| [0, 1].map(|k| a[i][k] + (b[i][k] - a[i][k]) * x))
}

impl Trail {
    pub fn end(&self) -> i64 {
        self.first + self.spots.len() as i64
    }
    pub fn get(&self, n: i64) -> Option<&Sight> {
        self.spots.get(usize::try_from(n.checked_sub(self.first)?).ok()?)
    }
    /// Where nobody saw it, it goes straight from the last place to the next one, or stays.
    pub fn fill_gaps(&mut self) {
        let seen: Vec<usize> = (0..self.spots.len()).filter(|i| self.spots[*i].sure > 0.0).collect();
        let Some((&first, &last)) = seen.first().zip(seen.last()) else { return };
        let (a, b) = (self.spots[first].at, self.spots[last].at);
        self.spots[..first].iter_mut().for_each(|s| s.at = a);
        self.spots[last..].iter_mut().for_each(|s| s.at = b);
        for w in seen.windows(2).filter(|w| w[1] > w[0] + 1) {
            let (a, b) = (self.spots[w[0]].at, self.spots[w[1]].at);
            for i in w[0] + 1..w[1] {
                self.spots[i].at = halfway(&a, &b, (i - w[0]) as f32 / (w[1] - w[0]) as f32);
            }
        }
    }
    /// Picture `n` with everything around it: a straight line through the pictures nearby, those close by count most.
    fn calm(&self, n: i64, smooth: f32) -> Option<Quad> {
        if self.spots.is_empty() {
            return None;
        }
        let k = (n - self.first).clamp(0, self.spots.len() as i64 - 1);
        let wide = (smooth * smooth) as f64 * self.fps.f64();
        if wide < 0.2 {
            return Some(self.spots[k as usize].at);
        }
        let reach = (wide * 2.5).ceil() as i64;
        let (mut s0, mut s1, mut s2) = (0f64, 0f64, 0f64);
        let (mut v0, mut v1) = ([[0f64; 2]; 4], [[0f64; 2]; 4]);
        for i in (k - reach).max(0)..=(k + reach).min(self.spots.len() as i64 - 1) {
            let x = (i - k) as f64;
            let g = (-0.5 * (x / wide).powi(2)).exp();
            (s0, s1, s2) = (s0 + g, s1 + g * x, s2 + g * x * x);
            for (c, p) in self.spots[i as usize].at.iter().enumerate() {
                for a in 0..2 {
                    v0[c][a] += g * p[a] as f64;
                    v1[c][a] += g * x * p[a] as f64;
                }
            }
        }
        let det = s0 * s2 - s1 * s1;
        let line = |c: usize, a: usize| if det > 1e-9 { (s2 * v0[c][a] - s1 * v1[c][a]) / det } else { v0[c][a] / s0 };
        Some(std::array::from_fn(|c| [0, 1].map(|a| line(c, a) as f32)))
    }
    /// how large it ever is, as `about_quad` says, in a picture of this size
    pub fn largest(&self, size: [f32; 2]) -> f32 {
        self.spots.iter().map(|s| about_quad(&s.at.map(|p| [p[0] * size[0], p[1] * size[1]])).1).fold(0.0, f32::max)
    }
    /// at a moment that can be between two pictures
    pub fn at(&self, x: f64, smooth: f32) -> Option<Quad> {
        let n = x.floor();
        let a = self.calm(n as i64, smooth)?;
        let part = (x - n) as f32;
        if part < 1e-4 { Some(a) } else { Some(halfway(&a, &self.calm(n as i64 + 1, smooth)?, part)) }
    }
}

/// the middle of a thing, how large it is as the side of a square, and how far it is turned in degrees
pub fn about_quad(q: &Quad) -> ([f32; 2], f32, f32) {
    let mid = [0, 1].map(|k| q.iter().map(|p| p[k]).sum::<f32>() / 4.0);
    let cross = |i: usize| q[i][0] * q[(i + 1) % 4][1] - q[(i + 1) % 4][0] * q[i][1];
    let size = ((0..4).map(cross).sum::<f32>() / 2.0).abs().sqrt();
    // both sides say it, or perspective would look like turning
    let way = [0, 1].map(|k| q[1][k] - q[0][k] + q[2][k] - q[3][k]);
    (mid, size, way[1].atan2(way[0]).to_degrees())
}

/// as it is in a picture that is mirrored or upside down, and the way back
pub fn mirrored(q: &Quad, h: bool, v: bool) -> Quad {
    let mut q = *q;
    if h {
        q = [q[1], q[0], q[3], q[2]].map(|[x, y]| [-x, y]);
    }
    if v {
        q = [q[3], q[2], q[1], q[0]].map(|[x, y]| [x, -y]);
    }
    q
}

/// How a mask or an effect goes along with a thing in the picture of its clip: from where the thing was when that began. Its own
/// numbers stay as they are.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Stick {
    /// `Trace::id`. One that is gone moves nothing.
    pub to: Id,
    pub place: bool,
    pub size: bool,
    pub turn: bool,
    /// where the thing was then
    pub rest: Quad,
}

impl Stick {
    /// Where a point goes, both around the middle of a picture of this size, in canvas heights.
    pub fn way(&self, now: &Quad, size: [f32; 2], flat: bool) -> Option<Mat> {
        let real = |q: &Quad| q.map(|p| [0, 1].map(|i| (p[i] * size[i]) as f64));
        if flat && self.place && self.size && self.turn {
            return Some(plane::mul(&plane::onto(&real(now))?, &plane::undo(&plane::onto(&real(&self.rest))?)?));
        }
        let small = |q: &Quad| q.map(|p| [0, 1].map(|i| p[i] * size[i]));
        let ((a, big, lean), (b, large, turned)) = (about_quad(&small(&self.rest)), about_quad(&small(now)));
        let k = if self.size { (large / big.max(1e-6)) as f64 } else { 1.0 };
        let (s, c) = if self.turn { ((turned - lean) as f64).to_radians().sin_cos() } else { (0.0, 1.0) };
        let (a, b) = (a.map(f64::from), if self.place { b } else { a }.map(f64::from));
        let (s, c) = (s * k, c * k);
        Some([[c, -s, b[0] - c * a[0] + s * a[1]], [s, c, b[1] - s * a[0] - c * a[1]], [0.0, 0.0, 1.0]])
    }
    pub(super) fn flip(&mut self, over: bool) {
        self.rest = mirrored(&self.rest, !over, over);
    }
    pub(super) fn sane(&self) -> bool {
        self.rest.iter().flatten().all(|v| v.is_finite() && v.abs() < 100.0)
    }
}

/// A clip that is larger than the canvas is moved so that a thing in it stays in view, like somebody films who holds the camera
/// calmly: a wide video becomes an upright one. The place of the clip says where on the canvas the thing should be.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Aim {
    /// `Trace::id`
    pub to: Id,
    /// from 0 for never leaving the middle to 1 for only the large movements
    pub calm: f32,
}

impl Trail {
    /// Where a calm camera looks at picture `x`, that sees `view` of the picture, all as parts of it.
    pub fn filmed(&self, x: f64, view: [f32; 2], calm: f32) -> Option<[f32; 2]> {
        let mids: Vec<[f32; 2]> = self.spots.iter().map(|s| about_quad(&s.at).0).collect();
        let k = (x - self.first as f64).clamp(0.0, mids.len().checked_sub(1)? as f64);
        let wide = (0.08 + 1.2 * (calm * calm) as f64) * self.fps.f64();
        let reach = wide * 2.5;
        let near = (k - reach).ceil().max(0.0) as usize..=((k + reach) as usize).min(mids.len() - 1);
        Some([0, 1].map(|a| {
            // It stands still as long as the thing only sways, and goes no further than it has to. Once from the front and once from
            // the back, or it would always be late.
            let slack = 0.3 * calm * view[a];
            let lazy = |at: &mut f32, x: f32| {
                *at = at.clamp(x - slack, x + slack);
                *at
            };
            let (mut one, mut two) = (mids[0][a], mids[mids.len() - 1][a]);
            let mut way: Vec<f32> = mids.iter().map(|m| lazy(&mut one, m[a])).collect();
            way.iter_mut().zip(&mids).rev().for_each(|(w, m)| *w = (*w + lazy(&mut two, m[a])) / 2.0);
            let (mut sum, mut all) = (0f64, 0f64);
            for i in near.clone() {
                let g = (-0.5 * ((i as f64 - k) / wide).powi(2)).exp();
                (sum, all) = (sum + g * way[i] as f64, all + g);
            }
            // whatever happens, it does not leave the picture
            let here = mids[k as usize][a] + (mids[(k as usize + 1).min(mids.len() - 1)][a] - mids[k as usize][a]) * k.fract() as f32;
            ((sum / all) as f32).clamp(here - 0.38 * view[a], here + 0.38 * view[a])
        }))
    }
}

impl VisualEffect {
    /// It has a place in the picture, so it can go along with something.
    pub fn has_place(&self) -> bool {
        self.kind().is_some_and(|k| k.values.iter().any(|v| v.kind == ValueKind::Point))
    }
}

/// `m` as it moves one point and what is right around it: where to, how much larger, turned by how many degrees
fn around(m: &Mat, [x, y]: [f32; 2]) -> ([f32; 2], f32, f32) {
    let at = |x: f32, y: f32| plane::at(m, [x as f64, y as f64]);
    let (o, a, b) = (at(x, y), at(x + 1e-3, y), at(x, y + 1e-3));
    let (a, b) = ([0, 1].map(|i| (a[i] - o[i]) * 1e3), [0, 1].map(|i| (b[i] - o[i]) * 1e3));
    (o.map(|v| v as f32), (a[0] * b[1] - a[1] * b[0]).abs().sqrt() as f32, a[1].atan2(a[0]).to_degrees() as f32)
}

impl Clip {
    fn sticks(&self) -> impl Iterator<Item = &Stick> {
        let masks = self.masks.iter().chain(self.effects.iter().flat_map(|e| &e.masks));
        masks.filter_map(|m| m.stick.as_ref()).chain(self.effects.iter().filter_map(|e| e.stick.as_ref()))
    }
    pub fn sticks_mut(&mut self) -> impl Iterator<Item = &mut Option<Stick>> {
        let effects = self.effects.iter_mut().flat_map(|e| e.masks.iter_mut().map(|m| &mut m.stick).chain([&mut e.stick]));
        self.masks.iter_mut().map(|m| &mut m.stick).chain(effects)
    }
    /// something on it goes with a thing in its picture
    pub(super) fn is_stuck(&self) -> bool {
        self.aim.is_some() || self.sticks().next().is_some()
    }
    /// the traces it needs
    pub fn traces(&self) -> impl Iterator<Item = Id> {
        self.sticks().map(|s| s.to).chain(self.follow.and_then(|f| f.trace)).chain(self.aim.map(|a| a.to))
    }
}

impl Project {
    pub fn trace(&self, id: Id) -> Option<(&Media, &Trace)> {
        self.media.iter().find_map(|m| Some((m, m.traces.iter().find(|t| t.id == id)?)))
    }
    pub fn trace_mut(&mut self, id: Id) -> Option<&mut Trace> {
        self.media.iter_mut().flat_map(|m| &mut m.traces).find(|t| t.id == id)
    }
    /// Can something be followed in the picture of this clip?
    pub fn traceable(&self, c: &Clip) -> bool {
        !c.is_globe() && self.media_of(c).is_some_and(|m| m.video && !m.still && !m.loops && !m.is_line())
    }

    /// Which picture of its file a clip shows at its frame `t`, in between for a moment that is. Also a little before its start and
    /// after its end, a transition shows that.
    fn picture_then(&self, c: &Clip, t: f64, rate: Fps) -> f64 {
        let near = |t: f64| (c.source_at(t, self.fps) + EARLY) * rate.f64();
        let k = t.round();
        if c.between != Between::Repeat {
            return near(t).max(0.0);
        }
        // it is where the picture shows it, and for motion blur it moves on around that
        (near(k).floor() + near(t) - near(k)).max(0.0)
    }

    /// Where a thing is in the picture of a clip at its frame `t`, as one sees it: a mirrored clip has it on the other side.
    pub fn traced(&self, c: &Clip, id: Id, t: f64) -> Option<Quad> {
        let trace = self.media_of(c)?.traces.iter().find(|t| t.id == id)?;
        let q = trace.trail.at(self.picture_then(c, t, trace.trail.fps), trace.smooth)?;
        Some(mirrored(&q, c.flip_h, c.flip_v))
    }

    /// how large the picture of a clip is at 100 %, in canvas heights
    pub fn picture_size(&self, c: &Clip) -> [f32; 2] {
        let wide = self.w as f32 / self.h as f32;
        let Some(m) = self.media_of(c).filter(|m| m.w > 0 && m.h > 0) else { return [wide, 1.0] };
        let own = m.w as f32 / m.h as f32;
        if own > wide { [wide, wide / own] } else { [own, 1.0] }
    }

    /// Another canvas. Lengths on a picture are parts of the canvas height, so they change with how large the picture is on the new
    /// one, or a blurred face becomes a blurred person.
    pub fn set_canvas(&mut self, size: (u32, u32)) {
        let films: Vec<(Id, f32)> = self
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .filter(|c| !c.is_globe() && c.media().is_some())
            .map(|c| (c.id, self.picture_size(c)[1]))
            .collect();
        (self.w, self.h) = size;
        for (id, was) in films {
            let k = self.clip(id).map_or(1.0, |c| self.picture_size(c)[1]) / was;
            if (k - 1.0).abs() > 1e-4
                && let Some(c) = self.clip_mut(id)
            {
                c.effects.iter_mut().for_each(|e| e.resize(k));
                c.masks.iter_mut().for_each(|m| m.resize(k));
            }
        }
    }

    /// what a stick does at frame `t` of its clip
    pub fn stick_way(&self, c: &Clip, s: &Stick, t: f64) -> Option<Mat> {
        let now = self.traced(c, s.to, t)?;
        s.way(&now, self.picture_size(c), self.trace(s.to)?.1.flat)
    }

    /// Where a point of an effect is that goes along with something, both as parts of the picture.
    pub fn gone_along(&self, c: &Clip, s: Option<&Stick>, at: [f32; 2], t: f64) -> [f32; 2] {
        self.taken(c, s.and_then(|s| self.stick_way(c, s, t)), at)
    }
    /// the way back
    pub fn before_going(&self, c: &Clip, s: Option<&Stick>, at: [f32; 2], t: f64) -> [f32; 2] {
        self.taken(c, s.and_then(|s| plane::undo(&self.stick_way(c, s, t)?)), at)
    }
    fn taken(&self, c: &Clip, m: Option<Mat>, at: [f32; 2]) -> [f32; 2] {
        let (Some(m), size) = (m, self.picture_size(c)) else { return at };
        let to = plane::at(&m, [0, 1].map(|i| (at[i] * size[i]) as f64));
        [0, 1].map(|i| to[i] as f32 / size[i])
    }

    /// The clip with numbers of its own for everything that goes along with something at frame `t`.
    pub fn loose<'a>(&self, c: &'a Clip, t: f64) -> std::borrow::Cow<'a, Clip> {
        if !c.is_stuck() {
            return std::borrow::Cow::Borrowed(c);
        }
        let mut now = c.clone();
        self.unstick(c, &mut now, t);
        std::borrow::Cow::Owned(now)
    }

    /// does something turn with it
    pub fn turned_by(&self, trace: Id) -> bool {
        let turns = |c: &Clip| c.follow.is_some_and(|f| f.trace == Some(trace) && f.turn) || c.sticks().any(|s| s.to == trace && s.turn);
        self.all_tracks().flat_map(|t| &t.clips).any(turns)
    }

    /// how many clips, masks and effects go with each of these things
    pub fn trace_users(&self, of: &[Trace]) -> Vec<(Id, usize)> {
        let count = |id: Id| self.all_tracks().flat_map(|t| &t.clips).flat_map(|c| c.traces()).filter(|t| *t == id).count();
        of.iter().map(|t| (t.id, count(t.id))).collect()
    }

    /// Write into `now`, which is `c` at frame `t`, where its masks and effects are that go with something in the picture.
    pub(super) fn unstick(&self, c: &Clip, now: &mut Clip, t: f64) {
        let size = self.picture_size(c);
        let way = |s: Stick| self.stick_way(c, &s, t);
        for e in &mut now.effects {
            if let Some(m) = e.stick.take().and_then(way) {
                e.carry(&m, size, t);
            }
            for mask in e.masks.iter_mut() {
                if let Some(m) = mask.stick.take().and_then(way) {
                    mask.carry(&m, size, t);
                }
            }
        }
        for mask in &mut now.masks {
            if let Some(m) = mask.stick.take().and_then(way) {
                mask.carry(&m, size, t);
            }
        }
    }

    /// Write into `now`, which is `c` at frame `t`, where the clip has to be so that the thing it aims at is in view.
    pub(super) fn keep_in_view(&self, c: &Clip, now: &mut Clip, t: f64) {
        let Some(aim) = now.aim.take() else { return };
        let Some(trace) = self.media_of(c).and_then(|m| m.traces.iter().find(|t| t.id == aim.to)) else { return };
        let (own, scale) = (self.picture_size(c), now.scales(t));
        let size = [0, 1].map(|i| own[i] * scale[i].max(1e-3));
        let canvas = [self.w as f32 / self.h as f32, 1.0];
        let view = [canvas[0] / size[0], canvas[1] / size[1]];
        let x = self.picture_then(c, t, trace.trail.fps);
        let Some(at) = trace.trail.filmed(x, view, aim.calm) else { return };
        let at = [if c.flip_h { -at[0] } else { at[0] }, if c.flip_v { -at[1] } else { at[1] }];
        let cut = [[Param::CropL, Param::CropR], [Param::CropT, Param::CropB]].map(|p| p.map(|p| now.get(p, t)));
        for (i, p) in [Param::X, Param::Y].into_iter().enumerate() {
            let (low, high) = (cut[i][0] - 0.5 + view[i] / 2.0, 0.5 - cut[i][1] - view[i] / 2.0);
            // nothing to choose from in this direction
            if low < high {
                let mid = (at[i] - now.get(p, t) * view[i]).clamp(low, high);
                still(now.anim(p), -mid / view[i]);
            }
        }
    }

    /// Let go of a thing that is gone, or of everything that is not in the picture of its clip any more. What went with it stays
    /// where it is at `frame`.
    pub fn tidy_sticks(&mut self, before: &Project, frame: i64) {
        let mut done = vec![];
        for c in self.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.is_stuck()) {
            let here = |id: Id| self.media_of(c).is_some_and(|m| m.traces.iter().any(|t| t.id == id));
            if c.sticks().map(|s| s.to).chain(c.aim.map(|a| a.to)).all(here) {
                continue;
            }
            let t = (frame - c.start).clamp(0, c.len - 1) as f64;
            let mut then = c.clone();
            if let Some(was) = before.clip(c.id) {
                before.unstick(was, &mut then, t);
                before.keep_in_view(was, &mut then, t);
            }
            let mut new = c.clone();
            if c.aim.is_some_and(|a| !here(a.to)) {
                new.aim = None;
                [Param::X, Param::Y].into_iter().for_each(|p| *new.anim(p) = then.anim(p).clone());
            }
            let gone = |s: &Option<Stick>| s.is_some_and(|s| !here(s.to));
            for (m, then) in new.masks.iter_mut().zip(then.masks) {
                if gone(&m.stick) {
                    *m = Mask { stick: None, ..then };
                }
            }
            for (e, then) in new.effects.iter_mut().zip(then.effects) {
                if gone(&e.stick) {
                    (e.stick, e.values) = (None, then.values);
                }
                for (m, then) in e.masks.iter_mut().zip(then.masks) {
                    if gone(&m.stick) {
                        *m = Mask { stick: None, ..then };
                    }
                }
            }
            done.push(new);
        }
        for new in done {
            if let Some(c) = self.clip_mut(new.id) {
                *c = new;
            }
        }
    }

    /// files may hold numbers that are none, and things nobody ever sees
    pub(super) fn tidy_traces(&mut self) {
        let mut ids = BTreeSet::new();
        for m in &mut self.media {
            m.traces.truncate(200);
            for t in &mut m.traces {
                t.name = t.name.chars().filter(|c| !c.is_control()).take(120).collect();
                t.smooth = if t.smooth.is_finite() { t.smooth.clamp(0.0, 1.0) } else { 0.0 };
                t.hand = t.hand.iter().copied().filter(|n| t.trail.get(*n).is_some()).collect();
            }
            m.traces.retain(|t| t.id != 0 && !t.trail.spots.is_empty() && ids.insert(t.id));
        }
        self.next_id = self.next_id.max(ids.last().map_or(0, |top| top.saturating_add(1)));
    }
}

/// a still value, or none of it is left
fn still(a: &mut Anim, v: f32) {
    *a = Anim { v, ..Default::default() };
}

fn times(a: Option<&mut Anim>, k: f32) {
    let Some(a) = a else { return };
    a.v *= k;
    a.keys.iter_mut().for_each(|key| key.v *= k);
}

impl VisualEffect {
    /// all of its lengths and those of its masks, with their keys
    fn resize(&mut self, k: f32) {
        let lengths = self.kind().into_iter().flat_map(|k| k.values).filter(|v| v.length);
        lengths.for_each(|v| times(self.anim(v, 0), k));
        self.masks.iter_mut().for_each(|m| m.resize(k));
    }
    /// `m` takes it along at frame `t`, in canvas heights around the middle of a picture of this size.
    fn carry(&mut self, m: &Mat, size: [f32; 2], t: f64) {
        let Some(kind) = self.kind() else { return };
        let get = |e: &VisualEffect, v: &'static Value, i: u8| {
            e.values.get(v.key).and_then(|a| a.get(i as usize)).map_or(v.default[i as usize], |a| a.at(t))
        };
        let points = || kind.values.iter().filter(|v| v.kind == ValueKind::Point);
        let Some(first) = points().next() else { return };
        let heights = |e: &VisualEffect, v| [0, 1].map(|i| get(e, v, i as u8) * size[i]);
        let (_, k, a) = around(m, heights(self, first));
        for v in points() {
            let (to, ..) = around(m, heights(self, v));
            (0..2).for_each(|i| _ = self.anim(v, i as u8).map(|a| still(a, to[i] / size[i])));
        }
        for v in kind.values.iter().filter(|v| v.kind != ValueKind::Point) {
            let now = get(self, v, 0);
            if v.length {
                _ = self.anim(v, 0).map(|x| still(x, now * k));
            } else if v.key == "turn" {
                _ = self.anim(v, 0).map(|x| still(x, now + a));
            }
        }
    }
}

impl Clip {
    /// Its picture got another size on the canvas and its own size the other way: lengths of effects and masks stay as they are
    /// seen, and their points go where `to` says for each axis.
    pub(super) fn resize_looks(&mut self, k: f32, to: impl Fn(usize, f32) -> f32) {
        let go = |i: usize, a: Option<&mut Anim>| {
            let Some(a) = a else { return };
            a.v = to(i, a.v);
            a.keys.iter_mut().for_each(|k| k.v = to(i, k.v));
        };
        for e in &mut self.effects {
            e.resize(k);
            for v in e.kind().into_iter().flat_map(|k| k.values).filter(|v| v.kind == ValueKind::Point) {
                (0..2).for_each(|i| go(i, e.anim(v, i as u8)));
            }
        }
        self.masks.iter_mut().for_each(|m| m.resize(k));
        for m in self.masks.iter_mut().chain(self.effects.iter_mut().flat_map(|e| &mut e.masks)) {
            let centre = m.value("centre");
            centre.into_iter().for_each(|v| (0..2).for_each(|i| go(i, m.anim(v, i as u8))));
        }
    }
}

impl Mask {
    fn resize(&mut self, k: f32) {
        LENGTHS.into_iter().for_each(|v| times(self.anim(v, 0), k));
    }
    fn carry(&mut self, m: &Mat, size: [f32; 2], t: f64) {
        let centre = [0, 1].map(|i| self.get("centre", i as u8, t) * size[i]);
        let (to, k, a) = around(m, centre);
        if m[2][0].abs().max(m[2][1].abs()) > 1e-9 || (m[0][0] - m[1][1]).abs().max((m[0][1] + m[1][0]).abs()) > 1e-9 {
            // Seen in perspective it is another shape. Its curves stay curves, close enough for a mask
            let now = self.now(t);
            let point = |[x, y]: [f32; 2]| plane::at(m, [(x + centre[0]) as f64, (y + centre[1]) as f64]).map(|v| v as f32);
            let nodes: Vec<Node> = now.nodes.iter().map(|n| n.map(point)).collect();
            let plain = |v: f32| Anim { v, ..Default::default() };
            self.path = nodes.iter().map(|[p, a, b]| [p[0], p[1], a[0] - p[0], a[1] - p[1], b[0] - p[0], b[1] - p[1]].map(plain)).collect();
            self.shape = Form::Path;
            for (key, v) in [("centre", 0.0), ("angle", 0.0), ("width", 1.0), ("height", 1.0)] {
                self.set(key, 0, v);
            }
            self.set("centre", 1, 0.0);
        } else {
            let own = |s: &Mask, key: &str| s.get(key, 0, t);
            let (w, h, angle) = (own(self, "width"), own(self, "height"), own(self, "angle"));
            (0..2).for_each(|i| self.set("centre", i as u8, to[i] / size[i]));
            self.set("width", 0, w * k);
            self.set("height", 0, h * k);
            self.set("angle", 0, angle + a);
        }
        for key in ["feather", "expand"] {
            let v = self.get(key, 0, t);
            self.set(key, 0, v * k);
        }
    }
}
