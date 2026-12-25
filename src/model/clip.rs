use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Media(Id),
    Text(TextStyle),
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
    #[serde(default)]
    pub anim_in: Option<Motion>,
    #[serde(default)]
    pub anim_out: Option<Motion>,
    #[serde(default)]
    pub anim_loop: Option<Motion>,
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
            tape: false,
            ramp: None,
            between: Between::Repeat,
            shutter: None,
            sound: 0,
            side: Channel::Both,
            anim_in: None,
            anim_out: None,
            anim_loop: None,
        }
    }
    pub fn end(&self) -> i64 {
        self.start + self.len
    }
    pub fn get(&self, p: Param, t: f64) -> f32 {
        let i = p.info();
        let v = self.params.get(&p).map_or(i.default, |a| a.at(t));
        match p {
            Param::X | Param::Y | Param::Time | Param::Scale | Param::Rotation => v,
            // curves that overshoot must not turn a sound around or crop less than nothing
            _ => v.clamp(i.min, i.max),
        }
    }
    pub fn anim(&mut self, p: Param) -> &mut Anim {
        self.params.entry(p).or_insert_with(|| Anim { v: p.info().default, ..Default::default() })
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
        if self.len == was.len || self.reverse || self.freeze || self.speed != was.speed || self.ramp != was.ramp {
            return 0;
        }
        (was.run_to(self.src_in) * fps.f64()).round() as i64
    }
    /// cut `d` frames off the front, or add them when negative
    pub(super) fn shift_head(&mut self, d: i64, fps: Fps) {
        self.len -= d;
        if !self.reverse && !self.freeze && !self.remapped() {
            self.src_in = self.run(fps.secs(d)).max(0.0);
        }
        for a in self.params.values_mut() {
            for k in &mut a.keys {
                k.t -= d;
            }
        }
        if let Some(m) = &mut self.anim_loop {
            m.done += d;
        }
    }
    /// new length with all keyframes at the same place in the picture
    pub(super) fn stretch(&mut self, len: i64) {
        let r = len.max(1) as f64 / self.len as f64;
        self.len = len.max(1);
        for a in self.params.values_mut() {
            a.keys.iter_mut().for_each(|k| k.t = (k.t as f64 * r).round() as i64);
            a.keys.dedup_by_key(|k| k.t);
        }
    }
    pub(super) fn set_tail(&mut self, len: i64, fps: Fps) {
        if self.reverse && !self.freeze && !self.remapped() {
            self.src_in = self.run(fps.secs(self.len - len)).max(0.0);
        }
        self.len = len;
    }
}
