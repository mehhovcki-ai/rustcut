//! Values of a strip that change over time, drawn as a line or recorded while playing.
use crate::model::*;
use serde::{Deserialize, Serialize};

/// Lines of a strip. While one has no keys the plain value next to it counts.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Auto {
    pub volume: Anim,
    pub pan: Anim,
    pub back: Anim,
}

/// one value of a strip that can have a line
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Lane {
    Volume,
    Pan,
    Back,
    /// to the bus with this number
    Send(Id),
    /// effect and its knob, by their places
    Fx(usize, u8),
}

static VOLUME: Value = Value::sound("volume", "Volume", 0.0, LOUDEST, 1.0, " dB", Scale::Fader);
static PAN: Value = Value::sound("pan", "Pan", -1.0, 1.0, 0.0, "%", Scale::Even);
static BACK: Value = Value::sound("back", "Front to back", 0.0, 1.0, 0.0, "%", Scale::Even);
static SEND: Value = Value::sound("send", "Send", 0.0, LOUDEST, 1.0, " dB", Scale::Fader);

/// where a level sits on faders and meters: much room around 0 dB, little for the quiet end
const SCALE: [(f32, f32); 8] =
    [(-72.0, 0.0), (-60.0, 0.05), (-40.0, 0.17), (-30.0, 0.29), (-20.0, 0.44), (-10.0, 0.62), (0.0, 0.82), (12.0, 1.0)];
/// dB below which a fader is closed
pub const FLOOR: f32 = SCALE[0].0;

fn between(x: f32, from: impl Fn((f32, f32)) -> (f32, f32)) -> f32 {
    let mut out = from(SCALE[0]).1;
    for w in SCALE.windows(2) {
        let ((a, u), (b, v)) = (from(w[0]), from(w[1]));
        out += (v - u) * ((x - a) / (b - a)).clamp(0.0, 1.0);
    }
    out
}
/// height on a fader for dB, and back
pub fn fader_place(db: f32) -> f32 {
    between(db, |s| s)
}
pub fn fader_level(place: f32) -> f32 {
    between(place, |(db, p)| (p, db))
}
/// the gain of a fader at so many dB
pub fn fader_gain(db: f32) -> f32 {
    if db <= FLOOR { 0.0 } else { from_db(db).min(LOUDEST) }
}

impl Value {
    /// where a number is on a slider or a line, 0 to 1
    pub fn height(&self, v: f32) -> f32 {
        match self.scale {
            Scale::Fader => fader_place(to_db(v)),
            Scale::Log => (v / self.min).max(1e-9).ln() / (self.max / self.min).ln(),
            Scale::Even => (v - self.min) / (self.max - self.min),
        }
    }
    pub fn from_height(&self, h: f32) -> f32 {
        let h = h.clamp(0.0, 1.0);
        match self.scale {
            Scale::Fader => fader_gain(fader_level(h)),
            Scale::Log => self.min * (self.max / self.min).powf(h),
            Scale::Even => self.min + (self.max - self.min) * h,
        }
    }
    pub fn text(&self, v: f32) -> String {
        let v = if self.scale == Scale::Fader { to_db(v) } else { v * self.show };
        match () {
            _ if self.scale == Scale::Fader && v <= FLOOR => t!("silent").into(),
            _ if (self.max - self.min) * self.show >= 100.0 && self.scale != Scale::Fader => format!("{v:.0}{}", t!(self.unit)),
            _ => tf!("{v:.1}{}", t!(self.unit)),
        }
    }
}

