use crate::model::SR;
use std::sync::LazyLock;

/// samples from the middle of one grain to the next, 20 ms: long enough for a deep voice, short enough for a drum
const HOP: usize = 960;
/// how far a grain may be away from where it belongs, so that it fits to the one before
const REACH: f64 = 600.0;
/// the search first looks at sums of this many samples
const ROUGH: usize = 6;
/// zero crossings on each side of the filter between samples, and its steps between two of them
const WIDE: usize = 8;
const FINE: usize = 256;

static FILTER: LazyLock<Vec<f32>> = LazyLock::new(|| {
    let at = |x: f64| {
        let pi = std::f64::consts::PI;
        let window = 0.42 + 0.5 * (pi * x / WIDE as f64).cos() + 0.08 * (2.0 * pi * x / WIDE as f64).cos();
        if x == 0.0 { 1.0 } else { (pi * x).sin() / (pi * x) * window }
    };
    (0..=WIDE * FINE + 1).map(|i| if i >= WIDE * FINE { 0.0 } else { at(i as f64 / FINE as f64) as f32 }).collect()
});

/// A decoded sound with any number of channels. Outside of it there is silence.
#[derive(Clone, Copy)]
pub(super) struct Sound<'a> {
    pub all: &'a [i16],
    pub channels: usize,
}

impl<'a> Sound<'a> {
    /// all channels of one moment
    pub fn moment(&self, i: i64) -> Option<&'a [i16]> {
        let i = usize::try_from(i).ok()?.checked_mul(self.channels)?;
        self.all.get(i..i.checked_add(self.channels)?)
    }
    fn mono(&self, i: i64) -> f32 {
        self.moment(i).map_or(0.0, |v| v.iter().map(|v| *v as f32).sum())
    }

    /// The sound at a place between two samples, for every channel. `rate` is how many samples it moves on for each one
    /// that is heard: above one what would get too high is filtered out.
    pub fn read(&self, at: f64, rate: f64, into: &mut [f32]) {
        into.fill(0.0);
        let rate = rate.abs().max(1.0);
        if rate == 1.0 && at.fract() == 0.0 {
            if let Some(v) = self.moment(at as i64) {
                into.iter_mut().zip(v).for_each(|(o, v)| *o = *v as f32);
            }
            return;
        }
        // ponytail: at more than eight times the speed only every nth sample is looked at, a little of what is too high stays
        let step = (rate / 8.0).floor().max(1.0) as usize;
        let half = WIDE as f64 * rate;
        if at + half < 0.0 || at - half > (self.all.len() / self.channels) as f64 {
            return;
        }
        let mut all = 0f32;
        for i in ((at - half).ceil() as i64..=(at + half).floor() as i64).step_by(step) {
            let x = ((i as f64 - at).abs() / rate * FINE as f64) as f32;
            let n = x as usize;
            let w = FILTER[n] + (FILTER[n + 1] - FILTER[n]) * (x - n as f32);
            all += w;
            if let Some(v) = self.moment(i) {
                into.iter_mut().zip(v).for_each(|(o, v)| *o += *v as f32 * w);
            }
        }
        into.iter_mut().for_each(|o| *o /= all);
    }
}

/// a piece of the sound as it is, faded in and out around its middle
#[derive(Clone, Copy)]
struct Grain {
    /// where its middle is in the sound
    at: f64,
    /// 1 forwards, -1 backwards
    way: f64,
}

/// Plays a sound faster or slower without changing its pitch, also when the speed changes all the time.
///
/// What is heard is a chain of overlapping grains. As long as it does not get too far from where it should be, a grain
/// goes on exactly where the last one was, and nothing is changed at all. Then it jumps to a place that looks alike.
/// The start of a drum or a consonant is never cut and never played twice.
#[derive(Default)]
pub(super) struct Stretch {
    /// the number of the first of the two grains that sound now
    first: i64,
    grains: Option<[Grain; 2]>,
    next: i64,
    /// the last sudden start that was heard
    hit: Option<f64>,
}

