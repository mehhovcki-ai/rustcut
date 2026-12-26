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
    /// Moves all the time and in no hurry, like a camera in a hand. The others have a moment at which they are most.
    pub fn goes_on(self) -> bool {
        self.reacts() == (None, None)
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
                // whole frames, and never over the end of the round: there it would begin once more
                let far = heard.since as f64 * fps + u as f64 * m.len as f64;
                m.done = (far - t).floor().max((-t).ceil()) as i64 + wait;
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

#[test]
fn loops_go_by_hits_and_by_loudness() {
    let fps = Fps { num: 30, den: 1 };
    let p = Project::default();
    // a hit at frame 40, another half as strong at 60, and how loud it is falls from there on
    let hits = [(40.0, 1.0), (60.0, 0.5)];
    let ears: Ears = &|what, t| {
        let Ask::Hit(..) = what else { return None };
        let last = hits.iter().rev().find(|h| h.0 <= t);
        let since = last.map_or(f32::INFINITY, |h| ((t - h.0) / 30.0) as f32);
        Some(Sounding { since, strength: last.map_or(0.0, |h| h.1), ..Sounding::level((1.0 - since / 0.5).max(0.0)) })
    };
    let far = |a: &Pose| {
        let size = (a.scale[0] - 1.0).abs() + (a.scale[1] - 1.0).abs() + (1.0 - a.alpha).abs();
        size + a.shift[0].abs()
            + a.shift[1].abs()
            + a.turn.abs() / 90.0
            + a.slice
            + a.tilt.iter().map(|t| (t % 360.0).abs() / 90.0).sum::<f32>()
    };
    for kind in MotionKind::LOOP.into_iter().filter(|k| !k.whole() && !k.info().letters) {
        for level in [false, true] {
            if level && !kind.can_be_loud() {
                continue;
            }
            // a clip that begins at frame 10 and is cut in two at 50
            let listen = Some(Listen { level, ..Default::default() });
            let m = Motion { listen, len: if kind.goes_on() { 60 } else { 12 }, ..Motion::new(kind, fps) };
            let pose = |c: &Clip, frame: i64, ears| {
                let t = (frame - c.start) as f64;
                p.live(c, t, ears).poses(t, 0, fps).remove(0)
            };
            let c = Clip { anim_loop: vec![m], ..Clip::new(7, Kind::Adjust, 10, 100) };
            let moved: Vec<f32> = (10..110).map(|f| far(&pose(&c, f, ears))).collect();
            let most = |a: usize, b: usize| moved[a - 10..b - 10].iter().fold(0.0, |a: f32, v| a.max(*v));
            let what = format!("{kind:?} level {level}: {moved:?}");
            assert!(most(10, 40) < 1e-4, "still before the first hit, {what}");
            assert!(most(40, 47) > 0.002, "it moves with the hit, {what}");
            assert!(most(80, 110) < 1e-4, "and rests again, {what}");
            if !level && kind != MotionKind::Turn && kind != MotionKind::Carousel && !kind.goes_on() {
                assert!(most(60, 75) < most(40, 55) * 0.75, "the quiet one is weaker, {what}");
            }
            let right = Clip { start: 50, len: 60, seed: 7, anim_loop: vec![Motion { done: 40, ..c.anim_loop[0].clone() }], ..c.clone() };
            for f in 50..110 {
                let (a, b) = (pose(&c, f, ears), pose(&right, f, ears));
                assert!((far(&a) - far(&b)).abs() < 1e-3, "a cut shows at frame {f}: {what}");
            }
            // nothing can be heard yet
            assert!((10..110).all(|f| far(&pose(&c, f, &|_, _| None)) < 1e-4), "{what}");
        }
    }
}

#[test]
fn what_a_loop_hears_is_saved_and_goes_along() {
    let mut p = Project::default();
    let l =
        Listen { hear: Hear::Track(9), tones: Tones::From(9e9, -3.0), rise: -5.0, marks: Some("x".repeat(100_000)), ..Default::default() };
    let m = Motion { listen: Some(l), ..Motion::new(MotionKind::Beat, p.fps) };
    p.tracks[0].clips.push(Clip { anim_loop: vec![m], ..Clip::new(3, Kind::Text(TextStyle::default()), 0, 60) });
    p.next_id = 10;
    let d = crate::media::tests::dir("listensaved");
    let f = d.join("p.rustcut");
    p.save(&f).unwrap();
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&std::fs::read(&f).unwrap()).unwrap()["version"], LISTENS);
    let back = Project::load(&f).unwrap();
    let l = back.tracks[0].clips[0].anim_loop[0].listen.clone().unwrap();
    assert!((1.0..=40.0).contains(&l.rise) && l.tones.hz().0 <= Tones::HIGHEST && l.marks.is_none(), "{l:?}");
    // to another project it goes without the number of a track
    let saved = back.moves_of(3).unwrap();
    assert_eq!(saved.moving_clip().unwrap().anim_loop[0].listen.as_ref().unwrap().hear, Hear::Mix);
    // one that nobody told to listen is written as before
    p.tracks[0].clips[0].anim_loop[0].listen = None;
    p.save(&f).unwrap();
    let text = std::fs::read_to_string(&f).unwrap();
    assert!(text.contains("\"version\":1") && !text.contains("listen"));
    std::fs::remove_dir_all(d).unwrap();
}
