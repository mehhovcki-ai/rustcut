//! Holes in speech: where they are, and laying the quiet of the same room there. The noise itself is a file that
//! `audio/room.rs` makes, so it is a clip like any other.
use crate::model::*;
use std::collections::BTreeSet;

/// time in which a voice should not stop sounding like its room
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hole {
    /// a clip on its track, the noise is taken from that recording
    pub like: Id,
    pub from: i64,
    pub to: i64,
    /// Its own track has nothing there and the voice does not fade, so the noise goes between the clips and joins
    /// them. Otherwise it lies on another track and is as loud as the voice is not.
    pub joined: bool,
}

impl Project {
    fn voice(&self, c: &Clip) -> bool {
        self.sounds(c) && c.sound_effects.len() < 32
    }

    /// The hole between two frames of a track, if there is a recording around it whose room is known.
    pub fn hole(&self, t: usize, (from, to): (i64, i64)) -> Option<Hole> {
        let track = self.tracks.get(t).filter(|t| !t.lock && from < to)?;
        let inside = track.clips.iter().find(|c| c.start < to && c.end() > from && self.voice(c));
        let before = track.clips.iter().rfind(|c| c.end() <= from && self.voice(c));
        let after = track.clips.iter().find(|c| c.start >= to && self.voice(c));
        let like = inside.or(before).or(after)?;
        let fades = |c: &Clip| c.end() == from && c.fade_out > 0 || c.start == to && c.fade_in > 0;
        let joined = track.kind == TrackKind::Audio && !track.clips.iter().any(|c| fades(c) || c.start == to && c.trans.is_some());
        Some(Hole { like: like.id, from, to, joined })
    }

    /// The holes somebody means: those between the selected clips, or beside a single one, or the one at the playhead.
    /// Where clips touch but fade to silence there is one too.
    pub fn holes(&self, sel: &BTreeSet<Id>, head: i64) -> Vec<Hole> {
        let mut out = vec![];
        for (t, track) in self.tracks.iter().enumerate().filter(|(_, t)| !t.lock) {
            let voices: Vec<&Clip> = track.clips.iter().filter(|c| self.voice(c)).collect();
            let chosen = voices.iter().filter(|c| sel.contains(&c.id)).count();
            let wanted = |w: &[&Clip]| match (sel.is_empty(), chosen) {
                (true, _) => w[0].end() - w[0].fade_out <= head && head <= w[1].start + w[1].fade_in,
                (false, 1) => sel.contains(&w[0].id) || sel.contains(&w[1].id),
                _ => sel.contains(&w[0].id) && sel.contains(&w[1].id),
            };
            for w in voices.windows(2).filter(|w| wanted(w)) {
                let (mut from, mut to) = (w[0].end(), w[1].start);
                if from == to {
                    (from, to) = (from - w[0].fade_out, to + w[1].fade_in);
                }
                out.extend(self.hole(t, (from, to)).map(|h| Hole { joined: h.joined && w[0].end() < w[1].start, ..h }));
            }
        }
        out
    }

    /// Put the noise in `media` into a hole. When it joins the clips it is as long as the hole, and what was there goes.
    /// On another track it begins and ends a frame outside, and what was there is muted. Gives the new clip.
    pub fn fill_hole(&mut self, h: &Hole, media: Id) -> Option<Id> {
        let (t, _) = self.find(h.like)?;
        let like = self.clip(h.like)?.clone();
        // the parts of a voice that goes on under a crossfade stay, only a marked part of it is taken out
        let covered = self.tracks[t].clips.iter().any(|c| c.start < h.from && c.end() > h.to);
        if h.joined || covered {
            for at in [h.from, h.to] {
                if let Some(i) = self.tracks[t].at(at).filter(|i| self.tracks[t].clips[*i].start < at) {
                    self.cut(self.tracks[t].clips[i].id, at);
                }
            }
        }
        let within = |c: &Clip| c.start >= h.from && c.end() <= h.to;
        if h.joined {
            self.tracks[t].clips.retain(|c| !within(c));
        } else {
            self.tracks[t].clips.iter_mut().filter(|c| within(c)).for_each(|c| c.muted = true);
        }
        let edge = !h.joined as i64;
        let start = (h.from - edge).max(0);
        let mut new = Clip::new(self.id(), Kind::Media(media), start, h.to + edge - start);
        // it goes the same way as the voice, so it sounds the same at the end of it
        (new.gain, new.side, new.sound_effects) = (like.gain, like.side, like.sound_effects.clone());
        let near = (h.from - like.start).clamp(0, like.len - 1) as f64;
        for p in [Param::Volume, Param::Pan] {
            new.anim(p).v = like.get(p, near);
        }
        new.name = "Room".into();
        let id = new.id;
        if h.joined {
            self.tracks[t].clips.push(new);
            self.tracks[t].sort();
        } else {
            self.place(TrackKind::Audio, new);
        }
        Some(id)
    }
}
