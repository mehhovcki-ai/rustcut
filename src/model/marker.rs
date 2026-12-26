use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A note at a moment, or for a while when it has a length. Those on the timeline stay where they are, those of a
/// clip count from its start and move with it.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Marker {
    pub t: i64,
    pub name: String,
    pub note: String,
    pub color: [u8; 3],
    #[serde(default)]
    pub len: i64,
    /// One of many that a search has put there. It is no chapter, and the next search of this name replaces it. What
    /// somebody has written on is theirs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub found: bool,
}

/// which one is meant
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Line(usize),
    Clip(Id, usize),
}

impl Clip {
    /// Its markers stay on what is seen and heard at them, after what it shows when has changed since `was`.
    pub(super) fn keep_marks(&mut self, was: &Clip, fps: Fps) {
        if was.freeze || was.remapped() {
            return;
        }
        let at = |c: &Clip, t: i64| c.frame_at(was.moment(t as f64, fps), fps).map(|t| t.round() as i64);
        let all = was.marks.iter().map(|m| Marker { t: at(self, m.t).unwrap_or(m.t), ..m.clone() }).collect();
        self.marks = all;
    }
}

impl Project {
    /// Every marker that can be seen with its place on the timeline, in order.
    pub fn marks(&self) -> Vec<(i64, Mark, &Marker)> {
        let mut all: Vec<_> = self.markers.iter().enumerate().map(|(i, m)| (m.t, Mark::Line(i), m)).collect();
        for c in self.tracks.iter().flat_map(|t| &t.clips) {
            let seen = c.marks.iter().enumerate().filter(|(_, m)| (0..c.len).contains(&m.t));
            all.extend(seen.map(|(i, m)| (c.start + m.t, Mark::Clip(c.id, i), m)));
        }
        all.sort_by_key(|m| m.0);
        all
    }

    pub fn mark(&self, at: Mark) -> Option<&Marker> {
        match at {
            Mark::Line(i) => self.markers.get(i),
            Mark::Clip(id, i) => self.clip(id)?.marks.get(i),
        }
    }

    pub fn mark_mut(&mut self, at: Mark) -> Option<&mut Marker> {
        match at {
            Mark::Line(i) => self.markers.get_mut(i),
            Mark::Clip(id, i) => self.clip_mut(id)?.marks.get_mut(i),
        }
    }

    pub fn remove_mark(&mut self, at: Mark) {
        let (all, i) = match at {
            Mark::Line(i) => (&mut self.markers, i),
            Mark::Clip(id, i) => match self.clip_mut(id) {
                Some(c) => (&mut c.marks, i),
                None => return,
            },
        };
        if i < all.len() {
            all.remove(i);
        }
    }

    /// Put a marker on every one of these seconds of the source that a clip shows, instead of those an earlier search has put
    /// there under this name. Returns how many there are now.
    pub fn put_found(&mut self, id: Id, name: &str, color: [u8; 3], at: &[f64]) -> usize {
        let fps = self.fps;
        let Some(c) = self.clip_mut(id) else { return 0 };
        let all: BTreeSet<i64> = c.when(at, fps).into_iter().map(|w| w.1.round() as i64).filter(|t| (0..c.len).contains(t)).collect();
        c.marks.retain(|m| !(m.found && m.name == name));
        c.marks.extend(all.iter().map(|&t| Marker { t, name: name.into(), color, found: true, ..Default::default() }));
        c.marks.sort_by_key(|m| m.t);
        all.len()
    }

    /// the markers that searches have put on the clips of this timeline: name, colour, how many are seen
    pub fn found_marks(&self) -> Vec<(String, [u8; 3], usize)> {
        let mut all: Vec<(String, [u8; 3], usize)> = vec![];
        for (_, _, m) in self.marks().into_iter().filter(|m| m.2.found) {
            match all.iter_mut().find(|a| a.0 == m.name) {
                Some(a) => a.2 += 1,
                None => all.push((m.name.clone(), m.color, 1)),
            }
        }
        all
    }

