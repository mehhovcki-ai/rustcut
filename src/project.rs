use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub type Id = u64;
pub const SR: i64 = 48000;
const FAR: i64 = 1 << 40;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Fps {
    pub num: u32,
    pub den: u32,
}

impl Fps {
    pub fn f64(self) -> f64 {
        self.num as f64 / self.den as f64
    }
    pub fn secs(self, frame: i64) -> f64 {
        frame as f64 * self.den as f64 / self.num as f64
    }
    pub fn sample(self, frame: i64) -> i64 {
        (frame as i128 * SR as i128 * self.den as i128).div_euclid(self.num as i128) as i64
    }
    pub fn frame_of_sample(self, sample: i64) -> i64 {
        // sample() floors, so nudge by one to land back on the same frame
        ((sample + 1) as i128 * self.num as i128).div_euclid(SR as i128 * self.den as i128) as i64
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Param {
    X,
    Y,
    Scale,
    Rotation,
    AnchorX,
    AnchorY,
    Opacity,
    CropL,
    CropT,
    CropR,
    CropB,
    Volume,
    Pan,
}

pub struct ParamInfo {
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub unit: &'static str,
    /// stored value * show = value on screen
    pub show: f32,
}

impl Param {
    pub const PICTURE: [Param; 11] = [
        Param::X,
        Param::Y,
        Param::Scale,
        Param::Rotation,
        Param::Opacity,
        Param::AnchorX,
        Param::AnchorY,
        Param::CropL,
        Param::CropT,
        Param::CropR,
        Param::CropB,
    ];
    pub const SOUND: [Param; 2] = [Param::Volume, Param::Pan];

    pub fn info(self) -> ParamInfo {
        let (name, min, max, default, unit, show) = match self {
            Param::X => ("Position X", -2.0, 2.0, 0.0, "%", 100.0),
            Param::Y => ("Position Y", -2.0, 2.0, 0.0, "%", 100.0),
            Param::Scale => ("Scale", 0.01, 10.0, 1.0, "%", 100.0),
            Param::Rotation => ("Rotation", -3600.0, 3600.0, 0.0, "°", 1.0),
            Param::AnchorX => ("Anchor X", -1.0, 1.0, 0.0, "%", 100.0),
            Param::AnchorY => ("Anchor Y", -1.0, 1.0, 0.0, "%", 100.0),
            Param::Opacity => ("Opacity", 0.0, 1.0, 1.0, "%", 100.0),
            Param::CropL => ("Crop left", 0.0, 0.99, 0.0, "%", 100.0),
            Param::CropT => ("Crop top", 0.0, 0.99, 0.0, "%", 100.0),
            Param::CropR => ("Crop right", 0.0, 0.99, 0.0, "%", 100.0),
            Param::CropB => ("Crop bottom", 0.0, 0.99, 0.0, "%", 100.0),
            Param::Volume => ("Volume", 0.0, 4.0, 1.0, "%", 100.0),
            Param::Pan => ("Pan", -1.0, 1.0, 0.0, "%", 100.0),
        };
        ParamInfo { name, min, max, default, unit, show }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Ease {
    Linear,
    Hold,
    In,
    Out,
    InOut,
}

/// `t` is in frames from the start of the clip. `ease` shapes the way to the next key.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Key {
    pub t: i64,
    pub v: f32,
    pub ease: Ease,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Anim {
    pub v: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<Key>,
}

impl Anim {
    pub fn at(&self, t: f64) -> f32 {
        let next = self.keys.partition_point(|k| k.t as f64 <= t);
        if self.keys.is_empty() {
            return self.v;
        }
        if next == 0 {
            return self.keys[0].v;
        }
        let a = self.keys[next - 1];
        let Some(b) = self.keys.get(next) else { return a.v };
        let x = ((t - a.t as f64) / (b.t - a.t) as f64) as f32;
        let x = match a.ease {
            Ease::Linear => x,
            Ease::Hold => 0.0,
            Ease::In => x * x * x,
            Ease::Out => 1.0 - (1.0 - x).powi(3),
            Ease::InOut => x * x * (3.0 - 2.0 * x),
        };
        a.v + (b.v - a.v) * x
    }

    pub fn set(&mut self, t: i64, v: f32) {
        if self.keys.is_empty() {
            self.v = v;
        } else {
            self.key(t, v);
        }
    }

    pub fn key(&mut self, t: i64, v: f32) {
        match self.keys.binary_search_by_key(&t, |k| k.t) {
            Ok(i) => self.keys[i].v = v,
            Err(i) => self.keys.insert(i, Key { t, v, ease: Ease::InOut }),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TextStyle {
    pub text: String,
    pub font: String,
    /// pixels on a canvas 1080 high
    pub size: f32,
    pub color: [u8; 4],
    pub bold: bool,
    pub italic: bool,
    pub align: i8,
    pub outline: f32,
    pub outline_color: [u8; 4],
    pub shadow: f32,
    pub back: Option<[u8; 4]>,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            text: "Text".into(),
            font: String::new(),
            size: 96.0,
            color: [255; 4],
            bold: true,
            italic: false,
            align: 0,
            outline: 0.0,
            outline_color: [0, 0, 0, 255],
            shadow: 0.0,
            back: None,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Media(Id),
    Text(TextStyle),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum TransKind {
    Dissolve,
    Black,
    WipeLeft,
    WipeRight,
    WipeUp,
    WipeDown,
    PushLeft,
    PushRight,
    PushUp,
    PushDown,
    Zoom,
}

impl TransKind {
    pub const ALL: [(TransKind, &'static str); 11] = [
        (TransKind::Dissolve, "Dissolve"),
        (TransKind::Black, "Fade through black"),
        (TransKind::WipeLeft, "Wipe left"),
        (TransKind::WipeRight, "Wipe right"),
        (TransKind::WipeUp, "Wipe up"),
        (TransKind::WipeDown, "Wipe down"),
        (TransKind::PushLeft, "Push left"),
        (TransKind::PushRight, "Push right"),
        (TransKind::PushUp, "Push up"),
        (TransKind::PushDown, "Push down"),
        (TransKind::Zoom, "Zoom"),
    ];
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Trans {
    pub kind: TransKind,
    pub len: i64,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub id: Id,
    pub kind: Kind,
    pub start: i64,
    pub len: i64,
    /// seconds into the source, always the earliest source moment the clip uses
    pub src_in: f64,
    pub speed: f64,
    pub reverse: bool,
    pub freeze: bool,
    pub flip_h: bool,
    pub flip_v: bool,
    pub muted: bool,
    pub fade_in: i64,
    pub fade_out: i64,
    pub trans: Option<Trans>,
    pub group: Option<Id>,
    pub params: BTreeMap<Param, Anim>,
}

impl Clip {
    pub fn new(id: Id, kind: Kind, start: i64, len: i64) -> Clip {
        Clip {
            id,
            kind,
            start,
            len: len.max(1),
            src_in: 0.0,
            speed: 1.0,
            reverse: false,
            freeze: false,
            flip_h: false,
            flip_v: false,
            muted: false,
            fade_in: 0,
            fade_out: 0,
            trans: None,
            group: None,
            params: BTreeMap::new(),
        }
    }
    pub fn end(&self) -> i64 {
        self.start + self.len
    }
    pub fn get(&self, p: Param, t: f64) -> f32 {
        self.params.get(&p).map_or(p.info().default, |a| a.at(t))
    }
    pub fn anim(&mut self, p: Param) -> &mut Anim {
        self.params.entry(p).or_insert_with(|| Anim { v: p.info().default, keys: vec![] })
    }
    /// 0..1 from the fades at both ends
    pub fn fade(&self, t: f64) -> f32 {
        let mut f = 1.0f64;
        if self.fade_in > 0 {
            f = f.min(t / self.fade_in as f64);
        }
        if self.fade_out > 0 {
            f = f.min((self.len as f64 - t) / self.fade_out as f64);
        }
        f.clamp(0.0, 1.0) as f32
    }
    /// cut `d` frames off the front, or add them when negative
    fn shift_head(&mut self, d: i64, fps: Fps) {
        self.len -= d;
        if !self.reverse && !self.freeze {
            self.src_in = (self.src_in + fps.secs(d) * self.speed).max(0.0);
        }
        for a in self.params.values_mut() {
            for k in &mut a.keys {
                k.t -= d;
            }
        }
    }
    fn set_tail(&mut self, len: i64, fps: Fps) {
        if self.reverse && !self.freeze {
            self.src_in = (self.src_in + fps.secs(self.len - len) * self.speed).max(0.0);
        }
        self.len = len;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum TrackKind {
    Video,
    Audio,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Track {
    pub kind: TrackKind,
    pub name: String,
    pub mute: bool,
    pub hide: bool,
    pub lock: bool,
    pub height: f32,
    pub clips: Vec<Clip>,
}

impl Track {
    pub fn at(&self, frame: i64) -> Option<usize> {
        let i = self.clips.partition_point(|c| c.start <= frame).checked_sub(1)?;
        (frame < self.clips[i].end()).then_some(i)
    }
    /// the clip that ends exactly where clip `i` starts
    pub fn before(&self, i: usize) -> Option<&Clip> {
        let p = &self.clips[i.checked_sub(1)?];
        (p.end() == self.clips[i].start).then_some(p)
    }
    fn free(&self, start: i64, end: i64) -> bool {
        let i = self.clips.partition_point(|c| c.end() <= start);
        self.clips.get(i).is_none_or(|c| c.start >= end)
    }
    fn sort(&mut self) {
        self.clips.sort_by_key(|c| c.start);
    }
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Media {
    pub id: Id,
    pub path: PathBuf,
    pub name: String,
    pub dur: f64,
    pub w: u32,
    pub h: u32,
    pub fps: f64,
    pub video: bool,
    pub audio: bool,
    pub still: bool,
    pub alpha: bool,
    pub hdr: bool,
    /// matrix the file was made with, in ffmpeg's words
    pub matrix: String,
    pub vcodec: String,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Marker {
    pub t: i64,
    pub name: String,
    pub note: String,
    pub color: [u8; 3],
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub w: u32,
    pub h: u32,
    pub fps: Fps,
    pub magnetic: bool,
    pub next_id: Id,
    pub range: Option<(i64, i64)>,
    pub markers: Vec<Marker>,
    pub media: Vec<Media>,
    /// video tracks go bottom to top
    pub tracks: Vec<Track>,
}

impl Default for Project {
    fn default() -> Self {
        let mut p = Project {
            version: 1,
            w: 1920,
            h: 1080,
            fps: Fps { num: 30, den: 1 },
            magnetic: false,
            next_id: 1,
            range: None,
            markers: vec![],
            media: vec![],
            tracks: vec![],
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
        self.tracks.push(Track { kind, name, mute: false, hide: false, lock: false, height: 56.0, clips: vec![] });
        self.tracks.len() - 1
    }

    pub fn of_kind(&self, kind: TrackKind) -> Vec<usize> {
        (0..self.tracks.len()).filter(|&i| self.tracks[i].kind == kind).collect()
    }

    pub fn duration(&self) -> i64 {
        self.tracks.iter().filter_map(|t| t.clips.last()).map(|c| c.end()).max().unwrap_or(0)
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
    fn edit(&self, id: Id) -> Option<(usize, usize)> {
        self.find(id).filter(|&(t, _)| !self.tracks[t].lock)
    }

    /// frames of source left before the first and after the last frame of a clip
    fn room(&self, c: &Clip) -> (i64, i64) {
        let Some(m) = self.media_of(c) else { return (FAR, FAR) };
        if m.still || c.freeze {
            return (FAR, FAR);
        }
        let per = c.speed / self.fps.f64();
        let low = (c.src_in / per + 0.01).floor() as i64;
        let high = ((m.dur - c.src_in) / per + 0.01).floor() as i64 - c.len;
        if c.reverse { (high.max(0), low.max(0)) } else { (low.max(0), high.max(0)) }
    }

    pub fn trim_start(&mut self, id: Id, to: i64, ripple: bool) {
        let Some((t, i)) = self.edit(id) else { return };
        let c = &self.tracks[t].clips[i];
        let mut d = (to - c.start).clamp(-self.room(c).0, c.len - 1);
        if !ripple {
            let wall = if i > 0 { self.tracks[t].clips[i - 1].end() } else { 0 };
            d = d.max(wall - c.start);
        }
        let fps = self.fps;
        let clips = &mut self.tracks[t].clips;
        clips[i].shift_head(d, fps);
        if ripple {
            clips[i + 1..].iter_mut().for_each(|c| c.start -= d);
        } else {
            clips[i].start += d;
        }
    }

    pub fn trim_end(&mut self, id: Id, to: i64, ripple: bool) {
        let Some((t, i)) = self.edit(id) else { return };
        let c = &self.tracks[t].clips[i];
        let mut len = (to - c.start).clamp(1, c.len + self.room(c).1);
        if !ripple && let Some(n) = self.tracks[t].clips.get(i + 1) {
            len = len.min(n.start - c.start);
        }
        let fps = self.fps;
        let clips = &mut self.tracks[t].clips;
        let d = len - clips[i].len;
        clips[i].set_tail(len, fps);
        if ripple {
            clips[i + 1..].iter_mut().for_each(|c| c.start += d);
        }
    }

    /// move the cut between a clip and the one touching its end
    pub fn roll(&mut self, id: Id, to: i64) {
        let Some((t, i)) = self.edit(id) else { return };
        let clips = &self.tracks[t].clips;
        let Some(b) = clips.get(i + 1).filter(|b| b.start == clips[i].end()) else { return };
        let a = &clips[i];
        let d = (to - a.end()).clamp((1 - a.len).max(-self.room(b).0), (b.len - 1).min(self.room(a).1));
        let fps = self.fps;
        let clips = &mut self.tracks[t].clips;
        let len = clips[i].len + d;
        clips[i].set_tail(len, fps);
        clips[i + 1].shift_head(d, fps);
        clips[i + 1].start += d;
    }

    /// change which part of the source shows, without moving the clip
    pub fn slip(&mut self, id: Id, frames: i64) {
        let Some((t, i)) = self.edit(id) else { return };
        let c = &self.tracks[t].clips[i];
        let (head, tail) = self.room(c);
        if head == FAR {
            return;
        }
        let (low, high) = if c.reverse { (tail, head) } else { (head, tail) };
        let d = self.fps.secs(frames.clamp(-low, high)) * c.speed;
        let c = &mut self.tracks[t].clips[i];
        c.src_in = (c.src_in + d).max(0.0);
    }

    /// move a clip between two neighbours that give and take the time
    pub fn slide(&mut self, id: Id, d: i64) {
        let Some((t, i)) = self.edit(id) else { return };
        let clips = &self.tracks[t].clips;
        if i == 0 || i + 1 >= clips.len() || clips[i - 1].end() != clips[i].start || clips[i].end() != clips[i + 1].start {
            return;
        }
        let (a, b) = (&clips[i - 1], &clips[i + 1]);
        let d = d.clamp((1 - a.len).max(-self.room(b).0), (b.len - 1).min(self.room(a).1));
        let fps = self.fps;
        let clips = &mut self.tracks[t].clips;
        let len = clips[i - 1].len + d;
        clips[i - 1].set_tail(len, fps);
        clips[i].start += d;
        clips[i + 1].shift_head(d, fps);
        clips[i + 1].start += d;
    }

    pub fn split(&mut self, id: Id, at: i64) -> Option<Id> {
        let (t, i) = self.edit(id)?;
        let c = &self.tracks[t].clips[i];
        if at <= c.start || at >= c.end() {
            return None;
        }
        let fps = self.fps;
        let new = self.id();
        let left = &mut self.tracks[t].clips[i];
        let mut right = left.clone();
        let d = at - left.start;
        right.id = new;
        right.shift_head(d, fps);
        right.start = at;
        right.trans = None;
        right.fade_in = 0;
        left.set_tail(d, fps);
        left.fade_out = 0;
        self.tracks[t].clips.insert(i + 1, right);
        Some(new)
    }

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
        let from: Vec<TrackKind> = moving.iter().map(|(t, _)| self.tracks[*t].kind).collect();
        for ((t, _), kind) in moving.iter_mut().zip(from) {
            let row = self.of_kind(kind).iter().position(|x| x == t).unwrap_or(0) as i32;
            let row = (row + dtrack).max(0) as usize;
            while self.of_kind(kind).len() <= row {
                self.add_track(kind);
            }
            let to = self.of_kind(kind)[row];
            if !self.tracks[to].lock {
                *t = to;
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
            self.split(self.tracks[t].clips[i].id, clip.start);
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
                self.split(self.tracks[t].clips[i].id, at);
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

    pub fn set_speed(&mut self, id: Id, speed: f64) {
        let Some((t, i)) = self.edit(id) else { return };
        let speed = speed.clamp(0.1, 100.0);
        let clips = &mut self.tracks[t].clips;
        let c = &mut clips[i];
        let r = c.speed / speed;
        c.speed = speed;
        c.len = ((c.len as f64 * r).round() as i64).max(1);
        for a in c.params.values_mut() {
            a.keys.iter_mut().for_each(|k| k.t = (k.t as f64 * r).round() as i64);
            a.keys.dedup_by_key(|k| k.t);
        }
        let end = c.end();
        let push = clips.get(i + 1).map_or(0, |n| (end - n.start).max(0));
        clips[i + 1..].iter_mut().for_each(|c| c.start += push);
    }

    pub fn detach_audio(&mut self, id: Id) {
        let Some((t, i)) = self.edit(id) else { return };
        if self.tracks[t].kind != TrackKind::Video || !self.media_of(&self.tracks[t].clips[i]).is_some_and(|m| m.audio) {
            return;
        }
        let (new, group) = (self.id(), self.id());
        let c = &mut self.tracks[t].clips[i];
        let group = *c.group.get_or_insert(group);
        let mut a = c.clone();
        c.muted = true;
        a.id = new;
        a.group = Some(group);
        a.muted = false;
        a.trans = None;
        a.params.retain(|p, _| Param::SOUND.contains(p));
        self.place(TrackKind::Audio, a);
    }

    /// hold one frame for `len` frames, pushing the rest of the track right
    pub fn freeze(&mut self, id: Id, at: i64, len: i64) -> Option<Id> {
        let (t, i) = self.edit(id)?;
        let mut c = self.tracks[t].clips[i].clone();
        if !(c.start..c.end()).contains(&at) || !matches!(c.kind, Kind::Media(_)) || c.freeze {
            return None;
        }
        let k = at - c.start;
        c.src_in += self.fps.secs(if c.reverse { c.len - 1 - k } else { k }) * c.speed;
        for p in c.params.values_mut() {
            *p = Anim { v: p.at(k as f64), keys: vec![] };
        }
        (c.freeze, c.start, c.len, c.trans, c.fade_in, c.fade_out) = (true, at, len, None, 0, 0);
        c.id = self.id();
        let id = c.id;
        self.insert(t, c);
        Some(id)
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
                for a in c.params.values_mut() {
                    a.keys.iter_mut().for_each(|k| k.t = f(k.t));
                    a.keys.dedup_by_key(|k| k.t);
                }
            }
        }
        self.markers.iter_mut().for_each(|m| m.t = f(m.t));
        self.range = self.range.map(|(a, b)| (f(a), f(b)));
        self.fps = fps;
    }

    /// closest snap target for any of `edges`: (how far to move, where the line goes)
    pub fn snap(&self, edges: &[i64], skip: &BTreeSet<Id>, playhead: Option<i64>, reach: i64) -> Option<(i64, i64)> {
        let clips = self.tracks.iter().flat_map(|t| &t.clips).filter(|c| !skip.contains(&c.id)).flat_map(|c| [c.start, c.end()]);
        let points = clips.chain(self.markers.iter().map(|m| m.t)).chain(playhead).chain([0]);
        points.flat_map(|p| edges.iter().map(move |e| (p - e, p))).filter(|(d, _)| d.abs() <= reach).min_by_key(|(d, _)| d.abs())
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("rustcut.tmp");
        let write = || -> std::io::Result<()> {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
            std::fs::rename(&tmp, path)
        };
        write().map_err(|e| format!("could not save {}: {e}", path.display()))
    }

    pub fn load(path: &Path) -> Result<Project, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("could not open {}: {e}", path.display()))?;
        let mut p: Project = serde_json::from_str(&text).map_err(|e| format!("{} is not a rustcut project: {e}", path.display()))?;
        if p.version > 1 {
            return Err("this project was made with a newer rustcut".into());
        }
        let ok = |x: f64, lo: f64, hi: f64| x.is_finite() && x >= lo && x <= hi;
        let mut bad = p.fps.den == 0 || !ok(p.fps.f64(), 1.0, 480.0) || !(16..=16384).contains(&p.w) || !(16..=16384).contains(&p.h);
        bad |= p.media.iter().any(|m| !ok(m.dur, 0.0, 1e7) || (m.video && (m.w == 0 || m.h == 0 || m.w > 32768 || m.h > 32768)));
        let ids: BTreeSet<Id> = p.media.iter().map(|m| m.id).collect();
        let mut top = ids.iter().max().copied().unwrap_or(0);
        for t in &mut p.tracks {
            t.sort();
            bad |= t.clips.windows(2).any(|w| w[0].end() > w[1].start);
            t.height = t.height.clamp(24.0, 400.0);
            for c in &mut t.clips {
                top = top.max(c.id).max(c.group.unwrap_or(0));
                bad |= !(0..FAR).contains(&c.start) || !(1..FAR).contains(&c.len) || !ok(c.src_in, 0.0, 1e7) || !ok(c.speed, 0.1, 100.0);
                bad |= matches!(c.kind, Kind::Media(m) if !ids.contains(&m));
                if let Kind::Text(s) = &mut c.kind {
                    s.size = s.size.clamp(4.0, 2000.0);
                    s.outline = s.outline.clamp(0.0, 40.0);
                    s.shadow = s.shadow.clamp(0.0, 100.0);
                }
                for a in c.params.values_mut() {
                    a.keys.sort_by_key(|k| k.t);
                    a.keys.dedup_by_key(|k| k.t);
                }
            }
        }
        if bad {
            return Err(format!("{} is damaged", path.display()));
        }
        p.next_id = p.next_id.max(top + 1);
        if let Some(dir) = path.parent() {
            p.relink(dir);
        }
        Ok(p)
    }

    /// point missing media at files with the same name in `dir`
    pub fn relink(&mut self, dir: &Path) -> usize {
        let mut found = 0;
        for m in self.media.iter_mut().filter(|m| !m.path.exists()) {
            // split by hand, a Windows path has to resolve on any system
            let full = m.path.to_string_lossy().into_owned();
            let near = dir.join(full.rsplit(['/', '\\']).next().unwrap_or(""));
            if near.is_file() {
                m.path = near;
                found += 1;
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Project, Vec<Id>) {
        let mut p = Project::default();
        p.media.push(Media { id: 100, dur: 10.0, video: true, audio: true, w: 1920, h: 1080, fps: 30.0, ..Default::default() });
        p.next_id = 101;
        let ids = (0..3)
            .map(|i| {
                let (_, mut c) = p.clip_from(100, i * 90).unwrap();
                (c.len, c.src_in) = (90, 2.0);
                let id = c.id;
                p.tracks[0].clips.push(c);
                id
            })
            .collect();
        (p, ids)
    }
    fn starts(p: &Project) -> Vec<(i64, i64)> {
        p.tracks[0].clips.iter().map(|c| (c.start, c.len)).collect()
    }
    fn set(ids: &[Id]) -> BTreeSet<Id> {
        ids.iter().copied().collect()
    }

    #[test]
    fn trims_and_cuts() {
        let (mut p, id) = setup();
        p.trim_start(id[1], 100, false);
        assert_eq!(starts(&p), [(0, 90), (100, 80), (180, 90)]);
        assert!((p.clip(id[1]).unwrap().src_in - (2.0 + 10.0 / 30.0)).abs() < 1e-9);
        p.trim_start(id[1], 0, false);
        assert_eq!(p.clip(id[1]).unwrap().start, 90);
        p.trim_end(id[1], 9999, false);
        assert_eq!(p.clip(id[1]).unwrap().end(), 180);
        p.trim_end(id[2], 9999, false);
        assert_eq!(p.clip(id[2]).unwrap().len, 240, "stops at the end of the source");
        p.trim_end(id[0], 60, true);
        assert_eq!(starts(&p), [(0, 60), (60, 90), (150, 240)]);
        p.roll(id[0], 70);
        assert_eq!(starts(&p), [(0, 70), (70, 80), (150, 240)]);
        p.slide(id[1], -20);
        assert_eq!(starts(&p), [(0, 50), (50, 80), (130, 260)]);
        p.slip(id[1], -9999);
        assert_eq!(p.clip(id[1]).unwrap().src_in, 0.0);
        p.delete(&set(&[id[1]]), true);
        assert_eq!(starts(&p), [(0, 50), (50, 260)]);
    }

    #[test]
    fn split_keeps_the_picture() {
        for reverse in [false, true] {
            let (mut p, id) = setup();
            let c = p.clip_mut(id[0]).unwrap();
            (c.reverse, c.speed) = (reverse, 1.5);
            c.anim(Param::X).keys = vec![Key { t: 0, v: 0.0, ease: Ease::Linear }, Key { t: 90, v: 9.0, ease: Ease::Linear }];
            let shot = |p: &Project, f: i64| {
                let c = &p.tracks[0].clips[p.tracks[0].at(f).unwrap()];
                let k = f - c.start;
                let k2 = if c.reverse { c.len - 1 - k } else { k };
                (c.src_in + p.fps.secs(k2) * c.speed, c.get(Param::X, k as f64))
            };
            let before: Vec<_> = (0..90).map(|f| shot(&p, f)).collect();
            assert!(p.split(id[0], 0).is_none());
            p.split(id[0], 31).unwrap();
            for f in 0..90 {
                let (a, b) = (before[f as usize], shot(&p, f));
                assert!((a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-4, "frame {f} reverse {reverse}: {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn moving() {
        let (mut p, id) = setup();
        p.move_clips(&set(&[id[0]]), 100, 0);
        assert_eq!(p.clip(id[0]).unwrap().start, 0, "no room nearby, goes back");
        p.move_clips(&set(&[id[0]]), 200, 0);
        assert_eq!(p.clip(id[0]).unwrap().start, 270);
        p.move_clips(&set(&[id[1]]), -500, 1);
        let v = p.of_kind(TrackKind::Video);
        assert_eq!((v.len(), p.find(id[1])), (2, Some((v[1], 0))));
        assert_eq!(p.clip(id[1]).unwrap().start, 0);

        let (mut p, id) = setup();
        p.magnetic = true;
        p.move_clips(&set(&[id[0]]), 140, 0);
        assert_eq!(p.tracks[0].clips.iter().map(|c| c.id).collect::<Vec<_>>(), [id[1], id[0], id[2]]);
        assert_eq!(starts(&p), [(0, 90), (90, 90), (180, 90)]);
        p.tracks[0].lock = true;
        let same = p.clone();
        p.delete(&set(&id), true);
        p.trim_end(id[0], 3, true);
        assert_eq!(p, same, "locked tracks do not change");
    }

    #[test]
    fn insert_overwrite_speed_fps() {
        let (mut p, id) = setup();
        let c = Clip::new(p.id(), Kind::Text(TextStyle::default()), 45, 30);
        p.insert(0, c.clone());
        assert_eq!(starts(&p), [(0, 45), (45, 30), (75, 45), (120, 90), (210, 90)]);
        let (mut p, _) = (setup().0, ());
        p.overwrite(0, Clip { start: 80, ..c });
        assert_eq!(starts(&p), [(0, 80), (80, 30), (110, 70), (180, 90)]);
        let (mut p, _) = setup();
        p.set_speed(id[0], 0.5);
        assert_eq!(starts(&p), [(0, 180), (180, 90), (270, 90)]);
        p.set_fps(Fps { num: 24000, den: 1001 });
        assert_eq!(starts(&p), [(0, 144), (144, 72), (216, 72)]);
        let f = p.fps;
        assert!((0..100_000).all(|i| f.frame_of_sample(f.sample(i)) == i));
    }

    #[test]
    fn files() {
        let dir = std::env::temp_dir().join(format!("rustcut-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("клип.mp4"), "x").unwrap();
        let (mut p, _) = setup();
        p.media[0].path = r"D:\gone\клип.mp4".into();
        let f = dir.join("a.rustcut");
        p.save(&f).unwrap();
        let q = Project::load(&f).unwrap();
        assert_eq!(q.media[0].path, dir.join("клип.mp4"));
        assert_eq!(q.tracks, p.tracks);
        p.tracks[0].clips[0].speed = 0.0;
        p.save(&f).unwrap();
        assert!(Project::load(&f).unwrap_err().contains("damaged"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
