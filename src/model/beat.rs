use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The beats of a piece of music, in seconds of its file, so they stay right however a clip is cut or sped up.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Beats {
    pub at: Vec<f64>,
    /// beats in a bar, 0 when that is not known
    pub bar: u8,
    /// number of the first beat that starts a bar
    pub first: u8,
}

impl Beats {
    pub fn tidy(&mut self) {
        self.at.retain(|t| t.is_finite() && (0.0..1e7).contains(t));
        self.at.truncate(BEATS_MOST.most);
        self.at.sort_by(f64::total_cmp);
        self.at.dedup_by(|b, a| *b - *a < 0.05);
        if self.bar > 32 || self.first >= self.bar {
            (self.bar, self.first) = (0, 0);
        }
    }
    /// does a bar start with this one
    pub fn down(&self, i: usize) -> bool {
        self.bar > 0 && i % self.bar as usize == self.first as usize
    }
    /// beats per minute, for most of it
    pub fn bpm(&self) -> Option<f64> {
        let mut gaps: Vec<f64> = self.at.windows(2).map(|w| w[1] - w[0]).collect();
        gaps.sort_by(f64::total_cmp);
        // each one is off by some ms, all that are about the same together are not
        let usual = *gaps.get(gaps.len() / 2)?;
        gaps.retain(|g| (g / usual - 1.0).abs() < 0.08);
        Some(60.0 * gaps.len() as f64 / gaps.iter().sum::<f64>())
    }
    /// a beat between every two
    pub fn double(&mut self) {
        let last = self.at.last().copied();
        self.at = self.at.windows(2).flat_map(|w| [w[0], (w[0] + w[1]) / 2.0]).chain(last).collect();
        (self.bar, self.first) = if self.bar <= 16 { (self.bar * 2, self.first * 2) } else { (0, 0) };
    }
    /// only every second one, those that start the bars stay
    pub fn halve(&mut self) {
        let odd = self.first as usize % 2;
        self.at = self.at.iter().copied().skip(odd).step_by(2).collect();
        (self.bar, self.first) = if self.bar % 2 == 0 { (self.bar / 2, self.first / 2) } else { (0, 0) };
    }
    /// half a beat later, when the marks sit between the beats
    pub fn shift(&mut self) {
        self.at = self.at.windows(2).map(|w| (w[0] + w[1]) / 2.0).collect();
    }
    /// is this one of every `n`, counted from the start of a bar
    pub(super) fn nth(&self, i: usize, n: usize) -> bool {
        let n = n.max(1);
        i % n == self.first as usize % n
    }
}

impl Project {
    /// Frames on the timeline where the music of a clip beats, and whether a bar starts there.
    pub fn beats<'a>(&'a self, c: &'a Clip) -> impl Iterator<Item = (i64, bool)> + 'a {
        self.beat_times(c, 1).into_iter().map(|(k, down)| (c.start + k.round() as i64, down))
    }

    /// the clips whose beats count: those among `ids`, or else everything that is heard
    fn music(&self, ids: &BTreeSet<Id>) -> Vec<&Clip> {
        let has = |c: &&Clip| {
            self.media_of(c).is_some_and(|m| !m.beats.at.is_empty() || m.is_line() && !self.beat_times(c, 1).is_empty()) && !c.freeze
        };
        let all = || self.tracks.iter().flat_map(|t| &t.clips).filter(has);
        let chosen: Vec<&Clip> = all().filter(|c| ids.contains(&c.id)).collect();
        if chosen.is_empty() { all().filter(|c| self.sounds(c)).collect() } else { chosen }
    }

    /// every `n`th beat on the timeline
    pub fn beat_frames(&self, ids: &BTreeSet<Id>, n: usize) -> BTreeSet<i64> {
        let of = |c: &Clip| self.beat_times(c, n).into_iter().map(|b| c.start + b.0.round() as i64).collect::<Vec<_>>();
        self.music(ids).into_iter().flat_map(of).collect()
    }

    /// Cut the selected clips at every `n`th beat. With only the music selected, the main track. Returns the number of cuts.
    pub fn cut_at_beats(&mut self, ids: &BTreeSet<Id>, n: usize) -> usize {
        let music = self.music(ids).iter().map(|c| c.id).collect();
        self.cut_at(&self.beat_frames(ids, n), self.meant(ids, music))
    }

