use crate::model::*;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::sync::Arc;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub w: u32,
    pub h: u32,
    pub fps: Fps,
    /// the main track, the lowest video track, never has gaps
    pub magnetic: bool,
    /// clips on other tracks follow the main clip they sit on
    #[serde(default = "yes")]
    pub linked: bool,
    /// motion blur of all clips that do not say otherwise, in degrees of a shutter
    #[serde(default)]
    pub shutter: f32,
    /// the video shows everything around, 2:1, and players let people look where they like
    #[serde(default, skip_serializing_if = "no")]
    pub globe: bool,
    /// The video goes on in black until the last sound is over. Otherwise it ends with the last picture.
    #[serde(default, skip_serializing_if = "no")]
    pub sound_end: bool,
    pub next_id: Id,
    pub range: Option<(i64, i64)>,
    pub markers: Vec<Marker>,
    pub media: Vec<Media>,
    /// video tracks go bottom to top
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub master: Master,
    /// strips without clips: groups of tracks, and effects that several share
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buses: Vec<Track>,
    #[serde(default)]
    pub speakers: Speakers,
    /// what somebody wants to say, for the teleprompter
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub script: String,
    /// Which of the timelines in `media` the tracks and everything about them belong to right now, see timeline.rs.
    /// 0 in a project with only one.
    #[serde(default, skip_serializing_if = "none")]
    pub open: Id,
    /// Only in files: the tables of its LUTs. In memory the effects have them, see `packed`.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "super::lut::whole")]
    pub luts: Vec<Arc<Cube>>,
}

/// the newest version a file can have
pub const VERSION: u32 = TEMPLATE;
/// It was made from a template. An older rustcut would forget which clips wait for a picture.
pub const TEMPLATE: u32 = 9;
/// The background behind people is removed, or it has a sound effect that an older rustcut does not know.
pub const CLEANED: u32 = 8;
/// Something in it is stretched in one direction, or the lines of a text have a length of their own. An older rustcut does not
/// know either.
pub const STRETCHED: u32 = 7;
/// Things in its videos were followed, it knows when each word of its captions is said, or it has a sound whose author has to be
/// named. An older rustcut would forget all three.
pub const TRACED: u32 = 6;
/// A value in it follows markers, an animation goes by what is heard, or the sound goes on after the last picture. An older rustcut
/// can not read the first and would forget the others.
pub const LISTENS: u32 = 5;
/// It has a LUT, a track for captions or something 360° in it. An older rustcut would forget the table, what the track is for,
/// and where one looks.
pub const TABLES: u32 = 4;
/// Something in it stands in space. Those with several timelines, or with other things an older rustcut can not read, are
/// `LINES`, all others are 1 and open in every one.
pub const SPACE: u32 = 3;
pub const LINES: u32 = 2;

pub(super) fn no(on: &bool) -> bool {
    !on
}
fn none(id: &Id) -> bool {
    *id == 0
}

impl Default for Project {
    fn default() -> Self {
        let mut p = Project {
            version: 1,
            w: 1920,
            h: 1080,
            fps: Fps { num: 30, den: 1 },
            magnetic: true,
            linked: true,
            shutter: 0.0,
            globe: false,
            sound_end: false,
            next_id: 1,
            range: None,
            markers: vec![],
            media: vec![],
            tracks: vec![],
            master: Master::default(),
            buses: vec![],
            speakers: Speakers::default(),
            script: String::new(),
            open: 0,
            luts: vec![],
        };
        p.add_track(TrackKind::Video);
        p.add_track(TrackKind::Audio);
        p
    }
}

impl Project {
    pub fn id(&mut self) -> Id {
        self.next_id += 1;
        self.next_id - 1
    }

    pub fn add_track(&mut self, kind: TrackKind) -> usize {
        let n = self.of_kind(kind).len() + 1;
        let name = if kind == TrackKind::Video { format!("Video {n}") } else { format!("Audio {n}") };
        self.tracks.push(Track::new(kind, name));
        self.tracks.len() - 1
    }

    /// The tracks of a kind, of video the main one first. Those for backgrounds are only in `under`.
    pub fn of_kind(&self, kind: TrackKind) -> Vec<usize> {
        (0..self.tracks.len()).filter(|&i| self.tracks[i].kind == kind && !self.tracks[i].under).collect()
    }

    /// How long the video is, where playing and exporting end: with the last picture, also when there is more sound. Without a
    /// picture, or when somebody wants to hear all of it, with the last sound. A timeline that lies in another one is as long as
    /// its clip there, which shows the whole length.
    pub fn duration(&self) -> i64 {
        let picture = self.ends().0;
        if picture == 0 || self.sound_end || self.lies_inside() { self.length() } else { picture }
    }