    /// take away all that searches have put there under this name
    pub fn remove_found(&mut self, name: &str) {
        self.tracks.iter_mut().flat_map(|t| &mut t.clips).for_each(|c| c.marks.retain(|m| !(m.found && m.name == name)));
    }

    /// where markers are, all of them or those with a name. None of clips that are switched off
    pub fn mark_frames(&self, name: Option<&str>) -> BTreeSet<i64> {
        let off = |m: Mark| matches!(m, Mark::Clip(id, _) if self.clip(id).is_some_and(|c| c.off));
        self.marks().into_iter().filter(|m| name.is_none_or(|n| m.2.name == n) && !off(m.1)).map(|m| m.0).collect()
    }

    /// frames since the last marker with this name
    pub(super) fn since_mark(&self, name: &str, t: f64) -> Option<f64> {
        let line = self.markers.iter().filter(|m| m.name == name).map(|m| m.t);
        let clips = self.tracks.iter().flat_map(|t| &t.clips).filter(|c| !c.off && c.start as f64 <= t);
        let clips = clips.flat_map(|c| c.marks.iter().filter(|m| m.name == name && (0..c.len).contains(&m.t)).map(|m| c.start + m.t));
        line.chain(clips).filter(|m| *m as f64 <= t + 1e-6).max().map(|m| t - m as f64)
    }

    /// the clips on sound tracks that have such markers
    pub(super) fn marked_sounds(&self, name: Option<&str>) -> BTreeSet<Id> {
        let marked = |c: &&Clip| c.marks.iter().any(|m| (0..c.len).contains(&m.t) && name.is_none_or(|n| m.name == n));
        self.of_kind(TrackKind::Audio).into_iter().flat_map(|t| self.tracks[t].clips.iter().filter(marked)).map(|c| c.id).collect()
    }

    /// Chapters for the part from `from` to `to`, counted from its start. Players want the first one at 0. Markers
    /// with a name count, or all of them when none has one. What a search has found are no chapters.
    pub fn chapters(&self, from: i64, to: i64) -> Vec<(i64, String)> {
        let off = |m: Mark| matches!(m, Mark::Clip(id, _) if self.clip(id).is_some_and(|c| c.off));
        let mut marks: Vec<_> = self.marks().into_iter().filter(|m| !m.2.found && !off(m.1)).map(|m| (m.0, m.2.name.clone())).collect();
        marks.extend(self.marks_inside());
        marks.retain(|m| (from..to).contains(&m.0));
        marks.sort_by_key(|m| m.0);
        let named = |m: &(i64, String)| !m.1.trim().is_empty();
        if marks.iter().any(named) {
            marks.retain(named);
        }
        let mut all: Vec<(i64, String)> = vec![];
        for (n, (t, name)) in marks.iter().enumerate() {
            let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
            let name = if name.is_empty() { format!("Chapter {}", n + 1) } else { name };
            if all.last().is_none_or(|l| l.0 < t - from) {
                all.push((t - from, name));
            }
        }
        if all.first().is_some_and(|c| c.0 > 0) {
            all.insert(0, (0, "Start".into()));
        }
        all
    }
}

/// The list YouTube reads from the text under a video, and what it would not like about it.
pub fn youtube(chapters: &[(i64, String)], len: i64, fps: Fps) -> (String, Option<&'static str>) {
    let secs = |t: i64| fps.secs(t).round() as i64;
    let long = secs(len) >= 3600;
    let line = |(t, name): &(i64, String)| {
        let s = secs(*t);
        if long { format!("{}:{:02}:{:02} {name}\n", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02} {name}\n", s / 60, s % 60) }
    };
    let ends = chapters.iter().skip(1).map(|c| secs(c.0)).chain([secs(len)]);
    let short = chapters.iter().zip(ends).any(|(c, end)| end - secs(c.0) < 10);
    let trouble = if chapters.len() < 3 {
        Some("YouTube shows chapters from three on")
    } else if short {
        Some("YouTube wants every chapter to be 10 seconds or longer")
    } else {
        None
    };
    (chapters.iter().map(line).collect(), trouble)
}
