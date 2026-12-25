//! Fourier transform, and what the tools that look into sounds share.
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
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, 8);
    let part = count.div_ceil(threads).max(1);
    let make = &make;
    let run = move |from: usize| {
        let mut l = Looker::new(size);
        (from..(from + part).min(count)).map(|i| make(&mut l, i)).collect::<Vec<T>>()
    };
    std::thread::scope(|s| {
        let all: Vec<_> = (0..count).step_by(part).map(|from| s.spawn(move || run(from))).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    })
}
