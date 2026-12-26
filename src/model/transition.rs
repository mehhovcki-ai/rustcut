//! How one clip turns into the next. A kind is an `EffectKind` like that of any effect, only that its shader gets the
//! finished pictures of both sides: the table is effects/transition.rs, the shaders are in render/transitions/.
use crate::model::*;
use serde::{Deserialize, Serialize};

/// On the clip that comes in. It says how the one before it goes.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Trans {
    /// frames, as many as were wished for. `Track::around` says how many there is room for
    pub len: i64,
    #[serde(default)]
    pub sits: Sits,
    /// None: as the kind has it
    #[serde(default)]
    pub ease: Option<Ease>,
    /// a file of the project whose brightness says what turns first, for the kinds that ask for one
    #[serde(default)]
    pub picture: Option<Id>,
    /// Its kind and values, in the project next to the length. The number of this effect is always `TRANS`.
    #[serde(flatten)]
    pub look: VisualEffect,
}

/// The number transitions have as an effect, so everything that works on a `Slot` works on their values.
pub const TRANS: Id = 1 << 41;

/// where a transition is, seen from the cut
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Sits {
    /// it starts at the cut, the clip before plays on below it
    #[default]
    After,
    Middle,
    /// it is over at the cut, the new clip starts earlier
    Before,
}

impl Sits {
    pub const ALL: [(Sits, &'static str); 3] = [(Sits::Before, "Before cut"), (Sits::Middle, "On cut"), (Sits::After, "After cut")];
}

pub struct TransKind {
    pub look: EffectKind,
    /// how it goes when nobody says otherwise
    pub ease: Ease,
    /// takes `Trans::picture`
    pub picture: bool,
    /// the moment that says most about it, for a still picture
    pub shown: f32,
}

/// names from before there was a table, with the direction they had
const OLD: [(&str, &str, f32); 11] = [
    ("Dissolve", "to_dissolve", 0.0),
    ("Black", "to_black", 0.0),
    ("WipeLeft", "to_wipe", 0.0),
    ("WipeRight", "to_wipe", 1.0),
    ("WipeUp", "to_wipe", 2.0),
    ("WipeDown", "to_wipe", 3.0),
    ("PushLeft", "to_push", 0.0),
    ("PushRight", "to_push", 1.0),
    ("PushUp", "to_push", 2.0),
    ("PushDown", "to_push", 3.0),
    ("Zoom", "to_zoom", 0.0),
];

impl TransKind {
    pub fn all() -> impl Iterator<Item = &'static TransKind> {
        effects::transition::ALL.iter()
    }
    pub fn find(key: &str) -> Option<&'static TransKind> {
        TransKind::all().find(|k| k.look.key == key)
    }
}

impl Trans {
    pub fn new(key: &str, len: i64) -> Trans {
        let look = VisualEffect {
            id: TRANS,
            kind: key.into(),
            off: false,
            values: Default::default(),
            masks: vec![],
            look: Default::default(),
            stick: None,
            lut: None,
        };
        Trans { len: len.max(1), sits: Sits::Middle, ease: None, picture: None, look }
    }
    /// what is heard when two sounds overlap, and the plainest thing to see
    pub fn dissolve(len: i64) -> Trans {
        Trans { sits: Sits::After, ..Trans::new("to_dissolve", len) }
    }
    /// One from a newer version dissolves until that version opens it again.
    pub fn kind(&self) -> &'static TransKind {
        TransKind::find(&self.look.kind).unwrap_or(&effects::transition::ALL[0])
    }
    /// how far it is, `x` from 0 to 1 by the clock
    pub fn at(&self, x: f32) -> f32 {
        self.ease.unwrap_or(self.kind().ease).at(x)
    }
    /// another kind with the length and the place of this one
    pub fn into_kind(self, key: &str) -> Trans {
        Trans { len: self.len, sits: self.sits, ..Trans::new(key, self.len) }
    }
    /// from a file of a stranger, or of an older version
    pub(super) fn tidy(&mut self) {
        self.len = self.len.clamp(1, FAR);
        self.look.id = TRANS;
        self.ease.iter_mut().for_each(|e| e.tidy());
        if let Some((_, key, way)) = OLD.iter().find(|o| o.0 == self.look.kind) {
            self.look.kind = (*key).into();
            let mut set = |key: &str, v| _ = self.look.values.insert(key.into(), vec![Anim { v, ..Default::default() }]);
            if *way > 0.0 {
                set("way", *way);
            }
            // smaller clips and texts looked different then, and finished videos must not change
            if ["to_dissolve", "to_wipe", "to_zoom"].contains(key) {
                set("stay", 1.0);
            }
        }
        self.look.values.values_mut().for_each(|v| v.truncate(4));
        self.look.values.values_mut().flatten().for_each(|a| {
            a.keys.clear();
            a.tidy();
        });
    }
}

