//! Frame rates, and how frames, seconds and sound samples convert into each other.
use serde::{Deserialize, Serialize};

pub type Id = u64;

pub const SR: i64 = 48000;

pub(super) const FAR: i64 = 1 << 40;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Fps {
    pub num: u32,
    pub den: u32,
}

impl Fps {
    const RATES: [(u32, u32); 11] =
        [(24000, 1001), (24, 1), (25, 1), (30000, 1001), (30, 1), (50, 1), (60000, 1001), (60, 1), (120, 1), (144, 1), (240, 1)];

    pub fn usual() -> [Fps; 11] {
        Self::RATES.map(|(num, den)| Fps { num, den })
    }
    /// the usual rate closest to a measured one, phones and screen recorders are never exact
    pub fn nearest(fps: f64) -> Fps {
        Self::usual().into_iter().min_by(|a, b| (a.f64() - fps).abs().total_cmp(&(b.f64() - fps).abs())).unwrap()
    }
    pub fn f64(self) -> f64 {
        self.num as f64 / self.den as f64
    }
    pub fn secs(self, frame: i64) -> f64 {
        frame as f64 * self.den as f64 / self.num as f64
    }
    pub fn sample(self, frame: i64) -> i64 {
        (frame as i128 * SR as i128 * self.den as i128).div_euclid(self.num as i128) as i64
    }
    pub fn frame_of_sample(self, sample: i64) -> i64 {
        // sample() floors, so nudge by one to land back on the same frame
        ((sample + 1) as i128 * self.num as i128).div_euclid(SR as i128 * self.den as i128) as i64
    }
}
