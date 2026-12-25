use crate::model::*;
use serde::{Deserialize, Serialize};

/// One of several recordings of the same moment. A clip shows one of its takes, the others wait under it.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Recorded {
    pub media: Id,
    /// the moment that is second 0 of the first take is this second here
    pub at: f64,
}

impl Clip {
    /// number of the take that is heard
    pub fn take(&self) -> Option<usize> {
        self.takes.iter().position(|t| self.kind == Kind::Media(t.media))
    }
    pub(super) fn tidy_takes(&mut self, media: &std::collections::BTreeSet<Id>) {
        self.takes.retain(|t| media.contains(&t.media) && t.at.is_finite() && t.at.abs() < 1e7);
        self.takes.truncate(500);
    }
}

impl Project {
    /// Let another take be heard, at the same moment. A cut clip can have another take in each half.
    pub fn choose_take(&mut self, id: Id, n: usize) {
        let Some((t, i)) = self.edit(id) else { return };
        let c = &self.tracks[t].clips[i];
        let (Some(now), Some(new)) = (c.take().map(|n| c.takes[n]), c.takes.get(n).copied()) else { return };
        if self.media(new.media).is_none() {
            return;
        }
        let c = &mut self.tracks[t].clips[i];
        c.move_source((new.at - now.at).max(-c.src_in));
        c.kind = Kind::Media(new.media);
    }

    /// Forget a take, the file stays. The last one can not go.
    pub fn drop_take(&mut self, id: Id, n: usize) {
        let Some((t, i)) = self.edit(id).filter(|&(t, i)| n < self.tracks[t].clips[i].takes.len()) else { return };
        let (now, count) = (self.tracks[t].clips[i].take(), self.tracks[t].clips[i].takes.len());
        if count < 2 {
            return;
        }
        if now == Some(n) {
            self.choose_take(id, if n > 0 { n - 1 } else { 1 });
        }
        self.tracks[t].clips[i].takes.remove(n);
    }

    /// Put a new recording on the timeline, `src` is the second in it that belongs to frame `start`. Where a
    /// recording lies on that track already it becomes another take of it: with `punch` only from `start` on
    /// for `len` frames, the rest stays as it was. Elsewhere it goes on the track, or on a new one when there
    /// is no room. Returns the clip and its track.
    pub fn add_take(&mut self, track: Option<usize>, media: Id, src: f64, (start, len): (i64, i64), punch: bool) -> Option<(Id, usize)> {
        let (_, mut new) = self.clip_from(media, start)?;
        (new.src_in, new.len) = (src.max(0.0), len.max(1));
        new.takes = vec![Recorded { media, at: 0.0 }];
        let fits = |t: &usize| self.tracks.get(*t).is_some_and(|t| t.kind == TrackKind::Audio && !t.lock);
        if let Some(t) = track.filter(fits) {
            let on = &self.tracks[t];
            let end = start + new.len;
            if let Some(i) = on.at(start) {
                let c = &on.clips[i];
                let room = on.clips.get(i + 1).map_or(FAR, |n| n.start);
                if !c.takes.is_empty() && c.pitch() == Pitch::Plain && !c.reverse && !c.freeze && end <= room.max(c.end()) {
                    let mut id = c.id;
                    id = self.cut(id, start).unwrap_or(id);
                    if punch {
                        self.cut(id, end);
                    }
                    let c = self.clip_mut(id)?;
                    let now = c.takes.get(c.take().unwrap_or(0))?.at;
                    c.takes.push(Recorded { media, at: now + src - c.src_in });
                    c.len = c.len.max(new.len);
                    let last = c.takes.len() - 1;
                    self.choose_take(id, last);
                    return Some((id, t));
                }
            }
            if on.free(start, end) {
                let id = new.id;
                self.tracks[t].clips.push(new);
                self.tracks[t].sort();
                return Some((id, t));
            }
        }
        let id = new.id;
        self.place(TrackKind::Audio, new);
        Some((id, self.find(id)?.0))
    }
}
