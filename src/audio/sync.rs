//! Finds how far apart two recordings of the same moment started. First roughly, by when it is loud and when
//! quiet, over the whole length. Then exactly, by comparing the waves in many short places. Those also show
//! whether one clock ran faster than the other.
use crate::audio::*;
use crate::model::*;

/// samples per step of the rough comparison, 10 ms
const HOP: usize = SR as usize / 100;
/// steps in one stretch that is looked for in the other recording, 5 minutes. Short enough that clocks which
/// drift apart do not blur it.
const PIECE: usize = 30_000;
/// samples of one exact comparison, 1.4 s
const EXACT: usize = 1 << 16;
/// clocks that are further off than this do not exist, parts per million
const WORST: f64 = 500.0;
const SURE: f32 = 0.5;
const APART: f64 = 0.02;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Match {
    /// second 0 of the second recording is this second of the first
    pub offset: f64,
    /// parts per million the second one has to be played faster to stay in step
    pub drift: f64,
    pub sure: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lost {
    Nowhere,
    Twice,
}

impl Match {
    pub const SAME: Match = Match { offset: 0.0, drift: 0.0, sure: 1.0 };

    /// which second of the first recording is second `t` of the second one
    pub fn at(&self, t: f64) -> f64 {
        self.offset + t / (1.0 + self.drift * 1e-6)
    }
    /// this one is the place of a recording, `next` that of another one in it
    fn then(&self, next: &Match) -> Match {
        let drift = ((1.0 + self.drift * 1e-6) * (1.0 + next.drift * 1e-6) - 1.0) * 1e6;
        Match { offset: self.at(next.offset), drift, sure: self.sure.min(next.sure) }
    }
    /// both put a recording of this length to the same place
    fn agrees(&self, o: &Match, secs: f64, by: f64) -> bool {
        [0.0, secs].iter().all(|t| (self.at(*t) - o.at(*t)).abs() <= by)
    }
}

/// How loud it gets every 10 ms, without how loud it is in general.
fn shape(s: &[[i16; 2]]) -> Vec<f32> {
    let mut old = 0.0;
    let loud: Vec<f32> = s
        .chunks(HOP)
        .map(|c| {
            let mut sum = 0f32;
            for v in c {
                // rumble and hum are in every recording and say nothing
                let x = v[0] as f32 + v[1] as f32;
                sum += (x - old).abs();
                old = x;
            }
            (sum / c.len() as f32 + 4.0).ln()
        })
        .collect();
    let mut sum = vec![0f64; loud.len() + 1];
    loud.iter().enumerate().for_each(|(i, v)| sum[i + 1] = sum[i] + *v as f64);
    (0..loud.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(100), (i + 101).min(loud.len()));
            loud[i] - ((sum[b] - sum[a]) / (b - a) as f64) as f32
        })
        .collect()
}

/// Where every recording is in the time of `sounds[first]`, or why nobody can say. Cameras that never ran at the same moment find
/// each other through one that did, a recorder for example that ran all the time.
pub fn sync_all(sounds: &[&[[i16; 2]]], first: usize) -> Vec<Result<Match, Lost>> {
    let shapes = each(sounds.len(), 2, |_, i| shape(sounds[i]));
    let secs = |i: usize| sounds[i].len() as f64 / SR as f64;
    let mut out = vec![Err(Lost::Nowhere); sounds.len()];
    out[first] = Ok(Match::SAME);
    let mut new = vec![first];
    while !new.is_empty() {
        let rest: Vec<usize> = (0..sounds.len()).filter(|i| out[*i] == Err(Lost::Nowhere)).collect();
        let pairs: Vec<(usize, usize)> = rest.iter().flat_map(|i| new.iter().map(|by| (*i, *by))).collect();
        let found = each(pairs.len(), 2, |_, n| {
            let (i, by) = pairs[n];
            find((sounds[by], &shapes[by]), (sounds[i], &shapes[i])).map(|m| out[by].unwrap().then(&m))
        });
        new.clear();
        for i in rest {
            let ways = || pairs.iter().zip(&found).filter(|(p, _)| p.0 == i).map(|(_, f)| *f);
            let best = ways().flatten().max_by(|a, b| a.sure.total_cmp(&b.sure));
            // one of those in between has a hole, or the same thing happened twice: nobody knows which way is right
            let odd =
                ways().any(|w| w == Err(Lost::Twice)) || best.is_some_and(|b| ways().flatten().any(|w| !w.agrees(&b, secs(i), APART)));
            out[i] = match best {
                _ if odd => Err(Lost::Twice),
                Some(m) => {
                    new.push(i);
                    Ok(m)
                }
                None => Err(Lost::Nowhere),
            };
        }
    }
    out
}

