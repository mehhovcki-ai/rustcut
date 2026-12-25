//! Finds the beats of music: how much new sound starts at every moment, how fast that repeats, and the
//! chain of moments that fits both best (dynamic programming after Ellis, 2007).
use crate::audio::*;
use crate::model::*;

/// moments per second
const RATE: f32 = 100.0;
const HOP: usize = SR as usize / 100;
/// at half the sample rate, a window of 43 ms
const SIZE: usize = 1024;
const TONES: usize = 32;
/// beats per minute that are looked for, and how fine
const SLOW: f32 = 50.0;
const FAST: f32 = 210.0;
const TEMPOS: usize = 72;

/// What starts when in a sound, kept to follow taps without going through the file again.
pub struct Onsets {
    /// new sound of any kind
    any: Vec<f32>,
    /// the same, but loud sounds count for more
    loud: Vec<f32>,
    /// only the bass
    low: Vec<f32>,
    /// the strength of each tone, for comparing places
    pub(super) tones: Vec<[f32; TONES]>,
}

pub(super) fn tones(s: &[[i16; 2]]) -> Vec<[f32; TONES]> {
    let bin = SR as f32 / 2.0 / SIZE as f32;
    let edge = |b: usize| 40.0 * 250f32.powf(b as f32 / TONES as f32) / bin;
    let edges: Vec<(usize, usize)> =
        (0..TONES).map(|b| (edge(b) as usize, (edge(b + 1).ceil() as usize).max(edge(b) as usize + 1))).collect();
    each(s.len().div_ceil(HOP), SIZE, |l, i| {
        let mut m = [0f32; SIZE / 2];
        let at = (i * HOP) as i64 - SIZE as i64;
        l.look(|i| (mono(s, at + 2 * i as i64) + mono(s, at + 2 * i as i64 + 1)) / 2.0, &mut m);
        std::array::from_fn(|b| m[edges[b].0..edges[b].1].iter().map(|v| v * v).sum::<f32>().sqrt())
    })
}

impl Onsets {
    pub fn new(s: &[[i16; 2]]) -> Onsets {
        let tones = tones(s);
        let mean = tones.iter().flatten().sum::<f32>() / (tones.len() * TONES).max(1) as f32;
        let k = 10.0 / mean.max(1e-7);
        let new = |shape: &dyn Fn(f32) -> f32, bands: std::ops::Range<usize>| -> Vec<f32> {
            let raw: Vec<f32> = (0..tones.len())
                .map(|t| {
                    let old = &tones[t.saturating_sub(1)];
                    bands.clone().map(|b| (shape(tones[t][b] * k) - shape(old[b] * k)).max(0.0)).sum()
                })
                .collect();
            level(&smooth(&raw))
        };
        let log = |v: f32| (1.0 + v).ln();
        Onsets { any: new(&log, 0..TONES), loud: new(&f32::sqrt, 0..TONES), low: new(&f32::sqrt, 0..7), tones }
    }
}

fn smooth(x: &[f32]) -> Vec<f32> {
    let at = |i: i64| usize::try_from(i).ok().and_then(|i| x.get(i)).copied().unwrap_or(0.0);
    let w = [0.4, 0.25, 0.05];
    (0..x.len() as i64).map(|i| w[0] * at(i) + w[1] * (at(i - 1) + at(i + 1)) + w[2] * (at(i - 2) + at(i + 2))).collect()
}

/// without what is always there, and as strong in quiet parts as in loud ones
fn level(x: &[f32]) -> Vec<f32> {
    let around = |x: &[f32], r: usize| -> Vec<f32> {
        let mut sum = vec![0f64; x.len() + 1];
        x.iter().enumerate().for_each(|(i, v)| sum[i + 1] = sum[i] + *v as f64);
        (0..x.len())
            .map(|i| (i.saturating_sub(r), (i + r + 1).min(x.len())))
            .map(|(a, b)| ((sum[b] - sum[a]) / (b - a) as f64) as f32)
            .collect()
    };
    let mean = around(x, 40);
    let mut y: Vec<f32> = x.iter().zip(mean).map(|(x, m)| (x - m).max(0.0)).collect();
    let power = around(&y.iter().map(|v| v * v).collect::<Vec<_>>(), 400);
    let all = (power.iter().sum::<f32>() / power.len().max(1) as f32).sqrt();
    y.iter_mut().zip(power).for_each(|(v, p)| *v /= p.sqrt().max(all * 0.2).max(1e-9));
    y
}

