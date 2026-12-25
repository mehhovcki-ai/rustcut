use super::*;
use std::collections::BTreeSet;

impl Project {
    pub fn delete(&mut self, ids: &BTreeSet<Id>, ripple: bool) {
        for t in self.tracks.iter_mut().filter(|t| !t.lock) {
            let mut gone = 0;
            t.clips.retain_mut(|c| {
                if ids.contains(&c.id) {
                    gone += c.len;
                    return false;
                }
                if ripple {
                    c.start -= gone;
                }
                true
            });
        }
    }

    /// adds everything grouped with the clips
    pub fn with_groups(&self, ids: &BTreeSet<Id>) -> BTreeSet<Id> {
        let all = || self.tracks.iter().flat_map(|t| &t.clips);
        let groups: BTreeSet<Id> = all().filter(|c| ids.contains(&c.id)).filter_map(|c| c.group).collect();
        all().filter(|c| ids.contains(&c.id) || c.group.is_some_and(|g| groups.contains(&g))).map(|c| c.id).collect()
    }

    /// Move clips by time and by track. When something is in the way they land on the
    /// closest free spot. Moving past the last track makes a new one.
    pub fn move_clips(&mut self, ids: &BTreeSet<Id>, dt: i64, dtrack: i32) {
        let mut moving = vec![];
        for (t, track) in self.tracks.iter_mut().enumerate().filter(|(_, t)| !t.lock) {
            let (out, stay) = std::mem::take(&mut track.clips).into_iter().partition(|c| ids.contains(&c.id));
            track.clips = stay;
            moving.extend(Vec::into_iter(out).map(|c: Clip| (t, c)));
        }
        if moving.is_empty() {
            return;
        }
        // each kind moves as one block, or clips from two tracks could end up on top of each other
        for kind in [TrackKind::Video, TrackKind::Audio] {
            let old = self.of_kind(kind);
            let row = |t: usize| old.iter().position(|&x| x == t).map(|r| r as i32);
            let used: BTreeSet<i32> = moving.iter().filter_map(|(t, _)| row(*t)).collect();
            let (Some(low), Some(high)) = (used.first(), used.last()) else { continue };
            let d = dtrack.max(-low);
            while (self.of_kind(kind).len() as i32) <= high + d {
                self.add_track(kind);
            }
            let new = self.of_kind(kind);
            if used.iter().any(|r| self.tracks[new[(r + d) as usize]].lock) {
                continue;
            }
            for (t, _) in &mut moving {
                if let Some(r) = row(*t) {
                    *t = new[(r + d) as usize];
                }
            }
        }

        let main = self.of_kind(TrackKind::Video).first().copied();
        if self.magnetic && moving.iter().all(|(t, _)| Some(*t) == main) {
            // others are keyed by their middle, so a clip slots in once it passes half of a neighbour
            let track = &mut self.tracks[main.unwrap()];
            let mut all: Vec<(i64, Clip)> = track.clips.drain(..).map(|c| (c.start + c.len / 2, c)).collect();
            all.extend(moving.into_iter().map(|(_, c)| (c.start + dt, c)));
            all.sort_by_key(|(k, _)| *k);
            track.clips = all.into_iter().map(|(_, c)| c).collect();
            self.pack_main();
            return;
        }

        // ponytail: tries every clip edge, fine until thousands of clips move at once
        let first = moving.iter().map(|(_, c)| c.start).min().unwrap();
        let fits = |d: i64| first + d >= 0 && moving.iter().all(|(t, c)| self.tracks[*t].free(c.start + d, c.end() + d));
        let mut tries = vec![dt, -first];
        for (t, c) in &moving {
            for o in &self.tracks[*t].clips {
                tries.push(o.end() - c.start);
                tries.push(o.start - c.end());
            }
        }
        tries.sort_by_key(|d| (d - dt).abs());
        let d = tries.into_iter().find(|&d| fits(d)).unwrap_or(0);
        for (t, mut c) in moving {
            c.start += d;
            self.tracks[t].clips.push(c);
            self.tracks[t].sort();
        }
    }

