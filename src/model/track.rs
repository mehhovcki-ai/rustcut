use crate::model::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum TrackKind {
    Video,
    Audio,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Track {
    pub kind: TrackKind,
    pub name: String,
    pub mute: bool,
    pub hide: bool,
    pub lock: bool,
    pub height: f32,
    pub clips: Vec<Clip>,
    /// 0 until another track refers to this one, see `Project::track_id`
    #[serde(default)]
    pub id: Id,
    #[serde(default = "one")]
    pub volume: f32,
    /// -1 left to 1 right
    #[serde(default)]
    pub pan: f32,
    /// while any track is solo, only those are heard
    #[serde(default)]
    pub solo: bool,
    /// in the order the sound goes through them
    #[serde(default)]
    pub effects: Vec<Effect>,
    #[serde(default)]
    pub duck: Duck,
    /// the bus it goes into, 0 for the main mix
    #[serde(default)]
    pub out: Id,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sends: Vec<Feed>,
    #[serde(default)]
    pub place: Place,
    /// volume, pan and place over time, in frames of the project
    #[serde(default)]
    pub auto: Auto,
    /// a video track below the main one, for backgrounds
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub under: bool,
    /// Only for captions: the list shows it, exports can take it out of the picture, and nothing else lands here by itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub captions: bool,
    /// the line drawn under the track
    #[serde(default)]
    pub shown: Option<Lane>,
}

fn one() -> f32 {
    1.0
}

impl Track {
    pub fn new(kind: TrackKind, name: String) -> Track {
        Track {
            kind,
            name,
            mute: false,
            hide: false,
            lock: false,
            height: 56.0,
            clips: vec![],
            id: 0,
            volume: 1.0,
            pan: 0.0,
            solo: false,
            effects: vec![],
            duck: Duck::default(),
            out: 0,
            sends: vec![],
            place: Place::default(),
            auto: Auto::default(),
            under: false,
            captions: false,
            shown: None,
        }
    }
    pub fn at(&self, frame: i64) -> Option<usize> {
        let i = self.clips.partition_point(|c| c.start <= frame).checked_sub(1)?;
        (frame < self.clips[i].end()).then_some(i)
    }
    /// the clip that ends exactly where clip `i` starts
    pub fn before(&self, i: usize) -> Option<&Clip> {
        let p = &self.clips[i.checked_sub(1)?];
        (p.end() == self.clips[i].start).then_some(p)
    }
    pub fn free(&self, start: i64, end: i64) -> bool {
        let i = self.clips.partition_point(|c| c.end() <= start);
        self.clips.get(i).is_none_or(|c| c.start >= end)
    }
    /// the cut between two clips that is closest to `at`, or the end
    pub fn gap_at(&self, at: i64) -> i64 {
        let end = self.clips.last().map_or(0, |c| c.end());
        self.clips.iter().find(|c| c.start + c.len / 2 > at).map_or(end, |c| c.start)
    }
    pub fn sort(&mut self) {
        self.clips.sort_by_key(|c| c.start);
    }
}
