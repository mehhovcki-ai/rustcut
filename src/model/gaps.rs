use super::*;
use std::collections::BTreeSet;

impl Project {
    /// Clips after or before a frame on unlocked tracks, or only on `on`. A clip across the frame counts for both sides.
    pub fn beside(&self, at: i64, after: bool, on: Option<&BTreeSet<usize>>) -> BTreeSet<Id> {
        let tracks = self.tracks.iter().enumerate().filter(|(t, tr)| !tr.lock && on.is_none_or(|on| on.contains(t)));
        tracks.flat_map(|(_, t)| &t.clips).filter(|c| if after { c.end() > at } else { c.start < at }).map(|c| c.id).collect()
    }

    pub fn tracks_of(&self, ids: &BTreeSet<Id>) -> BTreeSet<usize> {
        let on: BTreeSet<usize> = ids.iter().filter_map(|id| self.find(*id)).map(|(t, _)| t).collect();
        if on.is_empty() { self.of_kind(TrackKind::Video).into_iter().take(1).collect() } else { on }
    }

    pub fn gaps(&self, t: usize) -> Vec<(i64, i64)> {
        let mut at = 0;
        let step = |c: &Clip| Some((std::mem::replace(&mut at, c.end()), c.start)).filter(|(a, b)| a < b);
        self.tracks[t].clips.iter().filter_map(step).collect()
    }

    /// Moves everything behind the gap on this track up.
    pub fn close_gap(&mut self, t: usize, (a, b): (i64, i64)) {
        self.tracks[t].clips.iter_mut().filter(|c| c.start >= b).for_each(|c| c.start -= b - a);
    }

    /// Closes the gaps on a track, and on the main track the one before its first clip too. Returns how many.
    pub fn close_gaps(&mut self, t: usize) -> usize {
        let main = self.of_kind(TrackKind::Video).first() == Some(&t);
        let gaps: Vec<_> = self.gaps(t).into_iter().filter(|g| !self.tracks[t].lock && (main || g.0 > 0)).collect();
        gaps.iter().rev().for_each(|g| self.close_gap(t, *g));
        gaps.len()
    }

    pub fn close_all_gaps(&mut self) -> usize {
        let mut all: Vec<(i64, i64)> = self.tracks.iter().filter(|t| !t.lock).flat_map(|t| &t.clips).map(|c| (c.start, c.end())).collect();
        all.sort();
        let (mut end, mut empty, mut gaps) = (0, 0, vec![]);
        for (a, b) in all {
            if a > end {
                empty += a - end;
                gaps.push((a, empty));
            }
            end = end.max(b);
        }
        for c in self.tracks.iter_mut().filter(|t| !t.lock).flat_map(|t| &mut t.clips) {
            c.start -= gaps.partition_point(|g| g.0 <= c.start).checked_sub(1).map_or(0, |i| gaps[i].1);
        }
        gaps.len()
    }

    /// Takes `a` to `b` off all unlocked tracks, and moves later clips up when `close` is on or the magnet needs it.
    /// Returns whether the gap was closed.
    pub fn take_out(&mut self, (a, b): (i64, i64), mut close: bool) -> bool {
        if let Some(main) = self.of_kind(TrackKind::Video).first().map(|&t| &self.tracks[t]).filter(|t| self.magnetic && !t.lock) {
            close |= !main.free(a, b) && main.clips.iter().any(|c| c.end() > b);
        }
        for at in [a, b] {
            let across = |c: &&Clip| c.start < at && at < c.end();
            let ids: Vec<Id> = self.tracks.iter().filter(|t| !t.lock).flat_map(|t| &t.clips).filter(across).map(|c| c.id).collect();
            for id in ids {
                self.split(id, at);
            }
        }
        for t in self.tracks.iter_mut().filter(|t| !t.lock) {
            t.clips.retain(|c| c.end() <= a || c.start >= b);
            if close {
                t.clips.iter_mut().filter(|c| c.start >= b).for_each(|c| c.start -= b - a);
            }
        }
        close
    }
}
