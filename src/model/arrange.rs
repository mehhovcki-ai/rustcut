use super::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// what a dropped clip does to those that are there already
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Landing {
    /// only where there is room
    Fit,
    /// they make room
    Insert,
    Overwrite,
}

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

    /// Move clips by time, and those of one kind by `dtrack` tracks: sound that is grouped to a picture stays
    /// on its track when the picture goes up. When something is in the way they land on the closest free spot.
    /// Moving past the last track makes a new one.
    pub fn move_clips(&mut self, ids: &BTreeSet<Id>, mut dt: i64, kind: TrackKind, dtrack: i32) {
        // only materials go below the main track
        let held = |t: &Track| !t.lock && t.clips.iter().any(|c| ids.contains(&c.id));
        let picture = |t: &&Track| t.kind == TrackKind::Video && !t.lock;
        let mut clips = self.tracks.iter().filter(picture).flat_map(|t| &t.clips).filter(|c| ids.contains(&c.id));
        let ground = kind == TrackKind::Video && clips.all(|c| c.material().is_some());
        let low = self.of_kind(kind).iter().position(|&t| held(&self.tracks[t])).map_or(0, |r| r as i32);
        if ground && low + dtrack < 0 && self.under().is_empty() {
            self.add_under();
        }
        let main = self.of_kind(TrackKind::Video).first().copied();
        let hosts: Vec<(i64, i64)> =
            main.map_or(vec![], |t| self.tracks[t].clips.iter().filter(|c| ids.contains(&c.id)).map(|c| (c.start, c.end())).collect());
        let mut moving = vec![];
        for (t, track) in self.tracks.iter_mut().enumerate().filter(|(_, t)| !t.lock) {
            let (out, stay) = std::mem::take(&mut track.clips).into_iter().partition(|c| ids.contains(&c.id));
            track.clips = stay;
            moving.extend(Vec::into_iter(out).map(|c: Clip| (t, c)));
        }
        let home: BTreeMap<Id, usize> = moving.iter().map(|(t, c)| (c.id, *t)).collect();
        // they move as one block, or clips from two tracks could end up on top of each other
        let old = self.of_kind(kind);
        let under = self.under();
        let row = |t: usize| old.iter().position(|&x| x == t).map(|r| r as i32).or((ground && under.contains(&t)).then_some(-1));
        let used: BTreeSet<i32> = moving.iter().filter_map(|(t, _)| row(*t)).collect();
        if let (Some(low), Some(high)) = (used.first(), used.last()) {
            let d = dtrack.max(-low - ground as i32);
            while (self.of_kind(kind).len() as i32) <= high + d {
                self.add_track(kind);
            }
            let new = self.of_kind(kind);
            let to = |r: i32| if r + d < 0 { under[0] } else { new[(r + d) as usize] };
            if d != 0 && !used.iter().any(|r| self.tracks[to(*r)].lock) {
                for (t, _) in &mut moving {
                    if let Some(r) = row(*t) {
                        *t = to(r);
                    }
                }
                // all tracks below the main one count as one row, so clips from two of them can meet: then they stay on theirs
                let mut spots: Vec<_> = moving.iter().map(|(t, c)| (*t, c.start, c.end())).collect();
                spots.sort();
                if spots.windows(2).any(|w| w[0].0 == w[1].0 && w[0].2 > w[1].1) {
                    moving.iter_mut().for_each(|(t, c)| *t = home[&c.id]);
                }
            }
        }

        let (slot, mut moving): (Vec<_>, Vec<_>) = moving.into_iter().partition(|(t, _)| self.magnetic && Some(*t) == main);
        if let Some((_, first)) = slot.first() {
            let (id, was) = (first.id, first.start);
            // ordered by their middles, so a clip slots in once most of it is past a neighbour
            let track = &mut self.tracks[main.unwrap()];
            let mut all: Vec<(i64, Clip)> = track.clips.drain(..).map(|c| (c.start + c.len / 2, c)).collect();
            all.extend(slot.into_iter().map(|(_, c)| (c.start + c.len / 2 + dt, c)));
            all.sort_by_key(|(k, _)| *k);
            track.clips = all.into_iter().map(|(_, c)| c).collect();
            self.pack_main();
            // the rest of the block goes as far as the main clip really went
            dt = self.clip(id).map_or(0, |c| c.start - was);
            if self.linked {
                // What sits on a main clip is moved by follow_main, when all main clips are in place. On another track
                // its place may be taken, so there it is put like the rest.
                let stays = |(t, c): &(usize, Clip)| home[&c.id] == *t && hosts.iter().any(|h| (h.0..h.1).contains(&c.start));
                let (stay, free) = moving.into_iter().partition(stays);
                moving = free;
                for (t, c) in Vec::into_iter(stay) {
                    self.tracks[t].clips.push(c);
                    self.tracks[t].sort();
                }
            }
        }
        let cross = !self.magnetic && self.cross(&mut moving, dt);
        self.settle_down(moving, if cross { 0 } else { dt });
    }

    /// Lifted clips that lie over a neighbour by less than half turn the overlap into a dissolve: the clip on the
    /// left ends where the right one starts, and plays on under the transition. False when that is not possible.
    fn cross(&mut self, moving: &mut [(usize, Clip)], dt: i64) -> bool {
        let mut todo = vec![];
        for (t, c) in moving.iter() {
            let (start, end) = (c.start + dt, c.end() + dt);
            for o in self.tracks[*t].clips.iter().filter(|o| o.start < end && o.end() > start) {
                let over = if o.start < start { o.end() - start } else { end - o.start };
                let inside = o.start >= start && o.end() <= end || o.start <= start && o.end() >= end;
                if start < 0 || inside || over * 2 >= o.len.min(c.len) {
                    return false;
                }
                todo.push((c.id, o.id, o.start < start, over));
            }
        }
        if todo.is_empty() {
            return false;
        }
        moving.iter_mut().for_each(|(_, c)| c.start += dt);
        let fps = self.fps;
        for (id, other, left, over) in todo {
            let c = &mut moving.iter_mut().find(|(_, c)| c.id == id).unwrap().1;
            let Some(o) = self.clip_mut(other) else { continue };
            let (a, b) = if left { (o, c) } else { (c, o) };
            a.set_tail(b.start - a.start, fps);
            b.trans = Some(Trans::dissolve(over));
        }
        true
    }

    /// put lifted clips back `dt` later, or on the closest spot where all of them fit
    fn settle_down(&mut self, moving: Vec<(usize, Clip)>, dt: i64) {
        let Some(first) = moving.iter().map(|(_, c)| c.start).min() else { return };
        let fits = |d: i64| first + d >= 0 && moving.iter().all(|(t, c)| self.tracks[*t].free(c.start + d, c.end() + d));
        // ponytail: tries every clip edge, fine until thousands of clips move at once
        let d = if fits(dt) {
            dt
        } else {
            let mut tries = vec![-first];
            for (t, c) in &moving {
                tries.extend(self.tracks[*t].clips.iter().flat_map(|o| [o.end() - c.start, o.start - c.end()]));
            }
            tries.sort_by_key(|d| (d - dt).abs());
            tries.dedup();
            tries.into_iter().find(|&d| fits(d)).unwrap_or(0)
        };
        for (t, mut c) in moving {
            c.start += d;
            let clips = &mut self.tracks[t].clips;
            clips.insert(clips.partition_point(|o| o.start <= c.start), c);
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
        let open = |t: &Track| !t.lock && !t.captions && t.free(clip.start, clip.end());
        let free = self.of_kind(kind).into_iter().find(|&t| open(&self.tracks[t]));
        let t = free.unwrap_or_else(|| self.add_track(kind));
        self.tracks[t].clips.push(clip);
        self.tracks[t].sort();
    }

    /// Take away tracks that had clips in `before` and have none any more. Those stay that somebody added empty, locked or
    /// gave settings of their own, and there is always a main track and one for sound.
    pub fn drop_emptied(&mut self, before: &Project) {
        let same = |a: &Track, b: &Track| (a.kind, &a.name) == (b.kind, &b.name);
        for i in (0..self.tracks.len()).rev() {
            let t = &self.tracks[i];
            let plain = Track {
                height: t.height,
                shown: t.shown.clone(),
                under: t.under,
                captions: t.captions,
                ..Track::new(t.kind, t.name.clone())
            };
            let old = || before.tracks.iter().filter(|o| same(o, t));
            let emptied = *t == plain && old().count() > 0 && old().all(|o| !o.clips.is_empty());
            if emptied && self.of_kind(t.kind).first() != Some(&i) {
                self.tracks.remove(i);
            }
        }
    }

    /// Put a new clip on the `row`-th track of its kind, 0 is the main one, as letting go of the mouse there does.
    /// Returns where it begins, None when there was no room and it went to another track.
    pub fn drop_in(&mut self, kind: TrackKind, mut c: Clip, row: usize, at: i64, how: Landing) -> Option<i64> {
        while self.of_kind(kind).len() <= row {
            self.add_track(kind);
        }
        let t = self.of_kind(kind)[row];
        let track = &mut self.tracks[t];
        // An adjustment layer works on what is below it. So it is no caption, and without room here it goes over everything.
        let adjust = c.kind == Kind::Adjust;
        let elsewhere = |p: &mut Project, c| if adjust { p.place_on_top(c) } else { p.place(kind, c) };
        if track.lock || adjust && track.captions {
            elsewhere(self, c);
            return None;
        }
        if self.magnetic && kind == TrackKind::Video && row == 0 {
            c.start = track.gap_at(at);
            let start = c.start;
            self.insert(t, c);
            return Some(start);
        }
        let start = c.start;
        match how {
            Landing::Insert => self.insert(t, c),
            Landing::Overwrite => self.overwrite(t, c),
            Landing::Fit if track.free(c.start, c.end()) => {
                track.clips.push(c);
                track.sort();
            }
            Landing::Fit => {
                elsewhere(self, c);
                return None;
            }
        }
        Some(start)
    }

    /// Put the clip over everything that is seen at its time.
    pub fn place_on_top(&mut self, clip: Clip) {
        let used = |t: &usize| !self.tracks[*t].free(clip.start, clip.end());
        let video = self.of_kind(TrackKind::Video);
        let over = video.iter().rposition(used).map_or(1, |i| i + 1).max(1);
        let t = video
            .into_iter()
            .skip(over)
            .find(|&t| !self.tracks[t].lock && !self.tracks[t].captions)
            .unwrap_or_else(|| self.add_track(TrackKind::Video));
        self.tracks[t].clips.push(clip);
        self.tracks[t].sort();
    }

    /// Drop the clip on the first track over the main one that has room there. Text belongs on top of the picture.
    pub fn place_above(&mut self, clip: Clip) {
        let video = self.of_kind(TrackKind::Video);
        let open = |t: &Track| !t.lock && !t.captions && t.free(clip.start, clip.end());
        let above = video.iter().copied().skip(1).find(|&t| open(&self.tracks[t]));
        let t = above.unwrap_or_else(|| {
            if video.is_empty() {
                self.add_track(TrackKind::Video);
            }
            self.add_track(TrackKind::Video)
        });
        self.tracks[t].clips.push(clip);
        self.tracks[t].sort();
    }

    /// None when there is no such file, or when `refuses` has a reason.
    pub fn clip_from(&mut self, media: Id, start: i64) -> Option<(TrackKind, Clip)> {
        if self.refuses(media).is_some() {
            return None;
        }
        let m = self.media(media)?;
        let len = if m.still { 5.0 } else { m.dur };
        let len = (len * self.fps.f64() + 0.01).floor() as i64;
        let kind = if m.video { TrackKind::Video } else { TrackKind::Audio };
        let globe = self.globe_of(media);
        Some((kind, Clip { globe, ..Clip::new(self.id(), Kind::Media(media), start, len) }))
    }

    /// closest snap target for any of `edges`: (how far to move, where the line goes)
    pub fn snap(&self, edges: &[i64], skip: &BTreeSet<Id>, playhead: Option<i64>, reach: i64) -> Option<(i64, i64)> {
        let clips = self.tracks.iter().flat_map(|t| &t.clips).filter(|c| !skip.contains(&c.id)).flat_map(|c| [c.start, c.end()]);
        // of clips that are being moved the marks go along
        let marks =
            self.marks().into_iter().filter(|m| matches!(m.1, Mark::Clip(id, _) if !skip.contains(&id))).map(|m| m.0).collect::<Vec<_>>();
        let beats = self.tracks.iter().flat_map(|t| &t.clips).filter(|c| !skip.contains(&c.id)).flat_map(|c| self.beats(c)).map(|b| b.0);
        let points = clips.chain(self.markers.iter().flat_map(|m| [m.t, m.t + m.len])).chain(marks).chain(beats).chain(playhead).chain([0]);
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
        // a film can have thousands of captions, and this runs while the mouse drags
        let place = before.tracks.iter().enumerate().flat_map(|(t, tr)| tr.clips.iter().enumerate().map(move |(i, c)| (c.id, (t, i))));
        let place: HashMap<Id, (usize, usize)> = place.collect();
        let mut moves: HashMap<Id, i64> = HashMap::new();
        for (t, track) in self.tracks.iter().enumerate().filter(|(t, tr)| *t != main && !tr.lock) {
            for c in &track.clips {
                let Some(&(was_t, i)) = place.get(&c.id) else { continue };
                let was = &before.tracks[was_t].clips[i];
                let own = c.cut_since(was, self.fps);
                if was_t != t || (c.start != was.start && c.start != was.start + own) {
                    continue; // moved by hand
                }
                let Some(host) = old.iter().find(|h| h.start <= was.start && was.start < h.end()) else { continue };
                let Some(now) = self.tracks[main].clips.iter().find(|n| n.id == host.id) else { continue };
                // stay on the same moment of the picture, also when the front of the main clip was cut off
                let to = was.start + own + now.start - host.start - now.cut_since(host, self.fps);
                let to = to.max(now.start.min(was.start + own));
                if to != c.start {
                    moves.insert(c.id, to - c.start);
                }
            }
        }
        // lift all of them first, so two clips can trade places
        let mut lifted: Vec<(usize, Clip)> = vec![];
        for (t, track) in self.tracks.iter_mut().enumerate().filter(|_| !moves.is_empty()) {
            let (out, stay): (Vec<Clip>, _) = std::mem::take(&mut track.clips).into_iter().partition(|c| moves.contains_key(&c.id));
            track.clips = stay;
            lifted.extend(out.into_iter().map(|c| (t, Clip { start: c.start + moves[&c.id], ..c })));
        }
        lifted.sort_by_key(|(_, c)| c.start);
        for one in lifted {
            self.settle_down(vec![one], 0);
        }
    }
}