    /// magnetic mode: the first video track never has gaps
    pub fn pack_main(&mut self) {
        let Some(&t) = self.of_kind(TrackKind::Video).first() else { return };
        if !self.magnetic || self.tracks[t].lock {
            return;
        }
        let mut at = 0;
        for c in &mut self.tracks[t].clips {
            c.start = at;
            at += c.len;
        }
    }

    /// push everything after `clip.start` to the right and drop the clip in
    pub fn insert(&mut self, t: usize, clip: Clip) {
        if let Some(i) = self.tracks[t].at(clip.start) {
            self.cut(self.tracks[t].clips[i].id, clip.start);
        }
        let track = &mut self.tracks[t];
        track.clips.iter_mut().filter(|c| c.start >= clip.start).for_each(|c| c.start += clip.len);
        track.clips.push(clip);
        track.sort();
    }

    /// drop the clip in and cut away whatever was under it
    pub fn overwrite(&mut self, t: usize, clip: Clip) {
        for at in [clip.start, clip.end()] {
            if let Some(i) = self.tracks[t].at(at) {
                self.cut(self.tracks[t].clips[i].id, at);
            }
        }
        let track = &mut self.tracks[t];
        track.clips.retain(|c| c.end() <= clip.start || c.start >= clip.end());
        track.clips.push(clip);
        track.sort();
    }

    /// drop the clip on the first track of its kind with room at that time
    pub fn place(&mut self, kind: TrackKind, clip: Clip) {
        let free = self.of_kind(kind).into_iter().find(|&t| !self.tracks[t].lock && self.tracks[t].free(clip.start, clip.end()));
        let t = free.unwrap_or_else(|| self.add_track(kind));
        self.tracks[t].clips.push(clip);
        self.tracks[t].sort();
    }

    pub fn clip_from(&mut self, media: Id, start: i64) -> Option<(TrackKind, Clip)> {
        let m = self.media(media)?;
        let len = if m.still { 5.0 } else { m.dur };
        let len = (len * self.fps.f64() + 0.01).floor() as i64;
        let kind = if m.video { TrackKind::Video } else { TrackKind::Audio };
        Some((kind, Clip::new(self.id(), Kind::Media(media), start, len)))
    }

    /// closest snap target for any of `edges`: (how far to move, where the line goes)
    pub fn snap(&self, edges: &[i64], skip: &BTreeSet<Id>, playhead: Option<i64>, reach: i64) -> Option<(i64, i64)> {
        let clips = self.tracks.iter().flat_map(|t| &t.clips).filter(|c| !skip.contains(&c.id)).flat_map(|c| [c.start, c.end()]);
        let points = clips.chain(self.markers.iter().map(|m| m.t)).chain(playhead).chain([0]);
        points.flat_map(|p| edges.iter().map(move |e| (p - e, p))).filter(|(d, _)| d.abs() <= reach).min_by_key(|(d, _)| d.abs())
    }

    /// After the main track changed from how it was in `before`, move everything that sits on one of
    /// its clips along with it. Clips that were moved by hand in the same step stay where they were put.
    pub fn follow_main(&mut self, before: &Project) {
        let Some(&main) = self.of_kind(TrackKind::Video).first() else { return };
        let Some(old) = before.of_kind(TrackKind::Video).first().map(|&t| &before.tracks[t].clips) else { return };
        if !self.linked {
            return;
        }
        let mut moves: Vec<(i64, Id)> = vec![];
        for (t, track) in self.tracks.iter().enumerate().filter(|(t, tr)| *t != main && !tr.lock) {
            for c in &track.clips {
                let Some((was_t, i)) = before.find(c.id) else { continue };
                let was = &before.tracks[was_t].clips[i];
                if was_t != t || was.start != c.start {
                    continue;
                }
                let Some(host) = old.iter().find(|h| h.start <= c.start && c.start < h.end()) else { continue };
                let Some(now) = self.tracks[main].clips.iter().find(|n| n.id == host.id) else { continue };
                if now.start != host.start {
                    moves.push((now.start - host.start, c.id));
                }
            }
        }
        // to the right: last one first, to the left: first one first, so they do not block each other
        moves.sort_by_key(|&(d, id)| {
            let start = self.clip(id).unwrap().start;
            if d > 0 { (0, -start) } else { (1, start) }
        });
        for (d, id) in moves {
            self.move_clips(&BTreeSet::from([id]), d, 0);
        }
    }
}
