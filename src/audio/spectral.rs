//! Effects that take the sound apart into frequencies: noise, echo and voice.
use crate::audio::*;
use crate::model::*;
use std::f32::consts::{PI, TAU};

/// 43 ms, fine enough to tell the overtones of a low voice apart
pub const SPAN: usize = 2048;
/// a new spectrum every quarter of that
pub const HOP: usize = SPAN / 4;
const HALF: usize = SPAN / 2;

/// Cuts the sound into overlapping pieces, changes their spectra and adds them up again. Left and right travel as the
/// real and imaginary part of one transform.
pub struct Stft {
    fft: Fft,
    window: Vec<f32>,
    heard: Vec<C>,
    out: Vec<C>,
    second: bool,
}

impl Stft {
    /// chunks until a piece is complete
    pub const LATE: usize = SPAN / CHUNK - 1;

    pub fn new() -> Stft {
        let window = hann(SPAN).into_iter().map(f32::sqrt).collect();
        Stft { fft: Fft::new(SPAN), window, heard: vec![[0.0; 2]; SPAN], out: vec![[0.0; 2]; SPAN + CHUNK], second: false }
    }
    /// `change` gets a spectrum every other chunk
    pub fn run(&mut self, buf: &mut Chunk, change: impl FnOnce(&Fft, &mut [C])) {
        self.heard.copy_within(CHUNK.., 0);
        self.heard[SPAN - CHUNK..].copy_from_slice(buf);
        self.out.copy_within(CHUNK.., 0);
        self.out[SPAN..].fill([0.0; 2]);
        self.second = !self.second;
        if !self.second {
            let mut z: Vec<C> = self.heard.iter().zip(&self.window).map(|(v, w)| [v[0] * w, v[1] * w]).collect();
            self.fft.run(&mut z);
            change(&self.fft, &mut z);
            self.fft.back(&mut z);
            // four squared windows on top of each other make 2
            for ((o, v), w) in self.out.iter_mut().zip(&z).zip(&self.window) {
                *o = [o[0] + v[0] * w * 0.5, o[1] + v[1] * w * 0.5];
            }
        }
        buf.copy_from_slice(&self.out[..CHUNK]);
    }
}

/// power of both sides in every frequency, a full scale sine is 1
pub fn powers(z: &[C]) -> Vec<f32> {
    let n = z.len();
    let sq = |v: C| v[0] * v[0] + v[1] * v[1];
    // the window lets 2/pi of a sine through
    let k = 0.5 * (PI / n as f32).powi(2) * 0.5;
    (0..=n / 2).map(|i| (sq(z[i]) + sq(z[(n - i) % n])) * k).collect()
}

/// turn every frequency by a gain, the same for both sides
fn weigh(z: &mut [C], gains: &[f32]) {
    let n = z.len();
    for (i, g) in gains.iter().enumerate() {
        z[i] = z[i].map(|x| x * g);
        if i != 0 && i != n / 2 {
            z[n - i] = z[n - i].map(|x| x * g);
        }
    }
}

/// Decides how much of every frequency is wanted. It leans on what it decided for the moment before (Ephraim and Malah,
/// 1984), so single noisy spots do not open and close, which one would hear as chirping.
struct Judge {
    /// how far the wanted sound was over the unwanted one a moment ago
    before: Vec<f32>,
}

impl Judge {
    fn new() -> Judge {
        Judge { before: vec![1.0; HALF + 1] }
    }
    fn gains(&mut self, power: &[f32], unwanted: impl Fn(usize) -> f32, floor: f32, lean: f32) -> Vec<f32> {
        let mut gains: Vec<f32> = (0..power.len())
            .map(|i| {
                let over = power[i] / unwanted(i).max(1e-20);
                let wanted = (lean * self.before[i] + (1.0 - lean) * (over - 1.0).max(0.0)).max(0.003);
                let g = wanted / (1.0 + wanted);
                self.before[i] = g * g * over.min(1e6);
                g.max(floor)
            })
            .collect();
        // neighbours belong together, a gain that jumps between them rings
        let old = gains.clone();
        for i in 1..gains.len() - 1 {
            gains[i] = old[i - 1] * 0.25 + old[i] * 0.5 + old[i + 1] * 0.25;
        }
        gains
    }
}

pub struct NoiseDsp {
    stft: Stft,
    judge: Judge,
    /// the profile spread over all frequencies, and what it was made of
    noise: Vec<f32>,
    of: Option<(Profile, f32)>,
}

/// the noise of a profile at every frequency, as power
pub fn spread(p: &Profile) -> Vec<f32> {
    (0..=HALF)
        .map(|i| {
            let b = Profile::band(i as f32 * SR as f32 / SPAN as f32).clamp(0.0, Profile::BANDS as f32 - 1.0);
            let (n, x) = (b as usize, b.fract());
            let db = p.get(n) * (1.0 - x) + p.get((n + 1).min(Profile::BANDS - 1)) * x;
            10f32.powf(db / 10.0)
        })
        .collect()
}

