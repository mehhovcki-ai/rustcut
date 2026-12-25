//! Equaliser and everything that works with levels. All effects work on whole chunks, so where a block of the mix
//! starts or ends changes nothing.
use crate::audio::*;
use crate::model::*;
use std::f32::consts::{FRAC_PI_4, SQRT_2, TAU};

pub type Frame = [f32; 2];
pub type Chunk = [Frame; CHUNK];

/// levels are looked at once per this many samples
pub const STEP: usize = 8;

pub fn peak(buf: &[Frame]) -> f32 {
    buf.iter().fold(0.0, |m, v| m.max(v[0].abs()).max(v[1].abs()))
}

/// share of the old value that is left after `n` samples, for something that takes `ms`
pub fn keep(ms: f32, n: usize) -> f32 {
    (-(n as f32) / (ms.max(0.01) * 0.001 * SR as f32)).exp()
}

/// left and right for a pan of -1..1: the sum of the powers stays the same, the middle changes nothing
pub fn pan(p: f32) -> [f32; 2] {
    if p == 0.0 {
        return [1.0; 2];
    }
    let (r, l) = ((p + 1.0) * FRAC_PI_4).sin_cos();
    [l * SQRT_2, r * SQRT_2].map(|v| v.max(0.0))
}

/// A value that follows its target within some 30 ms, so a moved fader does not click.
#[derive(Clone, Copy)]
pub struct Glide(pub f32);

impl Glide {
    /// where it was and where it is after this chunk
    pub fn to(&mut self, target: f32) -> (f32, f32) {
        let from = self.0;
        self.0 += (target - from) * (1.0 - keep(10.0, CHUNK));
        if (self.0 - target).abs() < 1e-4 * target.abs().max(0.1) {
            self.0 = target;
        }
        (from, self.0)
    }
}

/// a value on a straight line through the chunk
pub fn ramp((from, to): (f32, f32), i: usize) -> f32 {
    from + (to - from) * (i + 1) as f32 / CHUNK as f32
}

// equaliser

/// one second order filter, both channels at once
#[derive(Clone, Copy, Default)]
pub struct Biquad {
    /// b0 b1 b2 a1 a2
    pub c: [f64; 5],
    z: [[f64; 2]; 2],
}

impl Biquad {
    pub fn new(c: [f64; 5]) -> Biquad {
        Biquad { c, z: [[0.0; 2]; 2] }
    }
    pub fn step(&mut self, x: [f64; 2]) -> [f64; 2] {
        let [b0, b1, b2, a1, a2] = self.c;
        let [z1, z2] = self.z;
        let y = [b0 * x[0] + z1[0], b0 * x[1] + z1[1]];
        self.z = [[b1 * x[0] - a1 * y[0] + z2[0], b1 * x[1] - a1 * y[1] + z2[1]], [b2 * x[0] - a2 * y[0], b2 * x[1] - a2 * y[1]]];
        y
    }
    /// numbers near zero make processors slow
    pub fn settle(&mut self) {
        self.z.iter_mut().flatten().filter(|z| z.abs() < 1e-15).for_each(|z| *z = 0.0);
    }
    /// how much louder `freq` comes out
    fn at(&self, freq: f64) -> f64 {
        let (s, c) = (std::f64::consts::TAU * freq / SR as f64).sin_cos();
        let (s2, c2) = (2.0 * s * c, 2.0 * c * c - 1.0);
        let [b0, b1, b2, a1, a2] = self.c;
        let size = |a: f64, b: f64, c0: f64| (a + b * c + c0 * c2).hypot(b * s + c0 * s2);
        size(b0, b1, b2) / size(1.0, a1, a2)
    }
}

