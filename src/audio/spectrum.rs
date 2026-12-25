//! Fourier transform, and what the tools that look into sounds share.
use crate::model::SR;
use std::f64::consts::TAU;

/// real and imaginary part
pub type C = [f32; 2];

pub fn mul(a: C, b: C) -> C {
    [a[0] * b[0] - a[1] * b[1], a[0] * b[1] + a[1] * b[0]]
}

/// Transforms of one length, a power of two.
pub struct Fft {
    turn: Vec<C>,
}

impl Fft {
    pub fn new(n: usize) -> Fft {
        assert!(n.is_power_of_two() && n > 1);
        let turn = (0..n / 2).map(|i| (TAU * i as f64 / n as f64).sin_cos()).map(|(s, c)| [c as f32, -s as f32]).collect();
        Fft { turn }
    }
    pub fn len(&self) -> usize {
        self.turn.len() * 2
    }
    pub fn run(&self, a: &mut [C]) {
        assert_eq!(a.len(), self.len());
        let shift = usize::BITS - self.len().trailing_zeros();
        for i in 0..a.len() {
            let j = i.reverse_bits() >> shift;
            if i < j {
                a.swap(i, j);
            }
        }
        step(a, &self.turn, 1);
    }
    /// the way back, scaled so that nothing is left of the round trip
    pub fn back(&self, a: &mut [C]) {
        let k = 1.0 / a.len() as f32;
        a.iter_mut().for_each(|v| v[1] = -v[1]);
        self.run(a);
        a.iter_mut().for_each(|v| *v = [v[0] * k, -v[1] * k]);
    }
}

/// halves first: small pieces stay in the processor's cache, transforms of a whole recording are huge
fn step(a: &mut [C], turn: &[C], skip: usize) {
    if a.len() == 2 {
        let [x, y] = [a[0], a[1]];
        (a[0], a[1]) = ([x[0] + y[0], x[1] + y[1]], [x[0] - y[0], x[1] - y[1]]);
        return;
    }
    let (l, r) = a.split_at_mut(a.len() / 2);
    step(l, turn, skip * 2);
    step(r, turn, skip * 2);
    for ((x, y), w) in l.iter_mut().zip(r).zip(turn.iter().step_by(skip)) {
        let t = mul(*y, *w);
        *y = [x[0] - t[0], x[1] - t[1]];
        *x = [x[0] + t[0], x[1] + t[1]];
    }
}

/// a window that fades both ends, pieces that overlap by half add up to one
pub fn hann(n: usize) -> Vec<f32> {
    (0..n).map(|i| (0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()) as f32).collect()
}

/// both channels as one, 0 where the sound has not started or is over
pub fn mono(s: &[[i16; 2]], i: i64) -> f32 {
    usize::try_from(i).ok().and_then(|i| s.get(i)).map_or(0.0, |v| (v[0] as f32 + v[1] as f32) / 65536.0)
}

/// The strength of every frequency around a sample. A full scale sine gives 1 in its bin.
pub struct Looker {
    fft: Fft,
    window: Vec<f32>,
    work: Vec<C>,
}

impl Looker {
    pub fn new(n: usize) -> Looker {
        Looker { fft: Fft::new(n), window: hann(n), work: vec![[0.0; 2]; n] }
    }
    /// `get` gives the samples 0 to `n`, `out` has at most half as many places
    pub fn look(&mut self, get: impl Fn(usize) -> f32, out: &mut [f32]) {
        for (i, (w, v)) in self.window.iter().zip(&mut self.work).enumerate() {
            *v = [get(i) * w, 0.0];
        }
        self.fft.run(&mut self.work);
        let k = 4.0 / self.work.len() as f32;
        out.iter_mut().zip(&self.work).for_each(|(o, v)| *o = v[0].hypot(v[1]) * k);
    }
}

/// `make` for every number below `count`, on several threads, each with its own `Looker`
pub fn each<T: Send>(count: usize, size: usize, make: impl Fn(&mut Looker, usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, 4);
    let part = count.div_ceil(threads).max(1);
    let make = &make;
    let run = move |from: usize| {
        let mut l = Looker::new(size);
        (from..(from + part).min(count)).map(|i| make(&mut l, i)).collect::<Vec<T>>()
    };
    std::thread::scope(|s| {
        // a busy system can refuse a thread, then this one does the work
        let start = |from: usize| (from, std::thread::Builder::new().spawn_scoped(s, move || run(from)).ok());
        let all: Vec<_> = (0..count).step_by(part).map(start).collect();
        all.into_iter().flat_map(|(from, t)| t.map_or_else(|| run(from), |t| t.join().unwrap())).collect()
    })
}

/// A stretch of sound as a picture: one byte per pixel for -96 to 0 dB, high tones at the top, evenly spaced for
/// the ear. `time` in seconds, `hz` from the lowest to the highest tone.
pub fn spectrogram(s: &[[i16; 2]], time: (f64, f64), hz: (f32, f32), w: usize, h: usize) -> Vec<u8> {
    let step = (time.1 - time.0) / w.max(1) as f64 * SR as f64;
    // Long windows tell tones apart, short ones moments. Close up the moments matter.
    let size = match step {
        s if s < 60.0 => 1024,
        s if s < 250.0 => 2048,
        _ => 4096,
    };
    let bin = SR as f32 / size as f32;
    let edge: Vec<f32> = (0..=h).map(|y| hz.1 * (hz.0 / hz.1).powf(y as f32 / h as f32) / bin).collect();
    let columns = each(w, size, |l, x| {
        let mut m = vec![0f32; size / 2 + 1];
        let mut most = m.clone();
        // far out a column stands for more than one window sees, look at a few places in it
        let looks = ((step / size as f64).ceil() as usize).clamp(1, 4);
        for i in 0..looks {
            let mid = time.0 * SR as f64 + (x as f64 + (i as f64 + 0.5) / looks as f64) * step;
            let from = mid as i64 - size as i64 / 2;
            l.look(|i| mono(s, from + i as i64), &mut m);
            most.iter_mut().zip(&m).for_each(|(a, b)| *a = a.max(*b));
        }
        (0..h)
            .map(|y| {
                let (hi, lo) = (edge[y].min(size as f32 / 2.0), edge[y + 1].min(size as f32 / 2.0));
                let v = if hi - lo < 1.0 {
                    let (i, x) = (lo as usize, lo.fract());
                    most[i] * (1.0 - x) + most[(i + 1).min(size / 2)] * x
                } else {
                    most[lo as usize..=hi as usize].iter().fold(0.0, |a: f32, b| a.max(*b))
                };
                ((v.max(1e-6).log10() / 4.8 + 1.0) * 255.0).clamp(0.0, 255.0) as u8
            })
            .collect::<Vec<u8>>()
    });
    (0..w * h).map(|i| columns[i % w][i / w]).collect()
}
