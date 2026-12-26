//! Finds the moments in a sound that are like one example picked by hand, e.g. every kick.
use crate::audio::*;
use crate::model::SR;
use std::sync::{Arc, LazyLock};

/// offsets in steps of `STEP` seconds from the hit
const AFTER: [i64; 4] = [0, 1, 2, 4];
const BEFORE: [i64; 3] = [-3, -2, -1];
const STEP: f64 = 0.01;
const SIZE: usize = AFTER.len() * BANDS;
pub const APART: f64 = 0.04;
const LEAST: f32 = 0.3;

/// how much of each tone starts at a moment
type Start = [f32; SIZE];

/// a sound that was looked through
pub struct Alike {
    pcm: Arc<Pcm>,
    even: [f32; BANDS],
    starts: Vec<f32>,
}

/// a place, and how alike it is, 1 is the same
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hit {
    pub at: f64,
    pub like: f32,
}

/// an example that is ready to be compared
struct Shape {
    tones: Start,
    counts: Start,
    size: f32,
}

impl Shape {
    fn new(tones: Start) -> Shape {
        let top = tones.iter().fold(1e-9f32, |a, v| a.max(*v));
        let counts = tones.map(|v| 0.1 + 0.9 * v / top);
        let size = tones.iter().zip(&counts).map(|(v, c)| v * v * c).sum();
        Shape { tones: std::array::from_fn(|i| tones[i] * counts[i]), counts, size }
    }
    /// How alike, and how loud compared to it
    fn like(&self, x: &Start) -> (f32, f32) {
        let (mut both, mut own) = (0f32, 1e-12f32);
        for i in 0..SIZE {
            both += x[i] * self.tones[i];
            own += x[i] * x[i] * self.counts[i];
        }
        (both / (own * self.size.max(1e-12)).sqrt(), both / self.size.max(1e-12))
    }
}

impl Alike {
    pub fn new(pcm: Arc<Pcm>) -> Alike {
        let bands = pcm.bands(true).expect("it was waited for");
        let mut even = [0f32; BANDS];
        for b in bands {
            even.iter_mut().zip(b).for_each(|(e, v)| *e += STRENGTH[*v as usize].powi(2));
        }
        let n = bands.len().max(1) as f32;
        let even = even.map(|e| ((e / n).sqrt() + 1e-6).powf(-1.1));
        let count = bands.len();
        let mut a = Alike { pcm, even, starts: vec![] };
        // only what is there at once, or a loud sound would seem to begin early
        a.starts = each(count, 2, |_, t| a.start(t as i64)[..2 * BANDS].iter().sum());
        a
    }

    fn start(&self, t: i64) -> Start {
        const NONE: [u8; BANDS] = [0; BANDS];
        let bands = self.pcm.bands(true).expect("it was waited for");
        let at = |d: i64| usize::try_from(t + d).ok().and_then(|t| bands.get(t)).unwrap_or(&NONE);
        let mut out = [0f32; SIZE];
        let before: [f32; BANDS] =
            std::array::from_fn(|b| BEFORE.iter().map(|d| STRENGTH[at(*d)[b] as usize]).sum::<f32>() / BEFORE.len() as f32);
        for (part, d) in out.chunks_mut(BANDS).zip(AFTER) {
            let now = at(d);
            for (b, o) in part.iter_mut().enumerate() {
                let more = STRENGTH[now[b] as usize] - before[b];
                if more > 0.0 {
                    *o = (more * self.even[b]).powf(0.7);
                }
            }
        }
        out
    }

    /// The sound that starts closest to `at`, a strong one from further away. None where it is quiet.
    pub fn near(&self, at: f64, reach: f64) -> Option<f64> {
        let (mid, wide) = (at / STEP, (reach / STEP).max(2.0));
        let range = (mid - wide).max(0.0) as usize..((mid + wide).max(0.0) as usize + 1).min(self.starts.len());
        let pull = |t: usize| self.starts[t] * (-4.5 * ((t as f64 - mid) / wide).powi(2)).exp() as f32;
        let top = |t: usize| {
            let get = |t: usize| self.starts.get(t).copied().unwrap_or(0.0);
            (1..3).all(|d| get(t) >= get(t.wrapping_sub(d)) && get(t) >= get(t + d))
        };
        let best = range.filter(|t| top(*t) && self.starts[*t] > 1.0).max_by(|a, b| pull(*a).total_cmp(&pull(*b)))?;
        Some(best as f64 * STEP)
    }

