//! Distortion and everything that bends the wave. New overtones above half the sample rate would come back as wrong
//! tones, so the bending happens at four times the rate, and with the mean of the curve between two samples
//! (antiderivative antialiasing) instead of single points.
use crate::audio::*;
use crate::model::*;

/// Doubles or halves the sample rate with a filter that has only every other tap.
struct Half {
    /// one side, from the middle out
    taps: Vec<f32>,
    up: Vec<Frame>,
    down: Vec<Frame>,
}

impl Half {
    fn new(n: usize) -> Half {
        // a sinc in a Kaiser window
        let bessel =
            |x: f64| (1..30).fold((1.0, 1.0), |(sum, t), k| (sum + t * (x / 2.0 / k as f64).powi(2), t * (x / 2.0 / k as f64).powi(2))).0;
        let mut taps: Vec<f64> = (0..n)
            .map(|q| {
                let k = 2.0 * q as f64 + 1.0;
                let sinc = (k * std::f64::consts::FRAC_PI_2).sin() / (k * std::f64::consts::PI);
                sinc * bessel(8.0 * (1.0 - (k / (2 * n) as f64).powi(2)).sqrt()) / bessel(8.0)
            })
            .collect();
        let sum: f64 = taps.iter().sum();
        taps.iter_mut().for_each(|t| *t *= 0.25 / sum);
        Half { taps: taps.iter().map(|t| *t as f32).collect(), up: vec![[0.0; 2]; 2 * n], down: vec![[0.0; 2]; 4 * n] }
    }
    /// `past` holds what came before `x`, and afterwards the end of `x`
    fn joined(past: &mut Vec<Frame>, x: &[Frame]) -> Vec<Frame> {
        let all = [&past[..], x].concat();
        let n = past.len();
        past.copy_from_slice(&all[all.len() - n..]);
        all
    }
    /// twice as many samples
    fn up(&mut self, x: &[Frame]) -> Vec<Frame> {
        let n = self.taps.len();
        let all = Self::joined(&mut self.up, x);
        let mut out = Vec::with_capacity(x.len() * 2);
        for i in 0..x.len() {
            let now = &all[i + 1..i + 1 + 2 * n];
            let (old, new) = now.split_at(n);
            let mut y = [0f32; 2];
            for ((a, b), t) in new.iter().zip(old.iter().rev()).zip(&self.taps) {
                y = [y[0] + (a[0] + b[0]) * t, y[1] + (a[1] + b[1]) * t];
            }
            out.extend([y.map(|v| v * 2.0), new[0]]);
        }
        out
    }
    /// Half as many samples. Up and down together take 2n - 1 of the slow samples, and `more` on top.
    fn down(&mut self, x: &[Frame], more: usize) -> Vec<Frame> {
        let all = Self::joined(&mut self.down, x);
        let first = 2 * self.taps.len() + 1 - 2 * more;
        (0..x.len() / 2)
            .map(|i| {
                let mid = first + 2 * i;
                let mut y = all[mid].map(|v| v * 0.5);
                for (q, t) in self.taps.iter().enumerate() {
                    let (a, b) = (all[mid - 2 * q - 1], all[mid + 2 * q + 1]);
                    y = [y[0] + (a[0] + b[0]) * t, y[1] + (a[1] + b[1]) * t];
                }
                y
            })
            .collect()
    }
}

/// runs `f` at four times the rate, everything comes out exactly one chunk later
struct Fast {
    outer: Half,
    inner: Half,
    held: Vec<Frame>,
}

impl Fast {
    /// samples the four filters take, measured by the test `bent_sound_keeps_its_time`
    const TAKES: usize = 36;
    fn new() -> Fast {
        Fast { outer: Half::new(16), inner: Half::new(5), held: vec![[0.0; 2]; CHUNK - Self::TAKES] }
    }
    fn run(&mut self, buf: &mut Chunk, f: impl FnMut(&mut Frame)) {
        let mut wide = self.outer.up(buf);
        wide = self.inner.up(&wide);
        wide.iter_mut().for_each(f);
        wide = self.inner.down(&wide, 1); // or it would be half a sample off
        let out = self.outer.down(&wide, 0);
        let all = Half::joined(&mut self.held, &out);
        buf.copy_from_slice(&all[..CHUNK]);
    }
}

/// what a distortion makes of a sample
pub fn curve(kind: Dirt, x: f64) -> f64 {
    match kind {
        Dirt::Soft => x.tanh(),
        Dirt::Hard => x.clamp(-1.0, 1.0),
        // one half gives in sooner than the other, that makes even overtones
        Dirt::Tube if x >= 0.0 => -(-x).exp_m1(),
        Dirt::Tube => 2.0 * (x / 2.0).exp_m1(),
        Dirt::Crush => x,
    }
}

