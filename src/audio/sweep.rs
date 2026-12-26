//! Effects that move by themselves: chorus, flanger, phaser and tremolo.
use crate::audio::*;
use crate::model::*;
use std::f32::consts::TAU;

/// A slow wave. It starts where it would be had it run since the start of the project.
struct Wave(f32);

impl Wave {
    fn new(rate: f32, at: i64) -> Wave {
        Wave((at as f64 / SR as f64 * rate as f64).rem_euclid(1.0) as f32)
    }
    /// how far round it is at both ends of the chunk, counted on past 1
    fn turn(&mut self, rate: f32) -> (f32, f32) {
        let from = self.0;
        let to = from + rate * CHUNK as f32 / SR as f32;
        self.0 = to.fract();
        (from, to)
    }
}

/// the last 85 ms of a sound
pub(super) struct Line {
    past: Box<[Frame; 4096]>,
    at: usize,
}

impl Line {
    pub fn new() -> Line {
        Line { past: Box::new([[0.0; 2]; 4096]), at: 0 }
    }
    pub fn push(&mut self, v: Frame) {
        self.at = self.at.wrapping_add(1);
        self.past[self.at & 4095] = v;
    }
    /// one side `ms` ago, a curve through four samples
    pub fn read(&self, ms: f32, c: usize) -> f32 {
        let far = (ms * 0.001 * SR as f32).clamp(1.0, 4090.0);
        let (n, x) = (far as usize, far.fract());
        let get = |k: usize| self.past[self.at.wrapping_sub(n + k).wrapping_add(1) & 4095][c];
        let [a, b, d, e] = [0, 1, 2, 3].map(get);
        let k = [(d - a) * 0.5, a - 2.5 * b + 2.0 * d - 0.5 * e, (e - a) * 0.5 + 1.5 * (b - d)];
        b + x * (k[0] + x * (k[1] + x * k[2]))
    }
}

pub struct ChorusDsp {
    line: Line,
    wave: Wave,
    depth: Glide,
    delay: Glide,
}

impl ChorusDsp {
    pub fn new(c: &Chorus, at: i64) -> ChorusDsp {
        ChorusDsp { line: Line::new(), wave: Wave::new(c.rate, at), depth: Glide(c.depth), delay: Glide(c.delay) }
    }
    pub fn run(&mut self, c: &Chorus, _: &Levels, buf: &mut Chunk) -> Work {
        let (turn, depth, delay) = (self.wave.turn(c.rate), self.depth.to(c.depth), self.delay.to(c.delay));
        // three voices a third of a turn apart, the right side a quarter behind the left
        let far = |i: usize| -> [f32; 6] {
            let (t, depth, delay) = (ramp(turn, i), ramp(depth, i), ramp(delay, i));
            std::array::from_fn(|k| delay + depth * (TAU * (t + (k % 3) as f32 / 3.0 + (k / 3) as f32 * 0.25)).sin())
        };
        let mut from = far(0);
        for (n, part) in buf.chunks_exact_mut(STEP).enumerate() {
            let to = far((n + 1) * STEP);
            for (i, v) in part.iter_mut().enumerate() {
                self.line.push(*v);
                let x = i as f32 / STEP as f32;
                let voice = |k: usize| self.line.read(from[k] + (to[k] - from[k]) * x, k / 3);
                *v = [(voice(0) + voice(1) + voice(2)) * 0.577, (voice(3) + voice(4) + voice(5)) * 0.577];
            }
            from = to;
        }
        NO_WORK
    }
}

pub struct FlangeDsp {
    line: Line,
    wave: Wave,
    depth: Glide,
    delay: Glide,
    back: Glide,
}

impl FlangeDsp {
    pub fn new(f: &Flanger, at: i64) -> FlangeDsp {
        let (depth, delay, back) = (Glide(f.depth), Glide(f.delay), Glide(f.feedback));
        FlangeDsp { line: Line::new(), wave: Wave::new(f.rate, at), depth, delay, back }
    }
    pub fn run(&mut self, f: &Flanger, _: &Levels, buf: &mut Chunk) -> Work {
        let (turn, depth) = (self.wave.turn(f.rate), self.depth.to(f.depth));
        let (delay, back) = (self.delay.to(f.delay), self.back.to(f.feedback));
        for (i, v) in buf.iter_mut().enumerate() {
            let (t, depth, delay, back) = (ramp(turn, i), ramp(depth, i), ramp(delay, i), ramp(back, i));
            let out = [0, 1].map(|s| {
                // up from the shortest delay, so the sweep reaches it
                // the line still ends one sample ago
                self.line.read(delay + depth * (0.5 - 0.5 * (TAU * (t + s as f32 * 0.25)).cos()) - 1000.0 / SR as f32, s)
            });
            self.line.push([v[0] + out[0] * back + 1e-20, v[1] + out[1] * back + 1e-20]);
            *v = out;
        }
        NO_WORK
    }
}

/// Six allpasses that turn the phase, mixed with the dry sound three notches come out.
pub struct PhaseDsp {
    past: [Frame; 6],
    last: Frame,
    wave: Wave,
}

impl PhaseDsp {
    pub fn new(p: &Phaser, at: i64) -> PhaseDsp {
        PhaseDsp { past: [[0.0; 2]; 6], last: [0.0; 2], wave: Wave::new(p.rate, at) }
    }
    pub fn run(&mut self, p: &Phaser, _: &Levels, buf: &mut Chunk) -> Work {
        let turn = self.wave.turn(p.rate);
        let tune = |t: f32| {
            let freq = (p.freq * 2f32.powf(p.depth * (TAU * t).sin())).clamp(20.0, 20000.0);
            let x = (std::f32::consts::PI * freq / SR as f32).tan();
            (x - 1.0) / (x + 1.0)
        };
        for (n, part) in buf.chunks_exact_mut(STEP).enumerate() {
            let t = ramp(turn, n * STEP);
            let k = [tune(t), tune(t + 0.25)];
            for v in part {
                for c in 0..2 {
                    let mut x = v[c] + self.last[c] * p.feedback;
                    for old in &mut self.past {
                        let y = k[c] * x + old[c];
                        old[c] = x - k[c] * y + 1e-20;
                        x = y;
                    }
                    (self.last[c], v[c]) = (x, x);
                }
            }
        }
        NO_WORK
    }
}

pub struct TremoloDsp {
    wave: Wave,
    depth: Glide,
}

impl TremoloDsp {
    pub fn new(t: &Tremolo, at: i64) -> TremoloDsp {
        TremoloDsp { wave: Wave::new(t.rate, at), depth: Glide(t.depth) }
    }
    pub fn run(&mut self, t: &Tremolo, _: &Levels, buf: &mut Chunk) -> Work {
        let (turn, depth) = (self.wave.turn(t.rate), self.depth.to(t.depth));
        for (i, v) in buf.iter_mut().enumerate() {
            let (x, depth) = (ramp(turn, i), ramp(depth, i));
            let g = |x: f32| 1.0 - depth * (0.5 - 0.5 * (TAU * x).cos());
            *v = [v[0] * g(x), v[1] * g(x + 0.5 * t.sides)];
        }
        NO_WORK
    }
}
