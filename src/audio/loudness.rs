//! Loudness after ITU-R BS.1770-4, the way streaming services and TV measure it.
use crate::audio::*;
use crate::model::*;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Loudness {
    /// integrated loudness, minus infinity for silence
    pub lufs: f32,
    /// true peak in dB
    pub peak: f32,
}

/// a block of 400 ms starts every 100 ms
const HOP: usize = SR as usize / 10;

/// one pair of speakers
struct Ears {
    /// a model of the head and of the ear, for 48 kHz
    filters: [Biquad; 2],
    peaks: TruePeak,
}

#[derive(Default)]
pub struct Gauge {
    pairs: Vec<Ears>,
    sum: f64,
    n: usize,
    hops: Vec<f64>,
    top: f32,
    /// the peak of every hop
    tops: Vec<f32>,
}

impl Ears {
    fn new() -> Ears {
        Ears {
            filters: [
                Biquad::new([1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585]),
                Biquad::new([1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621]),
            ],
            peaks: TruePeak::default(),
        }
    }
}

/// what comes from the side and from behind counts more, the subwoofer not at all
const WEIGHTS: [[f64; 2]; PAIRS] = [[1.0, 1.0], [1.0, 0.0], [1.41, 1.41], [1.41, 1.41]];

impl Gauge {
    pub fn push(&mut self, buf: &[Frame]) {
        self.push_wide(bytemuck::cast_slice(buf), 2);
    }
    pub fn push_wide(&mut self, buf: &[f32], channels: usize) {
        self.pairs.resize_with(channels.div_ceil(2), Ears::new);
        for all in buf.chunks_exact(channels) {
            let mut top = 0f32;
            for ((e, v), w) in self.pairs.iter_mut().zip(all.chunks(2)).zip(WEIGHTS) {
                let v = [v[0], v.get(1).copied().unwrap_or(0.0)];
                top = top.max(e.peaks.step(v));
                let x = e.filters[0].step(v.map(f64::from));
                let y = e.filters[1].step(x);
                self.sum += y[0] * y[0] * w[0] + y[1] * y[1] * w[1];
            }
            self.top = self.top.max(top);
            match self.tops.last_mut().filter(|_| self.n > 0) {
                Some(t) => *t = t.max(top),
                None => self.tops.push(top),
            }
            self.n += 1;
            if self.n == HOP {
                self.hops.push(self.sum / HOP as f64);
                (self.sum, self.n) = (0.0, 0);
                self.pairs.iter_mut().flat_map(|e| &mut e.filters).for_each(Biquad::settle);
            }
        }
    }

    pub fn read(&self) -> Loudness {
        let blocks: Vec<f64> = self.hops.windows(4).map(|w| w.iter().sum::<f64>() / 4.0).collect();
        // quiet parts do not count: first everything below -70, then what is 10 under the rest
        let mean = |over: f64| {
            let loud = blocks.iter().filter(|b| lufs(**b) > over);
            let (sum, n) = loud.fold((0.0, 0), |(s, n), b| (s + b, n + 1));
            if n == 0 { f64::NEG_INFINITY } else { lufs(sum / n as f64) }
        };
        let first = mean(-70.0);
        let all = if first.is_finite() { mean((first - 10.0).max(-70.0)) } else { first };
        Loudness { lufs: all as f32, peak: to_db(self.top) }
    }
}

fn lufs(power: f64) -> f64 {
    -0.691 + 10.0 * power.log10()
}

/// Loudness over time, one value every 100 ms.
#[derive(Clone, PartialEq, Debug)]
pub struct Course {
    /// over the last 0.4 s, what a needle would show
    pub momentary: Vec<f32>,
    /// over the last 3 s
    pub short: Vec<f32>,
    /// true peak in dB
    pub peak: Vec<f32>,
    /// everything up to here, what counts for streaming services
    pub whole: Vec<f32>,
    pub total: Loudness,
    /// between the quiet and the loud parts, in LU (EBU Tech 3342)
    pub range: f32,
}

impl Gauge {
    pub fn course(&self) -> Course {
        // a window that starts before the sound does only counts what is there
        let over = |n: usize| -> Vec<f32> {
            let mean = |i: usize| self.hops[(i + 1).saturating_sub(n)..=i].iter().sum::<f64>() / n as f64;
            (0..self.hops.len()).map(|i| lufs(mean(i)) as f32).collect()
        };
        let (momentary, short) = (over(4), over(30));
        let mut loud: Vec<f32> = short.iter().skip(29).copied().filter(|v| *v > -70.0).collect();
        let mean = loud.iter().map(|v| 10f64.powf(*v as f64 / 10.0)).sum::<f64>() / loud.len().max(1) as f64;
        loud.retain(|v| *v as f64 > 10.0 * mean.log10() - 20.0);
        loud.sort_by(f32::total_cmp);
        let at = |x: f32| loud.get(((loud.len() as f32 - 1.0) * x).round() as usize).copied().unwrap_or(0.0);
        let range = at(0.95) - at(0.1);
        // The gate moves with every block, so each value would need all blocks before it. Sorted into steps of
        // 0.1 LU they are counted instead.
        let mut steps = vec![(0u32, 0f64); 1000];
        let whole = (0..self.hops.len())
            .map(|i| {
                if i >= 3 && momentary[i] > -70.0 {
                    let s = &mut steps[((momentary[i] + 70.0) * 10.0).min(999.0) as usize];
                    *s = (s.0 + 1, s.1 + 10f64.powf((momentary[i] as f64 + 0.691) / 10.0));
                }
                let sum = |from: usize| steps[from..].iter().fold((0, 0.0), |a, s| (a.0 + s.0, a.1 + s.1));
                let (n, all) = sum(0);
                if n == 0 {
                    return f32::NEG_INFINITY;
                }
                let gate = lufs(all / n as f64) - 10.0;
                let (n, all) = sum(((gate + 70.0) * 10.0).max(0.0) as usize);
                lufs(all / n as f64) as f32
            })
            .collect();
        let peak = self.tops.iter().take(self.hops.len()).map(|v| to_db(*v)).collect();
        Course { momentary, short, peak, whole, total: self.read(), range }
    }
}

/// Loudness of the mix between two samples, None when stopped. All sounds have to be decoded already.
pub fn measure(p: &Project, bank: &Bank, (from, to): (i64, i64), boost: f32, stop: &AtomicBool) -> Option<Gauge> {
    let mut mixer = Mixer::new(None);
    mixer.boost = boost;
    let mut gauge = Gauge::default();
    let channels = p.speakers.channels();
    let mut block = vec![0f32; HOP * channels];
    let mut at = from;
    while at < to {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let n = (to - at).min(HOP as i64) as usize;
        mixer.mix_to(p, bank, at, 1, &mut block[..n * channels], channels);
        gauge.push_wide(&block[..n * channels], channels);
        at += n as i64;
    }
    Some(gauge)
}

/// The gain that brings the project to its target loudness, 1 when it should stay as it is.
pub fn matched(p: &Project, bank: &Bank, range: (i64, i64), stop: &AtomicBool) -> f32 {
    let mut boost = 1.0;
    if !p.master.match_loudness {
        return boost;
    }
    // the limiter takes some of the gain back, so look again and add what is missing
    for _ in 0..3 {
        let Some(l) = measure(p, bank, range, boost, stop).map(|g| g.read()).filter(|l| l.lufs.is_finite()) else { break };
        let miss = p.master.target - l.lufs;
        boost = (boost * from_db(miss)).clamp(0.01, 30.0);
        if miss.abs() < 0.1 {
            break;
        }
    }
    boost
}