fn tempo(i: usize) -> f32 {
    SLOW * (FAST / SLOW).powf(i as f32 / (TEMPOS - 1) as f32)
}

/// The time between beats in moments, for every second of the sound.
fn periods(x: &[f32]) -> Vec<f32> {
    // eight seconds tell a tempo, and it can be another one later on
    const WIDE: usize = 800;
    let seconds = x.len().div_ceil(RATE as usize).max(1);
    let window = hann(WIDE);
    let longest = (RATE * 60.0 / SLOW * 4.0) as usize + 2;
    let score = |second: usize| -> [f32; TEMPOS] {
        // shifted inwards at both ends, half a window tells little
        let at = (second * RATE as usize).min(x.len().saturating_sub(WIDE / 2)).max(WIDE / 2) - WIDE / 2;
        let part: Vec<f32> = window.iter().enumerate().map(|(i, w)| x.get(at + i).copied().unwrap_or(0.0) * w.sqrt()).collect();
        let mean = part.iter().sum::<f32>() / WIDE as f32;
        let part: Vec<f32> = part.iter().map(|v| v - mean).collect();
        let same = |lag: usize| part[..WIDE - lag].iter().zip(&part[lag..]).map(|(a, b)| a * b).sum::<f32>();
        let whole = same(0).max(1e-6);
        let r: Vec<f32> = (0..=longest).map(|l| same(l) / whole).collect();
        std::array::from_fn(|i| {
            let p = RATE * 60.0 / tempo(i);
            let at = |k: f32| {
                let (j, f) = ((p * k) as usize, (p * k).fract());
                r[j] * (1.0 - f) + r[j + 1] * f
            };
            // people hear a beat most easily at 120
            let far = (tempo(i) / 120.0).log2();
            (at(1.0) + 0.8 * at(2.0) + 0.3 * at(3.0) + 0.6 * at(4.0)) * (-0.5 * far * far).exp()
        })
    };
    let scores: Vec<[f32; TEMPOS]> = (0..seconds).map(score).collect();
    // the best path: the tempo may drift a little, or jump once in a while
    let mut best = scores[0];
    let mut from: Vec<[usize; TEMPOS]> = vec![];
    for s in &scores[1..] {
        let (top, value) = (0..TEMPOS).map(|i| (i, best[i])).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        let mut row = [0; TEMPOS];
        let mut next = [0f32; TEMPOS];
        for i in 0..TEMPOS {
            let near = (i.saturating_sub(3)..(i + 4).min(TEMPOS)).map(|j| (j, best[j] - 0.15 * i.abs_diff(j) as f32));
            let (j, v) = near.chain([(top, value - 1.5)]).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
            (row[i], next[i]) = (j, v + s[i]);
        }
        from.push(row);
        best = next;
    }
    let mut i = (0..TEMPOS).max_by(|a, b| best[*a].total_cmp(&best[*b])).unwrap();
    let mut path = vec![i];
    for row in from.iter().rev() {
        i = row[i];
        path.push(i);
    }
    path.iter().rev().map(|i| RATE * 60.0 / tempo(*i)).collect()
}

/// the chain of moments with the most new sound whose gaps are close to the tempo
fn chain(x: &[f32], period: &dyn Fn(usize) -> f32) -> Vec<usize> {
    const TIGHT: f32 = 120.0;
    let mut sum: Vec<f32> = vec![0.0; x.len()];
    let mut from: Vec<usize> = vec![usize::MAX; x.len()];
    for t in 0..x.len() {
        let p = period(t);
        let (near, far) = ((p * 0.6) as usize, (p * 1.6) as usize);
        let mut best = (0.0, usize::MAX);
        for d in near.max(1)..=far.min(t) {
            let off = (d as f32 / p).ln();
            let v = sum[t - d] - TIGHT * off * off;
            if v > best.0 {
                best = (v, t - d);
            }
        }
        (sum[t], from[t]) = (x[t] + best.0, best.1);
    }
    let Some(last) = x.len().checked_sub(1) else { return vec![] };
    let tail = (period(last) * 1.2) as usize;
    let mut t = (last.saturating_sub(tail)..=last).max_by(|a, b| sum[*a].total_cmp(&sum[*b])).unwrap();
    let mut out = vec![t];
    while from[t] != usize::MAX {
        t = from[t];
        out.push(t);
    }
    out.reverse();
    out
}