/// the area under the curve
fn area(kind: Dirt, x: f64) -> f64 {
    match kind {
        Dirt::Soft => x.abs() + (-2.0 * x.abs()).exp().ln_1p() - std::f64::consts::LN_2,
        Dirt::Hard if x.abs() < 1.0 => x * x / 2.0,
        Dirt::Hard => x.abs() - 0.5,
        Dirt::Tube if x >= 0.0 => x + (-x).exp_m1(),
        Dirt::Tube => 4.0 * (x / 2.0).exp_m1() - 2.0 * x,
        Dirt::Crush => x * x / 2.0,
    }
}

/// the mean of the curve on the way from the last sample to this one
fn bend(kind: Dirt, old: &mut (f64, f64), x: f64) -> f64 {
    let now = area(kind, x);
    let (from, was) = std::mem::replace(old, (x, now));
    if (x - from).abs() < 1e-5 { curve(kind, (x + from) / 2.0) } else { (now - was) / (x - from) }
}

pub struct DirtDsp {
    fast: Fast,
    old: [(f64, f64); 2],
    /// the bit crusher holds a sample until the next one is due
    held: Frame,
    due: f32,
    drive: Glide,
    level: Glide,
    tone: Biquad,
    /// takes away what an uneven curve shifts
    block: Biquad,
}

impl DirtDsp {
    pub fn new(d: &Distortion, _: i64) -> DirtDsp {
        DirtDsp {
            fast: Fast::new(),
            old: [(0.0, 0.0); 2],
            held: [0.0; 2],
            due: 0.0,
            drive: Glide(d.drive),
            level: Glide(d.level),
            tone: Biquad::default(),
            block: Biquad::new(design(Shape::LowCut, &Band { on: true, freq: 10.0, gain: 0.0, q: 0.7 })),
        }
    }
    pub fn run(&mut self, d: &Distortion, _: &Levels, buf: &mut Chunk) -> Work {
        let (drive, level) = (self.drive.to(d.drive), self.level.to(d.level));
        for (i, v) in buf.iter_mut().enumerate() {
            let g = from_db(ramp(drive, i));
            *v = v.map(|x| x * g);
        }
        let (old, held, due) = (&mut self.old, &mut self.held, &mut self.due);
        let step = 2f32.powf(1.0 - d.bits);
        let pace = d.rate / (4 * SR) as f32;
        let crush = d.kind == Dirt::Crush;
        self.fast.run(buf, |v| {
            if crush {
                *due += pace;
                if *due >= 1.0 {
                    *due -= 1.0;
                    *held = v.map(|x| (x.clamp(-1.0, 1.0) / step).round() * step);
                }
                *v = *held;
            } else {
                *v = [0, 1].map(|c| bend(d.kind, &mut old[c], v[c] as f64) as f32);
            }
        });
        self.tone.c = design(Shape::HighCut, &Band { on: true, freq: d.tone, gain: 0.0, q: 0.7 });
        let open = d.tone >= 20000.0;
        for (i, v) in buf.iter_mut().enumerate() {
            let g = from_db(ramp(level, i)) as f64;
            let x = v.map(f64::from);
            let x = if open { x } else { self.tone.step(x) };
            *v = self.block.step(x).map(|x| (x * g) as f32);
        }
        self.tone.settle();
        self.block.settle();
        NO_WORK
    }
}

/// New overtones from what is above a frequency, added to the sound.
pub struct ExciteDsp {
    fast: Fast,
    dry: Chunk,
    old: [(f64, f64); 2],
    cuts: [Biquad; 2],
}

impl ExciteDsp {
    pub fn new(_: &Exciter, _: i64) -> ExciteDsp {
        ExciteDsp { fast: Fast::new(), dry: [[0.0; 2]; CHUNK], old: [(0.0, 0.0); 2], cuts: Default::default() }
    }
    pub fn run(&mut self, e: &Exciter, _: &Levels, buf: &mut Chunk) -> Work {
        let dry = std::mem::replace(&mut self.dry, *buf);
        let cut = design(Shape::LowCut, &Band { on: true, freq: e.freq, gain: 0.0, q: 0.7 });
        self.cuts.iter_mut().for_each(|c| c.c = cut);
        let g = from_db(e.drive);
        for v in buf.iter_mut() {
            *v = self.cuts[0].step(v.map(f64::from)).map(|x| x as f32 * g);
        }
        let old = &mut self.old;
        self.fast.run(buf, |v| *v = [0, 1].map(|c| bend(Dirt::Tube, &mut old[c], v[c] as f64) as f32));
        for (v, d) in buf.iter_mut().zip(dry) {
            // back to where it came from, louder only where it was bent
            let new = self.cuts[1].step(v.map(f64::from)).map(|x| x as f32 * 2.0 / g.max(1.0).sqrt());
            *v = [d[0] + new[0], d[1] + new[1]];
        }
        self.cuts.iter_mut().for_each(Biquad::settle);
        NO_WORK
    }
}
