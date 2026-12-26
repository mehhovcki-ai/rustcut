use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Media(Id),
    Text(TextStyle),
    /// moves with a sound
    Visual(Visual),
    /// never seen, it is there for others to follow
    Controller,
    /// films the layers that stand in space, see space.rs
    Camera(VisualEffect),
    /// lights them
    Light(VisualEffect),
    /// a picture without a file: a colour, a pattern, a clock
    Material(VisualEffect),
    /// lines and surfaces: an arrow, a box, a drawing
    Shape(Figure),
    /// An adjustment layer: shows nothing itself, its effects work on everything below it.
    Adjust,
}

impl Kind {
    /// made by rustcut and not from a file: always there and without sound
    pub fn drawn(&self) -> bool {
        !matches!(self, Kind::Media(_))
    }
}

/// which channel of the sound is heard, a single one comes out of both speakers
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Channel {
    #[default]
    Both,
    Left,
    Right,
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
    /// what keys do when the clip gets longer or shorter
    #[serde(default)]
    pub timing: Timing,
    /// what moves its values besides their keys, one for a value at most
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drives: Vec<Drive>,
    /// goes where another clip goes
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow: Option<Follow>,
    /// keeps a thing of its picture in the middle of the canvas, see trace.rs
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aim: Option<Aim>,
    /// the clip it was cut from, see `family`
    #[serde(default)]
    pub kin: Id,
    /// stands in space and not flat on the canvas
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<Standing>,
    /// how thick it is there and what it is made of, None for a sheet. See solid.rs
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<VisualEffect>,
    /// what is seen of a 360° picture, None for an ordinary one. See globe.rs
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub globe: Option<VisualEffect>,
    /// turns to where it is going, its rotation counts on top
    #[serde(default)]
    pub orient: bool,
    /// at another speed the pitch goes along, like on a tape, instead of staying
    #[serde(default)]
    pub tape: bool,
    /// a speed that changes on the way, `speed` counts on top of it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ramp: Option<Ramp>,
    #[serde(default)]
    pub between: Between,
    /// motion blur in degrees of a shutter, 0 for none. None: as the project says
    #[serde(default)]
    pub shutter: Option<f32>,
    /// which sound track of the file is heard, counted from 0
    #[serde(default)]
    pub sound: u8,
    #[serde(default)]
    pub side: Channel,
    /// dB before everything else, to make recordings equally loud
    #[serde(default)]
    pub gain: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sound_effects: Vec<Effect>,
    /// for every speaker the channel of the file it plays, counted from 1, 0 for none. Empty: as the file says.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub route: Vec<u8>,
    /// ready-made animations, all of a list play at once
    #[serde(default, with = "one_or_many")]
    pub anim_in: Vec<Motion>,
    #[serde(default, with = "one_or_many")]
    pub anim_out: Vec<Motion>,
    #[serde(default, with = "one_or_many")]
    pub anim_loop: Vec<Motion>,
    /// what was painted on the spectrogram
    #[serde(default)]
    pub repairs: Vec<Repair>,
    /// everything that was recorded for this moment, empty for other clips
    #[serde(default)]
    pub takes: Vec<Recorded>,
    /// what happens to the picture before it is placed, in this order
    #[serde(default)]
    pub effects: Vec<VisualEffect>,
    /// which part of the picture is seen, before any effect
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<Mask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matte: Option<Matte>,
    #[serde(default)]
    pub blend: Blend,
    /// Frames cut off the front so far and what random things come from, 0 takes the id of the clip.
    /// Effects that move on their own go on over a cut with these two.
    #[serde(default)]
    pub done: i64,
    #[serde(default)]
    pub seed: Id,
    #[serde(default)]
    pub marks: Vec<Marker>,
    /// The words that were heard in it and when, in its frames like the markers. See spoken.rs
    #[serde(default, skip_serializing_if = "<[Word]>::is_empty")]
    pub said: Arc<[Word]>,
    /// what the user calls it, empty: as its file
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    /// switched off: it keeps its place, and nobody sees or hears it
    #[serde(default)]
    pub off: bool,
    /// a place in a template, others put their own there. See template.rs
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening: Option<Opening>,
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
            timing: Timing::Picture,
            drives: vec![],
            follow: None,
            aim: None,
            kin: 0,
            space: None,
            body: None,
            globe: None,
            orient: false,
            tape: false,
            ramp: None,
            between: Between::Repeat,
            shutter: None,
            sound: 0,
            side: Channel::Both,
            gain: 0.0,
            sound_effects: vec![],
            route: vec![],
            anim_in: vec![],
            anim_out: vec![],
            anim_loop: vec![],
            repairs: vec![],
            takes: vec![],
            effects: vec![],
            masks: vec![],
            matte: None,
            blend: Blend::Normal,
            done: 0,
            seed: 0,
            marks: vec![],
            said: Arc::default(),
            name: String::new(),
            color: None,
            off: false,
            opening: None,
        }
    }
    pub fn end(&self) -> i64 {
        self.start + self.len
    }
    /// the file or timeline it shows
    pub fn media(&self) -> Option<Id> {
        if let Kind::Media(m) = self.kind { Some(m) } else { None }
    }
    /// Mirror what is seen, or turn it over. What was cropped away stays away, so the crop changes sides too
    /// and the masks go along.
    pub fn flip(&mut self, over: bool) {
        let (flag, a, b) =
            if over { (&mut self.flip_v, Param::CropT, Param::CropB) } else { (&mut self.flip_h, Param::CropL, Param::CropR) };
        *flag = !*flag;
        let (was_a, was_b) = (self.params.remove(&a), self.params.remove(&b));
        self.params.extend(was_a.map(|v| (b, v)));
        self.params.extend(was_b.map(|v| (a, v)));
        self.masks.iter_mut().chain(self.effects.iter_mut().flat_map(|e| &mut e.masks)).for_each(|m| m.flip(over));
        self.effects.iter_mut().filter_map(|e| e.stick.as_mut()).for_each(|s| s.flip(over));
    }
    /// which sample of its file is heard `t` frames after its start
    pub fn sample_at(&self, t: f64, fps: Fps) -> i64 {
        (self.moment(t, fps) * SR as f64).round() as i64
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
    /// frames taken off the front compared to `was`, 0 for a slip or when the source can not tell
    pub(super) fn cut_since(&self, was: &Clip, fps: Fps) -> i64 {
        if let (Some(a), Some(b)) = (self.params.get(&Param::Time), was.params.get(&Param::Time)) {
            // the keys stay on their pictures
            return a.keys.first().zip(b.keys.first()).map_or(0, |(a, b)| b.t - a.t);
        }
        if self.len == was.len || self.done == was.done || self.reverse || self.freeze || self.speed != was.speed || self.ramp != was.ramp {
            return 0;
        }
        (was.run_to(self.src_in) * fps.f64()).round() as i64
    }
    /// cut `d` frames off the front, or add them when negative
    pub(super) fn shift_head(&mut self, d: i64, fps: Fps) {
        let old = self.len;
        self.len -= d;
        if !self.reverse && !self.freeze && !self.remapped() {
            self.src_in = self.run(fps.secs(d)).max(0.0);
        }
        if self.timing == Timing::Picture {
            self.anims_mut().flat_map(|a| &mut a.keys).for_each(|k| k.t -= d);
        } else {
            self.params.get_mut(&Param::Time).into_iter().flat_map(|a| &mut a.keys).for_each(|k| k.t -= d);
            self.fit_keys(old);
        }
        self.marks.iter_mut().for_each(|m| m.t -= d);
        self.retime(|w| w.t -= d);
        self.done += d;
        self.anim_loop.iter_mut().filter(|m| !m.kind.whole()).for_each(|m| m.done += d);
        self.whole_motions().for_each(|m| m.len = (m.len - d).max(1));
    }
    /// another speed: new length with all keyframes at the same place in the picture, unless `timing` says otherwise
    pub(super) fn stretch(&mut self, len: i64) {
        let r = len.max(1) as f64 / self.len as f64;
        let old = std::mem::replace(&mut self.len, len.max(1));
        let scaled = |a: &mut Anim| {
            a.keys.iter_mut().for_each(|k| k.t = (k.t as f64 * r).round() as i64);
            a.keys.dedup_by_key(|k| k.t);
        };
        if let Timing::Ends { .. } = self.timing {
            self.params.get_mut(&Param::Time).into_iter().for_each(scaled);
            self.fit_keys(old);
        } else {
            self.anims_mut().for_each(scaled);
        }
        self.whole_motions()
            .for_each(|m| (m.len, m.done) = (((m.len as f64 * r).round() as i64).max(1), (m.done as f64 * r).round() as i64));
        for m in &mut self.marks {
            (m.t, m.len) = ((m.t as f64 * r).round() as i64, (m.len as f64 * r).round() as i64);
        }
        self.retime(|w| (w.t, w.len) = ((w.t as f64 * r).round() as i64, (w.len as f64 * r).round() as i64));
    }
    pub(super) fn set_tail(&mut self, len: i64, fps: Fps) {
        if self.reverse && !self.freeze && !self.remapped() {
            self.src_in = self.run(fps.secs(self.len - len)).max(0.0);
        }
        let old = std::mem::replace(&mut self.len, len);
        self.whole_motions().for_each(|m| m.len = (m.len + len - old).max(1));
        if self.timing != Timing::Picture {
            self.fit_keys(old);
        }
    }
}