impl Stretch {
    /// Samples `from..` as they are heard. `map` says which sample of the sound belongs to one that is heard, how many
    /// it moves on there comes from it too. Another `from` than the next one starts anew. All channels of `out` get the
    /// same grains, or a sound would wander between the speakers.
    pub fn fill(&mut self, pcm: Sound, from: i64, out: &mut [f32], map: impl Fn(f64) -> f64) {
        // halves of a cut clip count from other places, a rounding error between them must not lead to other grains
        let map = |x: f64| (map(x) * 64.0).round() / 64.0;
        let hop = HOP as i64;
        let n = pcm.channels;
        let mut other = vec![0f32; n];
        if self.next != from {
            (self.grains, self.hit) = (None, None);
        }
        self.next = from + (out.len() / n) as i64;
        for (i, o) in out.chunks_exact_mut(n).enumerate() {
            let x = from + i as i64;
            let n = x.div_euclid(hop);
            if self.grains.is_none() {
                let at = map((n * hop) as f64).round();
                let way = if map((n * hop + hop) as f64) < at { -1.0 } else { 1.0 };
                let a = Grain { at, way };
                (self.first, self.grains) = (n, Some([a, self.follow(pcm, a, n + 1, &map)]));
            }
            let [_, b] = self.grains.unwrap();
            if n != self.first {
                (self.first, self.grains) = (n, Some([b, self.follow(pcm, b, n + 1, &map)]));
            }
            let [a, b] = self.grains.unwrap();
            let t = (x - n * hop) as f64;
            pcm.read(a.at + a.way * t, 1.0, o);
            // the same place twice, no need to mix anything
            if a.at + a.way * hop as f64 == b.at && a.way == b.way {
                continue;
            }
            let w = 0.5 - 0.5 * (std::f32::consts::PI * t as f32 / hop as f32).cos();
            pcm.read(b.at + b.way * (t - hop as f64), 1.0, &mut other);
            o.iter_mut().zip(&other).for_each(|(a, b)| *a += (b - *a) * w);
        }
    }

    /// the grain number `n`, after `last`
    fn follow(&mut self, pcm: Sound, last: Grain, n: i64, map: &impl Fn(f64) -> f64) -> Grain {
        let hop = HOP as f64;
        let x = n as f64 * hop;
        let want = map(x);
        let speed = (map(x + hop / 2.0) - map(x - hop / 2.0)) / hop;
        let way = if speed.abs() < 1e-3 { last.way } else { speed.signum() };
        if way != last.way {
            self.hit = None;
            return Grain { at: want.round(), way };
        }
        let on = last.at + way * hop;
        let v = speed.abs().max(1e-3);
        // Playing slowly makes every millisecond off count more, but a jump needs room for one wave of a voice.
        let reach = (REACH * v).clamp(300.0, REACH);
        // seen from `want` in the direction it is played
        let ahead = |at: f64| (at - want) * way;
        let heard = self.hit.map_or(f64::MIN, ahead);
        // one that just started goes on undisturbed
        if (0.0..hop).contains(&(ahead(on) - heard)) && ahead(on).abs() < 3.0 * REACH * v.max(1.0) {
            return Grain { at: on, way };
        }
        let (mut low, mut high) = (-reach, reach);
        let from = (heard + 480.0).max(-hop);
        // as far as this grain and the next have to carry
        let step = ahead(map(x + hop)).max(1e-3 * hop);
        let far = step.clamp(hop, 8.0 * hop) + reach;
        if let Some(hit) = onset(pcm, want + way * from, way, far - from) {
            let due = ahead(hit) / step * hop;
            if due < hop {
                // it starts in the second half of this grain: have it there at the right moment
                self.hit = Some(hit);
                let at = hit - way * due.max(0.0);
                return Grain { at: self.alike(pcm, last, at, way, (-48.0, 48.0)), way };
            }
            // not yet
            high = high.min(ahead(hit) - hop);
            low = low.min(high - 2.0 * reach);
        }
        if ahead(on) >= low && ahead(on) <= high {
            return Grain { at: on, way };
        }
        // Not back to before a start that was heard already. When both ends pull, the next start wins.
        low = low.max(heard + hop).min(high - 96.0);
        high = high.max(low + 96.0).min(low.max(-reach) + 2.0 * REACH);
        Grain { at: self.alike(pcm, last, want, way, (low, high)), way }
    }

