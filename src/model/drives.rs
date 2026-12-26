//! Values that something else moves: another value, a sound, the beat, or a formula. What comes from there is added to
//! the value and its keys, or takes their place. Everything is worked out anew for the moment that is asked for.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

/// `Slot` as it is saved
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Address {
    Clip(Param),
    /// id of the effect, key of the value, which part of it
    Effect(Id, String, u8),
    Mask(MaskAt, String, u8),
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Source {
    /// of this family of clips
    Value(Id, Address),
    Sound {
        hear: Hear,
        tones: Tones,
        /// seconds to fall
        smooth: f32,
    },
    Beat {
        hear: Hear,
        /// one of so many
        every: u32,
        /// seconds until the push is over
        fall: f32,
    },
    Formula(String),
}

/// All numbers are those one sees in the window, percent and degrees.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Drive {
    pub what: Address,
    pub by: Source,
    pub factor: f32,
    pub offset: f32,
    /// the value and its keys do not count. A formula always says all of it, it can name the `value`
    pub replace: bool,
}

/// how loud something is at a frame of the project, None when nobody can tell
pub type Ears<'a> = &'a dyn Fn(Hear, Tones, f32, f64) -> Option<f32>;

/// so that values which ask for each other in a file from a stranger end soon
const MOST_ASKED: u32 = 200;
const DEEPEST_ASKED: usize = 12;

impl Slot {
    /// None for what nothing can move: the time of the clip, colours and paths
    pub fn address(self) -> Option<Address> {
        match self {
            // a transition moves by itself
            Slot::Clip(Param::Time) | Slot::Effect(TRANS, ..) => None,
            s if matches!(s.kind(), ValueKind::Colour | ValueKind::Path) => None,
            Slot::Clip(p) => Some(Address::Clip(p)),
            Slot::Effect(id, v, part) => Some(Address::Effect(id, v.key.into(), part)),
            Slot::Mask(at, v, part) => Some(Address::Mask(at, v.key.into(), part)),
            // ponytail: the mixer reads the knobs of effects from their lines only, ask `Project::value` there if anybody misses it
            Slot::Sound(..) | Slot::Path(..) => None,
        }
    }
    /// the mixer works these out, it can not wait for other sounds
    pub fn heard(self) -> bool {
        matches!(self, Slot::Clip(Param::Volume | Param::Pan))
    }
}

impl Clip {
    pub fn slot(&self, a: &Address) -> Option<Slot> {
        let s = match a {
            Address::Clip(p) if p.visual() && !matches!(self.kind, Kind::Visual(_)) => None,
            Address::Clip(p) => Some(Slot::Clip(*p)),
            Address::Effect(id, key, part) => self.effect(*id)?.slot(key, *part),
            Address::Mask(at, key, part) => {
                let mine = |s: &Slot| matches!(s, Slot::Mask(_, v, p) if v.key == key && p == part);
                self.masks_of(at.0).iter().find(|m| m.id == at.1)?.slots(at.0).into_iter().find(mine)
            }
        };
        s.filter(|s| s.address().is_some())
    }
    pub fn drive(&self, s: Slot) -> Option<&Drive> {
        let a = s.address()?;
        self.drives.iter().find(|d| d.what == a)
    }
    /// give a value something that moves it, or take that away
    pub fn set_drive(&mut self, s: Slot, d: Option<Drive>) {
        let Some(a) = s.address() else { return };
        self.drives.retain(|d| d.what != a);
        self.drives.extend(d.map(|d| Drive { what: a, ..d }));
    }
    /// those of effects that were taken away go with them
    pub fn tidy_drives(&mut self) {
        let mut all = std::mem::take(&mut self.drives);
        all.retain(|d| {
            self.slot(&d.what).is_some() || matches!(d.what, Address::Effect(id, ..) if self.effect(id).is_some_and(|e| e.kind().is_none()))
        });
        self.drives = all;
    }
    pub(super) fn check_drives(&mut self) {
        self.drives.truncate(64);
        for d in &mut self.drives {
            let fix = |v: &mut f32, lo: f32, hi: f32, or: f32| *v = if v.is_finite() { v.clamp(lo, hi) } else { or };
            fix(&mut d.factor, -1e5, 1e5, 1.0);
            fix(&mut d.offset, -1e5, 1e5, 0.0);
            match &mut d.by {
                Source::Sound { tones, smooth, .. } => {
                    tones.tidy();
                    fix(smooth, 0.0, 2.0, 0.15);
                }
                Source::Beat { every, fall, .. } => {
                    *every = (*every).clamp(1, 64);
                    fix(fall, 0.02, 10.0, 0.4);
                }
                Source::Formula(text) if text.len() > LONGEST => text.clear(),
                _ => {}
            }
        }
    }
}

/// names in formulas for the values of a clip
fn named(c: &Clip, name: &str) -> Option<Slot> {
    if let Some((kind, key)) = name.split_once('.') {
        return c.effects.iter().find(|e| e.kind == kind)?.slot(key, 0);
    }
    let of = NAMES.iter().find(|n| n.0 == name)?.1;
    Some(Slot::Clip(of))
}

