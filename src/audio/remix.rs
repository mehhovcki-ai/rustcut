//! Makes music longer or shorter: looks for beats after which the music goes on alike, and jumps between
//! them until the length is right. The beginning and the end stay.
use crate::audio::beats::tones;
use crate::audio::*;
use crate::model::*;

/// at least this many beats are played between two jumps
const LEAST: usize = 8;
/// places every beat may jump to
const WAYS: usize = 6;
/// what a jump costs besides how it sounds
const JUMP: f32 = 0.05;

#[derive(Clone, PartialEq, Debug)]
pub struct Remix {
    /// from and to in seconds of the file, one after the other
    pub pieces: Vec<[f64; 2]>,
    /// how alike the worst joint is: 1 goes on as it was, 0 is like jumping anywhere
    pub alike: f32,
}

impl Remix {
    pub fn secs(&self) -> f64 {
        self.pieces.iter().map(|p| p[1] - p[0]).sum()
    }
}

/// the sound of the first and of the second half of a beat
type Look = [f32; 64];

fn far(a: &Look, b: &Look) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum()
}

/// Bring the part `a..b` seconds of a sound to `want` seconds. None when there are too few beats in it.
pub fn remix(s: &[[i16; 2]], beats: &Beats, (a, b): (f64, f64), want: f64) -> Option<Remix> {
    let b = b.min(s.len() as f64 / SR as f64);
    let inside: Vec<usize> = (0..beats.at.len()).filter(|&i| a <= beats.at[i] && beats.at[i] < b).collect();
    // piece i goes from beat i to beat i + 1
    let n = inside.len().checked_sub(1).filter(|n| *n >= 2 * LEAST + 2)?;
    let at: Vec<f64> = inside.iter().map(|&i| beats.at[i]).collect();
    let bar = (beats.bar as usize).max(1);

    let zero = (at[0] * SR as f64) as usize;
    let tones = tones(&s[zero..((at[n] * SR as f64) as usize).min(s.len())]);
    let mean = tones.iter().flatten().sum::<f32>() / (tones.len() * tones[0].len()) as f32;
    let looks: Vec<Look> = (0..n)
        .map(|i| {
            let step = |t: f64| (((t - at[0]) * 100.0).round() as usize).min(tones.len() - 1);
            let (from, to) = (step(at[i]), step(at[i + 1]));
            let mid = (from + to) / 2;
            std::array::from_fn(|k| {
                let part = if k < 32 { &tones[from..mid.max(from + 1)] } else { &tones[mid..to.max(mid + 1)] };
                (part.iter().map(|t| t[k % 32]).sum::<f32>() / part.len() as f32 / mean.max(1e-9)).sqrt()
            })
        })
        .collect();
    // how different two beats of this music usually are
    let usual = {
        let pairs = (0..n).map(|i| far(&looks[i], &looks[(i * 7 + n / 3) % n]));
        (pairs.sum::<f32>() / n as f32).max(1e-6)
    };
    // jumping from before beat i to beat j: what comes should sound like what would have come, and what was too
    let joint = |i: usize, j: usize| -> f32 {
        let mut sum = (0.0, 0.0);
        for (d, w) in [(-2i64, 0.5), (-1, 0.8), (0, 1.0), (1, 1.0), (2, 0.8), (3, 0.5)] {
            let get = |x: usize| usize::try_from(x as i64 + d).ok().and_then(|x| looks.get(x));
            if let (Some(a), Some(b)) = (get(i), get(j)) {
                sum = (sum.0 + w * far(a, b), sum.1 + w);
            }
        }
        (sum.0 / sum.1 / usual).sqrt()
    };
    let ways: Vec<Vec<(usize, f32)>> = (0..n)
        .map(|i| {
            let same = |j: &usize| inside[i] % bar == inside[*j] % bar && i.abs_diff(*j) >= LEAST && j + LEAST <= n;
            let mut to: Vec<(usize, f32)> = (0..n).filter(same).map(|j| (j, joint(i, j))).collect();
            to.sort_by(|a, b| a.1.total_cmp(&b.1));
            to.truncate(WAYS);
            to
        })
        .collect();

    // the cheapest way to be at a beat after so many
    let ends = (at[0] - a) + (b - at[n]);
    let beat = (at[n] - at[0]) / n as f64;
    let most = (((want - ends) / beat).round().max(2.0 * LEAST as f64) as usize + 4).min(20_000);
    let mut cost = vec![f32::INFINITY; (n + 1) * (most + 1)];
    // the beat a jump came from, or MAX for simply going on
    let mut from = vec![u32::MAX; cost.len()];
    let cell = |p: usize, k: usize| k * (n + 1) + p;
    cost[cell(LEAST, LEAST)] = 0.0;
    for k in LEAST..most {
        for p in 0..n {
            let c = cost[cell(p, k)];
            if c.is_infinite() {
                continue;
            }
            let next = cell(p + 1, k + 1);
            if c < cost[next] {
                (cost[next], from[next]) = (c, u32::MAX);
            }
            if k + LEAST > most {
                continue;
            }
            for &(j, d) in &ways[p] {
                // short loops get noticed
                let c = c + d * d + JUMP + if j < p { 1.0 / (p - j) as f32 } else { 0.0 };
                let next = cell(j + LEAST, k + LEAST);
                if c < cost[next] {
                    (cost[next], from[next]) = (c, p as u32);
                }
            }
        }
    }
    // the last beats have to come at the right time
    let wanted = ((want - ends) / beat).round().max(0.0) as usize;
    let mut best: Option<(f64, Remix)> = None;
    for k in wanted.saturating_sub(3).max(LEAST)..=(wanted + 3).min(most) {
        let c = cost[cell(n, k)];
        if c.is_infinite() {
            continue;
        }
        let (mut p, mut k) = (n, k);
        let mut jumps = vec![];
        while k > LEAST {
            let was = from[cell(p, k)];
            if was == u32::MAX {
                (p, k) = (p - 1, k - 1);
            } else {
                jumps.push((was as usize, p - LEAST));
                (p, k) = (was as usize, k - LEAST);
            }
        }
        jumps.reverse();
        let mut pieces = vec![];
        let (mut start, mut alike) = (a, 1f32);
        for (i, j) in jumps {
            alike = alike.min(1.0 - joint(i, j));
            pieces.push([start, at[i]]);
            start = at[j] + lag(s, at[i], at[j]);
        }
        pieces.push([start, b]);
        let r = Remix { pieces, alike: alike.max(0.0) };
        let miss = (r.secs() - want).abs() / beat;
        let value = c as f64 + miss * 0.5;
        if best.as_ref().is_none_or(|b| value < b.0) {
            best = Some((value, r));
        }
    }
    best.map(|b| b.1)
}

/// Found beats are a few ms off. How much later the sound at `b` has to start so its waves lie on those at `a`.
fn lag(s: &[[i16; 2]], a: f64, b: f64) -> f64 {
    const REACH: i64 = 200; // in steps of 4 samples, 17 ms
    let at = |t: f64| (t * SR as f64) as i64;
    let take = |from: i64, n: i64| -> Vec<f32> { (0..n).map(|i| (0..4).map(|k| mono(s, from + i * 4 + k)).sum()).collect() };
    let x = take(at(a) - 2400, 3000);
    let y = take(at(b) - 2400 - REACH * 4, 3000 + 2 * REACH);
    let size = |v: &[f32]| v.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
    let own = size(&x);
    let same = |d: i64| {
        let y = &y[d as usize..][..x.len()];
        x.iter().zip(y).map(|(a, b)| a * b).sum::<f32>() / own / size(y)
    };
    let (d, v) = (0..=2 * REACH).map(|d| (d, same(d))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    if v > 0.3 { (d - REACH) as f64 * 4.0 / SR as f64 } else { 0.0 }
}
