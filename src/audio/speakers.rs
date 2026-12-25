//! More speakers than two. Sound travels in pairs, always in this order: front, middle and subwoofer, back, sides.
use crate::audio::*;
use crate::model::*;
use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, SQRT_2};

pub const PAIRS: usize = 4;
/// one chunk for every pair of speakers
pub type Pairs = [Chunk; PAIRS];
/// a sample or level for every speaker
pub type Wide = [f32; 2 * PAIRS];

pub fn silence() -> Box<Pairs> {
    Box::new([[[0.0; 2]; CHUNK]; PAIRS])
}

/// where the channels of a file with so many of them belong, ffmpeg's usual order for each number
pub fn home(channels: usize) -> &'static [usize] {
    match channels {
        1 => &[0],
        3 => &[0, 1, 2],
        4 => &[0, 1, 4, 5],
        5 => &[0, 1, 2, 4, 5],
        6 => &[0, 1, 2, 3, 4, 5],
        8 => &[0, 1, 2, 3, 4, 5, 6, 7],
        _ => &[0, 1],
    }
}

/// Everything out of two speakers, after ITU-R BS.775: the middle and the surround 3 dB lower, no subwoofer.
pub fn fold(b: &[Chunk]) -> Chunk {
    let around = &b[2..];
    std::array::from_fn(|i| [0, 1].map(|c| b[0][i][c] + (b[1][i][0] + around.iter().map(|p| p[i][c]).sum::<f32>()) * FRAC_1_SQRT_2))
}

/// Gains that put a sound somewhere in the room.
#[derive(Clone, Copy, PartialEq, Default)]
pub struct Spot {
    front: f32,
    sides: f32,
    back: f32,
    middle: f32,
    low: f32,
}

impl Spot {
    pub fn new(place: Place, pan: f32, to: Speakers) -> Option<Spot> {
        if !to.wide() || place == Place::default() {
            return None;
        }
        let quarter = |x: f32| (x * FRAC_PI_2).sin_cos();
        let (front, sides, back) = match to {
            Speakers::Seven if place.back > 0.5 => {
                let (b, s) = quarter(place.back * 2.0 - 1.0);
                (0.0, s, b)
            }
            Speakers::Seven => {
                let (s, f) = quarter(place.back * 2.0);
                (f, s, 0.0)
            }
            _ => {
                let (b, f) = quarter(place.back);
                (f, 0.0, b)
            }
        };
        // hard left has nothing to share with the middle
        let (middle, rest) = quarter(place.middle * (1.0 - pan.abs()));
        Some(Spot { front: front * rest, sides, back, middle: front * middle, low: place.low })
    }
    fn parts(self) -> [f32; 5] {
        [self.front, self.sides, self.back, self.middle, self.low]
    }
}

/// moves the front pair of a strip to its spot
#[derive(Default)]
pub struct Placer {
    now: Option<[Glide; 5]>,
    low: Biquad,
}

impl Placer {
    pub fn run(&mut self, to: Option<Spot>, b: &mut Pairs) {
        let plain = Spot { front: 1.0, ..Default::default() };
        if to.is_none() && self.now.is_none_or(|n| n.map(|g| g.0) == plain.parts()) {
            return;
        }
        let to = to.unwrap_or(plain).parts();
        let now = self.now.get_or_insert(to.map(Glide));
        let g: [(f32, f32); 5] = std::array::from_fn(|i| now[i].to(to[i]));
        // the usual border of the subwoofer
        self.low.c = design(Shape::HighCut, &Band { on: true, freq: 120.0, gain: 0.0, q: FRAC_1_SQRT_2 });
        for i in 0..CHUNK {
            let [front, sides, back, middle, low] = g.map(|g| ramp(g, i));
            let v = b[0][i];
            // both sides together have as much power as the two front speakers had
            let mono = (v[0] + v[1]) * 0.5;
            b[0][i] = v.map(|x| x * front);
            b[1][i][0] += mono * SQRT_2 * middle;
            b[1][i][1] += self.low.step([mono as f64, 0.0])[0] as f32 * low;
            for c in 0..2 {
                b[2][i][c] += v[c] * back;
                b[3][i][c] += v[c] * sides;
            }
        }
        self.low.settle();
    }
}