fn mean(x: impl Iterator<Item = f32>) -> f32 {
    let (s, n) = x.fold((0.0, 0), |(s, n), v| (s + v, n + 1));
    s / n.max(1) as f32
}

/// the strongest value next to a moment
fn near(x: &[f32], t: usize) -> f32 {
    x[t.saturating_sub(3).min(x.len())..(t + 4).min(x.len())].iter().fold(0.0, |a, b| a.max(*b))
}

/// The beats of a sound and how sure that is, 0 to 1. Below 0.5 it is probably not music.
pub fn find_beats(o: &Onsets) -> Option<(Beats, f32)> {
    if o.any.len() < 300 {
        return None; // three seconds
    }
    let mut p = periods(&o.any);
    let follow = |p: &[f32]| chain(&o.any, &|t| p[(t / RATE as usize).min(p.len() - 1)]);
    let mut at = follow(&p);
    // The right speed among twice and half of it: a beat is followed by something nearly as strong, and
    // there is less between two of them.
    for _ in 0..2 {
        let bpm = 60.0 * RATE / p[p.len() / 2];
        let hit = |t: usize| near(&o.loud, t);
        let on = mean(at.iter().map(|t| hit(*t)));
        let between = mean(at.windows(2).map(|w| hit((w[0] + w[1]) / 2)));
        let odd = mean(at.iter().skip(1).step_by(2).map(|t| hit(*t)));
        let even = mean(at.iter().step_by(2).map(|t| hit(*t)));
        let k = if between > 0.6 * on && bpm < 100.0 {
            0.5
        } else if odd.min(even) < 0.45 * odd.max(even) && bpm > 90.0 {
            2.0
        } else {
            break;
        };
        p.iter_mut().for_each(|p| *p *= k);
        at = follow(&p);
    }
    finish(o, at)
}

/// Beats at the speed someone tapped, moved to where the music has them. `taps` are seconds.
pub fn tapped(o: &Onsets, taps: &[f64], dur: f64) -> Option<Beats> {
    let mut gaps: Vec<f64> = taps.windows(2).map(|w| w[1] - w[0]).filter(|g| (0.2..3.0).contains(g)).collect();
    if gaps.len() < 2 {
        return None;
    }
    // straight line through all taps, a single gap is off by some 30 ms
    gaps.sort_by(f64::total_cmp);
    let rough = gaps[gaps.len() / 2];
    let mut n = 0.0;
    let mut points = vec![(0.0, taps[0])];
    for w in taps.windows(2) {
        n += ((w[1] - w[0]) / rough).round().max(1.0);
        points.push((n, w[1]));
    }
    let k = points.len() as f64;
    let (mx, my) = (points.iter().map(|p| p.0).sum::<f64>() / k, points.iter().map(|p| p.1).sum::<f64>() / k);
    let step = points.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / points.iter().map(|p| (p.0 - mx).powi(2)).sum::<f64>();
    let zero = my - mx * step;
    // where the taps say a beat is counts as new sound too
    let mut x = o.any.clone();
    let steady = |i: i64| zero + i as f64 * step;
    let range = (-zero / step).ceil() as i64..=((dur - zero) / step).floor() as i64;
    for i in 0..=n as i64 {
        for d in -4i64..=4 {
            if let Some(v) = usize::try_from((steady(i) * RATE as f64).round() as i64 + d).ok().and_then(|t| x.get_mut(t)) {
                *v += 6.0 * (1.0 - d.abs() as f32 / 5.0);
            }
        }
    }
    let at = chain(&x, &|_| (step * RATE as f64) as f32);
    match finish(o, at).filter(|(b, sure)| *sure > 0.5 && b.bpm().is_some_and(|b| (b * step / 60.0 - 1.0).abs() < 0.06)) {
        Some((b, _)) => Some(b),
        // nothing to hold on to in the music, so exactly what was tapped
        None => Some(Beats { at: range.map(steady).collect(), ..Default::default() }),
    }
}

