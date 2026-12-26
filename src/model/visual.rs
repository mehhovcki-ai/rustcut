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

impl Shown {
    pub const ALL: [Shown; 5] = [Shown::Bars, Shown::Line, Shown::Wave, Shown::Circle, Shown::Dots];
    pub const NAMES: [&'static str; 5] = ["Bars", "Line", "Wave", "Circle", "Dots"];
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
        Shown::NAMES[self.shown as usize]
    }

    /// Old projects and presets hold these values in the visualiser itself, until the first edit.
    pub(super) fn get(&self, p: Param) -> Option<f32> {
        Some(match p {
            Param::VisualShape => self.shown as u8 as f32,
            Param::VisualSides => self.sides as u8 as f32,
            Param::VisualBoth => self.both as u8 as f32,
            Param::VisualStrength => self.strength,
            Param::VisualSmooth => self.smooth,
            Param::VisualFrom => self.from,
            Param::VisualTo => self.to,
            Param::VisualCount => self.count as f32,
            Param::VisualThick => self.thick,
            Param::VisualHigh => self.high,
            p => {
                let (which, part) = colour_part(p)?;
                [self.color, self.color2][which][part] as f32 / 255.0
            }
        })
    }

    pub(super) fn set(&mut self, p: Param, v: f32) {
        match p {
            Param::VisualShape => self.shown = Shown::ALL[(v.round() as usize).min(Shown::ALL.len() - 1)],
            Param::VisualSides => self.sides = v >= 0.5,
            Param::VisualBoth => self.both = v >= 0.5,
            Param::VisualStrength => self.strength = v,
            Param::VisualSmooth => self.smooth = v,
            Param::VisualFrom => self.from = v,
            Param::VisualTo => self.to = v,
            Param::VisualCount => self.count = v.round() as u32,
            Param::VisualThick => self.thick = v,
            Param::VisualHigh => self.high = v,
            p => {
                if let Some((which, part)) = colour_part(p) {
                    [&mut self.color, &mut self.color2][which][part] = (v * 255.0).round() as u8;
                }
            }
        }
    }

    /// The clip can be a live copy with values supplied by the beat, a formula or another clip.
    pub fn at(&self, c: &Clip, t: f64) -> Visual {
        let mut v = self.clone();
        for &p in c.params.keys().filter(|p| p.visual()) {
            v.set(p, c.get(p, t));
        }
        // The frequency curves can cross and easing can overshoot.
        v.tidy();
        v
    }
}

fn colour_part(p: Param) -> Option<(usize, usize)> {
    Param::VISUAL_COLOURS.iter().enumerate().find_map(|(i, c)| Some((i, c.iter().position(|x| *x == p)?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visual_keys_keep_the_old_style_and_follow_a_cut() {
        let old = Visual { high: 0.6, count: 60, color: [0, 100, 200, 255], ..Default::default() };
        let mut p = Project::default();
        p.tracks[0].clips.push(Clip::new(1, Kind::Visual(old.clone()), 0, 100));
        let read = |p: &Project| {
            let mut p: Project = serde_json::from_str(&serde_json::to_string(p).unwrap()).unwrap();
            p.check().unwrap();
            p
        };
        let mut p = read(&p);
        let c = p.clip_mut(1).unwrap();
        assert_eq!(old.at(c, 0.0), old);
        for (slot, end) in [
            (Param::VisualShape, Shown::Circle as u8 as f32),
            (Param::VisualBoth, 1.0),
            (Param::VisualSides, 1.0),
            (Param::VisualCount, 101.0),
            (Param::VisualHigh, 1.0),
            (Param::VisualR, 1.0),
            (Param::VisualTopA, 0.0),
            (Param::VisualFrom, 15000.0),
            (Param::VisualTo, 30.0),
        ] {
            let start = c.get(slot, 0.0);
            let a = c.anim(slot);
            a.key(0, start);
            a.key(40, end);
            a.keys[0].ease = Ease::Linear;
        }
        assert_eq!(old.at(c, 0.0), old);
        let mid = old.at(c, 20.0);
        assert_eq!((mid.count, mid.high, mid.shown), (81, 0.8, Shown::Bars));
        assert!(!mid.sides && !mid.both);
        assert_eq!((mid.color, mid.color2), ([128, 100, 200, 255], [255, 255, 255, 128]));
        assert_eq!((mid.from, mid.to), (6015.0, 7520.0));
        let end = old.at(c, 40.0);
        assert_eq!((end.sides, end.both, end.shown), (true, true, Shown::Circle));
        let mut p = read(&p);
        let right = p.split(1, 20).unwrap();
        let c = p.clip_mut(right).unwrap();
        assert_eq!(old.at(c, 0.0), mid);
        assert_eq!(old.at(c, 20.0), end);
        c.reset(Param::VisualR.into());
        let Kind::Visual(v) = &c.kind else { panic!() };
        assert_eq!(v.at(c, 0.0).color, [255; 4]);
    }

    #[test]
    fn visual_drives_respect_limits_and_leave_the_original_alone() {
        let v = Visual::default();
        let mut c = Clip::new(1, Kind::Visual(v.clone()), 100, 60);
        let p = Project::default();
        let s = Slot::Clip(Param::VisualCount);
        let by = Source::Sound { hear: Hear::Mix, tones: Tones::Low, smooth: 0.2 };
        let d = Drive { what: s.address().unwrap(), by, factor: 50.0, offset: 0.0, replace: false };
        let ears: Ears = &|_, tones, _, frame| {
            assert_eq!((tones, frame), (Tones::Low, 110.0));
            Some(0.5)
        };
        c.set_drive(s, Some(d.clone()));
        assert_eq!(v.at(&p.live(&c, 10.0, ears), 10.0).count, 73);
        c.set_drive(s, Some(Drive { replace: true, ..d.clone() }));
        assert_eq!(v.at(&p.live(&c, 10.0, ears), 10.0).count, 25);
        c.set_drive(s, Some(Drive { factor: 10000.0, ..d }));
        assert_eq!(v.at(&p.live(&c, 10.0, ears), 10.0).count, Visual::MOST);
        assert_eq!(v.at(&c, 10.0), v);
    }
}
