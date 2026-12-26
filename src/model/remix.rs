//! Puts pieces of a file in the place of a clip, and pushes clips so that none lies on another.
use crate::model::*;

/// A crossfade at every joint, in seconds: the hit still comes from the piece before.
const FADE: f64 = 0.08;

impl Project {
    /// Put pieces of its file, in seconds, in the place of a clip on a sound track. With `exact` seconds the
    /// speed changes a little so the length comes out right. What comes after makes room. Returns the new clips.
    pub fn refit(&mut self, id: Id, pieces: &[[f64; 2]], exact: Option<f64>) -> Vec<Id> {
        let Some((t, i)) = self.edit(id).filter(|_| !pieces.is_empty()) else { return vec![] };
        let c = self.tracks[t].clips.remove(i);
        let secs: f64 = pieces.iter().map(|p| p[1] - p[0]).sum();
        let speed = exact.map_or(c.speed, |e| secs / e).clamp(0.1, 100.0);
        let fps = self.fps.f64();
        let group = c.group.unwrap_or_else(|| self.id());
        let (mut at, mut start, mut new) = (0.0, c.start, vec![]);
        for (k, p) in pieces.iter().enumerate() {
            let end = c.start + ((at + (p[1] - p[0]) / speed) * fps).round() as i64;
            let mut x = Clip { speed, start, len: (end - start).max(1), group: Some(group), ramp: None, ..c.clone() };
            x.params.remove(&Param::Time);
            // frames are coarser than beats, start where the frame does
            x.src_in = (p[0] + ((start - c.start) as f64 / fps - at) * speed).max(0.0);
            // keyframes are reset: they belonged to the old order
            x.anims_mut().for_each(|a| *a = Anim { v: a.at(0.0), ..Default::default() });
            if k > 0 {
                x.id = self.id();
                x.fade_in = 0;
                x.trans = Some(Trans::dissolve(((FADE * fps).round() as i64).clamp(1, x.len)));
            }
            if k + 1 < pieces.len() {
                x.fade_out = 0;
            }
            at += (p[1] - p[0]) / speed;
            start = x.end();
            new.push(x.id);
            self.tracks[t].clips.push(x);
        }
        self.tracks[t].make_room();
        new
    }
}

impl Track {
    /// push clips to the right until none lies on another
    pub(super) fn make_room(&mut self) {
        self.sort();
        let mut wall = 0;
        for c in &mut self.clips {
            c.start = c.start.max(wall);
            wall = c.end();
        }
    }
}
