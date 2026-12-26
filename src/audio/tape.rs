//! A recording that sounds as if it came from a worn cassette or an old record. All chance in it comes from the sample a
//! moment has in the project, so the same moment always sounds the same, wherever playing began.
use crate::audio::sweep::Line; // the model has another one
use crate::audio::*;
use crate::model::*;
use std::f32::consts::{PI, TAU};

/// a record goes around 33 and a third times a minute
const ROUND: i64 = SR * 9 / 5;

/// 0 to 1, always the same for the same number. `kind` keeps things apart that must not happen together.
fn chance(n: i64, kind: u64) -> f32 {
    let mut x = (n as u64).wrapping_add(kind << 56).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

/// a line that wanders between -1 and 1, with a new aim every `every` samples
fn wander(at: i64, every: i64, kind: u64) -> f32 {
    let x = at.rem_euclid(every) as f32 / every as f32;
    let [a, b] = [0, 1].map(|k| chance(at.div_euclid(every) + k, kind) * 2.0 - 1.0);
    a + (b - a) * x * x * (3.0 - 2.0 * x)
}

/// a wave of so many samples
fn wave(at: i64, long: i64) -> f32 {
    (at.rem_euclid(long) as f32 / long as f32 * TAU).sin()
}

/// How far the tape is from where it should be, in ms: pulled slowly by a motor or a bent record, shaken quickly by a worn
/// wheel. In full it is up to 3 % too fast or too slow with the first and 1 % with the second.
fn pull(at: i64, slow: f32, fast: f32) -> f32 {
    slow * (4.5 * wave(at, ROUND) + 4.0 * wander(at, SR * 3 / 5, 1)) + fast * (0.12 * wave(at, SR / 7) + 0.1 * wander(at, SR / 22, 2))
}

/// The tape is a little away from the head, 0 to 1. At most once in 0.4 s.
fn lifted(at: i64, often: f32) -> f32 {
    const EVERY: i64 = SR * 2 / 5;
    let (n, x) = (at.div_euclid(EVERY), at.rem_euclid(EVERY) as f32 / EVERY as f32);
    if chance(n, 3) >= often * 0.35 {
        return 0.0;
    }
    let half = 0.05 + 0.17 * chance(n, 4);
    let middle = 0.25 + 0.5 * chance(n, 5);
    let far = ((x - middle).abs() / half).min(1.0);
    (0.5 + 0.5 * (PI * far).cos()) * (0.4 + 0.6 * chance(n, 6))
}

/// one tick of a needle on dust: how far into it, how long, how high
fn tick(k: i64, long: f32, hz: f32) -> f32 {
    if k < 0 { 0.0 } else { (-k as f32 / long).exp() * (TAU * hz * k as f32 / SR as f32 + 0.6).sin() }
}

/// dust everywhere, and scratches that come back each time the record has gone around
fn crackle(at: i64, much: f32) -> Frame {
    const EVERY: i64 = SR / 200;
    let (n, k) = (at.div_euclid(EVERY), at.rem_euclid(EVERY));
    let mut out = [0.0; 2];
    if chance(n, 7) < much * 0.25 {
        let from = (chance(n, 8) * 100.0) as i64;
        // most are small
        let loud = 0.006 + 0.25 * chance(n, 9).powi(6);
        let side = chance(n, 10);
        let v = loud * tick(k - from, 3.0 + 9.0 * chance(n, 11), 1500.0 + 4000.0 * chance(n, 12));
        out = [v * (1.0 - side * 0.8), v * (0.2 + side * 0.8)];
    }
    let (n, k) = (at.div_euclid(ROUND), at.rem_euclid(ROUND));
    for (i, place) in [(0, 0.13), (1, 0.171), (2, 0.62)] {
        let k = k - (place * ROUND as f32) as i64;
        if (0..1500).contains(&k) && chance(n, 13 + i) < 0.75 {
            let v = (0.12 + 0.18 * chance(n, 16 + i)) * tick(k, 90.0, 260.0);
            out = out.map(|o| o + v);
        }
    }
    out.map(|v| v * much.sqrt())
}

/// a small box around it: milliseconds, and how loud left and right
const BOX: [(f32, [f32; 2]); 8] = [
    (3.1, [0.5, 0.3]),
    (5.3, [-0.3, 0.45]),
    (8.9, [0.4, -0.25]),
    (13.7, [-0.2, 0.35]),
    (19.1, [0.28, 0.2]),
    (26.3, [0.16, -0.22]),
    (34.9, [-0.14, 0.1]),
    (45.7, [0.08, 0.1]),
];

pub struct TapeDsp {
    at: i64,
    line: Line,
    /// each value at its age, as it is now
    now: [Glide; 8],
    dirt: DirtDsp,
    hiss: [Biquad; 2],
}

impl TapeDsp {
    /// so many chunks the sound lies on the tape, it can come sooner and later than that
    const LIES: usize = 3;
    /// one more for the saturation
    pub const LATE: usize = Self::LIES + 1;

    fn values(t: &Aged) -> [f32; 8] {
        [t.slow, t.fast, t.dull, t.drive, t.hiss, t.crackle, t.drops, t.room].map(|v| v * t.age)
    }
    /// The saturation is the one of the distortion, which also takes the highs. What is quiet stays as loud as it was.
    fn bent(dull: f32, drive: f32) -> Distortion {
        let db = -30.0 + 48.0 * drive;
        let level = -db + 0.1 * db.max(0.0);
        Distortion { kind: Dirt::Tube, drive: db, tone: 20000.0 * 0.09f32.powf(dull), level, ..Default::default() }
    }
    pub fn new(t: &Aged, at: i64) -> TapeDsp {
        let v = Self::values(t);
        let band = |freq| Band { on: true, freq, gain: 0.0, q: 0.6 };
        let hiss = [design(Shape::LowCut, &band(900.0)), design(Shape::HighCut, &band(9000.0))].map(Biquad::new);
        TapeDsp { at, line: Line::new(), now: v.map(Glide), dirt: DirtDsp::new(&Self::bent(v[2], v[3]), at), hiss }
    }
    pub fn run(&mut self, t: &Aged, levels: &Levels, buf: &mut Chunk) -> Work {
        let to = Self::values(t);
        let v: [(f32, f32); 8] = std::array::from_fn(|i| self.now[i].to(to[i]));
        let [slow, fast, dull, drive, hiss, crackles, drops, room] = v;
        let at = self.at;
        self.at += CHUNK as i64;

        let lies = (Self::LIES * CHUNK) as f32 * 1000.0 / SR as f32;
        for (i, x) in buf.iter_mut().enumerate() {
            self.line.push(*x);
            let ms = lies + pull(at + i as i64, ramp(slow, i), ramp(fast, i));
            *x = [0, 1].map(|c| self.line.read(ms, c));
            let room = ramp(room, i);
            if room > 0.0 {
                for (far, g) in BOX {
                    let echo = (self.line.read(ms + far, 0) + self.line.read(ms + far, 1)) * 0.5 * room;
                    *x = [x[0] + echo * g[0], x[1] + echo * g[1]];
                }
            }
        }
        self.dirt.run(&Self::bent(dull.1, drive.1), levels, buf);
        for (i, x) in buf.iter_mut().enumerate() {
            let s = at + i as i64;
            let g = 1.0 - lifted(s, ramp(drops, i));
            // with some hiss there is a little, with all of it a lot
            let much = ramp(hiss, i).powi(2) * 0.09;
            let white = [chance(s, 20), chance(s, 21)].map(|v| (v as f64 - 0.5) * much as f64);
            let [low, high] = &mut self.hiss;
            let air = high.step(low.step(white));
            let dust = if crackles != (0.0, 0.0) { crackle(s, ramp(crackles, i)) } else { [0.0; 2] };
            *x = [0, 1].map(|c| x[c] * g + air[c] as f32 + dust[c]);
        }
        self.hiss.iter_mut().for_each(Biquad::settle);
        NO_WORK
    }
}

/// a moment of it for the eye
pub struct Worn {
    /// how much too fast it runs, as a share
    pub pitch: f32,
    pub level: f32,
    /// the loudest crackle in it
    pub tick: f32,
}

pub fn worn(t: &Aged, at: i64, long: i64) -> Worn {
    let [slow, fast, _, _, _, crackles, drops, _] = TapeDsp::values(t);
    let ms = long as f32 * 1000.0 / SR as f32;
    let tick = |i: i64| crackle(at + i, crackles)[0].abs();
    Worn {
        pitch: (pull(at, slow, fast) - pull(at + long, slow, fast)) / ms,
        level: 1.0 - lifted(at, drops),
        tick: if crackles > 0.0 { (0..long).step_by(4).map(tick).fold(0.0, f32::max) } else { 0.0 },
    }
}