impl NoiseDsp {
    pub fn new(_: &Noise, _: i64) -> NoiseDsp {
        NoiseDsp { stft: Stft::new(), judge: Judge::new(), noise: vec![], of: None }
    }
    pub fn run(&mut self, n: &Noise, _: &Levels, buf: &mut Chunk) -> Work {
        if self.of != Some((n.profile, n.more)) {
            self.of = Some((n.profile, n.more));
            // a little more than the mean, single moments of noise are louder than that
            let k = 1.25 * 10f32.powf(n.more / 10.0);
            self.noise = spread(&n.profile).into_iter().map(|v| v * k).collect();
        }
        let (judge, noise) = (&mut self.judge, &self.noise);
        self.stft.run(buf, |_, z| {
            let gains = judge.gains(&powers(z), |i| noise[i], from_db(-n.amount), 0.98);
            weigh(z, &gains);
        });
        NO_WORK
    }
}

/// Takes off what is left of a moment ago: an echo dies away evenly, so how loud it still is can be told from how loud
/// the sound was (Lebart, 2001).
pub struct EchoDsp {
    stft: Stft,
    judge: Judge,
    /// smoothed powers of the last moments
    past: std::collections::VecDeque<Vec<f32>>,
}

impl EchoDsp {
    /// moments of 11 ms after which the sound counts as echo
    const EARLY: usize = 5;

    pub fn new(_: &Echo, _: i64) -> EchoDsp {
        EchoDsp { stft: Stft::new(), judge: Judge::new(), past: Default::default() }
    }
    pub fn run(&mut self, e: &Echo, _: &Levels, buf: &mut Chunk) -> Work {
        let (judge, past) = (&mut self.judge, &mut self.past);
        self.stft.run(buf, |_, z| {
            let now = powers(z);
            // as a room of this length would let it die
            let per_hop = 10f32.powf(-6.0 * HOP as f32 / SR as f32 / e.length);
            let mut calm = now.clone();
            if let Some(last) = past.back() {
                calm.iter_mut().zip(last).for_each(|(c, l)| *c = (*c * 0.5 + l * 0.5).max(l * per_hop * 0.9));
            }
            past.push_back(calm);
            if past.len() <= Self::EARLY {
                return;
            }
            let old = past.pop_front().unwrap();
            let left = per_hop.powi(Self::EARLY as i32) * 0.8 * e.amount;
            let gains = judge.gains(&now, |i| old[i] * left, from_db(-24.0 * e.amount), 0.85);
            weigh(z, &gains);
        });
        NO_WORK
    }
}

// voice

pub struct VoiceDsp {
    stft: Stft,
    /// for both sides: phase of every frequency a moment ago, and how far it was turned
    sides: [[Vec<f32>; 2]; 2],
    dice: u32,
}

/// into -pi to pi
fn wrap(x: f32) -> f32 {
    x - TAU * (x / TAU).round()
}

/// The shape of a spectrum without its single overtones: what throat and mouth make of the voice.
fn envelope(fft: &Fft, power: &[f32]) -> Vec<f32> {
    // the slow part of the spectrum, seen as a wave itself
    let mut c: Vec<C> = (0..SPAN).map(|i| [0.5 * (power[i.min(SPAN - i)] + 1e-14).ln(), 0.0]).collect();
    fft.run(&mut c);
    for i in 0..=HALF {
        // overtones 400 Hz apart are at 120
        let keep = (1.0 - (i as f32 - 40.0) / 60.0).clamp(0.0, 1.0);
        c[i] = c[i].map(|x| x * keep);
        if i > 0 && i < HALF {
            c[SPAN - i] = c[SPAN - i].map(|x| x * keep);
        }
    }
    fft.back(&mut c);
    c[..=HALF].iter().map(|v| v[0].exp()).collect()
}

