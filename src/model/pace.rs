use crate::model::*;
use serde::{Deserialize, Serialize};

pub const SLOWEST: f64 = 0.1;
pub const FASTEST: f64 = 100.0;
/// Most of a day in frames. A clip of a thousand years from a stranger must not be walked through to its end.
pub(super) const LONGEST_LOOK: i64 = 2_000_000;

/// A point of a speed curve. `ease` shapes the way to the next one: Linear, Hold for a sudden change, or smooth.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Point {
    /// second in the source
    pub at: f64,
    pub v: f64,
    pub ease: Ease,
}

/// How fast the source is played at each of its moments. Because it sits on the source, cutting the clip does not
/// change it. Between two points the speed changes evenly in the time one watches, not in the source: that looks
/// natural and has a formula, so nothing has to be added up in small steps.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Ramp {
    /// in order, never empty
    pub points: Vec<Point>,
    /// the clip stays as long as it is and shows more or less of the source instead
    #[serde(default)]
    pub keep: bool,
}

/// a speed curve without a clip: where, from 0 to 1, how fast, and the way to the next point
pub type Bend = Vec<(f64, f64, Ease)>;

/// what is shown when a moment of the source lies between two of its frames
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Between {
    /// the frame before
    #[default]
    Repeat,
    /// both on top of each other
    Blend,
    /// everything is moved to where it was at that moment
    Flow,
}

/// how the sound of a clip gets to its speed
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pitch {
    /// normal speed, every sample as it is
    Plain,
    /// goes up and down with the speed, like on a tape
    Along,
    /// stays, the sound is put together anew
    Kept,
}

const READY: [(&str, &[(f64, f64)]); 9] = [
    ("Montage", &[(0.0, 1.0), (0.18, 5.0), (0.36, 0.5), (0.5, 0.5), (0.7, 5.0), (0.85, 0.7), (1.0, 1.0)]),
    ("Hero", &[(0.0, 3.0), (0.3, 3.0), (0.45, 0.5), (0.6, 0.5), (0.75, 3.0), (1.0, 3.0)]),
    ("Bullet", &[(0.0, 5.0), (0.42, 5.0), (0.47, 0.25), (0.53, 0.25), (0.58, 5.0), (1.0, 5.0)]),
    ("Jump in", &[(0.0, 0.5), (0.3, 0.5), (0.45, 6.0), (0.75, 6.0), (0.85, 1.0), (1.0, 1.0)]),
    ("Jump out", &[(0.0, 1.0), (0.15, 1.0), (0.25, 6.0), (0.55, 6.0), (0.7, 0.5), (1.0, 0.5)]),
    ("Flash in", &[(0.0, 8.0), (0.35, 8.0), (0.6, 1.0), (1.0, 1.0)]),
    ("Flash out", &[(0.0, 1.0), (0.4, 1.0), (0.65, 8.0), (1.0, 8.0)]),
    ("Ramp up", &[(0.0, 0.5), (0.25, 0.5), (0.75, 4.0), (1.0, 4.0)]),
    ("Ramp down", &[(0.0, 4.0), (0.25, 4.0), (0.75, 0.5), (1.0, 0.5)]),
];

impl Point {
    /// seconds until the next point is reached
    fn way(&self, next: &Point) -> f64 {
        let mean = if self.ease == Ease::Hold { self.v } else { (self.v + next.v) / 2.0 };
        (next.at - self.at) / mean
    }
    /// source seconds played `t` seconds after this point
    fn played(&self, next: &Point, t: f64) -> f64 {
        let all = self.way(next);
        let x = (t / all).clamp(0.0, 1.0);
        let turned = match self.ease {
            Ease::Hold => 0.0,
            Ease::Linear => x * x / 2.0,
            _ => x * x * x * (1.0 - x / 2.0),
        };
        self.v * t + (next.v - self.v) * all * turned
    }
}

impl Ramp {
    /// ready-made curves
    pub fn ready() -> Vec<(&'static str, Bend)> {
        let smooth = |p: &[(f64, f64)]| p.iter().map(|&(x, v)| (x, v, Ease::InOut)).collect();
        READY.iter().map(|(name, p)| (*name, smooth(p))).collect()
    }

