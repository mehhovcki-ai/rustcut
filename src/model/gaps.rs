use super::*;
use std::collections::BTreeSet;

/// What people do with everything at once: select one side, close gaps, take a range out.
impl Project {
    /// All clips after or before a frame, on every unlocked track or only on some. One that lies across the frame
    /// belongs to both sides.
    pub fn beside(&self, at: i64, after: bool, on: Option<&BTreeSet<usize>>) -> BTreeSet<Id> {
        let tracks = self.tracks.iter().enumerate().filter(|(t, tr)| !tr.lock && on.is_none_or(|on| on.contains(t)));
        tracks.flat_map(|(_, t)| &t.clips).filter(|c| if after { c.end() > at } else { c.start < at }).map(|c| c.id).collect()
    }

    /// the tracks these clips are on, the main one when there are none
    pub fn tracks_of(&self, ids: &BTreeSet<Id>) -> BTreeSet<usize> {
        let on: BTreeSet<usize> = ids.iter().filter_map(|id| self.find(*id)).map(|(t, _)| t).collect();
        if on.is_empty() { self.of_kind(TrackKind::Video).into_iter().take(1).collect() } else { on }
    }

    /// the empty time between the clips of a track, and before the first
    pub fn gaps(&self, t: usize) -> Vec<(i64, i64)> {
        let mut at = 0;
        let step = |c: &Clip| Some((std::mem::replace(&mut at, c.end()), c.start)).filter(|(a, b)| a < b);
        self.tracks[t].clips.iter().filter_map(step).collect()
    }

    /// Everything behind the gap on this track moves up. What sits on clips of the main track follows them.
    pub fn close_gap(&mut self, t: usize, (a, b): (i64, i64)) {
        self.tracks[t].clips.iter_mut().filter(|c| c.start >= b).for_each(|c| c.start -= b - a);
    }

    /// Close all gaps between the clips of a track. Only the main one also begins at 0 then, a title or a song
    /// that starts later does so on purpose. Tells how many there were.
    pub fn close_gaps(&mut self, t: usize) -> usize {
        let main = self.of_kind(TrackKind::Video).first() == Some(&t);
        let gaps: Vec<_> = self.gaps(t).into_iter().filter(|g| !self.tracks[t].lock && (main || g.0 > 0)).collect();
        gaps.iter().rev().for_each(|g| self.close_gap(t, *g));
        gaps.len()
    }

    /// Take out the time in which nothing lies on any unlocked track. What is seen and heard together stays together.
    pub fn close_all_gaps(&mut self) -> usize {
        let mut all: Vec<(i64, i64)> = self.tracks.iter().filter(|t| !t.lock).flat_map(|t| &t.clips).map(|c| (c.start, c.end())).collect();
        all.sort();
        // where a gap ends, and how much was empty up to there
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

    /// Take everything from `a` to `b` off all unlocked tracks. What comes later moves up when `close` is on. The
    /// main track has no gaps while the magnet is on, then all tracks move with it, or they would come apart. Tells
    /// whether the gap is closed.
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