    /// The place around `want` whose lead in sounds most like what follows `last`, `low` to `high` samples further on.
    fn alike(&self, pcm: Sound, last: Grain, want: f64, way: f64, (low, high): (f64, f64)) -> f64 {
        let get = |at: i64| pcm.mono(at);
        let w = way as i64;
        let start = last.at.round() as i64;
        let rough = |from: i64, n: usize| -> Vec<f32> {
            (0..n).map(|i| (0..ROUGH).map(|j| get(from + w * (i * ROUGH + j) as i64)).sum()).collect()
        };
        const N: usize = HOP / ROUGH;
        let mine = rough(start, N);
        let steps = ((high - low) / ROUGH as f64) as usize;
        let first = (want + way * (low - HOP as f64)).round() as i64;
        let other = rough(first, N + steps + 1);
        // how alike, from -1 to 1, a little less for places further away
        let same = |a: &[f32], b: &[f32]| {
            let (ab, aa, bb) = a.iter().zip(b).fold((0f32, 0f32, 0f32), |s, (a, b)| (s.0 + a * b, s.1 + a * a, s.2 + b * b));
            ab / (aa * bb).sqrt().max(1.0)
        };
        let far = |i: usize| 0.02 * ((low + (i * ROUGH) as f64) / REACH).abs() as f32;
        let best = (0..=steps).map(|i| (same(&mine, &other[i..i + N]) - far(i), i)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
        // then every sample around it, and between them
        let mine: Vec<f32> = (0..HOP as i64).step_by(2).map(|i| get(start + w * i)).collect();
        let near = first + w * (best * ROUGH) as i64;
        let score = |d: i64| same(&mine, &(0..HOP as i64).step_by(2).map(|i| get(near + w * (d + i))).collect::<Vec<_>>());
        let r = ROUGH as i64;
        let all: Vec<f32> = (-r - 1..=r + 1).map(score).collect();
        let i = (1..all.len() - 1).max_by(|a, b| all[*a].total_cmp(&all[*b])).unwrap();
        let (a, b, c) = (all[i - 1], all[i], all[i + 1]);
        let bend = a - 2.0 * b + c;
        let part = if bend < -1e-9 { (0.5 * (a - c) / bend).clamp(-0.5, 0.5) } else { 0.0 };
        near as f64 + way * ((i as i64 - r - 1) as f64 + part as f64 + HOP as f64) + (last.at - start as f64)
    }
}

/// Where the sound suddenly gets loud on the next `len` samples from `at` on.
fn onset(pcm: Sound, at: f64, way: f64, len: f64) -> Option<f64> {
    const STEP: i64 = SR / 400;
    let power = |i: i64| {
        let from = at as i64 + way as i64 * i * STEP;
        let sum: f32 = (0..STEP)
            .step_by(2)
            .map(|j| pcm.moment(from + way as i64 * j).map_or(0.0, |v| v.iter().map(|v| (*v as f32).powi(2)).sum()))
            .sum();
        sum / STEP as f32
    };
    let mut before: Vec<f32> = (-4..0).map(power).collect();
    (0..(len / STEP as f64) as i64).find_map(|i| {
        let now = power(i);
        // four times as loud as the last 10 ms, and not just a whisper
        let sudden = now > 16.0 * before.iter().sum::<f32>() / 4.0 && now > 1e4;
        before.remove(0);
        before.push(now);
        sudden.then(|| at + way * (i * STEP) as f64)
    })
}