    /// lay a curve over the part `from..to` of a source
    pub fn new(shape: &Bend, (from, to): (f64, f64), keep: bool) -> Ramp {
        let points = shape.iter().map(|&(x, v, ease)| Point { at: from + x * (to - from), v, ease }).collect();
        let mut r = Ramp { points, keep };
        r.tidy();
        r
    }

    /// the other way round, with the points outside the part left out
    pub fn shape(&self, (from, to): (f64, f64)) -> Bend {
        let wide = (to - from).max(1e-9);
        let mut s: Bend = self.points.iter().map(|p| ((p.at - from) / wide, p.v, p.ease)).filter(|p| (0.0..=1.0).contains(&p.0)).collect();
        if s.first().is_none_or(|p| p.0 > 1e-6) {
            s.insert(0, (0.0, self.speed(from), Ease::InOut));
        }
        if s[s.len() - 1].0 < 1.0 - 1e-6 {
            s.push((1.0, self.speed(to), Ease::InOut));
        }
        s
    }

    /// Numbers from a file or a mouse into the range the formulas can take.
    pub fn tidy(&mut self) {
        self.points.retain(|p| p.at.is_finite() && p.at.abs() <= 1e7 && p.v.is_finite());
        self.points.sort_by(|a, b| a.at.total_cmp(&b.at));
        self.points.dedup_by(|b, a| b.at - a.at < 1e-4);
        self.points.truncate(SPEEDS_MOST.most);
        for p in &mut self.points {
            p.v = p.v.clamp(SLOWEST, FASTEST);
            if !matches!(p.ease, Ease::Linear | Ease::Hold) {
                p.ease = Ease::InOut;
            }
        }
        if self.points.is_empty() {
            self.points.push(Point { at: 0.0, v: 1.0, ease: Ease::InOut });
        }
    }

    /// slowest and fastest point
    pub fn range(&self) -> (f64, f64) {
        self.points.iter().fold((f64::MAX, 0.0), |r, p| (r.0.min(p.v), r.1.max(p.v)))
    }

    /// The same with normal speed in between: neither the curve times the speed of the clip nor that speed alone may
    /// leave what a project file allows.
    pub(super) fn around(&self) -> (f64, f64) {
        let (low, high) = self.range();
        (low.min(1.0), high.max(1.0))
    }

    /// seconds from the first point to the source moment `at`
    fn time(&self, at: f64) -> f64 {
        let (first, last) = (self.points[0], self.points[self.points.len() - 1]);
        if at <= first.at {
            return (at - first.at) / first.v;
        }
        let mut before = 0.0;
        for w in self.points.windows(2) {
            let all = w[0].way(&w[1]);
            if at < w[1].at {
                let (mut lo, mut hi) = (0.0, all);
                for _ in 0..52 {
                    let mid = (lo + hi) / 2.0;
                    if w[0].at + w[0].played(&w[1], mid) < at { lo = mid } else { hi = mid }
                }
                return before + (lo + hi) / 2.0;
            }
            before += all;
        }
        before + (at - last.at) / last.v
    }

    /// source moment `t` seconds after the first point, and the speed there
    fn source(&self, mut t: f64) -> (f64, f64) {
        let (first, last) = (self.points[0], self.points[self.points.len() - 1]);
        if t <= 0.0 {
            return (first.at + t * first.v, first.v);
        }
        for w in self.points.windows(2) {
            let all = w[0].way(&w[1]);
            if t < all {
                let x = t / all;
                let turned = match w[0].ease {
                    Ease::Hold => 0.0,
                    Ease::Linear => x,
                    _ => x * x * (3.0 - 2.0 * x),
                };
                return (w[0].at + w[0].played(&w[1], t), w[0].v + (w[1].v - w[0].v) * turned);
            }
            t -= all;
        }
        (last.at + t * last.v, last.v)
    }

    /// speed at a moment of the source
    pub fn speed(&self, at: f64) -> f64 {
        self.source(self.time(at)).1
    }
}

