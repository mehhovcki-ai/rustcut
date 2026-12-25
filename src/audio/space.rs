//! Reverb and delay.
use crate::audio::*;
use crate::model::*;
use std::f32::consts::TAU;

/// how much of the dry and of the wet sound, half way both are full
fn blend(m: f32) -> (f32, f32) {
    ((2.0 - 2.0 * m).min(1.0), (2.0 * m).min(1.0))
}

/// Four allpasses smear the sound, then eight delay lines feed each other through a Hadamard matrix.
pub struct ReverbDsp {
    before: Box<[Frame; 8192]>,
    smear: Box<[[Frame; 1024]; 4]>,
    lines: Box<[[f32; 8]; 4096]>,
    low: [f32; 8],
    at: usize,
    sway: f32,
    mix: Glide,
}

/// What makes one kind of space: lengths in samples without common factors, so echoes do not pile up.
struct Walls {
    lines: [usize; 8],
    smear: [[usize; 2]; 4],
    /// the first echoes one hears apart: samples, and how loud left and right
    early: &'static [(usize, [f32; 2])],
}

const HALL: Walls =
    Walls { lines: [1567, 1801, 2053, 2311, 2609, 2903, 3203, 3557], smear: [[229, 241], [173, 181], [613, 631], [449, 463]], early: &[] };
/// a sheet of steel: dense at once, no walls to hear
const PLATE: Walls =
    Walls { lines: [887, 1009, 1153, 1289, 1433, 1583, 1721, 1867], smear: [[337, 353], [241, 251], [797, 811], [571, 577]], early: &[] };
/// close walls: a few clear reflections, then a short dense rest
const ROOM: Walls = Walls {
    lines: [601, 701, 811, 907, 1013, 1117, 1231, 1361],
    smear: [[113, 127], [83, 89], [211, 223], [157, 163]],
    early: &[(199, [0.5, 0.2]), (331, [0.2, 0.45]), (487, [0.35, 0.15]), (653, [0.1, 0.3]), (877, [0.22, 0.12]), (1103, [0.1, 0.18])],
};

impl ReverbDsp {
    pub fn new(r: &Reverb, _: i64) -> ReverbDsp {
        ReverbDsp {
            before: Box::new([[0.0; 2]; 8192]),
            smear: Box::new([[[0.0; 2]; 1024]; 4]),
            lines: Box::new([[0.0; 8]; 4096]),
            low: [0.0; 8],
            at: 0,
            sway: 0.0,
            mix: Glide(r.mix),
        }
    }
    pub fn run(&mut self, r: &Reverb, _: &Levels, buf: &mut Chunk) -> Work {
        let mix = self.mix.to(r.mix);
        let Walls { lines, smear, early } = match r.kind {
            Space::Hall => HALL,
            Space::Plate => PLATE,
            Space::Room => ROOM,
        };
        let back = lines.map(|n| 10f32.powf(-3.0 * n as f32 / (r.decay * SR as f32)));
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
            let mut first = [0.0; 2];
            for (far, g) in early {
                let old = self.before[at.wrapping_sub(before + far) & 8191];
                first = [first[0] + old[0] * g[0], first[1] + old[1] * g[1]];
            }
            for (n, (line, len)) in self.smear.iter_mut().zip(smear).enumerate() {
                let g = if n < 2 { 0.75 } else { 0.625 };
                let mut w = [0.0; 2];
                for c in 0..2 {
                    let old = line[at.wrapping_sub(len[c]) & 1023][c];
                    w[c] = x[c] - g * old + 1e-20;
                    x[c] = old + g * w[c];
                }
                line[at & 1023] = w;
            }
            let mut y = [0f32; 8];
            for k in 0..8 {
                y[k] = self.lines[at.wrapping_sub(lines[k]) & 4095][k];
            }
            for (s, k) in [0, 5].into_iter().enumerate() {
                let far = from[s] + (to[s] - from[s]) * i as f32 / CHUNK as f32;
                let (n, part) = (far as usize, far.fract());
                let read = |d: usize| self.lines[at.wrapping_sub(lines[k] + d) & 4095][k];
                y[k] = read(n) * (1.0 - part) + read(n + 1) * part;
            }
            for k in 0..8 {
                self.low[k] += (y[k] * back[k] - self.low[k]) * tone;
                y[k] = self.low[k];
            }
            let out = [y[0] - y[2] + y[4] - y[6], y[1] - y[3] + y[5] - y[7]];
            // the matrix, in three rounds of sums and differences
            let [a, b, c, d, e, f, g, h] = y;
            let [a, b, c, d, e, f, g, h] = [a + b, a - b, c + d, c - d, e + f, e - f, g + h, g - h];
            let [a, b, c, d, e, f, g, h] = [a + c, b + d, a - c, b - d, e + g, f + h, e - g, f - h];
            let y = [a + e, b + f, c + g, d + h, a - e, b - f, c - g, d - h];
            let new = &mut self.lines[at & 4095];
            for k in 0..8 {
                new[k] = y[k] * 0.353_553_4 + x[k & 1] + 1e-20;
            }
            let (dry, wet) = blend(ramp(mix, i));
            for c in 0..2 {
                v[c] = v[c] * dry + (out[c] * level + first[c]) * wet;
            }
        }
        NO_WORK
    }
}

pub struct DelayDsp {
    line: Vec<Frame>,
    low: Frame,
    at: usize,
    time: usize,
    mix: Glide,
}

const LONGEST: usize = 1 << 17;

impl DelayDsp {
    pub fn new(d: &Delay, _: i64) -> DelayDsp {
        DelayDsp { line: vec![[0.0; 2]; LONGEST], low: [0.0; 2], at: 0, time: Self::samples(d), mix: Glide(d.mix) }
    }
    fn samples(d: &Delay) -> usize {
        ((d.time * 0.001 * SR as f32) as usize).clamp(1, LONGEST - 1)
    }
    pub fn run(&mut self, d: &Delay, _: &Levels, buf: &mut Chunk) -> Work {
        let mix = self.mix.to(d.mix);
        let tone = 1.0 - (-TAU * d.tone / SR as f32).exp();
        let time = Self::samples(d);
        for (i, v) in buf.iter_mut().enumerate() {
            let at = self.at;
            self.at = at.wrapping_add(1);
            // a new time is faded to, not run to, or the echoes change their pitch
            let (old, new) = (self.line[at.wrapping_sub(self.time) & (LONGEST - 1)], self.line[at.wrapping_sub(time) & (LONGEST - 1)]);
            let x = ramp((0.0, 1.0), i);
            let echo = [0, 1].map(|c| old[c] + (new[c] - old[c]) * x);
            for c in 0..2 {
                self.low[c] += (echo[c] - self.low[c]) * tone;
            }
            let back = self.low.map(|x| x * d.feedback);
            self.line[at & (LONGEST - 1)] =
                if d.sides { [(v[0] + v[1]) * 0.5 + back[1] + 1e-20, back[0]] } else { [v[0] + back[0] + 1e-20, v[1] + back[1] + 1e-20] };
            let (dry, wet) = blend(ramp(mix, i));
            for c in 0..2 {
                v[c] = v[c] * dry + echo[c] * wet;
            }
        }
        self.time = time;
        NO_WORK
    }
}
