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
}

impl Track {
    pub fn at(&self, frame: i64) -> Option<usize> {
        let i = self.clips.partition_point(|c| c.start <= frame).checked_sub(1)?;
        (frame < self.clips[i].end()).then_some(i)
    }
    /// the clip that ends exactly where clip `i` starts
    pub fn before(&self, i: usize) -> Option<&Clip> {
        let p = &self.clips[i.checked_sub(1)?];
        (p.end() == self.clips[i].start).then_some(p)
    }
    pub(super) fn free(&self, start: i64, end: i64) -> bool {
        let i = self.clips.partition_point(|c| c.end() <= start);
        self.clips.get(i).is_none_or(|c| c.start >= end)
    }
    pub(super) fn sort(&mut self) {
        self.clips.sort_by_key(|c| c.start);
    }
}