/// Which moment of the source belongs to which moment of the timeline. This is the only place that knows. `k` and
/// `t` count frames from the start of the clip, the source is in seconds.
impl Clip {
    /// played by keyframes that say which moment of the source is shown
    pub fn remapped(&self) -> bool {
        self.params.get(&Param::Time).is_some_and(|a| !a.keys.is_empty())
    }

    /// played at anything but one steady speed
    pub fn bent(&self) -> bool {
        !self.freeze && (self.ramp.is_some() || self.remapped())
    }

    /// source second after playing forwards for `t` seconds from `src_in`
    pub(super) fn run(&self, t: f64) -> f64 {
        match &self.ramp {
            Some(r) => r.source(r.time(self.src_in) + t * self.speed).0,
            None => self.src_in + t * self.speed,
        }
    }

    /// the way back: seconds of playing from `src_in` to a source second
    pub fn run_to(&self, at: f64) -> f64 {
        match &self.ramp {
            Some(r) => (r.time(at) - r.time(self.src_in)) / self.speed,
            None => (at - self.src_in) / self.speed,
        }
    }

    /// The source at a moment between two frames as well, for sound and drawings. It can lie outside the file.
    pub fn moment(&self, t: f64, fps: Fps) -> f64 {
        let secs = |t: f64| t / fps.f64();
        match () {
            _ if self.freeze => self.src_in,
            _ if self.remapped() => self.src_in + self.get(Param::Time, t) as f64,
            _ if self.reverse => self.run(secs(self.len as f64 - t)),
            _ => self.run(secs(t)),
        }
    }

    /// The source second picture `k` shows. Backwards the last picture comes first, and each is seen from its start.
    pub fn source_at(&self, k: f64, fps: Fps) -> f64 {
        let back = self.reverse && !self.remapped() && !self.freeze;
        self.moment(if back { k + 1.0 } else { k }, fps)
    }

    /// The moment of the clip that shows a source second. None when there may be none or several.
    pub fn frame_at(&self, at: f64, fps: Fps) -> Option<f64> {
        if self.freeze || self.remapped() {
            return None;
        }
        let t = self.run_to(at) * fps.f64();
        Some(if self.reverse { self.len as f64 - t } else { t })
    }

    /// source seconds that pass in one second at `t`, below zero backwards
    pub fn rate(&self, t: f64, fps: Fps) -> f64 {
        const H: f64 = 0.01;
        (self.moment(t + H, fps) - self.moment(t - H, fps)) / (2.0 * H) * fps.f64()
    }

    pub fn pitch(&self) -> Pitch {
        match () {
            _ if self.speed == 1.0 && !self.bent() => Pitch::Plain,
            // The clock of another device is off by less than this. Nobody hears 1/20 of a semitone, and there is
            // nothing to put together.
            _ if self.tape || !self.bent() && (self.speed - 1.0).abs() < 0.003 => Pitch::Along,
            _ => Pitch::Kept,
        }
    }

    /// Where in the clip these seconds of the source come up, in frames, with the number of each. `at` is in order.
    /// With keyframes one can come several times, or never.
    pub fn when(&self, at: &[f64], fps: Fps) -> Vec<(usize, f64)> {
        let inside = |a: f64, b: f64| at.partition_point(|s| *s < a)..at.partition_point(|s| *s < b);
        if self.freeze {
            return vec![];
        }
        if !self.remapped() {
            // a little more on both sides, whoever asks may round
            let (a, b) = (self.moment(-1.0, fps), self.moment(self.len as f64 + 1.0, fps));
            return inside(a.min(b), a.max(b)).filter_map(|i| Some((i, self.frame_at(at[i], fps)?))).collect();
        }
        let mut out = vec![];
        let mut a = self.moment(0.0, fps);
        for k in 0..self.len.min(LONGEST_LOOK) {
            let b = self.moment(k as f64 + 1.0, fps);
            out.extend(inside(a.min(b), a.max(b)).map(|i| (i, k as f64 + (at[i] - a) / (b - a))));
            a = b;
        }
        out
    }