/// `b` is found in `a`, both with their `shape`
fn find((a, x): (&[[i16; 2]], &[f32]), (b, y): (&[[i16; 2]], &[f32])) -> Result<Match, Lost> {
    if x.len().min(y.len()) < 100 {
        return Err(Lost::Nowhere);
    }
    // up to 8 pieces, evenly over the recording
    let len = y.len().min(PIECE);
    let count = y.len().div_ceil(PIECE).clamp(1, 8);
    let fft = Fft::new((x.len() + len).next_power_of_two());
    let mut fx: Vec<C> = x.iter().map(|v| [*v, 0.0]).collect();
    fx.resize(fft.len(), [0.0; 2]);
    fft.run(&mut fx);
    let mut power = vec![0f64; x.len() + 1];
    x.iter().enumerate().for_each(|(i, v)| power[i + 1] = power[i] + (*v as f64).powi(2));

    // (steps of a at step 0 of b, how alike)
    let mut found: Vec<(f64, f32)> = vec![];
    for k in 0..count {
        let from = if count == 1 { 0 } else { (y.len() - len) * k / (count - 1) };
        let part = &y[from..from + len];
        let size: f64 = part.iter().map(|v| (*v as f64).powi(2)).sum();
        let mut f: Vec<C> = part.iter().map(|v| [*v, 0.0]).collect();
        f.resize(fft.len(), [0.0; 2]);
        fft.run(&mut f);
        f.iter_mut().zip(&fx).for_each(|(v, x)| *v = mul(*x, [v[0], -v[1]]));
        fft.back(&mut f);
        let mut peaks: Vec<(i64, f32)> = vec![];
        for lag in 100 - len as i64..x.len() as i64 - 100 {
            let v = f[lag.rem_euclid(fft.len() as i64) as usize][0];
            // only against the part that lies under it, and with doubts when that is short
            let (lo, hi) = (lag.max(0) as usize, ((lag + len as i64) as usize).min(x.len()));
            let under = (power[hi] - power[lo]) / (hi - lo) as f64 * len as f64;
            let share = (hi - lo) as f64 / len as f64;
            let v = v / (under * size).sqrt().max(1e-9) as f32 / (share.sqrt() as f32);
            match peaks.last_mut() {
                // close enough together to see that a short loop fits everywhere
                Some(p) if lag - p.0 < 10 => {
                    if v > p.1 {
                        *p = (lag, v);
                    }
                }
                _ => peaks.push((lag, v)),
            }
        }
        peaks.sort_by(|a, b| b.1.total_cmp(&a.1));
        found.extend(peaks.iter().take(4).map(|p| ((p.0 - from as i64) as f64, p.1)));
    }
    // pieces that agree speak for the same place, try the best ones closely
    let near = |a: f64, b: f64| (a - b).abs() < 10.0 + WORST * 1e-6 * y.len() as f64;
    let votes = |at: f64| found.iter().filter(|f| near(f.0, at)).map(|f| f.1).sum::<f32>();
    let mut places: Vec<(f64, f32)> = vec![];
    for f in &found {
        if !places.iter().any(|p| near(p.0, f.0)) {
            places.push((f.0, votes(f.0)));
        }
    }
    places.sort_by(|a, b| b.1.total_cmp(&a.1));
    let close = places.iter().take(4).filter_map(|p| exact(a, b, &found, p.0)).filter(|m| m.sure >= SURE);
    let close: Vec<Match> = close.collect();
    let best = close.iter().max_by(|a, b| a.sure.total_cmp(&b.sure)).ok_or(Lost::Nowhere)?;
    let secs = b.len() as f64 / SR as f64;
    if close.iter().all(|m| m.agrees(best, secs, 0.002)) { Ok(*best) } else { Err(Lost::Twice) }
}