/// exact times, bars, and how well it fits
fn finish(o: &Onsets, mut at: Vec<usize>) -> Option<(Beats, f32)> {
    // nothing beats before the music starts or after it ends
    let strong = |t: &usize| near(&o.any, *t) > 0.5;
    while at.last().is_some_and(|t| !strong(t)) {
        at.pop();
    }
    let first = at.iter().position(strong)?;
    at.drain(..first);
    if at.len() < 4 {
        return None;
    }
    let (on, all) = (mean(at.iter().map(|t| near(&o.any, *t))), mean((3..o.any.len()).step_by(7).map(|t| near(&o.any, t))));
    let sure = ((on / all.max(1e-6) - 1.0) / 1.5).clamp(0.0, 1.0);
    let time = |t: &usize| {
        // the top of the curve through the three highest points around it
        let top = (t.saturating_sub(3)..(t + 4).min(o.any.len())).max_by(|a, b| o.any[*a].total_cmp(&o.any[*b])).unwrap();
        let top = if o.any[top] > 0.5 { top } else { *t };
        let get = |i: usize| o.any.get(i).copied().unwrap_or(0.0);
        let (a, b, c) = (get(top.wrapping_sub(1)), get(top), get(top + 1));
        let d = if a - 2.0 * b + c < -1e-6 { 0.5 * (a - c) / (a - 2.0 * b + c) } else { 0.0 };
        (((top as f32 + d.clamp(-0.5, 0.5)) / RATE) as f64 + LATE).max(0.0)
    };
    let mut b = Beats { at: at.iter().map(time).collect(), bar: 0, first: 0 };
    b.at.dedup_by(|b, a| *b - *a < 0.05);
    if b.at.len() == at.len() {
        (b.bar, b.first) = bars(o, &at);
    }
    Some((b, sure))
}

/// the window sees a sound a little before it starts, measured with known songs
const LATE: f64 = 0.005;

/// Beats per bar and the first beat that starts one: there the bass comes in and the chords change. (0, 0) when that
/// does not stand out.
fn bars(o: &Onsets, at: &[usize]) -> (u8, u8) {
    let n = at.len();
    if n < 24 {
        return (0, 0);
    }
    let sound = |i: usize| -> [f32; TONES] {
        let end = at.get(i + 1).copied().unwrap_or(o.tones.len()).max(at[i] + 1);
        // without the hit itself, that is in `low`
        let part = &o.tones[(at[i] + (end - at[i]) / 3).min(end - 1)..end];
        let v: [f32; TONES] = std::array::from_fn(|b| mean(part.iter().map(|t| t[b])).sqrt());
        let size = v.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
        v.map(|x| x / size)
    };
    let sounds: Vec<_> = (0..n).map(sound).collect();
    let change =
        |i: usize| if i == 0 { 0.0 } else { sounds[i].iter().zip(&sounds[i - 1]).map(|(a, b)| (a - b).powi(2)).sum::<f32>().sqrt() };
    let even = |x: Vec<f32>| {
        let m = mean(x.iter().copied());
        let s = mean(x.iter().map(|v| (v - m).powi(2))).sqrt().max(1e-6);
        x.into_iter().map(|v| ((v - m) / s).clamp(-2.0, 2.0)).collect::<Vec<_>>()
    };
    let (bass, chords) = (even(at.iter().map(|t| near(&o.low, *t)).collect()), even((0..n).map(change).collect()));
    let x: Vec<f32> = bass.iter().zip(chords).map(|(a, b)| a + b).collect();
    let mut all = vec![];
    for bar in [3usize, 4] {
        for first in 0..bar {
            let own: Vec<f32> = x.iter().skip(first).step_by(bar).copied().collect();
            let m = mean(own.iter().copied());
            let spread = mean(own.iter().map(|v| (v - m).powi(2))).sqrt().max(0.3);
            all.push((m / spread * (own.len() as f32).sqrt(), m, bar as u8, first as u8));
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (best, second) = (all[0], all.iter().find(|x| x.2 == all[0].2 && x.3 != all[0].3).unwrap());
    if best.0 > 4.0 && best.1 - second.1 > 0.4 { (best.2, best.3) } else { (0, 0) }
}