pub const NAMES: [(&str, Param); 12] = [
    ("x", Param::X),
    ("y", Param::Y),
    ("scale", Param::Scale),
    ("rotation", Param::Rotation),
    ("opacity", Param::Opacity),
    ("volume", Param::Volume),
    ("pan", Param::Pan),
    ("size", Param::TextSize),
    ("cropleft", Param::CropL),
    ("croptop", Param::CropT),
    ("cropright", Param::CropR),
    ("cropbottom", Param::CropB),
];

/// One moment of the project. What is loud is worked out once, however many values and formulas want to know it.
pub(super) struct Asked<'a> {
    ears: Ears<'a>,
    left: Cell<u32>,
    heard: RefCell<Vec<((Hear, Tones, f32), f32)>>,
}

impl<'a> Asked<'a> {
    pub fn new(ears: Ears<'a>) -> Asked<'a> {
        Asked { ears, left: Cell::new(MOST_ASKED), heard: RefCell::default() }
    }
    fn level(&self, hear: Hear, tones: Tones, smooth: f32, now: f64) -> f32 {
        let what = (hear, tones, smooth);
        let known = self.heard.borrow().iter().find(|h| h.0 == what).map(|h| h.1);
        known.unwrap_or_else(|| {
            let v = (self.ears)(hear, tones, smooth, now).unwrap_or(0.0);
            self.heard.borrow_mut().push((what, v));
            v
        })
    }
}

impl Project {
    /// Frames since the last beat and until the next, for sounds that `hear` means. Endless before the first and after
    /// the last one, None when no beats are known.
    pub fn beat_around(&self, hear: Hear, every: u32, t: f64) -> Option<(f64, f64)> {
        let (mut last, mut next) = (None, None);
        for track in &self.tracks {
            for c in &track.clips {
                let fits = match hear {
                    Hear::Mix => self.hears(track) && self.sounds(c),
                    Hear::Track(id) => track.id == id && id != 0,
                    Hear::Clip(id) => c.family() == id || c.id == id,
                };
                if !fits || c.freeze {
                    continue;
                }
                let Some(m) = self.media_of(c).filter(|m| !m.beats.at.is_empty()) else { continue };
                let [before, after] = self.neighbouring_beats(c, &m.beats, every as usize, t);
                last = last.max(before);
                if let Some(b) = after {
                    next = Some(next.map_or(b, |n: i64| n.min(b)));
                }
            }
        }
        (last.is_some() || next.is_some())
            .then(|| (last.map_or(f64::INFINITY, |l| t - l as f64), next.map_or(f64::INFINITY, |n| n as f64 - t)))
    }

    /// A value of a clip at frame `t` of the clip with everything that moves it, as it is stored.
    pub fn value(&self, c: &Clip, s: impl Into<Slot>, t: f64, ears: Ears) -> f32 {
        let s = s.into();
        if c.drives.is_empty() {
            return c.get(s, t);
        }
        self.ask(c, s, t, &Asked::new(ears))
    }
    /// `q` is for one moment, a number of it always gets the same answer, whatever was asked before
    pub(super) fn ask(&self, c: &Clip, s: Slot, t: f64, q: &Asked) -> f32 {
        q.left.set(MOST_ASKED);
        self.asked(c, s, t, q, &mut vec![])
    }

    /// what a drive makes of a value at a moment in numbers as on screen, or what is wrong with it
    pub fn driven(&self, c: &Clip, d: &Drive, t: f64, ears: Ears) -> Result<f32, String> {
        let s = c.slot(&d.what).ok_or("its value is gone")?;
        self.moved(c, s, d, t, &Asked::new(ears), &mut vec![(c.id, s)])
    }

    fn asked(&self, c: &Clip, s: Slot, t: f64, q: &Asked, way: &mut Vec<(Id, Slot)>) -> f32 {
        let plain = c.get(s, t);
        let Some(d) = c.drive(s) else { return plain };
        // values that wait for each other: the one that is asked twice answers with its own
        if way.contains(&(c.id, s)) || way.len() >= DEEPEST_ASKED || q.left.get() == 0 {
            return plain;
        }
        q.left.set(q.left.get() - 1);
        way.push((c.id, s));
        let v = self.moved(c, s, d, t, q, way);
        way.pop();
        v.map_or(plain, |v| s.limit(v / s.info().show))
    }