/// the same place, sample by sample. `rough` holds what the pieces said, in steps
fn exact(a: &[[i16; 2]], b: &[[i16; 2]], rough: &[(f64, f32)], at: f64) -> Option<Match> {
    let wide = 10.0 + WORST * 1e-6 * (b.len() / HOP) as f64;
    let mean = {
        let own: Vec<f64> = rough.iter().filter(|r| (r.0 - at).abs() < wide).map(|r| r.0).collect();
        own.iter().sum::<f64>() / own.len() as f64
    };
    let start = (mean * HOP as f64).round() as i64;
    // where both are heard, in samples of b
    let (lo, hi) = ((-start).max(0), (a.len() as i64 - start).min(b.len() as i64));
    if hi - lo < SR {
        return None;
    }
    let count = ((hi - lo) / (EXACT as i64 / 2)).clamp(3, 48);
    // a long recording can have drifted far from the mean, those get wider windows
    let slack = (HOP as f64 * wide).min((hi - lo) as f64 * WORST * 1e-6 + 4800.0) as usize;
    let fft = Fft::new((EXACT + 2 * slack).next_power_of_two());
    let window = hann(EXACT);
    let mut points: Vec<(f64, f64)> = vec![];
    for k in 0..count {
        let mid = lo + (hi - lo) * (2 * k + 1) / (2 * count);
        let from = mid - EXACT as i64 / 2;
        // both real signals fit into one transform, one as the imaginary part
        let mut f: Vec<C> = (0..fft.len() as i64)
            .map(|i| {
                let y = if (i as usize) < EXACT { mono(b, from + i) * window[i as usize] } else { 0.0 };
                let x = if (i as usize) < EXACT + 2 * slack { mono(a, start + from - slack as i64 + i) } else { 0.0 };
                [x, y]
            })
            .collect();
        fft.run(&mut f);
        let n = f.len();
        let hz = |k: usize| k.min(n - k) as f64 * SR as f64 / n as f64;
        let mut c: Vec<C> = (0..n)
            .map(|k| {
                let (p, q) = (f[k], f[(n - k) % n]);
                let x = [(p[0] + q[0]) / 2.0, (p[1] - q[1]) / 2.0];
                let y = [(p[1] + q[1]) / 2.0, (q[0] - p[0]) / 2.0];
                let v = mul(x, [y[0], -y[1]]);
                // Every tone counts about the same, or the bass would blur it. What is weak in both is noise.
                let size = v[0].hypot(v[1]).powf(0.75).max(1e-9);
                if (150.0..6000.0).contains(&hz(k)) { [v[0] / size, v[1] / size] } else { [0.0; 2] }
            })
            .collect();
        fft.back(&mut c);
        let r = &c[..2 * slack + 1];
        let top = (0..r.len()).max_by(|a, b| r[*a][0].total_cmp(&r[*b][0])).unwrap();
        let noise = (r.iter().map(|v| (v[0] as f64).powi(2)).sum::<f64>() / r.len() as f64).sqrt();
        if top == 0 || top + 1 >= r.len() || (r[top][0] as f64) < 6.0 * noise {
            continue; // silence here, or something only one of them heard
        }
        // a short loop fits as well a round later
        if r.iter().enumerate().any(|(i, v)| i.abs_diff(top) > SR as usize / 200 && v[0] >= 0.9 * r[top][0]) {
            continue;
        }
        let (l, m, h) = (r[top - 1][0] as f64, r[top][0] as f64, r[top + 1][0] as f64);
        let part = if l - 2.0 * m + h < 0.0 { 0.5 * (l - h) / (l - 2.0 * m + h) } else { 0.0 };
        points.push((mid as f64, start as f64 + top as f64 + part - slack as f64));
    }
    if points.len() < 2 {
        return None;
    }
    // the straight line most of them lie on, within a millisecond
    let limit = SR as f64 / 1000.0;
    let on = |(slope, zero): (f64, f64)| points.iter().filter(move |p| (p.1 - zero - slope * p.0).abs() < limit);
    let mut lines: Vec<(f64, f64)> = points.iter().map(|p| (0.0, p.1)).collect();
    for (i, p) in points.iter().enumerate() {
        let far = points[i + 1..].iter().map(|q| ((q.1 - p.1) / (q.0 - p.0), *p));
        lines.extend(far.filter(|l| l.0.abs() < WORST * 1e-6).map(|(s, p)| (s, p.1 - s * p.0)));
    }
    let best = lines.into_iter().max_by_key(|l| on(*l).count())?;
    let good: Vec<(f64, f64)> = on(best).copied().collect();
    let n = good.len() as f64;
    let (mx, my) = (good.iter().map(|p| p.0).sum::<f64>() / n, good.iter().map(|p| p.1).sum::<f64>() / n);
    let spread = good.iter().map(|p| (p.0 - mx).powi(2)).sum::<f64>();
    let mut slope = if good.len() > 2 { good.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / spread } else { 0.0 };
    // too little to tell a drift from chance: less than a fifth of a millisecond over the whole length
    if (slope * (hi - lo) as f64).abs() < limit / 5.0 {
        slope = 0.0;
    }
    // any two places lie on a line, every further one is hard to explain by chance. Where most of them say
    // nothing it was too noisy, that alone is no reason for doubt
    let sure = (n / count as f64 * 4.0).min(1.0 - 0.7f64.powf(n - 2.0)).clamp(0.0, 1.0) as f32;
    // a.time = zero + slope * b.time + b.time, so b has to run at 1 / (1 + slope)
    Some(Match { offset: (my - slope * mx) / SR as f64, drift: (1.0 / (1.0 + slope) - 1.0) * 1e6, sure })
}
