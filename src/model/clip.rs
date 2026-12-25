use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Media(Id),
    Text(TextStyle),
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
    pub(super) fn shift_head(&mut self, d: i64, fps: Fps) {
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
        if self.reverse && !self.freeze {
            self.src_in = (self.src_in + fps.secs(self.len - len) * self.speed).max(0.0);
        }
        self.len = len;
    }
}