    /// Is the open timeline that of a compound clip somewhere?
    pub fn lies_inside(&self) -> bool {
        self.open != 0 && self.uses(self.open) > 0
    }

    /// How long all that is seen or heard goes on. What is switched off at its end does not count, and captions only when there
    /// is nothing else: nobody wants a black end with captions on it.
    pub fn length(&self) -> i64 {
        // echoes of a clip ring on after it
        let end = |c: &Clip| c.end() + if self.sounds(c) { (c.tail() * self.fps.f64()).ceil() as i64 } else { 0 };
        let ends = |captions: bool| {
            let tracks = self.tracks.iter().filter(move |t| t.captions == captions);
            tracks.flat_map(|t| t.clips.iter().rev().filter(|c| !c.off).take(4)).map(end).max()
        };
        ends(false).or_else(|| ends(true)).unwrap_or(0)
    }

    /// Where the last picture ends, and the last sound on a track for sound. A hidden track counts too, or looking at what is
    /// below it would make the video shorter.
    pub fn ends(&self) -> (i64, i64) {
        let seen = |c: &&Clip| {
            let sound = matches!(c.kind, Kind::Media(_)) && self.media_of(c).is_none_or(|m| !m.video);
            !c.off && !c.unseen() && c.kind != Kind::Adjust && !sound
        };
        let video = self.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.captions);
        let video = video.filter_map(|t| t.clips.iter().rev().find(seen));
        let sound = self.tracks.iter().filter(|t| t.kind == TrackKind::Audio && self.hears(t));
        let sound = sound.filter_map(|t| t.clips.iter().rev().find(|c| self.sounds(c)));
        (video.map(|c| c.end()).max().unwrap_or(0), sound.map(|c| c.end()).max().unwrap_or(0))
    }
    /// The frames an export of this range makes, of all of it without one. A range is an end that somebody chose, so it may reach
    /// into the music behind the last picture, but not past everything: clips behind it can be gone.
    pub fn part(&self, range: Option<(i64, i64)>) -> (i64, i64) {
        range.map_or((0, self.duration()), |(a, b)| (a, b.min(self.length())))
    }
    /// How the video sounds when the last picture ends it before the music is over: that fades out there. None when nothing is
    /// cut off, or when somebody marked an end of their own. Only for the ears, on the timeline everything stays.
    pub fn ended(&self) -> Option<Project> {
        let (at, sound) = (self.duration(), self.ends().1);
        let second = self.fps.f64().round() as i64;
        if sound <= at || self.range.is_some_and(|r| r.1 != at && r.1 > at - second) {
            return None;
        }
        let mut p = self.clone();
        p.tracks.iter_mut().for_each(|t| t.lock = false);
        p.end_sound(at);
        Some(p)
    }
    /// The music ends with the picture and fades out in its last second, or in less when only little of it is cut off.
    pub fn end_sound(&mut self, at: i64) {
        let second = self.fps.f64().round() as i64;
        let sound = |t: &&Track| t.kind == TrackKind::Audio && !t.lock;
        let late: Vec<Clip> = self.tracks.iter().filter(sound).flat_map(|t| &t.clips).filter(|c| c.end() > at).cloned().collect();
        self.delete(&late.iter().filter(|c| c.start >= at).map(|c| c.id).collect(), false);
        for (id, rest) in late.iter().filter(|c| c.start < at).map(|c| (c.id, c.end() - at)) {
            self.trim_end(id, at, false);
            if let Some(c) = self.clip_mut(id).filter(|c| c.fade_out == 0) {
                c.fade_out = second.min(rest).min(c.len / 2);
            }
        }
    }

    /// where the timeline ends, with everything that lies on it
    pub fn end(&self) -> i64 {
        self.tracks.iter().filter_map(|t| t.clips.last()).map(|c| c.end()).max().unwrap_or(0).max(self.length())
    }

    /// what a clip is called: its own name, its first words, or the name of its file
    pub fn called<'a>(&'a self, c: &'a Clip) -> &'a str {
        match &c.kind {
            _ if !c.name.is_empty() => &c.name,
            Kind::Text(t) => t.text.lines().next().unwrap_or(""),
            Kind::Visual(v) => v.name(),
            Kind::Controller => "Controller",
            Kind::Camera(e) | Kind::Light(e) => e.kind().map_or("?", |k| k.name),
            Kind::Material(m) => m.material_name(),
            Kind::Shape(s) => s.name(),
            Kind::Adjust => "Adjustment layer",
            Kind::Media(_) => self.media_of(c).map_or("?", |m| &m.name),
        }
    }

    /// the same for people: what rustcut calls it by itself is in the language of the window
    pub fn shown<'a>(&'a self, c: &'a Clip) -> Cow<'a, str> {
        match &c.kind {
            Kind::Media(_) if c.name.is_empty() => self.media_of(c).map_or("?".into(), Media::shown),
            Kind::Text(t) if t.font == EMOJI && !c.name.is_empty() => emoji_shown(&c.name).into(),
            Kind::Text(_) => self.called(c).into(),
            Kind::Adjust if c.name.is_empty() => c.effects_called().unwrap_or(t!(self.called(c)).into()),
            _ if c.name.is_empty() => t!(self.called(c)).into(),
            _ => self.called(c).into(),
        }
    }

    pub fn find(&self, id: Id) -> Option<(usize, usize)> {
        self.tracks.iter().enumerate().find_map(|(t, tr)| Some((t, tr.clips.iter().position(|c| c.id == id)?)))
    }

    pub fn clip(&self, id: Id) -> Option<&Clip> {
        self.find(id).map(|(t, i)| &self.tracks[t].clips[i])
    }

    pub fn clip_mut(&mut self, id: Id) -> Option<&mut Clip> {
        self.find(id).map(|(t, i)| &mut self.tracks[t].clips[i])
    }

    pub fn media(&self, id: Id) -> Option<&Media> {
        self.media.iter().find(|m| m.id == id)
    }

    pub fn media_of(&self, c: &Clip) -> Option<&Media> {
        match c.kind {
            Kind::Media(m) => self.media(m),
            _ => None,
        }
    }

    /// unlocked position of a clip
    pub(super) fn edit(&self, id: Id) -> Option<(usize, usize)> {
        self.find(id).filter(|&(t, _)| !self.tracks[t].lock)
    }

    pub fn set_fps(&mut self, fps: Fps) {
        let r = fps.f64() / self.fps.f64();
        let f = |t: i64| (t as f64 * r).round() as i64;
        for t in &mut self.tracks {
            let mut wall = 0;
            for c in &mut t.clips {
                let end = f(c.end());
                c.start = f(c.start).max(wall);
                c.len = (end - c.start).max(1);
                wall = c.end();
                (c.fade_in, c.fade_out) = (f(c.fade_in), f(c.fade_out));
                if let Some(tr) = &mut c.trans {
                    tr.len = f(tr.len).max(1);
                }
                for m in c.motions() {
                    (m.len, m.done, m.wait) = (f(m.len).max(1), f(m.done), f(m.wait));
                }
                c.done = f(c.done);
                if let Timing::Ends { intro, outro } = c.timing {
                    c.timing = Timing::Ends { intro: f(intro), outro: f(outro) }.fit(c.len);
                }
                c.marks.iter_mut().for_each(|m| (m.t, m.len) = (f(m.t), f(m.len)));
                c.retime(|w| (w.t, w.len) = (f(w.t), f(w.len)));
                for a in c.anims_mut() {
                    a.keys.iter_mut().for_each(|k| k.t = f(k.t));
                    a.keys.dedup_by_key(|k| k.t);
                }
            }
        }
        for a in self.tracks.iter_mut().chain(&mut self.buses).flat_map(|t| t.anims_mut()) {
            a.keys.iter_mut().for_each(|k| k.t = f(k.t));
            a.keys.dedup_by_key(|k| k.t);
        }
        // A length that was rounded up must not reach past the end of its file. A frame or two do not matter, the last
        // picture stays for them, but one frame of a very fast clip becomes many.
        self.fps = fps;
        for (t, i) in (0..self.tracks.len()).flat_map(|t| (0..self.tracks[t].clips.len()).map(move |i| (t, i))).collect::<Vec<_>>() {
            let most = self.longest(&self.tracks[t].clips[i]);
            let c = &mut self.tracks[t].clips[i];
            if c.len > most && c.ramp.is_none() {
                c.src_in = (c.src_in - fps.secs(c.len - most) * c.speed).max(0.0);
            }
            let most = self.longest(&self.tracks[t].clips[i]);
            let c = &mut self.tracks[t].clips[i];
            c.len = c.len.min(most.saturating_add(2));
        }
        self.markers.iter_mut().for_each(|m| (m.t, m.len) = (f(m.t), f(m.len)));
        self.range = self.range.map(|(a, b)| (f(a), f(b)));
    }
}

fn yes() -> bool {
    true
}
