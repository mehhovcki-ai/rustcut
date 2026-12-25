use crate::model::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Shown {
    #[default]
    Bars,
    /// the spectrum as one line
    Line,
    /// the sound itself, as an oscilloscope shows it
    Wave,
    Circle,
    /// dots that rise as high as their tone is loud
    Dots,
}

/// A picture that moves with the sound.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Visual {
    pub shown: Shown,
    pub hear: Hear,
    /// at the bottom, or in the middle
    pub color: [u8; 4],
    /// at the top, or outside
    pub color2: [u8; 4],
    /// bars, dots next to each other, points of a line
    pub count: u32,
    /// share of the canvas it is high
    pub high: f32,
    /// 0 to 1, how much of its place a bar fills or how thick a line is
    pub thick: f32,
    /// how far it goes for the same sound
    pub strength: f32,
    /// seconds it takes to fall
    pub smooth: f32,
    /// the deep tones in the middle and the same to both sides
    pub sides: bool,
    /// from the middle up and down
    pub both: bool,
    /// in Hz
    pub from: f32,
    pub to: f32,
}

impl Default for Visual {
    fn default() -> Self {
        Visual {
            shown: Shown::Bars,
            hear: Hear::Mix,
            color: [255; 4],
            color2: [255; 4],
            count: 48,
            high: 0.4,
            thick: 0.6,
            strength: 1.0,
            smooth: 0.15,
            sides: false,
            both: false,
            from: 40.0,
            to: 12000.0,
        }
    }
}

impl Visual {
    pub const MOST: u32 = 256;

    pub fn tidy(&mut self) {
        let limit = |v: &mut f32, lo: f32, hi: f32, or: f32| *v = if v.is_finite() { v.clamp(lo, hi) } else { or };
        self.count = self.count.clamp(4, Self::MOST);
        limit(&mut self.high, 0.02, 2.0, 0.4);
        limit(&mut self.thick, 0.02, 1.0, 0.6);
        limit(&mut self.strength, 0.0, 5.0, 1.0);
        limit(&mut self.smooth, 0.0, 2.0, 0.15);
        limit(&mut self.from, Tones::LOWEST, Tones::HIGHEST, 40.0);
        limit(&mut self.to, Tones::LOWEST, Tones::HIGHEST, 12000.0);
        if self.from > self.to {
            std::mem::swap(&mut self.from, &mut self.to);
        }
    }
    /// size at 100% scale on a canvas
    pub fn size(&self, canvas: (f32, f32)) -> (f32, f32) {
        let h = canvas.1 * self.high;
        (if self.shown == Shown::Circle { h } else { canvas.0 }, h)
    }
    pub fn name(&self) -> &'static str {
        match self.shown {
            Shown::Bars => "Bars",
            Shown::Line => "Line",
            Shown::Wave => "Wave",
            Shown::Circle => "Circle",
            Shown::Dots => "Dots",
        }
    }
}