    fn moved(&self, c: &Clip, s: Slot, d: &Drive, t: f64, q: &Asked, way: &mut Vec<(Id, Slot)>) -> Result<f32, String> {
        let now = c.start as f64 + t;
        let show = |s: Slot, v: f32| v * s.info().show;
        // of another clip at the same moment of the project
        let of = |c: &Clip, s: Slot, way: &mut Vec<(Id, Slot)>| show(s, self.asked(c, s, now - c.start as f64, q, way));
        let ears = |hear, tones, smooth| {
            if s.heard() {
                return Err(String::from("a sound can not follow how loud another one is, use ducking in the mixer"));
            }
            Ok(q.level(hear, tones, smooth, now))
        };
        let got = match &d.by {
            Source::Value(family, a) => {
                let l = self.lead(*family, now).ok_or("the clip it follows is gone")?;
                let s = l.slot(a).ok_or("the value it follows is gone")?;
                of(l, s, way)
            }
            Source::Sound { hear, tones, smooth } => ears(*hear, *tones, *smooth)?,
            Source::Beat { hear, every, fall } => self.push(*hear, *every, *fall, now),
            Source::Formula(text) => {
                let wrong = Cell::new(None);
                let way = RefCell::new(way);
                let secs = |frames: f64| frames / self.fps.f64();
                let names = |clip: Option<&str>, name: &str| -> Option<f64> {
                    if let Some(clip) = clip {
                        // of several with this name the one that is there now, or the closest
                        let far = |c: &&Clip| ((c.start as f64 - now).max(now - c.end() as f64).max(0.0) * 1e3) as i64;
                        let all = self.tracks.iter().flat_map(|t| &t.clips).filter(|c| self.called(c) == clip);
                        let l = all.min_by_key(far)?;
                        return Some(of(l, named(l, name)?, &mut way.borrow_mut()) as f64);
                    }
                    let level = |tones| match ears(Hear::Mix, tones, 0.15) {
                        Ok(v) => v as f64,
                        Err(e) => {
                            wrong.set(Some(e));
                            0.0
                        }
                    };
                    Some(match name {
                        "value" => show(s, c.get(s, t)) as f64,
                        "time" => secs(now),
                        "frame" => now.floor(),
                        "start" => secs(c.start as f64),
                        "since" => secs(t + c.done as f64),
                        "left" => secs(c.len as f64 - t),
                        "length" => secs(c.len as f64),
                        "beat" => self.push(Hear::Mix, 1, 0.4, now) as f64,
                        "sound" => level(Tones::All),
                        "bass" => level(Tones::Low),
                        "voice" => level(Tones::Mid),
                        "treble" => level(Tones::High),
                        name => of(c, named(c, name)?, &mut way.borrow_mut()) as f64,
                    })
                };
                let v = formula(text, &names, if c.seed == 0 { c.id } else { c.seed })? as f32;
                let wrong = wrong.take();
                return wrong.map_or(if v.is_finite() { Ok(v) } else { Err("the result is too large".into()) }, Err);
            }
        };
        let own = if d.replace { 0.0 } else { show(s, c.get(s, t)) };
        Ok(own + got * d.factor + d.offset)
    }

    /// 1 on a beat, then down to 0
    fn push(&self, hear: Hear, every: u32, fall: f32, t: f64) -> f32 {
        let Some((since, _)) = self.beat_around(hear, every, t) else { return 0.0 };
        (1.0 - (since / self.fps.f64()) as f32 / fall.max(0.02)).max(0.0).powi(2)
    }

    /// After copying: what followed a clip that was copied too follows its copy.
    pub(super) fn rewire_drives(&mut self, id: Id, families: &BTreeMap<Id, Id>) {
        for d in self.clip_mut(id).into_iter().flat_map(|c| &mut c.drives) {
            if let Source::Value(of, _) | Source::Sound { hear: Hear::Clip(of), .. } | Source::Beat { hear: Hear::Clip(of), .. } = &mut d.by
            {
                *of = families.get(of).copied().unwrap_or(*of);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulse_agrees_with_cut_marks_on_a_trimmed_reversed_or_remapped_song() {
        let mut p = Project::default();
        let beats = Beats { at: (0..100).map(|i| i as f64 * 0.13).collect(), bar: 4, first: 2 };
        p.media.push(Media { id: 1, dur: 20.0, audio: true, beats, ..Default::default() });
        let mut song = Clip::new(2, Kind::Media(1), 35, 122);
        song.src_in = 1.17;
        song.speed = 1.25;
        for n in 0..4 {
            let mut c = song.clone();
            c.reverse = n == 1;
            if n == 2 {
                c.ramp = Some(Ramp::new(&vec![(0.0, 0.7, Ease::InOut), (1.0, 1.9, Ease::InOut)], (1.0, 5.0), false));
            } else if n == 3 {
                for (t, v) in [(0, 0.0), (50, 3.0), (100, 1.0)] {
                    c.anim(Param::Time).key(t, v);
                }
            }
            p.tracks[1].clips = vec![c];
            for every in [1, 2, 4, 8] {
                let cuts = p.beat_frames(&[2].into(), every);
                for t in (0..190).step_by(3).flat_map(|k| [k as f64, k as f64 + 0.7]) {
                    let last = cuts.iter().rev().find(|k| **k as f64 <= t);
                    let next = cuts.iter().find(|k| **k as f64 > t);
                    let want = (!cuts.is_empty())
                        .then(|| (last.map_or(f64::INFINITY, |k| t - *k as f64), next.map_or(f64::INFINITY, |b| *b as f64 - t)));
                    assert_eq!(p.beat_around(Hear::Mix, every as u32, t), want, "case {n}, every {every}, frame {t}");
                }
            }
        }
    }
}