/// what of a track is seen at a frame
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Showing {
    pub clip: usize,
    /// During a transition: how far it is by the clock, and how many frames it has been going on. It belongs to `clip`.
    pub turn: Option<(f32, i64)>,
    /// the clip it takes over from, none when nothing touches `clip`
    pub leaving: Option<usize>,
}

impl Clip {
    /// Have the clip before it turn into this one. Another kind keeps the length and place that were set.
    pub fn turn_into(&mut self, key: &str, usual: i64) {
        self.trans = Some(self.trans.take().map_or_else(|| Trans::new(key, usual), |t| t.into_kind(key)));
    }
}

impl Track {
    /// the clip `i` can take over from: one that is switched off is not there
    pub fn touching(&self, i: usize) -> Option<&Clip> {
        self.before(i).filter(|b| !b.off)
    }
    /// Frames the transition into clip `i` takes before and after the cut. It gets what there is room for: a clip that
    /// is short, or has one at its other end too, makes it shorter.
    pub fn around(&self, i: usize) -> (i64, i64) {
        let Some(before) = self.touching(i) else { return (0, self.after(i)) };
        (self.wish(i).0.min(before.len - self.after(i - 1)), self.after(i))
    }
    /// as many frames as it should take before and after the cut. Without a clip before there is only one side.
    fn wish(&self, i: usize) -> (i64, i64) {
        match &self.clips[i].trans {
            None => (0, 0),
            Some(_) if self.clips[i].off => (0, 0),
            Some(t) if self.touching(i).is_none() => (0, t.len),
            Some(t) => match t.sits {
                Sits::After => (0, t.len),
                Sits::Middle => (t.len / 2, t.len - t.len / 2),
                Sits::Before => (t.len, 0),
            },
        }
    }
    fn after(&self, i: usize) -> i64 {
        self.wish(i).1.min(self.clips[i].len)
    }
    /// from the first frame clip `i` is seen to behind the last one, with the transitions at both ends
    pub fn seen(&self, i: usize) -> (i64, i64) {
        (self.clips[i].start - self.lead(i), self.clips[i].end() + self.tail(i))
    }
    /// frames clip `i` is seen before its start, in the transition into it
    pub fn lead(&self, i: usize) -> i64 {
        self.around(i).0
    }
    /// frames clip `i` keeps playing after its end, under the transition of the next one
    pub fn tail(&self, i: usize) -> i64 {
        if i + 1 < self.clips.len() && self.touching(i + 1).is_some() { self.around(i + 1).1 } else { 0 }
    }
    pub fn showing(&self, frame: i64) -> Option<Showing> {
        let i = self.at(frame)?;
        // the next one can be on its way already
        let next = i + 1 < self.clips.len() && self.touching(i + 1).is_some() && frame >= self.clips[i].end() - self.lead(i + 1);
        let clip = if next { i + 1 } else { i };
        if self.clips[clip].off {
            return None;
        }
        let (before, after) = self.around(clip);
        let gone = frame - self.clips[clip].start + before;
        let turn = (gone < before + after).then(|| ((gone as f32 + 0.5) / (before + after) as f32, gone));
        let leaving = turn.and_then(|_| self.touching(clip)).map(|_| clip - 1);
        Some(Showing { clip, turn, leaving })
    }
}

impl Project {
    /// Frames of the transition into a clip for which there is no footage, so a picture stands still: of the clip that
    /// comes and of the one that goes.
    pub fn missing(&self, track: &Track, i: usize) -> (i64, i64) {
        let (before, after) = track.around(i);
        let goes = track.touching(i).map_or(0, |b| after - self.room(b).1);
        ((before - self.room(&track.clips[i]).0).max(0), goes.max(0))
    }
}
