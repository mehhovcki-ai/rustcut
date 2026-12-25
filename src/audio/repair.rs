//! Changes single frequencies for a moment, for what was painted on the spectrogram.
use crate::audio::*;
use crate::model::*;

/// frames before and after a hole that tell how to fill it
const AROUND: usize = 8;

/// the longest hole that is filled from before and after, longer ones take what lies above and below
const LONG: f64 = 6.0;

/// Change the samples in place. Everything outside the area and half a window around it stays bit for bit.
pub(super) fn repair(s: &mut [[i16; 2]], r: &Repair) {
    let (from, to) = r.area.time();
    let sr = SR as f64;
    // short sounds need a short window, or the change spreads
    let n = (((to - from) * sr).max(1.0) as usize).next_power_of_two().clamp(512, 4096);
    let hop = n / 4;
    let reach = (n as f64 * 3.0 / 8.0) / sr;
    let first = ((from - reach) * sr / hop as f64).ceil() as i64;
    let last = ((to + reach) * sr / hop as f64).floor().min((s.len() / hop + 4) as f64) as i64;
    let first = first.max(-3);
    if last < first {
        return;
    }
    let filled = matches!(r.cure, Cure::Fill) && to - from <= LONG;
    let more = if filled { AROUND as i64 + 1 } else { 0 };
    let (fft, window) = (Fft::new(n), hann(n));
    let half = n / 2;
    // a sound that starts or ends inside of a frame: it counts when any part of its time does
    let mask = |frame: i64| -> Vec<f32> {
        let t = (frame * hop as i64) as f64 / sr;
        let near = [t.clamp(from, to), (t - reach).clamp(from, to), (t + reach).clamp(from, to)];
        let near: Vec<f64> = near.into_iter().filter(|x| (x - t).abs() <= reach * 1.01).collect();
        let bin = sr / n as f64;
        let hz = |k: usize| near.iter().map(|t| r.area.at(*t, k as f64 * bin)).fold(0f32, f32::max);
        let own: Vec<f32> = (0..=half).map(hz).collect();
        // a tone reaches into the bins next to its own
        (0..=half).map(|k| own[k.saturating_sub(1)..=(k + 1).min(half)].iter().fold(0f32, |a, b| a.max(*b))).collect()
    };
    let read = |s: &[[i16; 2]], frame: i64| -> Vec<C> {
        let at = frame * hop as i64 - half as i64;
        let mut a: Vec<C> = window
            .iter()
            .enumerate()
            .map(|(i, w)| usize::try_from(at + i as i64).ok().and_then(|i| s.get(i)).map_or([0.0; 2], |v| v.map(|v| v as f32 * w)))
            .collect();
        fft.run(&mut a);
        a
    };

    // both channels go through one transform, as its real and imaginary part
    let holes = if filled {
        fill(&(first - more..=last + more).map(|f| read(s, f)).collect::<Vec<_>>(), more as usize, &mask, first)
    } else {
        vec![]
    };

    // the difference to the sound that was there, so what is not touched stays exactly as it was
    let mut diff = vec![[0f32; 2]; n];
    let mut frame = first;
    while frame <= last {
        let old = read(s, frame);
        let m = mask(frame);
        let new = match holes.get((frame - first) as usize) {
            Some(h) => h.clone(),
            None => {
                let gain = gains(&old, &m, r.cure);
                (0..n).map(|k| old[k].map(|v| v * gain[k.min(n - k)])).collect()
            }
        };
        let mut d: Vec<C> = (0..n).map(|k| [new[k][0] - old[k][0], new[k][1] - old[k][1]]).collect();
        fft.back(&mut d);
        // the squares of windows a quarter apart add up to 1.5
        diff.iter_mut().zip(d.iter().zip(&window)).for_each(|(o, (d, w))| *o = [o[0] + d[0] * w / 1.5, o[1] + d[1] * w / 1.5]);
        let done = if frame == last { n } else { hop };
        let at = frame * hop as i64 - half as i64;
        for (i, d) in diff[..done].iter().enumerate() {
            if let Some(v) = usize::try_from(at + i as i64).ok().and_then(|i| s.get_mut(i)) {
                *v = [0, 1].map(|c| (v[c] as f32 + d[c]).round() as i16);
            }
        }
        diff.copy_within(done.min(n - 1).., 0);
        let left = n - done;
        diff[left..].fill([0.0; 2]);
        frame += 1;
    }
}