    /// show what comes `d` seconds later in the source, a curve stays where it is on the timeline
    pub fn move_source(&mut self, d: f64) {
        self.src_in += d;
        self.ramp.iter_mut().flat_map(|r| &mut r.points).for_each(|p| p.at += d);
    }

    /// Keyframes count from `src_in`, so a slip can push that before the start of the file while everything shown is
    /// inside it. Project files do not allow that, so the keyframes take over what is missing.
    pub(super) fn settle_source(&mut self) {
        let low = self.src_in.min(0.0);
        if self.remapped() && low < 0.0 && low > -1e7 {
            self.params.get_mut(&Param::Time).into_iter().flat_map(|a| &mut a.keys).for_each(|k| k.v += low as f32);
        }
        if low > -1e7 {
            self.src_in -= low;
        }
    }

    /// first and last second of the source the clip uses
    pub fn part(&self, fps: Fps) -> (f64, f64) {
        if self.remapped() && !self.freeze {
            let all = (0..=self.len.min(LONGEST_LOOK)).chain([self.len]).map(|k| self.moment(k as f64, fps));
            return all.fold((f64::MAX, f64::MIN), |r, s| (r.0.min(s), r.1.max(s)));
        }
        (self.src_in, if self.freeze { self.src_in } else { self.run(fps.secs(self.len)) })
    }

    /// change the direction
    pub fn turn_around(&mut self) {
        let len = self.len;
        // a marker on the first frame is on the last one then
        self.marks.iter_mut().for_each(|m| m.t = if m.t == 0 { len - 1 } else { len - m.t - m.len });
        self.retime(|w| w.t = len - w.t - w.len);
        match self.params.get_mut(&Param::Time) {
            Some(a) if !a.keys.is_empty() => {
                // each way between two keys is walked backwards, so its curve is turned too
                let mut keys: Vec<Key> = a.keys.iter().rev().map(|k| Key { t: len - k.t, ..*k }).collect();
                for i in 0..keys.len().saturating_sub(1) {
                    keys[i].ease = keys[i + 1].ease.mirrored();
                }
                a.keys = keys;
            }
            _ => self.reverse = !self.reverse,
        }
    }

    /// The way the source is played now, written as keyframes of the source moment: one at each point of a curve, and
    /// between them as few as it takes to stay within a few milliseconds.
    pub(super) fn time_keys(&self, fps: Fps) -> Anim {
        let at = |k: f64| self.source_at(k, fps) - self.src_in;
        let fit = |a: i64, b: i64| {
            let (x, wide) = (a as f64, (b - a) as f64);
            let (from, way) = (at(x), at(b as f64) - at(x));
            // slopes at both ends, 1 is a straight line
            let slope = |k: f64| (at(k + 0.01) - at(k)) / 0.01 * wide / way;
            let (s0, s1) = (slope(x) as f32, slope(b as f64 - 0.01) as f32);
            let good = |e: &Ease| (1..b - a).all(|k| (from + way * e.at((k as f64 / wide) as f32) as f64 - at(x + k as f64)).abs() < 0.008);
            [Ease::Linear, Ease::Bezier(1.0 / 3.0, s0 / 3.0, 2.0 / 3.0, 1.0 - s1 / 3.0)].into_iter().find(good)
        };
        let points = self.ramp.iter().flat_map(|r| &r.points).filter_map(|p| self.frame_at(p.at, fps)).map(|k| k.round() as i64);
        let mut stops: Vec<i64> = points.filter(|k| (1..self.len).contains(k)).chain([0, self.len]).collect();
        stops.sort();
        stops.dedup();
        let mut todo: Vec<(i64, i64)> = stops.windows(2).map(|w| (w[0], w[1])).rev().collect();
        let mut keys = vec![];
        while let Some((a, b)) = todo.pop() {
            match fit(a, b) {
                Some(ease) => keys.push(Key { t: a, v: at(a as f64) as f32, ease }),
                None => {
                    let mid = (a + b) / 2;
                    todo.extend([(mid, b), (a, mid)]);
                }
            }
        }
        keys.push(Key { t: self.len, v: at(self.len as f64) as f32, ease: Ease::Linear });
        Anim { v: 0.0, keys, after: After::Hold }
    }
}