impl Track {
    pub fn lane(&self, l: Lane) -> Option<&Anim> {
        static NONE: Anim = Anim { v: 0.0, keys: vec![], after: After::Hold };
        match l {
            Lane::Volume => Some(&self.auto.volume),
            Lane::Pan => Some(&self.auto.pan),
            Lane::Back => Some(&self.auto.back),
            Lane::Send(to) => Some(&self.sends.iter().find(|s| s.to == to)?.level),
            Lane::Fx(i, k) => {
                let e = self.effects.get(i)?;
                Some(e.lines.get(e.fx.clone().knobs().get(k as usize)?.key).unwrap_or(&NONE))
            }
        }
    }
    pub fn lane_mut(&mut self, l: Lane) -> Option<&mut Anim> {
        self.lane(l)?;
        match l {
            Lane::Volume => Some(&mut self.auto.volume),
            Lane::Pan => Some(&mut self.auto.pan),
            Lane::Back => Some(&mut self.auto.back),
            Lane::Send(to) => Some(&mut self.sends.iter_mut().find(|s| s.to == to)?.level),
            Lane::Fx(i, k) => {
                let e = self.effects.get_mut(i)?;
                let key = e.fx.clone().knobs().get(k as usize)?.key;
                e.line(key)
            }
        }
    }
    /// the value next to the line, which counts while the line is empty
    pub fn plain(&self, l: Lane) -> f32 {
        match l {
            Lane::Volume => self.volume,
            Lane::Pan => self.pan,
            Lane::Back => self.place.back,
            Lane::Send(_) => self.lane(l).map_or(0.0, |a| a.v),
            Lane::Fx(i, k) => self.effects.get(i).and_then(|e| e.fx.clone().knobs().get(k as usize).map(|k| *k.v)).unwrap_or(0.0),
        }
    }
    /// a control that is being recorded: only its value of this moment counts, not the line
    pub fn hold(&mut self, l: Lane, v: f32) {
        if let Some(a) = self.lane_mut(l) {
            (a.v, a.keys) = (v, vec![]);
        }
        self.set_plain(l, v);
    }
    fn set_plain(&mut self, l: Lane, v: f32) {
        match l {
            Lane::Volume => self.volume = v,
            Lane::Pan => self.pan = v,
            Lane::Back => self.place.back = v,
            Lane::Send(_) => self.lane_mut(l).into_iter().for_each(|a| a.v = v),
            Lane::Fx(i, k) => {
                if let Some(e) = self.effects.get_mut(i) {
                    e.fx.knobs().into_iter().nth(k as usize).into_iter().for_each(|k| *k.v = v);
                }
            }
        }
    }
    pub fn value(&self, l: Lane, t: f64) -> f32 {
        let Some(a) = self.lane(l).filter(|a| !a.keys.is_empty()) else { return self.plain(l) };
        self.lane_value(l).map_or(0.0, |of| a.at(t).clamp(of.min, of.max))
    }
    /// change a value: the plain one, or the line at frame `t` when there is one
    pub fn set_value(&mut self, l: Lane, t: i64, v: f32) {
        match self.lane_mut(l).filter(|a| !a.keys.is_empty()) {
            Some(a) => a.key(t, v),
            None => self.set_plain(l, v),
        }
    }
    pub fn lanes(&self, p: &Project) -> Vec<Lane> {
        let mut all = vec![Lane::Volume, Lane::Pan];
        if p.speakers.wide() {
            all.push(Lane::Back);
        }
        all.extend(self.sends.iter().map(|s| Lane::Send(s.to)));
        for (i, e) in self.effects.iter().enumerate() {
            all.extend((0..e.fx.clone().knobs().len()).map(|k| Lane::Fx(i, k as u8)));
        }
        all
    }
    pub fn lane_value(&self, l: Lane) -> Option<&'static Value> {
        Some(match l {
            Lane::Volume => &VOLUME,
            Lane::Pan => &PAN,
            Lane::Back => &BACK,
            Lane::Send(_) => &SEND,
            Lane::Fx(i, k) => self.effects.get(i)?.fx.clone().knobs().get(k as usize)?.of,
        })
    }
    pub fn lane_name(&self, p: &Project, l: Lane) -> String {
        let name = self.lane_value(l).map_or("", |v| t!(v.name));
        match l {
            Lane::Send(to) => tf!("{name} to {}", p.bus(to).map_or("".into(), |b| crate::lang::given(&p.buses[b].name))),
            Lane::Fx(i, _) => format!("{}: {name}", self.effects.get(i).map_or("", |e| t!(e.fx.name()))),
            _ => name.into(),
        }
    }
    pub fn anims_mut(&mut self) -> impl Iterator<Item = &mut Anim> {
        let fx = self.effects.iter_mut().flat_map(|e| e.lines.values_mut());
        let a = &mut self.auto;
        [&mut a.volume, &mut a.pan, &mut a.back].into_iter().chain(self.sends.iter_mut().map(|s| &mut s.level)).chain(fx)
    }
}

/// How a strip treats moves of its controls while the video plays.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Record {
    /// play what is there
    #[default]
    Off,
    /// write while a control is held, then go back to the line
    Touch,
    /// write from the first touch until playing stops
    Latch,
    /// write from the start of playing on, touched or not
    Write,
}

impl Record {
    pub const ALL: [(Record, &'static str, &'static str); 4] = [
        (Record::Off, "Read", "Play the lines. A control that has one only follows it while playing"),
        (Record::Touch, "Touch", "Record while you hold a control, then go back to the line"),
        (Record::Latch, "Latch", "Record from the first touch until you stop"),
        (Record::Write, "Write", "Record everything from the start of playing until you stop, over what was there"),
    ];
}

/// Leave out points a straight line between others shows as well, none is off by more than `by` of the height.
pub fn thin(points: &[(i64, f32)], of: &Value, by: f32) -> Vec<Key> {
    let Some(end) = points.len().checked_sub(1) else { return vec![] };
    let mut keep = vec![false; points.len()];
    (keep[0], keep[end]) = (true, true);
    let mut parts = vec![(0, end)];
    while let Some((a, b)) = parts.pop() {
        let ((ta, va), (tb, vb)) = (points[a], points[b]);
        let off = |i: usize| {
            let line = va + (vb - va) * (points[i].0 - ta) as f32 / (tb - ta).max(1) as f32;
            (of.height(points[i].1) - of.height(line)).abs()
        };
        if let Some(far) = (a + 1..b).max_by(|x, y| off(*x).total_cmp(&off(*y))).filter(|i| off(*i) > by) {
            keep[far] = true;
            parts.extend([(a, far), (far, b)]);
        }
    }
    points.iter().zip(keep).filter(|(_, k)| *k).map(|(&(t, v), _)| Key { t, v, ease: Ease::Linear }).collect()
}

impl Track {
    /// Put a recorded move into a line. What was there before and after stays, `back`: return to the old line afterwards.
    pub fn record(&mut self, l: Lane, points: &[(i64, f32)], back: bool) {
        let (Some(first), Some(last)) = (points.first(), points.last()) else { return };
        let Some(of) = self.lane_value(l) else { return };
        let new = thin(points, of, 0.01);
        let old = |t: i64| self.value(l, t as f64);
        // a step within one frame on both ends
        let before = (first.0 > 0).then(|| Key { t: first.0 - 1, v: old(first.0 - 1), ease: Ease::Linear });
        let after = back.then(|| Key { t: last.0 + 3, v: old(last.0 + 3), ease: Ease::Linear });
        let Some(a) = self.lane_mut(l) else { return };
        let to = after.map_or(last.0, |k| k.t);
        a.keys.retain(|k| k.t < first.0 - 1 || k.t > to);
        a.keys.extend(before.into_iter().chain(new).chain(after));
        a.keys.sort_by_key(|k| k.t);
    }
}
