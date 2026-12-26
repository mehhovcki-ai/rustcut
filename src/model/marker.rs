use crate::model::*;
use serde::{Deserialize, Serialize};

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
}

/// which one is meant
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Line(usize),
    Clip(Id, usize),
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

    /// Chapters for the part from `from` to `to`, counted from its start. Players want the first one at 0. Markers
    /// with a name count, or all of them when none has one.
    pub fn chapters(&self, from: i64, to: i64) -> Vec<(i64, String)> {
        let off = |m: Mark| matches!(m, Mark::Clip(id, _) if self.clip(id).is_some_and(|c| c.off));
        let mut marks: Vec<_> = self.marks().into_iter().filter(|m| !off(m.1)).map(|m| (m.0, m.2.name.clone())).collect();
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
