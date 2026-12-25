use crate::model::*;
use serde::{Deserialize, Serialize};

/// the sound that drives something: a picture, a value
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Hear {
    #[default]
    Mix,
    /// `Track::id`, heard also when the track is muted or its fader is down
    Track(Id),
    /// a clip before its volume
    Clip(Id),
}

/// which part of a sound
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[allow(dead_code)] // see `Bank::level`
pub enum Tones {
    #[default]
    All,
    /// the kick and the bass
    Low,
    /// voices and most instruments
    Mid,
    /// cymbals and hiss
    High,
    /// from and to in Hz
    From(f32, f32),
}

impl Tones {
    pub const LOWEST: f32 = 30.0;
    pub const HIGHEST: f32 = 16000.0;

    pub fn hz(self) -> (f32, f32) {
        match self {
            Tones::All => (Self::LOWEST, Self::HIGHEST),
            Tones::Low => (Self::LOWEST, 160.0),
            Tones::Mid => (300.0, 3000.0),
            Tones::High => (4000.0, Self::HIGHEST),
            Tones::From(a, b) => (a, b),
        }
    }
    /// values from a file that make no sense
    #[allow(dead_code)] // for whoever saves one: expressions, beat pulses
    pub fn tidy(&mut self) {
        if let Tones::From(a, b) = self {
            let ok = |v: f32, or: f32| if v.is_finite() { v.clamp(Self::LOWEST, Self::HIGHEST) } else { or };
            (*a, *b) = (ok(*a, Self::LOWEST), ok(*b, Self::HIGHEST));
            if *a > *b {
                std::mem::swap(a, b);
            }
        }
    }
}