    /// Cut them at every marker, or at those with this name. With nothing or only the marked music selected, the main track.
    pub fn cut_at_marks(&mut self, ids: &BTreeSet<Id>, name: Option<&str>) -> usize {
        self.cut_at(&self.mark_frames(name), self.meant(ids, self.marked_sounds(name)))
    }

    fn cut_at(&mut self, frames: &BTreeSet<i64>, mut cut: BTreeSet<Id>) -> usize {
        let mut count = 0;
        for &at in frames {
            let fresh = self.next_id;
            for id in cut.clone() {
                // a piece of a single frame is of no use to anybody
                let fits = self.clip(id).is_some_and(|c| c.start + 1 < at && at < c.end() - 1);
                count += (fits && self.split(id, at).is_some()) as usize;
            }
            // what was cut off goes on being cut, also when it belongs to a group. Not a clip that began there before
            let new = |w: &&[Clip]| w[1].start == at && w[1].id >= fresh && cut.contains(&w[0].id);
            let new = self.tracks.iter().flat_map(|t| t.clips.windows(2).filter(new));
            let new: Vec<Id> = new.map(|w| w[1].id).collect();
            cut.extend(new);
        }
        count
    }

    /// what a command about beats or markers changes: the selection without the music
    fn meant(&self, ids: &BTreeSet<Id>, music: BTreeSet<Id>) -> BTreeSet<Id> {
        let rest: BTreeSet<Id> = ids.difference(&music).copied().collect();
        if !rest.is_empty() {
            return rest;
        }
        let video = |id: &Id| self.find(*id).is_some_and(|(t, _)| self.tracks[t].kind == TrackKind::Video);
        if ids.iter().any(video) {
            return ids.clone(); // the music is in the video itself
        }
        self.of_kind(TrackKind::Video).first().map_or(BTreeSet::new(), |&t| self.tracks[t].clips.iter().map(|c| c.id).collect())
    }

    /// Give the selected clips or pictures of one track new lengths, one after the other, so that every cut
    /// between them falls on an `n`th beat. Returns how many were placed.
    pub fn place_on_beats(&mut self, ids: &BTreeSet<Id>, n: usize) -> usize {
        let music = self.music(ids).iter().map(|c| c.id).collect();
        self.place_on(&self.beat_frames(ids, n), &self.beat_frames(ids, 1), self.meant(ids, music))
    }

    /// The same with every cut on a marker, see `cut_at_marks`.
    pub fn place_on_marks(&mut self, ids: &BTreeSet<Id>, name: Option<&str>) -> usize {
        let marks = self.mark_frames(name);
        self.place_on(&marks, &marks, self.meant(ids, self.marked_sounds(name)))
    }

    /// `every`: where a clip may end that is too short for the next of `frames`
    fn place_on(&mut self, frames: &BTreeSet<i64>, every: &BTreeSet<i64>, on: BTreeSet<Id>) -> usize {
        let beats: Vec<i64> = frames.iter().copied().collect();
        let all =
            self.tracks.iter().enumerate().filter(|(_, t)| !t.lock).flat_map(|(i, t)| t.clips.iter().map(move |c| (c.start, i, c.id)));
        let Some((mut at, t, _)) = all.filter(|c| on.contains(&c.2)).min() else { return 0 };
        let order: Vec<Id> = self.tracks[t].clips.iter().filter(|c| on.contains(&c.id)).map(|c| c.id).collect();
        let gap = beats.windows(2).map(|w| w[1] - w[0]).min().unwrap_or(1);
        let (fps, before) = (self.fps, self.clone());
        let mut done = 0;
        let mut shape = vec![];
        for &id in &order {
            let c = before.clip(id).unwrap();
            let most = at + c.len + before.room(c).1;
            // the first one may start anywhere, but it should not flash by
            let next = beats.iter().copied().find(|b| *b >= at + (gap / 2).max(1));
            // a clip that is too short for that ends on an earlier beat
            let end = next.map(|b| if b <= most { b } else { every.range(at + 1..=most).next_back().copied().unwrap_or(most) });
            done += end.is_some() as usize;
            let end = end.unwrap_or(at + c.len);
            shape.push((id, at, end - at));
            at = end;
        }
        for (id, start, len) in shape {
            let was = before.clip(id).unwrap();
            for x in before.with_groups(&[id].into()) {
                let Some(c) = self.clip_mut(x) else { continue };
                if c.start == was.start && c.len == was.len {
                    c.set_tail(len, fps);
                }
                c.start += start - was.start;
            }
        }
        // whoever is in the way now makes room
        self.tracks.iter_mut().for_each(Track::make_room);
        done
    }
}