    /// The moment a sound begins that `near` has found, to a few milliseconds.
    pub fn exact(&self, at: f64) -> f64 {
        const FINE: usize = 512;
        const MS: i64 = SR / 1000;
        const AROUND: i64 = 25;
        const RISE: usize = 6;
        let s = self.pcm.samples();
        let mut l = Looker::new(FINE);
        let from = (at * SR as f64) as i64 - AROUND * MS;
        let looks: Vec<[f32; 15]> = (0..2 * AROUND + 1 + RISE as i64)
            .map(|k| {
                let mut m = [0f32; 171];
                l.look(|i| mono(s, from + k * MS + i as i64 - FINE as i64 / 2), &mut m);
                let edge = |b: usize| 170f32.powf(b as f32 / 15.0).round() as usize;
                std::array::from_fn(|b| m[edge(b)..edge(b + 1).max(edge(b) + 1)].iter().map(|v| v * v).sum::<f32>().powf(0.35))
            })
            .collect();
        let mean: [f32; 15] = std::array::from_fn(|b| looks.iter().map(|l| l[b]).sum::<f32>() / looks.len() as f32);
        let floor = mean.iter().fold(1e-6f32, |a, v| a.max(*v)) * 0.05;
        let rise = |k: usize| (0..15).map(|b| (looks[k + RISE][b] - looks[k][b]).max(0.0) / (mean[b] + floor)).sum::<f32>();
        let mid = AROUND as f32 - 3.0;
        let pull = |k: usize| rise(k) * (-0.5 * ((k as f32 - mid) / 15.0).powi(2)).exp();
        let best = (0..looks.len() - RISE).max_by(|a, b| pull(*a).total_cmp(&pull(*b))).unwrap_or(0);
        (at + (best as f64 + 3.0 - AROUND as f64) / 1000.0 + 0.001).max(0.0)
    }

    /// All that is a bit like one of `yes` between two moments, in order. What is more like one of `no` gets less.
    pub fn find(&self, yes: &[f64], no: &[f64], part: (f64, f64)) -> Vec<Hit> {
        let step = |at: f64| (at / STEP).round() as i64;
        // an example is taken from the strongest start within two steps
        let of = |at: f64| {
            let get = |t: i64| usize::try_from(t).ok().and_then(|t| self.starts.get(t)).copied().unwrap_or(0.0);
            (-2..=2).map(|d| step(at) + d).max_by(|a, b| get(*a).total_cmp(&get(*b))).unwrap()
        };
        let shape = |at: &f64| Shape::new(self.start(of(*at)));
        let (good, bad): (Vec<Shape>, Vec<Shape>) = (yes.iter().map(shape).collect(), no.iter().map(shape).collect());
        let from = step(part.0).max(0);
        let count = (step(part.1).min(self.starts.len() as i64) - from).max(0) as usize;
        let all: Vec<(f32, usize)> = each(count, 2, |_, i| {
            let x = self.start(from + i as i64);
            let like = |s: &Shape| Some(s.like(&x)).map_or(0.0, |(like, loud)| like * (loud / 0.4).min(1.0));
            let best = good.iter().map(like).enumerate().max_by(|a, b| a.1.total_cmp(&b.1));
            let Some((which, yes)) = best else { return (0.0, 0) };
            let no = bad.iter().map(|s| s.like(&x).0).fold(0.0, f32::max);
            (yes - 2.0 * (no - yes).max(0.0), which)
        });
        let get = |i: i64| usize::try_from(i).ok().and_then(|i| all.get(i)).map_or(0.0, |v| v.0);
        let reach = (APART / STEP) as i64;
        let top = |i: &i64| get(*i) > LEAST && (1..=reach).all(|d| get(*i) > get(i - d) && get(*i) >= get(i + d));
        let tops: Vec<i64> = (0..count as i64).filter(top).collect();
        let late: Vec<f64> = (0..yes.len())
            .map(|n| {
                let mut best: Vec<i64> = tops.iter().copied().filter(|i| all[*i as usize].1 == n).collect();
                best.sort_by(|a, b| get(*b).total_cmp(&get(*a)));
                let mut off: Vec<f64> = best.iter().take(15).map(|i| (from + i) as f64 * STEP).map(|at| self.exact(at) - at).collect();
                off.sort_by(f64::total_cmp);
                off.get(off.len() / 2).copied().unwrap_or(0.0)
            })
            .collect();
        let hits = tops.iter().map(|&i| {
            let (a, b, c) = (get(i - 1), get(i), get(i + 1));
            let between = if a - 2.0 * b + c < -1e-6 { (0.5 * (a - c) / (a - 2.0 * b + c)).clamp(-0.5, 0.5) } else { 0.0 };
            let at = ((from + i) as f64 + between as f64) * STEP + late[all[i as usize].1];
            Hit { at: at.max(0.0), like: b.clamp(0.0, 1.0) }
        });
        hits.collect()
    }

    pub fn pcm(&self) -> Arc<Pcm> {
        self.pcm.clone()
    }
}

/// the like value that splits meant hits from merely alike ones
pub fn border(hits: &[Hit]) -> f32 {
    let mut x: Vec<f64> = hits.iter().filter(|h| h.like > 0.45).map(|h| (h.like as f64).acos()).collect();
    if x.len() < 3 {
        return 0.6;
    }
    x.sort_by(f64::total_cmp);
    let (n, all) = (x.len() as f64, x.iter().sum::<f64>());
    let mut sum = 0.0;
    let mut best = (0.0, 0);
    for i in 0..x.len() - 1 {
        sum += x[i];
        let (k, rest) = (i as f64 + 1.0, n - i as f64 - 1.0);
        let apart = k * rest * (sum / k - (all - sum) / rest).powi(2);
        if apart > best.0 {
            best = (apart, i);
        }
    }
    (((x[best.1] + x[best.1 + 1]) / 2.0).cos() as f32).min(0.85)
}

/// maps a band byte to a wave height, not power
static STRENGTH: LazyLock<[f32; 256]> =
    LazyLock::new(|| std::array::from_fn(|i| if i == 0 { 0.0 } else { 10f32.powf((i as f32 / 255.0 - 1.0) * 4.8) }));