impl VoiceDsp {
    pub fn new(_: &Voice, _: i64) -> VoiceDsp {
        VoiceDsp { stft: Stft::new(), sides: std::array::from_fn(|_| std::array::from_fn(|_| vec![0.0; HALF + 1])), dice: 1 }
    }
    pub fn run(&mut self, v: &Voice, _: &Levels, buf: &mut Chunk) -> Work {
        let (sides, dice) = (&mut self.sides, &mut self.dice);
        self.stft.run(buf, |fft, z| {
            if *v == Voice::default() {
                return;
            }
            let shape = envelope(fft, &powers(z));
            let throat = 2f32.powf(-v.formant / 12.0);
            // the shape at a frequency of the new voice
            let at = |i: f32| {
                let x = (i * throat).min(HALF as f32 - 1.0);
                let (n, x) = (x as usize, x.fract());
                shape[n] * (1.0 - x) + shape[n + 1] * x
            };
            // both sides out of one transform
            let part = |side: usize| -> Vec<C> {
                let get = |i: usize| {
                    let (a, b) = (z[i], z[(SPAN - i) % SPAN]);
                    if side == 0 { [(a[0] + b[0]) * 0.5, (a[1] - b[1]) * 0.5] } else { [(a[1] + b[1]) * 0.5, (b[0] - a[0]) * 0.5] }
                };
                (0..=HALF).map(get).collect()
            };
            // most voices are the same on both sides
            let same = (1..HALF).step_by(7).all(|i| {
                let (a, b) = (z[i], z[SPAN - i]);
                let (l, r) = ([a[0] + b[0], a[1] - b[1]], [a[1] + b[1], b[0] - a[0]]);
                (l[0] - r[0]).abs() + (l[1] - r[1]).abs() <= 1e-4 * (l[0].abs() + l[1].abs()) + 1e-6
            });
            let one = |x: Vec<C>, memory: &mut [Vec<f32>; 2], dice: &mut u32| match v.kind {
                Speech::Natural => shift(&x, memory, 2f32.powf(v.pitch / 12.0), &shape, at),
                // one pulse per moment, so every sound gets the same pitch, `pitch` moves only the throat's part
                Speech::Robot => (0..=HALF)
                    .map(|i| {
                        let g = at(i as f32) / shape[i].max(1e-12);
                        let m = x[i][0].hypot(x[i][1]) * g * if i % 2 == 0 { 1.0 } else { -1.0 };
                        [m, 0.0]
                    })
                    .collect(),
                Speech::Whisper => {
                    let power: f32 = x.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum();
                    let mut y: Vec<C> = (0..=HALF)
                        .map(|i| {
                            *dice = dice.wrapping_mul(1664525).wrapping_add(1013904223);
                            let (s, c) = (*dice as f32 / u32::MAX as f32 * TAU).sin_cos();
                            // breath has no bass, and vowels keep their shape
                            let m = at(i as f32) * (i as f32 / 20.0).min(1.0);
                            [m * c, m * s]
                        })
                        .collect();
                    let new: f32 = y.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum();
                    let k = (power / new.max(1e-20)).sqrt();
                    y.iter_mut().for_each(|v| *v = v.map(|x| x * k));
                    y
                }
            };
            let l = one(part(0), &mut sides[0], dice);
            let r = if same { l.clone() } else { one(part(1), &mut sides[1], dice) };
            for i in 0..=HALF {
                // the lowest and the highest have no phase
                let real = |v: C| if i % HALF == 0 { [v[0], 0.0] } else { v };
                let (l, r) = (real(l[i]), real(r[i]));
                z[i] = [l[0] - r[1], l[1] + r[0]];
                if i > 0 && i < HALF {
                    z[SPAN - i] = [l[0] + r[1], r[0] - l[1]];
                }
            }
        });
        NO_WORK
    }
}

/// Move every overtone, with all around it, to its new place (Laroche and Dolson, 1999). `turned` keeps the phases going.
fn shift(x: &[C], [phase, turned]: &mut [Vec<f32>; 2], ratio: f32, shape: &[f32], at: impl Fn(f32) -> f32) -> Vec<C> {
    let size: Vec<f32> = x.iter().map(|v| v[0] * v[0] + v[1] * v[1]).collect();
    let now: Vec<f32> = x.iter().map(|v| v[1].atan2(v[0])).collect();
    let mut out = vec![[0.0; 2]; HALF + 1];
    let mut new_turned = vec![0.0; HALF + 1];
    let is_top = |i: usize| (1..=2).all(|d| (i < d || size[i] >= size[i - d]) && (i + d > HALF || size[i] > size[i + d]));
    let tops: Vec<usize> = (1..HALF).filter(|i| is_top(*i)).collect();
    let mut from = 0;
    for (n, &top) in tops.iter().enumerate() {
        // its land ends at the lowest point before the next one
        let to = tops.get(n + 1).map_or(HALF + 1, |next| (top..*next).min_by(|a, b| size[*a].total_cmp(&size[*b])).unwrap() + 1);
        // how far the phase really went tells the frequency exactly
        let step = TAU * HOP as f32 / SPAN as f32;
        let freq = top as f32 + wrap(now[top] - phase[top] - step * top as f32) / step;
        let move_by = freq * (ratio - 1.0);
        let bins = move_by.round() as i64;
        let turn = wrap(turned[top] + move_by * step);
        // measured from the middle of the window, where a move by whole bins changes nothing
        let (s, c) = (turn + if bins % 2 == 0 { 0.0 } else { PI }).sin_cos();
        for i in from..to {
            new_turned[i] = turn;
            let j = i as i64 + bins;
            if (0..=HALF as i64).contains(&j) {
                let g = (at(j as f32) / shape[i].max(1e-12)).min(30.0);
                let v = mul(x[i], [c * g, s * g]);
                let o = &mut out[j as usize];
                *o = [o[0] + v[0], o[1] + v[1]];
            }
        }
        from = to;
    }
    (*phase, *turned) = (now, new_turned);
    out
}