/// after the Audio EQ Cookbook by Robert Bristow-Johnson
pub fn design(shape: Shape, b: &Band) -> [f64; 5] {
    let w = std::f64::consts::TAU * (b.freq as f64 / SR as f64).clamp(1e-5, 0.49);
    let (s, c) = w.sin_cos();
    let al = s / (2.0 * b.q as f64);
    let a = 10f64.powf(b.gain as f64 / 40.0);
    let r = 2.0 * a.sqrt() * al;
    let (n, d) = match shape {
        Shape::LowCut => ([(1.0 + c) / 2.0, -1.0 - c, (1.0 + c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al]),
        Shape::HighCut => ([(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al]),
        Shape::Peak => ([1.0 + al * a, -2.0 * c, 1.0 - al * a], [1.0 + al / a, -2.0 * c, 1.0 - al / a]),
        Shape::LowShelf | Shape::HighShelf => {
            let m = if shape == Shape::LowShelf { 1.0 } else { -1.0 };
            let (up, down) = (a + 1.0, (a - 1.0) * m);
            (
                [a * (up - down * c + r), 2.0 * a * m * ((a - 1.0) - up * m * c), a * (up - down * c - r)],
                [up + down * c + r, -2.0 * m * ((a - 1.0) + up * m * c), up + down * c - r],
            )
        }
    };
    [n[0] / d[0], n[1] / d[0], n[2] / d[0], d[1] / d[0], d[2] / d[0]]
}

/// a band that is off, as one that can be reached without a jump
fn quiet(shape: Shape, b: &Band) -> Band {
    match shape {
        _ if b.on => *b,
        Shape::LowCut => Band { freq: 4.0, ..*b },
        Shape::HighCut => Band { freq: 23000.0, ..*b },
        _ => Band { gain: 0.0, ..*b },
    }
}
fn idle(shape: Shape, b: &Band) -> bool {
    match shape {
        Shape::LowCut => b.freq <= 4.0,
        Shape::HighCut => b.freq >= 23000.0,
        _ => b.gain == 0.0,
    }
}

/// dB the equaliser adds at `freq`
pub fn eq_db(e: &Eq, freq: f32) -> f32 {
    let bands = e.bands.iter().zip(Eq::SHAPES).filter(|(b, s)| b.on && !idle(*s, b));
    bands.map(|(b, s)| to_db(Biquad::new(design(s, b)).at(freq as f64) as f32)).sum()
}

pub struct EqDsp([(Band, Biquad); 6]);

impl EqDsp {
    pub fn new(e: &Eq, _: i64) -> EqDsp {
        EqDsp(std::array::from_fn(|i| {
            let b = quiet(Eq::SHAPES[i], &e.bands[i]);
            (b, Biquad::new(design(Eq::SHAPES[i], &b)))
        }))
    }
    pub fn run(&mut self, e: &Eq, _: &Levels, buf: &mut Chunk) -> Work {
        for ((now, f), (to, shape)) in self.0.iter_mut().zip(e.bands.iter().zip(Eq::SHAPES)) {
            let to = quiet(shape, to);
            if *now != to {
                let mut freq = Glide(now.freq.ln());
                let next = Band {
                    on: to.on,
                    freq: freq.to(to.freq.ln()).1.exp(),
                    gain: Glide(now.gain).to(to.gain).1,
                    q: Glide(now.q).to(to.q).1,
                };
                *now = if (next.freq / to.freq - 1.0).abs() < 1e-3 { Band { freq: to.freq, ..next } } else { next };
                f.c = design(shape, now);
            }
            if idle(shape, now) {
                f.z = Default::default();
                continue;
            }
            for v in buf.iter_mut() {
                *v = f.step(v.map(f64::from)).map(|x| x as f32);
            }
            f.settle();
        }
        NO_WORK
    }
}

// compressor, gate, de-esser

pub struct CompDsp {
    /// falls slowly, then `cut` follows it
    hold: f32,
    cut: f32,
    makeup: Glide,
}

impl CompDsp {
    pub fn new(c: &Compressor, _: i64) -> CompDsp {
        CompDsp { hold: 0.0, cut: 0.0, makeup: Glide(c.makeup) }
    }
    pub fn run(&mut self, c: &Compressor, levels: &Levels, buf: &mut Chunk) -> Work {
        let (attack, release) = (keep(c.attack, STEP), keep(c.release, STEP));
        let makeup = self.makeup.to(c.makeup);
        let mut from = from_db(makeup.0 - self.cut);
        let mut work = (-200f32, 0f32);
        for (n, part) in buf.chunks_exact_mut(STEP).enumerate() {
            let level = to_db(levels[n]);
            let want = c.cut(level);
            self.hold = want.max(want + (self.hold - want) * release);
            self.cut = self.hold + (self.cut - self.hold) * attack;
            let to = from_db(ramp(makeup, n * STEP + STEP - 1) - self.cut);
            turn(part, from, to);
            from = to;
            work = (work.0.max(level), work.1.max(self.cut));
        }
        work
    }
}

/// a gain that moves from one value to another
pub fn turn(part: &mut [Frame], from: f32, to: f32) {
    let n = part.len() as f32;
    for (i, v) in part.iter_mut().enumerate() {
        let g = from + (to - from) * (i + 1) as f32 / n;
        *v = v.map(|x| x * g);
    }
}

pub struct GateDsp {
    level: f32,
    /// samples it still stays open
    open: f32,
    gain: f32,
}

impl GateDsp {
    pub fn new(_: &Gate, _: i64) -> GateDsp {
        GateDsp { level: 0.0, open: 0.0, gain: 1.0 }
    }
    pub fn run(&mut self, g: &Gate, levels: &Levels, buf: &mut Chunk) -> Work {
        let (attack, release, fall) = (keep(g.attack, STEP), keep(g.release, STEP), keep(10.0, STEP));
        let (limit, floor) = (from_db(g.threshold), from_db(g.floor));
        let mut work = (-200f32, 0f32);
        for (part, &now) in buf.chunks_exact_mut(STEP).zip(levels) {
            self.level = now.max(self.level * fall);
            // once open it closes a little lower, or it would flutter
            if self.level > limit * if self.open > 0.0 { 0.63 } else { 1.0 } {
                self.open = g.hold * 0.001 * SR as f32;
            } else {
                self.open -= STEP as f32;
            }
            let (to, k) = if self.open > 0.0 { (1.0, attack) } else { (floor, release) };
            let from = self.gain;
            self.gain = to + (from - to) * k;
            turn(part, from, self.gain);
            work = (work.0.max(to_db(now)), work.1.max(-to_db(self.gain)));
        }
        work
    }
}

#[derive(Default)]
pub struct EssDsp {
    listen: Biquad,
    shelf: Biquad,
    cut: f32,
}

impl EssDsp {
    pub fn new(_: &DeEsser, _: i64) -> EssDsp {
        EssDsp::default()
    }
    pub fn run(&mut self, d: &DeEsser, _: &Levels, buf: &mut Chunk) -> Work {
        self.listen.c = design(Shape::LowCut, &Band { on: true, freq: d.freq, gain: 0.0, q: 0.7 });
        let (attack, release) = (keep(1.0, STEP), keep(60.0, STEP));
        let mut work = (-200f32, 0f32);
        for part in buf.chunks_exact_mut(STEP) {
            let sharp = part.iter().fold(0f64, |m, v| {
                let y = self.listen.step(v.map(f64::from));
                m.max(y[0].abs()).max(y[1].abs())
            });
            let level = to_db(sharp as f32);
            let want = ((level - d.threshold) * 0.8).clamp(0.0, d.amount);
            self.cut = want + (self.cut - want) * if want > self.cut { attack } else { release };
            if self.cut < 0.01 {
                self.cut = 0.0;
            }
            // a shelf that starts lower, so at `freq` most of the cut is there, and is not there at all at 0 dB
            self.shelf.c = design(Shape::HighShelf, &Band { on: true, freq: d.freq * 0.6, gain: -self.cut, q: 0.7 });
            for v in part {
                *v = self.shelf.step(v.map(f64::from)).map(|x| x as f32);
            }
            work = (work.0.max(level), work.1.max(self.cut));
        }
        self.listen.settle();
        self.shelf.settle();
        work
    }
}

/// A gentle gate. The cut follows the level like in the compressor, only upside down.
pub struct ExpandDsp {
    level: f32,
    cut: f32,
}

impl ExpandDsp {
    pub fn new(_: &Expander, _: i64) -> ExpandDsp {
        ExpandDsp { level: 0.0, cut: 0.0 }
    }
    pub fn run(&mut self, e: &Expander, levels: &Levels, buf: &mut Chunk) -> Work {
        let (attack, release, fall) = (keep(e.attack, STEP), keep(e.release, STEP), keep(10.0, STEP));
        let mut work = NO_WORK;
        for (part, &now) in buf.chunks_exact_mut(STEP).zip(levels) {
            self.level = now.max(self.level * fall);
            let (from, want) = (self.cut, e.cut(to_db(self.level)));
            self.cut = want + (from - want) * if want < from { attack } else { release };
            turn(part, from_db(-from), from_db(-self.cut));
            work = (work.0.max(to_db(now)), work.1.max(self.cut));
        }
        work
    }
}

/// Four followers of the level in dB. Where a quick one is over a slow one something was hit, where one that falls
/// slowly is over one that falls quickly something rings on.
pub struct HitDsp {
    /// quick and slow to rise, quick and slow to fall
    env: [f32; 4],
    gain: f32,
}

impl HitDsp {
    pub fn new(_: &Transients, _: i64) -> HitDsp {
        HitDsp { env: [-90.0; 4], gain: 0.0 }
    }
    pub fn run(&mut self, h: &Transients, levels: &Levels, buf: &mut Chunk) -> Work {
        // milliseconds up and down
        let times = [[1.0, 60.0], [25.0, 60.0], [1.0, 60.0], [1.0, 400.0]].map(|t| t.map(|ms| keep(ms, STEP)));
        let soft = keep(1.0, STEP);
        let mut work = NO_WORK;
        for (part, &now) in buf.chunks_exact_mut(STEP).zip(levels) {
            let db = to_db(now).max(-90.0);
            for (e, [up, down]) in self.env.iter_mut().zip(times) {
                *e = db + (*e - db) * if db > *e { up } else { down };
            }
            let part_of = |x: f32| (x / 9.0).clamp(0.0, 1.0);
            let hit = part_of(self.env[0] - self.env[1]);
            let rings = part_of(self.env[3] - self.env[2]) * (1.0 - hit);
            // silence is not worth lifting
            let want = if db < -70.0 { 0.0 } else { h.attack * hit + h.sustain * rings };
            let from = self.gain;
            self.gain = want + (from - want) * soft;
            turn(part, from_db(from), from_db(self.gain));
            work = (work.0.max(db), work.1.max(-self.gain));
        }
        work
    }
}

/// Middle and difference of both sides.
pub struct WidthDsp {
    low: f32,
    width: Glide,
}

impl WidthDsp {
    pub fn new(w: &Width, _: i64) -> WidthDsp {
        WidthDsp { low: 0.0, width: Glide(w.width) }
    }
    pub fn run(&mut self, w: &Width, _: &Levels, buf: &mut Chunk) -> Work {
        let width = self.width.to(w.width);
        let k = 1.0 - (-TAU * w.bass / SR as f32).exp();
        for (i, v) in buf.iter_mut().enumerate() {
            let (mid, side) = ((v[0] + v[1]) * 0.5, (v[0] - v[1]) * 0.5);
            self.low += (side - self.low) * k + 1e-20;
            let x = ramp(width, i);
            // bass is only made narrower, wide bass is weak on most speakers
            let side = side * x - self.low * (x - 1.0).max(0.0);
            *v = [mid + side, mid - side];
        }
        NO_WORK
    }
}
