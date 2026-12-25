//! Track effects. All of them work on whole chunks, so where a block of the mix starts or ends changes nothing.
use crate::audio::CHUNK;
use crate::model::*;
use std::f32::consts::{FRAC_PI_4, SQRT_2, TAU};

pub type Frame = [f32; 2];
pub type Chunk = [Frame; CHUNK];

/// levels are looked at once per this many samples
const STEP: usize = 8;

pub fn peak(buf: &[Frame]) -> f32 {
    buf.iter().fold(0.0, |m, v| m.max(v[0].abs()).max(v[1].abs()))
}

/// share of the old value that is left after `n` samples, for something that takes `ms`
fn keep(ms: f32, n: usize) -> f32 {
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
        self.z = [
            [b1 * x[0] - a1 * y[0] + z2[0], b1 * x[1] - a1 * y[1] + z2[1]],
            [b2 * x[0] - a2 * y[0], b2 * x[1] - a2 * y[1]],
        ];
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

struct EqDsp([(Band, Biquad); 6]);

impl EqDsp {
    fn new(e: &Eq) -> EqDsp {
        EqDsp(std::array::from_fn(|i| {
            let b = quiet(Eq::SHAPES[i], &e.bands[i]);
            (b, Biquad::new(design(Eq::SHAPES[i], &b)))
        }))
    }
    fn run(&mut self, e: &Eq, buf: &mut Chunk) {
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
    }
}

// compressor, gate, de-esser

/// level going in and dB taken off, for the settings on screen
pub type Work = (f32, f32);

struct CompDsp {
    /// falls slowly, then `cut` follows it
    hold: f32,
    cut: f32,
    makeup: Glide,
}

impl CompDsp {
    fn run(&mut self, c: &Compressor, buf: &mut Chunk) -> Work {
        let (attack, release) = (keep(c.attack, STEP), keep(c.release, STEP));
        let makeup = self.makeup.to(c.makeup);
        let mut from = from_db(makeup.0 - self.cut);
        let mut work = (-200f32, 0f32);
        for (n, part) in buf.chunks_exact_mut(STEP).enumerate() {
            let level = to_db(peak(part));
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
fn turn(part: &mut [Frame], from: f32, to: f32) {
    let n = part.len() as f32;
    for (i, v) in part.iter_mut().enumerate() {
        let g = from + (to - from) * (i + 1) as f32 / n;
        *v = v.map(|x| x * g);
    }
}

struct GateDsp {
    level: f32,
    /// samples it still stays open
    open: f32,
    gain: f32,
}

impl GateDsp {
    fn run(&mut self, g: &Gate, buf: &mut Chunk) -> Work {
        let (attack, release, fall) = (keep(g.attack, STEP), keep(g.release, STEP), keep(10.0, STEP));
        let (limit, floor) = (from_db(g.threshold), from_db(g.floor));
        let mut work = (-200f32, 0f32);
        for part in buf.chunks_exact_mut(STEP) {
            let now = peak(part);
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
struct EssDsp {
    listen: Biquad,
    shelf: Biquad,
    cut: f32,
}

impl EssDsp {
    fn run(&mut self, d: &DeEsser, buf: &mut Chunk) -> Work {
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

// reverb, delay

/// how much of the dry and of the wet sound, half way both are full
fn blend(m: f32) -> (f32, f32) {
    ((2.0 - 2.0 * m).min(1.0), (2.0 * m).min(1.0))
}

/// Four allpasses smear the sound, then eight delay lines feed each other through a Hadamard matrix.
struct ReverbDsp {
    before: Vec<Frame>,
    smear: [Vec<Frame>; 4],
    lines: Vec<[f32; 8]>,
    low: [f32; 8],
    at: usize,
    sway: f32,
    mix: Glide,
}

/// samples, no common factors, so echoes do not pile up
const LINES: [usize; 8] = [1567, 1801, 2053, 2311, 2609, 2903, 3203, 3557];
const SMEAR: [[usize; 2]; 4] = [[229, 241], [173, 181], [613, 631], [449, 463]];

impl ReverbDsp {
    fn new(r: &Reverb) -> ReverbDsp {
        ReverbDsp {
            before: vec![[0.0; 2]; 8192],
            smear: std::array::from_fn(|_| vec![[0.0; 2]; 1024]),
            lines: vec![[0.0; 8]; 4096],
            low: [0.0; 8],
            at: 0,
            sway: 0.0,
            mix: Glide(r.mix),
        }
    }
    fn run(&mut self, r: &Reverb, buf: &mut Chunk) {
        let mix = self.mix.to(r.mix);
        let back = LINES.map(|n| 10f32.powf(-3.0 * n as f32 / (r.decay * SR as f32)));
        let tone = 1.0 - (-TAU * r.tone / SR as f32).exp();
        // a long hall is not louder than a small room
        let level = (1.0 - back[3] * back[3]).sqrt() * 0.6;
        let before = (r.before * 0.001 * SR as f32) as usize;
        // two lines change their length a little all the time, that takes the ringing away
        let sway = |t: f32| [6.0 + 6.0 * (TAU * t).sin(), 6.0 + 6.0 * (TAU * t).cos()];
        let from = sway(self.sway);
        self.sway = (self.sway + 0.7 * CHUNK as f32 / SR as f32).fract();
        let to = sway(self.sway);
        for (i, v) in buf.iter_mut().enumerate() {
            let at = self.at;
            self.at = at.wrapping_add(1);
            self.before[at & 8191] = *v;
            let mut x = self.before[at.wrapping_sub(before) & 8191];
            for (n, (line, len)) in self.smear.iter_mut().zip(SMEAR).enumerate() {
                let g = if n < 2 { 0.75 } else { 0.625 };
                let mut w = [0.0; 2];
                for c in 0..2 {
                    let old = line[at.wrapping_sub(len[c]) & 1023][c];
                    w[c] = x[c] - g * old + 1e-20;
                    x[c] = old + g * w[c];
                }
                line[at & 1023] = w;
            }
            let mut y: [f32; 8] = std::array::from_fn(|k| self.lines[at.wrapping_sub(LINES[k]) & 4095][k]);
            for (s, k) in [0, 5].into_iter().enumerate() {
                let far = from[s] + (to[s] - from[s]) * i as f32 / CHUNK as f32;
                let (n, part) = (far as usize, far.fract());
                let read = |d: usize| self.lines[at.wrapping_sub(LINES[k] + d) & 4095][k];
                y[k] = read(n) * (1.0 - part) + read(n + 1) * part;
            }
            for k in 0..8 {
                self.low[k] += (y[k] * back[k] - self.low[k]) * tone;
                y[k] = self.low[k];
            }
            let out = [y[0] - y[2] + y[4] - y[6], y[1] - y[3] + y[5] - y[7]];
            // the matrix, in three rounds of sums and differences
            for d in [1, 2, 4] {
                for k in (0..8).filter(|k| k & d == 0) {
                    (y[k], y[k + d]) = (y[k] + y[k + d], y[k] - y[k + d]);
                }
            }
            self.lines[at & 4095] = std::array::from_fn(|k| y[k] * 0.353_553_4 + x[k & 1] + 1e-20);
            let (dry, wet) = blend(ramp(mix, i));
            for c in 0..2 {
                v[c] = v[c] * dry + out[c] * level * wet;
            }
        }
    }
}

struct DelayDsp {
    line: Vec<Frame>,
    low: Frame,
    at: usize,
    time: usize,
    mix: Glide,
}

const ROOM: usize = 1 << 17;

impl DelayDsp {
    fn new(d: &Delay) -> DelayDsp {
        DelayDsp { line: vec![[0.0; 2]; ROOM], low: [0.0; 2], at: 0, time: Self::samples(d), mix: Glide(d.mix) }
    }
    fn samples(d: &Delay) -> usize {
        ((d.time * 0.001 * SR as f32) as usize).clamp(1, ROOM - 1)
    }
    fn run(&mut self, d: &Delay, buf: &mut Chunk) {
        let mix = self.mix.to(d.mix);
        let tone = 1.0 - (-TAU * d.tone / SR as f32).exp();
        let time = Self::samples(d);
        for (i, v) in buf.iter_mut().enumerate() {
            let at = self.at;
            self.at = at.wrapping_add(1);
            // a new time is faded to, not run to, or the echoes change their pitch
            let (old, new) = (self.line[at.wrapping_sub(self.time) & (ROOM - 1)], self.line[at.wrapping_sub(time) & (ROOM - 1)]);
            let x = ramp((0.0, 1.0), i);
            let echo = [0, 1].map(|c| old[c] + (new[c] - old[c]) * x);
            for c in 0..2 {
                self.low[c] += (echo[c] - self.low[c]) * tone;
            }
            let back = self.low.map(|x| x * d.feedback);
            self.line[at & (ROOM - 1)] =
                if d.sides { [(v[0] + v[1]) * 0.5 + back[1] + 1e-20, back[0]] } else { [v[0] + back[0] + 1e-20, v[1] + back[1] + 1e-20] };
            let (dry, wet) = blend(ramp(mix, i));
            for c in 0..2 {
                v[c] = v[c] * dry + echo[c] * wet;
            }
        }
        self.time = time;
    }
}

// one effect of a track with its memory

enum Dsp {
    Eq(EqDsp),
    Compressor(CompDsp),
    Gate(GateDsp),
    DeEsser(EssDsp),
    Reverb(Box<ReverbDsp>),
    Delay(DelayDsp),
}

impl Dsp {
    fn new(fx: &Fx) -> Dsp {
        match fx {
            Fx::Eq(e) => Dsp::Eq(EqDsp::new(e)),
            Fx::Compressor(c) => Dsp::Compressor(CompDsp { hold: 0.0, cut: 0.0, makeup: Glide(c.makeup) }),
            Fx::Gate(_) => Dsp::Gate(GateDsp { level: 0.0, open: 0.0, gain: 1.0 }),
            Fx::DeEsser(_) => Dsp::DeEsser(EssDsp::default()),
            Fx::Reverb(r) => Dsp::Reverb(Box::new(ReverbDsp::new(r))),
            Fx::Delay(d) => Dsp::Delay(DelayDsp::new(d)),
        }
    }
}

pub struct Stage {
    /// what it was set to last time
    pub now: Effect,
    dsp: Dsp,
    on: Glide,
}

impl Stage {
    pub fn new(e: &Effect) -> Stage {
        Stage { now: *e, dsp: Dsp::new(&e.fx), on: Glide(if e.off { 0.0 } else { 1.0 }) }
    }
    /// can it take over these settings and keep its memory
    pub fn fits(&self, e: &Effect) -> bool {
        std::mem::discriminant(&self.now.fx) == std::mem::discriminant(&e.fx)
    }
    pub fn run(&mut self, e: &Effect, buf: &mut Chunk) -> Work {
        let was_off = self.now.off;
        self.now = *e;
        let on = self.on.to(if e.off { 0.0 } else { 1.0 });
        if on == (0.0, 0.0) {
            return (-200.0, 0.0);
        }
        if was_off && !e.off && on.0 == 0.0 {
            self.dsp = Dsp::new(&e.fx); // no echoes from before it was switched off
        }
        let dry = *buf;
        let work = match (&mut self.dsp, &e.fx) {
            (Dsp::Eq(d), Fx::Eq(e)) => {
                d.run(e, buf);
                (-200.0, 0.0)
            }
            (Dsp::Compressor(d), Fx::Compressor(e)) => d.run(e, buf),
            (Dsp::Gate(d), Fx::Gate(e)) => d.run(e, buf),
            (Dsp::DeEsser(d), Fx::DeEsser(e)) => d.run(e, buf),
            (Dsp::Reverb(d), Fx::Reverb(e)) => {
                d.run(e, buf);
                (-200.0, 0.0)
            }
            (Dsp::Delay(d), Fx::Delay(e)) => {
                d.run(e, buf);
                (-200.0, 0.0)
            }
            _ => (-200.0, 0.0),
        };
        if on != (1.0, 1.0) {
            for (i, (v, d)) in buf.iter_mut().zip(dry).enumerate() {
                let x = ramp(on, i);
                *v = [0, 1].map(|c| d[c] + (v[c] - d[c]) * x);
            }
        }
        work
    }
}

// limiter

/// four times as many samples, from the table in ITU-R BS.1770, annex 2
#[rustfmt::skip]
const BETWEEN: [[f32; 12]; 4] = [
    [0.001_708_984_4, 0.010_986_328, -0.019_653_32, 0.033_203_125, -0.059_448_242, 0.137_329_1, 0.972_167_97, -0.102_294_92, 0.047_607_422, -0.026_611_328, 0.014_892_578, -0.008_300_781],
    [-0.029_174_805, 0.029_296_875, -0.051_757_812, 0.089_111_328, -0.166_503_9, 0.465_087_9, 0.779_785_16, -0.200_317_38, 0.101_562_5, -0.058_227_54, 0.033_081_055, -0.018_920_898],
    [-0.018_920_898, 0.033_081_055, -0.058_227_54, 0.101_562_5, -0.200_317_38, 0.779_785_16, 0.465_087_9, -0.166_503_9, 0.089_111_328, -0.051_757_812, 0.029_296_875, -0.029_174_805],
    [-0.008_300_781, 0.014_892_578, -0.026_611_328, 0.047_607_422, -0.102_294_92, 0.972_167_97, 0.137_329_1, -0.059_448_242, 0.033_203_125, -0.019_653_32, 0.010_986_328, 0.001_708_984_4],
];

/// The loudest point of the wave between the samples, which a sample peak misses.
#[derive(Default)]
pub struct TruePeak {
    /// the last twelve samples, written twice so they can be read in one piece
    past: [[f32; 24]; 2],
    at: usize,
}

impl TruePeak {
    /// samples from a peak going in to it being reported
    pub const LATE: usize = 6;

    pub fn step(&mut self, v: Frame) -> f32 {
        let at = self.at;
        self.at = (at + 1) % 12;
        let mut top = 0f32;
        for (past, x) in self.past.iter_mut().zip(v) {
            (past[at], past[at + 12]) = (x, x);
            let now: &[f32; 12] = past[at + 1..at + 13].try_into().unwrap();
            top = top.max(now[11 - Self::LATE].abs());
            for row in &BETWEEN {
                let mut parts = [0f32; 4];
                for k in 0..12 {
                    parts[k & 3] += row[k] * now[k];
                }
                top = top.max(parts.iter().sum::<f32>().abs());
            }
        }
        top
    }
}

const AHEAD: usize = 96;
/// samples the limiter holds back
pub const LATE: usize = AHEAD - 1 + TruePeak::LATE;

/// Turns down before a peak arrives, so nothing gets over the ceiling and nothing is cut off.
pub struct Limiter {
    peaks: TruePeak,
    held: [Frame; LATE],
    /// how much each of the last samples has to be turned down
    need: [f32; AHEAD],
    /// the same with a slow way back up
    env: [f64; AHEAD],
    sum: f64,
    last: f32,
    at: usize,
}

impl Default for Limiter {
    fn default() -> Self {
        Limiter {
            peaks: TruePeak::default(),
            held: [[0.0; 2]; LATE],
            need: [1.0; AHEAD],
            env: [1.0; AHEAD],
            sum: AHEAD as f64,
            last: 1.0,
            at: 0,
        }
    }
}

impl Limiter {
    /// how many times lower the deepest cut made it
    pub fn run(&mut self, on: bool, ceiling: f32, buf: &mut Chunk) -> f32 {
        let back = 1.0 - keep(80.0, 1);
        let mut low = 1f32;
        for v in buf {
            let peak = self.peaks.step(*v);
            let slot = self.at % AHEAD;
            self.need[slot] = if on && peak > ceiling { ceiling / peak } else { 1.0 };
            // cheap while nothing is loud, which is nearly always
            let min = if self.last == 1.0 && self.need[slot] == 1.0 { 1.0 } else { self.need.iter().fold(1f32, |a, b| a.min(*b)) };
            self.last = min.min(self.last + (min - self.last) * back);
            if min == 1.0 && self.last > 0.99999 {
                self.last = 1.0;
            }
            self.sum += self.last as f64 - self.env[slot];
            self.env[slot] = self.last as f64;
            let g = if self.last == 1.0 && self.sum > AHEAD as f64 - 1e-9 { 1.0 } else { (self.sum / AHEAD as f64) as f32 };
            let h = self.at % LATE;
            let out = std::mem::replace(&mut self.held[h], *v);
            *v = out.map(|x| x * g);
            low = low.min(g);
            self.at += 1;
        }
        low
    }
}
