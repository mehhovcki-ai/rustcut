//! Changes painted on a part of a clip's sound: an area of the spectrogram and what to do there.
use crate::model::*;
use serde::{Deserialize, Serialize};

/// A spot in a sound: seconds into the file, and Hz.
pub type Spot = [f64; 2];

/// what was painted on the spectrogram
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Area {
    Box(Spot, Spot),
    Lasso(Vec<Spot>),
    /// a line, and how far it reaches to each side in seconds and octaves
    Brush(Vec<Spot>, Spot),
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Cure {
    /// quieter by this many dB
    Lower(f32),
    Remove,
    /// with what is heard around it
    Fill,
}

/// One change to a part of the sound of a clip. It stays with the clip, the file is never touched.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Repair {
    pub area: Area,
    pub cure: Cure,
}

const LOW: f64 = 10.0;

fn octave(hz: f64) -> f64 {
    hz.max(LOW).log2()
}

impl Area {
    fn spots(&self) -> &[Spot] {
        match self {
            Area::Box(a, b) => std::slice::from_ref(if a[0] < b[0] { a } else { b }),
            Area::Lasso(p) | Area::Brush(p, _) => p,
        }
    }

    /// first and last second it touches
    pub fn time(&self) -> (f64, f64) {
        if let Area::Box(a, b) = self {
            return (a[0].min(b[0]), a[0].max(b[0]));
        }
        let wide = if let Area::Brush(_, r) = self { r[0] } else { 0.0 };
        let (from, to) = self.spots().iter().fold((f64::MAX, f64::MIN), |(a, b), s| (a.min(s[0]), b.max(s[0])));
        (from - wide, to + wide)
    }

    /// how much a spot belongs to it, 0 to 1 with a soft edge
    pub fn at(&self, t: f64, hz: f64) -> f32 {
        let o = octave(hz);
        match self {
            Area::Box(a, b) => {
                let (f, g) = (octave(a[1].min(b[1])), octave(a[1].max(b[1])));
                (self.time().0 <= t && t <= self.time().1 && f <= o && o <= g) as u8 as f32
            }
            Area::Lasso(p) => {
                // a line from the spot to the right crosses the edge an odd number of times
                let odd = (0..p.len()).filter(|&i| {
                    let (a, b) = (p[i], p[(i + 1) % p.len()]);
                    let (ya, yb) = (octave(a[1]), octave(b[1]));
                    (ya > o) != (yb > o) && t < a[0] + (o - ya) / (yb - ya) * (b[0] - a[0])
                });
                (odd.count() % 2) as f32
            }
            Area::Brush(p, r) => {
                let to = |s: &Spot| [(s[0] - t) / r[0].max(1e-4), (octave(s[1]) - o) / r[1].max(1e-3)];
                let far = |a: Spot, b: Spot| {
                    let d = [b[0] - a[0], b[1] - a[1]];
                    let k = (-(a[0] * d[0] + a[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-12)).clamp(0.0, 1.0);
                    (a[0] + k * d[0]).hypot(a[1] + k * d[1])
                };
                let near = match p.len() {
                    1 => far(to(&p[0]), to(&p[0])),
                    _ => p.windows(2).map(|w| far(to(&w[0]), to(&w[1]))).fold(f64::MAX, f64::min),
                };
                ((1.0 - near) * 4.0).clamp(0.0, 1.0) as f32
            }
        }
    }
}

impl Clip {
    /// a number that changes with the repairs, 0 without any
    pub fn repairs_key(&self) -> u64 {
        let mut h = self.repairs.len() as u64;
        let mut add = |v: u64| h = (h ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29);
        for r in &self.repairs {
            match r.cure {
                Cure::Lower(db) => add(db.to_bits() as u64),
                Cure::Remove => add(1 << 40),
                Cure::Fill => add(2 << 40),
            }
            let (kind, last) = match &r.area {
                Area::Box(a, b) => (1, [*a, *b]),
                Area::Lasso(_) => (2, [[0.0; 2]; 2]),
                Area::Brush(_, r) => (3, [*r, [0.0; 2]]),
            };
            add(kind);
            r.area.spots().iter().chain(&last).flatten().for_each(|v| add(v.to_bits()));
        }
        h
    }

    pub(super) fn tidy_repairs(&mut self) {
        let good = |s: &Spot| s.iter().all(|v| v.is_finite()) && (-1.0..1e7).contains(&s[0]) && (0.0..=1e6).contains(&s[1]);
        self.repairs.retain(|r| match &r.area {
            Area::Box(a, b) => good(a) && good(b),
            Area::Lasso(p) => p.len() > 2 && p.len() <= 10_000 && p.iter().all(good),
            Area::Brush(p, r) => !p.is_empty() && p.len() <= 10_000 && p.iter().all(good) && good(r) && r[0] < 60.0 && r[1] < 20.0,
        });
        self.repairs.truncate(REPAIRS_MOST.most);
        for r in &mut self.repairs {
            if let Cure::Lower(db) = &mut r.cure {
                *db = if db.is_finite() { db.clamp(-60.0, 24.0) } else { 0.0 };
            }
        }
    }
}
