//! A loop that goes by what is heard: a hit starts it, or it is as strong as the sound is loud. What a hit is says
//! audio/listen.rs, here is what the loop makes of it.
use super::drives::Asked;
use crate::model::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Listen {
    pub hear: Hear,
    pub tones: Tones,
    /// so many dB a hit has to stand out from what goes on around it
    pub rise: f32,
    /// as strong as the sound is loud right now, instead of once for every hit
    pub level: bool,
    /// rustcut has looked for tones and rise by itself
    pub auto: bool,
    /// the markers with this name are the hits, and nothing has to be heard
    pub marks: Option<String>,
}

impl Default for Listen {
    fn default() -> Listen {
        Listen { hear: Hear::Mix, tones: Tones::Low, rise: 5.0, level: false, auto: false, marks: None }
    }
}

impl Listen {
    pub(super) fn tidy(&mut self) {
        self.tones.tidy();
        self.rise = if self.rise.is_finite() { self.rise.clamp(1.0, 40.0) } else { 5.0 };
        self.marks = self.marks.take().filter(|m| m.len() <= LONGEST);
    }
}

/// what somebody wants to know about a sound
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    /// how loud, with so many seconds to fall
    Level(Hear, Tones, f32),
    /// the last hit that stood out so many dB
    Hit(Hear, Tones, f32),
}

/// the answer
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sounding {
    /// 0 to 1. For `Hit` compared with the loudest around
    pub level: f32,
    /// seconds since the last hit, endless when there was none for a while
    pub since: f32,
    /// how loud that was compared with the loudest around, 1 is as loud
    pub strength: f32,
    /// how loud it is and how loud a hit would have to be, in dB
    pub loud: f32,
    pub line: f32,
}

impl Sounding {
    pub fn level(level: f32) -> Sounding {
        Sounding { level, since: f32::INFINITY, strength: 0.0, loud: -96.0, line: 0.0 }
    }
}

/// seconds in which a movement without a beginning and an end dies away after a hit
const FADE: f32 = 0.6;
/// and in which one that only grows is there
const ATTACK: f32 = 0.05;

impl MotionKind {
    /// Where in its round a loop begins at a hit, and where it is held while it is as strong as the sound is loud. Without
    /// the first it is only strong at a hit, without the second it goes on by its own clock.
    fn reacts(self) -> (Option<f32>, Option<f32>) {
        match self {
            MotionKind::Beat => (Some(0.0), Some(0.0)),
            MotionKind::Hop => (Some(0.0), Some(0.5)),
            MotionKind::Jelly => (Some(0.0), Some(0.25)),
            // it would take a while to its first beat
            MotionKind::Heartbeat => (Some(0.05), Some(0.12)),
            MotionKind::Static => (Some(0.1), None),
            MotionKind::Turn | MotionKind::Carousel => (Some(0.0), None),
            MotionKind::Pulse | MotionKind::Breathe => (None, Some(0.5)),
            _ => (None, None),
        }
    }
    /// can be more or less, and not only be there
    pub fn can_be_loud(self) -> bool {
        self.info().strong
    }
    /// frames for a round that is over before the next hit comes
    pub fn quick(self, fps: Fps) -> i64 {
        (0.45 * fps.f64()).round() as i64
    }
}

impl Clip {
    /// Everything that says what this clip listens to, as drives and animations do.
    pub(super) fn hears_mut(&mut self) -> impl Iterator<Item = &mut Hear> {
        let drives = self.drives.iter_mut().filter_map(|d| match &mut d.by {
            Source::Sound { hear, .. } | Source::Beat { hear, .. } => Some(hear),
            _ => None,
        });
        drives.chain(self.anim_loop.iter_mut().filter_map(|m| Some(&mut m.listen.as_mut()?.hear)))
    }
}

impl Project {
    /// `m` as it is at frame `t` of its clip, `now` is that frame of the project.
    pub(super) fn react(&self, m: &mut Motion, l: &Listen, t: f64, now: f64, q: &Asked) {
        let fps = self.fps.f64();
        let heard = match &l.marks {
            Some(name) => self.since_mark(name, now).map(|f| Sounding { strength: 1.0, ..Sounding::level(0.0) }.after((f / fps) as f32)),
            None => q.sound(Ask::Hit(l.hear, l.tones, l.rise), now),
        };
        // nobody can hear yet, or there is nothing: it rests
        let heard = heard.unwrap_or(Sounding::level(0.0));
        // as if it was at this place of its round for ever
        const LONG: i64 = 1 << 20;
        let wait = m.wait;
        let hold = |m: &mut Motion, u: f32| (m.len, m.done) = (LONG, (u as f64 * LONG as f64 - t).round() as i64 + wait);
        let (begin, held) = m.kind.reacts();
        if l.level && l.marks.is_none() && m.kind.can_be_loud() {
            m.strength *= heard.level;
            held.into_iter().for_each(|u| hold(m, u));
            return;
        }
        let round = m.len as f32 / fps as f32;
        match (begin, held) {
            (Some(u), _) if heard.since < round * (1.0 - u) => {
                m.strength *= heard.strength;
                m.done = ((heard.since as f64 * fps + u as f64 * m.len as f64) - t).round() as i64 + wait;
            }
            (Some(_), _) => {
                m.strength = 0.0;
                hold(m, 0.0);
            }
            (None, held) => {
                let x = heard.since / if held.is_some() { round } else { FADE };
                m.strength *= heard.strength * (heard.since / ATTACK).min(1.0).max(0.4) * (1.0 - x).max(0.0).powi(2);
                held.into_iter().for_each(|u| hold(m, u));
            }
        }
    }
}

impl Sounding {
    fn after(self, since: f32) -> Sounding {
        Sounding { since, ..self }
    }
}
