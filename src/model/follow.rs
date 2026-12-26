//! Clips that go where another clip goes. A clip keeps its own numbers and is carried along by as much as the other one
//! has moved since it began to follow, so nothing jumps when it begins. render/follow.rs has the geometry.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Follow {
    /// `Clip::family` of the one in front
    pub to: Id,
    /// what is followed
    pub place: bool,
    pub size: bool,
    pub turn: bool,
    /// where the one in front was then: its anchor as parts of the canvas, its scale, its degrees
    pub rest: [f32; 4],
    /// The same for two that stand in space: from around its anchor, as large as at 100 %, to a place in canvas heights.
    /// Three rows of four.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deep: Option<[f32; 12]>,
    /// not the clip itself but a thing in its picture, `Trace::id`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<Id>,
    /// where the corners of that thing were then, as parts of the canvas, when it is a surface
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quad: Option<Quad>,
    /// It is laid onto the four corners of the thing and covers it, like a picture on a screen. Its own numbers count on that surface.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fill: bool,
    /// How much the one in front was stretched then. Who follows is not stretched along, but stays on the same spot of it.
    #[serde(default = "plain", skip_serializing_if = "is_plain")]
    pub wide: [f32; 2],
}

fn plain() -> [f32; 2] {
    [1.0; 2]
}
fn is_plain(w: &[f32; 2]) -> bool {
    *w == plain()
}

impl Follow {
    /// all of what `to` does
    pub fn all(to: Id) -> Follow {
        let rest = [0.5, 0.5, 1.0, 0.0];
        Follow { to, place: true, size: true, turn: true, rest, deep: None, trace: None, quad: None, fill: false, wide: plain() }
    }
}

/// longer lines of clips behind each other than anybody makes
pub const DEEPEST: usize = 32;

impl Clip {
    /// The pieces of a clip that was cut are one family. Whoever followed the clip follows all of them.
    pub fn family(&self) -> Id {
        if self.kin == 0 { self.id } else { self.kin }
    }
}

impl Clip {
    /// the families it follows or gets a value from
    pub fn leaders(&self) -> impl Iterator<Item = Id> {
        let of = |d: &Drive| match d.by {
            Source::Value(of, _) | Source::Sound { hear: Hear::Clip(of), .. } | Source::Beat { hear: Hear::Clip(of), .. } => Some(of),
            _ => None,
        };
        let heard = |m: &Motion| if let Some(Hear::Clip(of)) = m.listen.as_ref().map(|l| l.hear) { Some(of) } else { None };
        self.follow.map(|f| f.to).into_iter().chain(self.drives.iter().filter_map(of)).chain(self.anim_loop.iter().filter_map(heard))
    }
}

impl Project {
    pub fn family(&self, of: Id) -> impl Iterator<Item = &Clip> {
        self.tracks.iter().flat_map(|t| &t.clips).filter(move |c| c.family() == of)
    }
    /// the piece that is there at a frame, or the closest one
    pub fn lead(&self, of: Id, frame: f64) -> Option<&Clip> {
        let far = |c: &Clip| (c.start as f64 - frame).max(frame - c.end() as f64 + 1e-6).max(0.0);
        self.family(of).min_by(|a, b| far(a).total_cmp(&far(b)))
    }
    /// Would `id` go around in a circle behind the family `to`?
    pub fn can_follow(&self, id: Id, to: Id) -> bool {
        let Some(own) = self.clip(id).map(|c| c.family()) else { return false };
        let (mut seen, mut todo) = (BTreeSet::new(), vec![to]);
        while let Some(f) = todo.pop() {
            if f == own {
                return false;
            }
            if seen.insert(f) {
                todo.extend(self.family(f).filter_map(|c| c.follow).map(|f| f.to));
            }
        }
        true
    }
    /// one of `ids` is in front of this clip and takes it along
    pub fn goes_with(&self, id: Id, ids: &BTreeSet<Id>) -> bool {
        let mut next = self.clip(id).and_then(|c| c.follow);
        for _ in 0..DEEPEST {
            let Some(f) = next else { return false };
            if self.family(f.to).any(|l| ids.contains(&l.id) && l.id != id) {
                return true;
            }
            next = self.family(f.to).find_map(|l| l.follow);
        }
        false
    }
    /// `new` clips were copied from others and still have their families. A copy of the one in front and of those behind it
    /// belong together, a copy of only the ones behind goes on following the same clip.
    pub fn rewire(&mut self, copies: &[(Id, Id)]) {
        let mut families: BTreeMap<Id, Id> = BTreeMap::new();
        for &(old, new) in copies {
            let was = self.clip(new).map_or(0, |c| if c.kin == 0 { old } else { c.kin });
            families.entry(was).or_insert(new);
        }
        for &(old, new) in copies {
            let Some(c) = self.clip_mut(new) else { continue };
            let family = families[&if c.kin == 0 { old } else { c.kin }];
            c.kin = if family == new { 0 } else { family };
            if let Some(f) = &mut c.follow {
                f.to = families.get(&f.to).copied().unwrap_or(f.to);
            }
            if let Some(s) = &mut c.space {
                s.focus = families.get(&s.focus).copied().unwrap_or(s.focus);
            }
            self.rewire_drives(new, &families);
        }
    }
    /// Take from these clips whatever leads to others. In another project the same numbers are other clips.
    pub fn cut_loose(&mut self, ids: &BTreeSet<Id>) {
        let inside: BTreeSet<Id> = ids.iter().filter_map(|id| self.clip(*id)).map(|c| c.family()).collect();
        for c in self.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| ids.contains(&c.id)) {
            c.follow = c.follow.filter(|f| inside.contains(&f.to));
            c.matte = None;
            c.space.iter_mut().filter(|s| !inside.contains(&s.focus)).for_each(|s| s.focus = 0);
            c.drives.retain(|d| !matches!(d.by, Source::Value(of, _) if !inside.contains(&of)));
            c.hears_mut().filter(|h| !matches!(h, Hear::Clip(id) if inside.contains(id))).for_each(|h| *h = Hear::Mix);
        }
    }
    /// files may hold circles and numbers that are none
    pub(super) fn tidy_follow(&mut self) {
        let ids: Vec<Id> = self.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.follow.is_some()).map(|c| c.id).collect();
        for id in ids {
            let f = self.clip(id).and_then(|c| c.follow).unwrap();
            let sane = f
                .rest
                .iter()
                .chain(f.deep.iter().flatten())
                .chain(f.quad.iter().flatten().flatten())
                .all(|v| v.is_finite() && v.abs() < 1e6)
                && f.rest[2] > 0.0;
            if !sane || !self.can_follow(id, f.to) {
                self.clip_mut(id).unwrap().follow = None;
            }
        }
    }
}
