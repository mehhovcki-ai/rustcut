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
        self.takes.truncate(TAKES_MOST.most);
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

/// what a file of a recording of the screen holds
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Role {
    Screen,
    Webcam,
    Voice,
    Computer,
}

impl Role {
    pub const ALL: [Role; 4] = [Role::Screen, Role::Webcam, Role::Voice, Role::Computer];
    /// the kind of its files
    pub fn ending(self) -> &'static str {
        if matches!(self, Role::Screen | Role::Webcam) { "mkv" } else { "wav" }
    }
    /// the name of its files, and of a track that is made for it
    // stays English
    pub fn file(self) -> &'static str {
        match self {
            Role::Screen => "Screen",
            Role::Webcam => "Webcam",
            Role::Voice => "Voice",
            Role::Computer => "Computer",
        }
    }
}

impl Project {
    /// A project without a video takes the shape and the frame rate of its first one.
    pub fn take_after(&mut self, m: &Media) {
        let first = m.video && !m.still && !self.media.iter().any(|m| m.video && !m.still && !m.is_line()) && self.only_captions();
        if !first {
            return;
        }
        // Of a 360° one a part is seen, like of any other. Whoever wants all of it chooses that shape
        if !m.globe {
            (self.w, self.h) = (m.w.clamp(16, 7680) / 2 * 2, m.h.clamp(16, 7680) / 2 * 2);
        }
        self.set_fps(Fps::nearest(m.fps));
    }

    /// Put the files of one recording at frame `at`, each on a track of its own and grouped, so nobody tears them apart. With
    /// each comes the second at which the recording begins in it. The first picture goes on the main track when
    /// nothing of that comes later, or over everything else, and the next one over it. Returns the clips, and where they begin.
    pub fn add_recording(&mut self, parts: &[(Role, Id, f64)], at: i64, secs: f64) -> (Vec<Id>, i64) {
        let main = self.of_kind(TrackKind::Video).first().copied().filter(|t| !self.tracks[*t].lock);
        let film = parts.iter().any(|p| p.0.ending() == "mkv");
        let last = main.map(|t| self.tracks[t].clips.last().map_or(0, |c| c.end())).filter(|e| film && *e <= at);
        // the magnet would move it there anyway, and its sounds would stay behind
        let at = last.filter(|_| self.magnetic).unwrap_or(at);
        let len = (secs * self.fps.f64()).round() as i64;
        let group = Some(self.id()).filter(|_| parts.len() > 1);
        let (mut made, mut on_main) = (vec![], last.is_some());
        for &(role, media, src) in parts {
            let Some((kind, mut c)) = self.clip_from(media, at) else { continue };
            let there = self.media(media).map_or(0.0, |m| m.dur) - src.max(0.0);
            (c.src_in, c.len, c.group) = (src.max(0.0), len.min((there * self.fps.f64()).floor() as i64), group);
            if c.len < 1 {
                continue;
            }
            made.push(c.id);
            if kind == TrackKind::Video {
                match main.filter(|_| std::mem::take(&mut on_main)) {
                    Some(t) => self.tracks[t].clips.push(c),
                    None => self.place_on_top(c),
                }
                continue;
            }
            let fits = |t: &Track| !t.lock && (t.clips.is_empty() || t.name == role.file() && t.free(c.start, c.end()));
            let t = self.of_kind(kind).into_iter().find(|&t| fits(&self.tracks[t])).unwrap_or_else(|| self.add_track(kind));
            let t = &mut self.tracks[t];
            if t.clips.is_empty() && t.name.starts_with("Audio ") {
                t.name = role.file().into();
            }
            t.clips.push(c);
            t.sort();
        }
        (made, at)
    }
}

#[test]
fn a_recording_gets_tracks_of_its_own() {
    let media = |id, video| Media {
        id,
        video,
        audio: !video,
        dur: 20.0,
        fps: 60.0,
        w: 2560,
        h: 1440,
        path: format!("{id}").into(),
        ..Default::default()
    };
    let mut p = Project::default();
    p.take_after(&media(1, true));
    assert_eq!((p.w, p.h, p.fps), (2560, 1440, Fps { num: 60, den: 1 }));
    p.media.extend([media(1, true), media(2, false), media(3, false)]);
    p.next_id = 10;
    let parts = [(Role::Screen, 1, 3.5), (Role::Voice, 2, 3.49), (Role::Computer, 3, 15.0)];
    // the playhead is somewhere behind the end, the magnet takes it to the start
    let (ids, at) = p.add_recording(&parts, 50, 10.0);
    let on = |p: &Project, id: Id| (p.tracks[p.find(id).unwrap().0].name.clone(), p.clip(id).unwrap().clone());
    let all: Vec<_> = ids.iter().map(|id| on(&p, *id)).collect();
    assert_eq!((at, all.iter().map(|c| c.0.as_str()).collect::<Vec<_>>()), (0, vec!["Video 1", "Voice", "Computer"]));
    // one that ended before the others is shorter, and none begins elsewhere
    assert_eq!(all.iter().map(|c| (c.1.start, c.1.len, c.1.src_in)).collect::<Vec<_>>(), [(0, 600, 3.5), (0, 600, 3.49), (0, 300, 15.0)]);
    assert!(all.iter().all(|c| c.1.group.is_some() && c.1.group == all[0].1.group));
    // the next one goes behind it, on the same tracks
    let (ids, at) = p.add_recording(&parts, 600, 10.0);
    assert_eq!((at, p.tracks.len(), on(&p, ids[1]).0.as_str(), on(&p, ids[1]).1.start), (600, 3, "Voice", 600));
    // and one in the middle over what is there
    let (ids, at) = p.add_recording(&parts, 100, 10.0);
    assert_eq!((at, on(&p, ids[0]).0.as_str(), on(&p, ids[0]).1.start, p.tracks.len()), (100, "Video 2", 100, 6));
    assert_eq!(p.of_kind(TrackKind::Video).len(), 2);
}