/// how much every bin keeps
fn gains(x: &[C], mask: &[f32], cure: Cure) -> Vec<f32> {
    let to = match cure {
        Cure::Lower(db) => from_db(db),
        Cure::Remove => 0.0,
        Cure::Fill => {
            // as loud as what lies above and below
            let n = x.len();
            let size = |k: usize| x[k][0].hypot(x[k][1]).max(x[(n - k) % n][0].hypot(x[(n - k) % n][1]));
            let (Some(a), Some(b)) = (mask.iter().position(|m| *m > 0.0), mask.iter().rposition(|m| *m > 0.0)) else {
                return vec![1.0; mask.len()];
            };
            let mean = |from: usize, to: usize| {
                let r = from..to.min(mask.len());
                (!r.is_empty()).then(|| r.clone().map(size).sum::<f32>() / r.len() as f32)
            };
            let sides = [mean(a.saturating_sub(4), a), mean(b + 1, b + 5)];
            let (low, high) = (sides[0].or(sides[1]).unwrap_or(0.0), sides[1].or(sides[0]).unwrap_or(0.0));
            return (0..mask.len())
                .map(|k| {
                    let t = (k as f32 - a as f32) / (b - a).max(1) as f32;
                    let want = low + (high - low) * t.clamp(0.0, 1.0);
                    1.0 + (((want / size(k).max(1e-9)).min(1.0)) - 1.0) * mask[k]
                })
                .collect();
        }
    };
    mask.iter().map(|m| 1.0 + (to - 1.0) * m).collect()
}

/// Every frame of a hole, made from what is before and after it. `x` has `more` extra frames on both sides.
fn fill(x: &[Vec<C>], more: usize, mask: &impl Fn(i64) -> Vec<f32>, first: i64) -> Vec<Vec<C>> {
    let n = x[0].len();
    let count = x.len() - 2 * more;
    let masks: Vec<Vec<f32>> = (0..count).map(|i| mask(first + i as i64)).collect();
    let mut out: Vec<Vec<C>> = x[more..more + count].to_vec();
    // apart again: left is the even part, right the odd one
    let split = |f: usize, k: usize| -> [C; 2] {
        let (a, b) = (x[f][k], x[f][(n - k) % n]);
        [[(a[0] + b[0]) / 2.0, (a[1] - b[1]) / 2.0], [(a[1] + b[1]) / 2.0, (b[0] - a[0]) / 2.0]]
    };
    for k in 0..=n / 2 {
        let mut i = 0;
        while i < count {
            if masks[i][k] == 0.0 {
                i += 1;
                continue;
            }
            let end = (i..count).find(|&j| masks[j][k] == 0.0).unwrap_or(count);
            // frames outside of the hole, counted in `x`
            let (l, r) = (i + more, end + more);
            let mut turn = [None::<f32>; 2];
            for f in i..end {
                let s = masks[f][k];
                // mirrored at the edges, so noise stays noise
                let (a, b) = (l - 1 - (f - i) % (AROUND - 1), (r + (end - 1 - f) % (AROUND - 1)).min(x.len() - 1));
                let t = (f - i + 1) as f32 / (end - i + 1) as f32;
                let (va, vb, before) = (split(a, k), split(b, k), split(a - 1, k));
                let start = split(l - 1, k);
                let old = split(f + more, k);
                let new: [C; 2] = [0, 1].map(|c| {
                    let size = |v: C| v[0].hypot(v[1]).max(1e-6);
                    let phase = |v: C| v[1].atan2(v[0]);
                    let m = size(va[c]).powf(1.0 - t) * size(vb[c]).powf(t);
                    // a tone goes on turning as fast as it did
                    let p = turn[c].unwrap_or(phase(start[c])) + phase(va[c]) - phase(before[c]);
                    turn[c] = Some(p);
                    let y = [m * p.cos(), m * p.sin()];
                    [0, 1].map(|j| old[c][j] + (y[j] - old[c][j]) * s)
                });
                let [l, r] = new;
                out[f][k] = [l[0] - r[1], l[1] + r[0]];
                if k > 0 && k < n / 2 {
                    out[f][n - k] = [l[0] + r[1], r[0] - l[1]];
                }
            }
            i = end;
        }
    }
    out
}
