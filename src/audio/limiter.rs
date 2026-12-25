//! The end of the mix: nothing gets louder than allowed.
use crate::audio::*;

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

/// Turns down before a peak arrives, so nothing gets over the ceiling and nothing is cut off. All speakers together,
/// or the sound would move about.
pub struct Limiter {
    /// one for each pair of speakers
    pairs: Vec<(TruePeak, [Frame; LATE])>,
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
        Limiter { pairs: vec![], need: [1.0; AHEAD], env: [1.0; AHEAD], sum: AHEAD as f64, last: 1.0, at: 0 }
    }
}

impl Limiter {
    /// how many times lower the deepest cut made it
    pub fn run(&mut self, on: bool, ceiling: f32, bufs: &mut [Chunk]) -> f32 {
        let back = 1.0 - keep(80.0, 1);
        let mut low = 1f32;
        self.pairs.resize_with(bufs.len(), || (TruePeak::default(), [[0.0; 2]; LATE]));
        for i in 0..CHUNK {
            let mut peak = 0f32;
            for ((peaks, _), b) in self.pairs.iter_mut().zip(bufs.iter()) {
                peak = peak.max(peaks.step(b[i]));
            }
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
            for ((_, held), b) in self.pairs.iter_mut().zip(bufs.iter_mut()) {
                b[i] = std::mem::replace(&mut held[h], b[i]).map(|x| x * g);
            }
            low = low.min(g);
            self.at += 1;
        }
        low
    }
}
