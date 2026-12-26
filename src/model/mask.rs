//! Masks: shapes that say which part of a picture, or of one of its effects, is seen. They lie on the whole picture of the
//! clip, also on what is cropped away, and go along with it wherever it goes.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::TAU;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Mask {
    /// different from the others in the same list
    pub id: Id,
    pub shape: Form,
    #[serde(default)]
    pub join: Join,
    #[serde(default)]
    pub invert: bool,
    #[serde(default)]
    pub off: bool,
    /// a path somebody is still drawing, it does nothing yet
    #[serde(default)]
    pub open: bool,
    /// a path with two ends, which only a shape can have
    #[serde(default, skip_serializing_if = "is_false")]
    pub line: bool,
    /// goes along with a thing in the picture of its clip
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stick: Option<Stick>,
    /// by `Value::key` like those of an effect
    #[serde(default)]
    pub values: BTreeMap<String, Vec<Anim>>,
    /// The points of a path: x and y in the box of the mask, which goes from -0.5 to 0.5, then how far away the ends of
    /// its two handles are, the one to the point before first. Every number has keyframes of its own, a person sees one line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<[Anim; 6]>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Form {
    /// everything on one side of a line
    Half,
    Rectangle,
    Ellipse,
    Heart,
    Star,
    Path,
    Polygon,
    /// a box with round corners that points at something
    Bubble,
}

fn is_false(b: &bool) -> bool {
    !b
}

/// what a mask does to those before it
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Join {
    #[default]
    Add,
    TakeAway,
    Overlap,
}

impl Join {
    pub const ALL: [(Join, &'static str, &'static str); 3] = [
        (Join::Add, "Add", "What is inside is seen too"),
        (Join::TakeAway, "Take away", "What is inside is not seen"),
        (Join::Overlap, "Overlap", "Only what is also inside this one is seen"),
    ];
}

/// What another track shows cuts this clip out. A track and not a clip, so cuts on either of them change nothing.
/// Where nothing is on it nothing is seen of this clip either.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Matte {
    /// `Track::id`. A track that is gone cuts nothing.
    pub track: Id,
    /// its brightness counts, not only its shape
    #[serde(default)]
    pub luma: bool,
    #[serde(default)]
    pub invert: bool,
}

impl Project {
    /// Does this clip cut another one, at any moment of its time? Then it is never shown itself: letters with a video in them must
    /// not flash up before and after that video. Other clips of its track are pictures like all others.
    /// Pieces of one that was split count together.
    pub fn cuts(&self, track: usize, i: usize) -> bool {
        if self.tracks.iter().flat_map(|t| &t.clips).all(|c| c.matte.is_none()) {
            return false;
        }
        let t = &self.tracks[track];
        let pieces = (0..t.clips.len()).filter(|k| t.clips[*k].family() == t.clips[i].family());
        pieces
            .map(|k| t.seen(k))
            .any(|time| (0..self.tracks.len()).any(|n| self.cut_by(n, time).any(|by| by == track) && !self.leads(track, n, time)))
    }
    /// the tracks that cut clips of track `n` seen in this time
    fn cut_by(&self, n: usize, (from, to): (i64, i64)) -> impl Iterator<Item = usize> {
        let t = &self.tracks[n];
        let clips = t.clips.iter().enumerate().filter(move |(k, c)| {
            let (a, b) = t.seen(*k);
            t.kind == TrackKind::Video && !c.off && a < to && from < b
        });
        let by = clips.filter_map(|(_, c)| c.matte).filter(|m| m.track != 0);
        by.filter_map(|m| self.tracks.iter().position(|t| t.id == m.track)).filter(move |by| *by != n)
    }
    /// Tracks can cut each other in a ring, then the last one of it, counted from below, is not cut: the renderer does the same.
    /// Does it go from `from` to `to` over tracks below `to`?
    fn leads(&self, from: usize, to: usize, time: (i64, i64)) -> bool {
        let (mut seen, mut todo) = (BTreeSet::new(), vec![from]);
        while let Some(t) = todo.pop() {
            if t == to {
                return true;
            }
            if t < to && seen.insert(t) {
                todo.extend(self.cut_by(t, time));
            }
        }
        false
    }
}

/// Where a mask is: the effect it belongs to, 0 for the clip itself, and its own id.
pub type MaskAt = (Id, Id);

/// Lengths are parts of the canvas height, like those of effects, so a circle stays round on any picture.
static VALUES: [Value; 11] = [
    Value::point("centre", "Position"),
    Value::length("width", "Width", 10.0, 0.5),
    Value::length("height", "Height", 10.0, 0.5),
    Value::angle("angle", "Turn", 0.0),
    Value::share("round", "Round corners", 0.0),
    Value::number("points", "Points", 3.0, 24.0, 5.0),
    Value::share("depth", "Inner size", 0.42),
    // in the box of the shape, its lower edge is at 50 %
    Value::point("tail", "Points at").at(-0.3, 0.85),
    Value::length("feather", "Feather", 1.0, 0.0),
    Value { min: -0.5, ..Value::length("expand", "Expand", 0.5, 0.0) },
    Value::share("opacity", "Opacity", 1.0),
];

/// what of a mask grows with its picture
pub(super) static LENGTHS: [&Value; 4] = [&VALUES[1], &VALUES[2], &VALUES[8], &VALUES[9]];

/// a point of an outline and the ends of its handles
pub type Node = [[f32; 2]; 3];

/// a circle out of four curves
const ROUND: f32 = 0.552_284_8;

impl Form {
    pub const ALL: [(Form, &'static str); 6] = [
        (Form::Half, "Half"),
        (Form::Rectangle, "Box"),
        (Form::Ellipse, "Circle"),
        (Form::Heart, "Heart"),
        (Form::Star, "Star"),
        (Form::Path, "Pen"),
    ];
    pub fn name(self) -> &'static str {
        match self {
            Form::Polygon => "Polygon",
            Form::Bubble => "Speech bubble",
            _ => Form::ALL.iter().find(|f| f.0 == self).map_or("", |f| f.1),
        }
    }
    /// width by height when nobody pulled it
    pub fn ratio(self) -> f32 {
        if self == Form::Star { 1.0515 } else { 1.0 }
    }
    /// The outline in a box of this size around 0. `get` knows the values that only some shapes have.
    fn nodes(self, w: f32, h: f32, get: &dyn Fn(&str, u8) -> f32) -> Vec<Node> {
        let round = get("round", 0);
        let sharp = |x: f32, y: f32| [[x * w, y * h]; 3];
        match self {
            // far enough to cover any picture
            Form::Half => [[-40.0, -40.0], [40.0, -40.0], [40.0, 0.0], [-40.0, 0.0]].map(|p| [p; 3]).into(),
            Form::Bubble => {
                // both ends of every corner, so a side begins at each second one
                let mut all = Form::Rectangle.nodes(w, h, &|_, _| round.max(0.01));
                let [x, y] = [0, 1].map(|i| get("tail", i));
                if x.abs().max(y.abs()) > 0.5 {
                    let flat = y.abs() >= x.abs();
                    let side = if flat {
                        if y < 0.0 { 0 } else { 2 }
                    } else if x > 0.0 {
                        1
                    } else {
                        3
                    };
                    let (a, b) = (all[side * 2][0], all[side * 2 + 1][0]);
                    let (tip, k) = ([x * w, y * h], !flat as usize);
                    // as wide as fits between the corners, close to what it points at
                    let room = (b[k] - a[k]).abs();
                    let half = (w.min(h) * 0.14).min(room / 2.0);
                    let low = a[k].min(b[k]) + half;
                    let mid = (tip[k] * 0.6).clamp(low, low + room - 2.0 * half);
                    let way = half * (b[k] - a[k]).signum();
                    let foot = |d: f32| if flat { [mid + d, a[1]] } else { [a[0], mid + d] };
                    all.splice(side * 2 + 1..side * 2 + 1, [foot(-way), tip, foot(way)].map(|p| [p; 3]));
                }
                all
            }
            Form::Rectangle if round > 0.0 => {
                let (x, y) = (w / 2.0, h / 2.0);
                let r = x.min(y) * round;
                let k = r * (1.0 - ROUND);
                // both ends of every corner, clockwise from the left end of the top edge
                vec![
                    [[r - x, -y], [k - x, -y], [r - x, -y]],
                    [[x - r, -y], [x - r, -y], [x - k, -y]],
                    [[x, r - y], [x, k - y], [x, r - y]],
                    [[x, y - r], [x, y - r], [x, y - k]],
                    [[x - r, y], [x - k, y], [x - r, y]],
                    [[r - x, y], [r - x, y], [k - x, y]],
                    [[-x, y - r], [-x, y - k], [-x, y - r]],
                    [[-x, r - y], [-x, r - y], [-x, k - y]],
                ]
            }
            Form::Rectangle => vec![sharp(-0.5, -0.5), sharp(0.5, -0.5), sharp(0.5, 0.5), sharp(-0.5, 0.5)],
            Form::Ellipse => {
                let (x, y) = (w / 2.0, h / 2.0);
                let (a, b) = (x * ROUND, y * ROUND);
                vec![
                    [[0.0, -y], [-a, -y], [a, -y]],
                    [[x, 0.0], [x, -b], [x, b]],
                    [[0.0, y], [a, y], [-a, y]],
                    [[-x, 0.0], [-x, b], [-x, -b]],
                ]
            }
            Form::Heart => [
                [[0.0, -0.27], [-0.05, -0.41], [0.05, -0.41]],
                [[0.265, -0.5], [0.13, -0.5], [0.405, -0.5]],
                [[0.5, -0.21], [0.5, -0.37], [0.5, 0.08]],
                [[0.0, 0.5], [0.17, 0.27], [-0.17, 0.27]],
                [[-0.5, -0.21], [-0.5, 0.08], [-0.5, -0.37]],
                [[-0.265, -0.5], [-0.405, -0.5], [-0.13, -0.5]],
            ]
            .map(|n| n.map(|[x, y]| [x * w, y * h]))
            .into(),
            Form::Star | Form::Polygon => {
                let n = get("points", 0).round().clamp(3.0, 24.0) as usize;
                let at = |r: f32, turn: f32| [r * (turn * TAU).sin(), -r * (turn * TAU).cos()];
                // a circle around the points is a little larger than what they reach
                let tips: Vec<_> = (0..n).map(|i| at(1.0, i as f32 / n as f32)).collect();
                let most = |f: fn([f32; 2]) -> f32| tips.iter().map(|p| f(*p)).fold(f32::MIN, f32::max);
                let (wide, low) = (most(|p| p[0]), most(|p| p[1]));
                let sharp = |[x, y]: [f32; 2]| sharp(x / (2.0 * wide), (y + 1.0) / (low + 1.0) - 0.5);
                let star = self == Form::Star;
                let depth = get("depth", 0);
                let inner = |i: usize| star.then(|| at(depth, (i as f32 + 0.5) / n as f32));
                (0..n).flat_map(|i| [Some(tips[i]), inner(i)]).flatten().map(sharp).collect()
            }
            Form::Path => vec![],
        }
    }
}

/// a mask at one moment, ready to be drawn
#[derive(Clone, PartialEq, Debug)]
pub struct MaskNow {
    /// closed unless it is a line, in canvas heights around `centre`
    pub nodes: Vec<Node>,
    pub line: bool,
    /// on the picture, 0 is its middle and 0.5 its edge
    pub centre: [f32; 2],
    pub join: Join,
    pub invert: bool,
    /// how wide the soft edge is, and how far the outline is moved, in canvas heights
    pub feather: f32,
    pub expand: f32,
    pub opacity: f32,
}

impl MaskNow {
    /// The outline as straight lines around the middle of the picture, in pixels when a canvas height has `unit` of them.
    /// `size` is that of the picture in canvas heights.
    pub fn outline(&self, size: [f32; 2], unit: f32) -> Vec<[f32; 2]> {
        let mut out = vec![];
        let at = |p: [f32; 2]| [0, 1].map(|i| (p[i] + self.centre[i] * size[i]) * unit);
        for (i, a) in self.nodes.iter().enumerate().take(self.nodes.len() - (self.line && !self.nodes.is_empty()) as usize) {
            let b = &self.nodes[(i + 1) % self.nodes.len()];
            curve([a[0], a[2], b[1], b[0]].map(at), &mut out);
        }
        out.extend(self.nodes.last().filter(|_| self.line).map(|n| at(n[0])));
        out
    }
}

/// Points along a curve, without its last one. No line is further than a fortieth of a pixel from it.
fn curve(p: [[f32; 2]; 4], out: &mut Vec<[f32; 2]>) {
    let bend = |i: usize| (p[i][0] - 2.0 * p[i + 1][0] + p[i + 2][0]).hypot(p[i][1] - 2.0 * p[i + 1][1] + p[i + 2][1]);
    let straight = p[0] == p[1] && p[2] == p[3];
    let n = if straight { 1 } else { ((0.75 * bend(0).max(bend(1)) / 0.025).sqrt().ceil() as usize).clamp(1, 400) };
    out.extend((0..n).map(|k| along(p, k as f32 / n as f32)));
}

pub fn along(p: [[f32; 2]; 4], t: f32) -> [f32; 2] {
    let s = 1.0 - t;
    let k = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
    [0, 1].map(|i| (0..4).map(|n| k[n] * p[n][i]).sum())
}

fn turned([x, y]: [f32; 2], angle: f32) -> [f32; 2] {
    let (sin, cos) = angle.to_radians().sin_cos();
    [x * cos - y * sin, x * sin + y * cos]
}

impl Mask {
    /// A new one in the middle of a picture whose size is `size`, in canvas heights.
    pub fn new(id: Id, shape: Form, size: [f32; 2]) -> Mask {
        let mut m = Mask {
            id,
            shape,
            join: Join::Add,
            invert: false,
            off: false,
            open: shape == Form::Path,
            line: false,
            stick: None,
            values: BTreeMap::new(),
            path: vec![],
        };
        // round on a usual picture. On a line of text or a panorama it is stretched, so there is as much to see of both sides
        let high = 0.6 * size[1].min(size[0] / shape.ratio());
        let (wide, high) = ((high * shape.ratio()).max(0.3375 * size[0]), high.max(0.3375 * size[1]));
        let first: &[(&str, f32)] = match shape {
            // the left half, that is what most people want to show next to something else
            Form::Half => &[("angle", -90.0)],
            // points are where the mouse was until the path is closed
            Form::Path => &[("width", 1.0), ("height", 1.0)],
            _ => &[("width", wide), ("height", high)],
        };
        first.iter().for_each(|(key, v)| m.set(key, 0, *v));
        m
    }
    /// change a value for good, keyframes or not
    pub(super) fn set(&mut self, key: &str, part: u8, v: f32) {
        if let Some(a) = self.value(key).and_then(|k| self.anim(k, part)) {
            *a = Anim { v, ..Default::default() };
        }
    }
    /// What can be set on this shape. The outline of a shape clip has no place of its own, its clip has one.
    fn known(&self, of: Id) -> impl Iterator<Item = &'static Value> + use<> {
        let (shape, clip) = (self.shape, of == SHAPE);
        VALUES.iter().filter(move |v| match v.key {
            "width" | "height" => shape != Form::Half,
            "round" => matches!(shape, Form::Rectangle | Form::Bubble),
            "points" => matches!(shape, Form::Star | Form::Polygon),
            "depth" => shape == Form::Star,
            "tail" => shape == Form::Bubble,
            _ => !clip,
        })
    }
    fn value(&self, key: &str) -> Option<&'static Value> {
        VALUES.iter().find(|v| v.key == key)
    }
    pub(super) fn anim(&mut self, v: &'static Value, part: u8) -> Option<&mut Anim> {
        own_anim(&mut self.values, v, part)
    }
    /// the address of a value, `of` is the effect the mask belongs to or 0
    pub fn slot(&self, of: Id, key: &str, part: u8) -> Option<Slot> {
        let v = self.known(of).find(|v| v.key == key)?;
        (part < v.parts()).then_some(Slot::Mask((of, self.id), v, part))
    }
    /// all the numbers of its path, which are one thing to a person
    pub fn shape_slot(&self, of: Id) -> Option<Slot> {
        (!self.path.is_empty()).then_some(Slot::Path((of, self.id), self.path.len() as u16, 0))
    }
    /// every value for a list
    pub fn slots(&self, of: Id) -> Vec<Slot> {
        let values = self.known(of).flat_map(|v| (0..v.parts()).map(move |i| (v, i)));
        self.shape_slot(of).into_iter().chain(values.map(|(v, i)| Slot::Mask((of, self.id), v, i))).collect()
    }
    pub fn anims(&self) -> impl Iterator<Item = &Anim> {
        self.values.values().flatten().chain(self.path.iter().flatten())
    }
    pub fn anims_mut(&mut self) -> impl Iterator<Item = &mut Anim> {
        self.values.values_mut().flatten().chain(self.path.iter_mut().flatten())
    }
    fn at(&self, key: &str, part: u8, t: f64) -> f32 {
        let v = self.value(key).expect("a value from the table");
        let now = self.values.get(key).and_then(|a| a.get(part as usize)).map_or(v.default[part as usize], |a| a.at(t));
        if v.kind == ValueKind::Angle { now } else { now.clamp(v.min, v.max) }
    }
    /// from the box of the mask to canvas heights around its centre
    fn placed(&self, p: [f32; 2], t: f64) -> [f32; 2] {
        turned([p[0] * self.at("width", 0, t), p[1] * self.at("height", 0, t)], self.at("angle", 0, t))
    }
    /// from the box of the mask to canvas heights around the middle of a picture of this size
    pub fn outside(&self, p: [f32; 2], size: [f32; 2], t: f64) -> [f32; 2] {
        let p = self.placed(p, t);
        [0, 1].map(|i| p[i] + self.at("centre", i as u8, t) * size[i])
    }
    /// the way back
    pub fn inside(&self, p: [f32; 2], size: [f32; 2], t: f64) -> [f32; 2] {
        let c = [0, 1].map(|i| p[i] - self.at("centre", i as u8, t) * size[i]);
        let [x, y] = turned(c, -self.at("angle", 0, t));
        [x / self.at("width", 0, t).max(1e-4), y / self.at("height", 0, t).max(1e-4)]
    }
    /// value `key` at frame `t`, for shapes that have it
    pub fn get(&self, key: &str, part: u8, t: f64) -> f32 {
        self.at(key, part, t)
    }
    /// Give a value something else at frame `t`, with a key when it has some.
    pub fn put(&mut self, key: &str, part: u8, t: i64, v: f32) {
        if let Some((k, a)) = self.value(key).and_then(|k| Some((k, self.anim(k, part)?))) {
            a.set(t, v.clamp(k.min, k.max));
        }
    }
    /// what the shape covers in its box, l t r b. A path can reach over it once its points were moved.
    pub fn bounds(&self, t: f64) -> [f32; 4] {
        if self.shape != Form::Path || self.path.is_empty() {
            return [-0.5, -0.5, 0.5, 0.5];
        }
        let points: Vec<[f32; 6]> = (0..self.path.len()).map(|i| self.point(i, t)).collect();
        let mut out = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for (i, a) in points.iter().enumerate().take(self.curves().max(1)) {
            let b = points[(i + 1) % points.len()];
            let c = [[a[0], a[1]], [a[0] + a[4], a[1] + a[5]], [b[0] + b[2], b[1] + b[3]], [b[0], b[1]]];
            for [x, y] in (0..16).map(|k| along(c, k as f32 / 16.0)) {
                out = [out[0].min(x), out[1].min(y), out[2].max(x), out[3].max(y)];
            }
        }
        out
    }
    /// A line that goes from one place to another, and does not come back to where it began like a circle drawn by hand.
    pub fn aims(&self, t: f64) -> bool {
        let (Some(last), true) = (self.path.len().checked_sub(1), self.line && !self.open) else { return false };
        let size = [self.at("width", 0, t), self.at("height", 0, t)];
        let (a, b) = (self.point(0, t), self.point(last, t));
        let way = [0, 1].map(|i| (b[i] - a[i]) * size[i]);
        way[0].hypot(way[1]) > 0.5 * size[0].max(size[1])
    }
    /// how many curves its path is made of
    pub fn curves(&self) -> usize {
        self.path.len().saturating_sub(self.line as usize)
    }
    pub fn point(&self, i: usize, t: f64) -> [f32; 6] {
        std::array::from_fn(|k| self.path[i][k].at(t))
    }
    /// how it is at frame `t`, also while it is switched off or still open
    pub fn now(&self, t: f64) -> MaskNow {
        let nodes = match self.shape {
            Form::Path => (0..self.path.len())
                .map(|i| {
                    let [x, y, a, b, c, d] = self.point(i, t);
                    [[x, y], [x + a, y + b], [x + c, y + d]].map(|p| self.placed(p, t))
                })
                .collect(),
            shape => {
                let mut all = shape.nodes(self.at("width", 0, t), self.at("height", 0, t), &|key, part| self.at(key, part, t));
                let angle = self.at("angle", 0, t);
                all.iter_mut().flatten().for_each(|p| *p = turned(*p, angle));
                all
            }
        };
        MaskNow {
            nodes,
            line: self.line,
            centre: [0, 1].map(|i| self.at("centre", i, t)),
            join: self.join,
            invert: self.invert,
            feather: self.at("feather", 0, t),
            expand: self.at("expand", 0, t),
            opacity: self.at("opacity", 0, t),
        }
    }
    /// does something to the picture
    fn works(&self) -> bool {
        !self.off && !self.open && (self.shape != Form::Path || self.path.len() > 2)
    }

    /// Mirrored together with its picture, or turned over.
    pub(super) fn flip(&mut self, over: bool) {
        self.stick.iter_mut().for_each(|s| s.flip(over));
        let turn = |a: &mut Anim, from: f32| {
            a.v = from - a.v;
            a.keys.iter_mut().for_each(|k| k.v = from - k.v);
        };
        // the shapes are the same on their left and right, so upside down is half way around
        let half = if over && self.shape != Form::Path { 180.0 } else { 0.0 };
        for (key, part, from) in [("centre", over as u8, 0.0), ("angle", 0, half)] {
            self.value(key).and_then(|v| self.anim(v, part)).into_iter().for_each(|a| turn(a, from));
        }
        self.path.iter_mut().flat_map(|p| p.iter_mut().skip(over as usize).step_by(2)).for_each(|a| turn(a, 0.0));
    }

    // the points of a path

    /// Change the points as they are at frame `t`. Once one of them has keys all of them get one here, so a shape is never
    /// half old and half new.
    pub fn reshape(&mut self, t: i64, change: impl FnOnce(&mut Vec<[f32; 6]>)) {
        let mut now: Vec<[f32; 6]> = (0..self.path.len()).map(|i| self.point(i, t as f64)).collect();
        change(&mut now);
        let moves = self.path.iter().flatten().any(|a| !a.keys.is_empty());
        self.path.resize_with(now.len(), Default::default);
        for (a, v) in self.path.iter_mut().flatten().zip(now.into_iter().flatten()) {
            if !moves {
                a.v = v;
                continue;
            }
            match a.keys.binary_search_by_key(&t, |k| k.t) {
                Ok(i) => a.keys[i].v = v,
                // an outline that follows something must not stop at every key
                Err(i) => a.keys.insert(i, Key { t, v, ease: i.checked_sub(1).map_or(Ease::Linear, |i| a.keys[i].ease) }),
            }
        }
    }

    /// the frames its shape has keys at, in order
    pub fn shape_keys(&self) -> Vec<i64> {
        let all: std::collections::BTreeSet<i64> = self.path.iter().flatten().flat_map(|a| &a.keys).map(|k| k.t).collect();
        all.into_iter().collect()
    }

    /// The shape at frame `t` is also the one at the next key, or at all of them that come later.
    pub fn carry_on(&mut self, t: i64, all: bool) {
        let now: Vec<[f32; 6]> = (0..self.path.len()).map(|i| self.point(i, t as f64)).collect();
        for later in self.shape_keys().into_iter().filter(|k| *k > t).take(if all { usize::MAX } else { 1 }) {
            self.reshape(later, |points| points.clone_from(&now));
        }
    }

    /// Change the points at frame `t`, and with `all` by as much at every other key too.
    pub fn reshape_keys(&mut self, t: i64, all: bool, change: impl Fn(&mut Vec<[f32; 6]>)) {
        let others = if all { self.shape_keys() } else { vec![] };
        // a frame between two keys needs none of its own when both of them change
        if !all || others.is_empty() {
            self.reshape(t, &change);
        }
        others.into_iter().for_each(|k| self.reshape(k, &change));
    }

    /// A corner becomes a curve and a curve a corner. `size` is that of the box of the mask, so curves come out even.
    /// A `line` has nothing before its first point and after its last.
    pub fn bend(points: &mut [[f32; 6]], i: usize, size: [f32; 2], line: bool) {
        let n = points.len();
        if points[i][2..].iter().any(|v| *v != 0.0) {
            points[i][2..].fill(0.0);
            return;
        }
        let at = |i: usize| [0, 1].map(|k| points[i % n][k] * size[k]);
        let me = at(i);
        let (before, next) = (if line && i == 0 { me } else { at(i + n - 1) }, if line && i == n - 1 { me } else { at(i + 1) });
        let far = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let way = far(before, next).max(1e-6);
        for k in 0..2 {
            // four points of a square become a circle
            let d = (next[k] - before[k]) / way * 0.39 / size[k].max(1e-6);
            (points[i][2 + k], points[i][4 + k]) = (-d * far(before, me), d * far(next, me));
        }
    }

    /// Put a new point behind point `i`, at `x` of the way to the next one, in every key. What is seen stays as it is.
    pub fn split_at(&mut self, i: usize, x: f32) {
        let next = (i + 1) % self.path.len();
        // every moment one of the two has a key at
        let times: std::collections::BTreeSet<i64> =
            [i, next].iter().flat_map(|p| &self.path[*p]).flat_map(|a| &a.keys).map(|k| k.t).collect();
        let ease = |t: i64| self.path[i].iter().flat_map(|a| &a.keys).find(|k| k.t == t).map_or(Ease::Linear, |k| k.ease);
        let cut = |t: f64| {
            let (a, b) = (self.point(i, t), self.point(next, t));
            let p = [[a[0], a[1]], [a[0] + a[4], a[1] + a[5]], [b[0] + b[2], b[1] + b[3]], [b[0], b[1]]];
            let mid = |a: [f32; 2], b: [f32; 2]| [0, 1].map(|i| a[i] + (b[i] - a[i]) * x);
            let (l, m, r) = (mid(p[0], p[1]), mid(p[1], p[2]), mid(p[2], p[3]));
            let (n, o) = (mid(l, m), mid(m, r));
            let new = mid(n, o);
            let by = |a: [f32; 2], b: [f32; 2]| [a[0] - b[0], a[1] - b[1]];
            // the handle out of the first, the new point with its own two, the handle into the next
            (by(l, p[0]), [new, by(n, new), by(o, new)], by(r, p[3]))
        };
        let still = cut(times.first().map_or(0.0, |t| *t as f64));
        let keys: Vec<_> = times.iter().map(|t| (*t, ease(*t), cut(*t as f64))).collect();
        let anim = |get: &dyn Fn(&([f32; 2], [[f32; 2]; 3], [f32; 2])) -> f32| {
            let keys = keys.iter().map(|(t, ease, c)| Key { t: *t, v: get(c), ease: *ease }).collect();
            Anim { v: get(&still), keys, after: self.path[i][0].after }
        };
        let new = std::array::from_fn(|k| anim(&|c| c.1[k / 2][k % 2]));
        let (out, back) = ([0, 1].map(|k| anim(&|c| c.0[k])), [0, 1].map(|k| anim(&|c| c.2[k])));
        let [x, y] = out;
        (self.path[i][4], self.path[i][5]) = (x, y);
        let [x, y] = back;
        (self.path[next][2], self.path[next][3]) = (x, y);
        self.path.insert(i + 1, new);
    }

    /// The path is finished: its box gets as large as it is, so it turns and grows around its own middle.
    /// `size` is that of the picture in canvas heights.
    pub fn close(&mut self, size: [f32; 2]) {
        self.open = false;
        let mut now = self.now(0.0);
        now.centre = [0.0; 2];
        let all = now.outline(size, 1000.0);
        let ends = |i: usize| {
            let of = all.iter().map(|p| p[i] / 1000.0);
            (of.clone().fold(f32::MAX, f32::min), of.fold(f32::MIN, f32::max))
        };
        if all.is_empty() {
            return;
        }
        let (x, y) = (ends(0), ends(1));
        let was = [self.at("width", 0, 0.0), self.at("height", 0, 0.0)];
        let (mid, box_) = ([(x.0 + x.1) / 2.0, (y.0 + y.1) / 2.0], [(x.1 - x.0).max(0.01), (y.1 - y.0).max(0.01)]);
        for p in &mut self.path {
            for (k, a) in p.iter_mut().enumerate() {
                let to = |v: f32| (v * was[k % 2] - if k < 2 { mid[k] } else { 0.0 }) / box_[k % 2];
                a.v = to(a.v);
                a.keys.iter_mut().for_each(|k| k.v = to(k.v));
            }
        }
        for i in 0..2 {
            self.set("centre", i, self.at("centre", i, 0.0) + mid[i as usize] / size[i as usize]);
            self.set(["width", "height"][i as usize], 0, box_[i as usize]);
        }
    }
}

/// Masks come from strangers too.
pub(super) fn tidy_masks(all: &mut Vec<Mask>) {
    all.truncate(MASKS_MOST.most);
    let mut seen = std::collections::BTreeSet::new();
    for m in all.iter_mut() {
        m.path.truncate(CORNERS_MOST.most);
        m.stick = m.stick.filter(|s| s.sane());
        m.values.values_mut().for_each(|v| v.truncate(4));
        while m.id == 0 || !seen.insert(m.id) {
            m.id = seen.last().map_or(1, |id| id.checked_add(1).unwrap_or(1));
        }
    }
}

impl Clip {
    /// the masks of an effect, or of the clip itself with 0
    pub fn masks_of(&self, effect: Id) -> &[Mask] {
        if effect == 0 { &self.masks } else { self.effect(effect).map_or(&[], |e| &e.masks) }
    }
    pub fn masks_mut(&mut self, effect: Id) -> Option<&mut Vec<Mask>> {
        if effect == 0 {
            return Some(&mut self.masks);
        }
        if effect == SHAPE {
            return self.shape_mut().map(|s| &mut s.look.masks);
        }
        self.effects.iter_mut().find(|e| e.id == effect).map(|e| &mut e.masks)
    }
    pub fn mask(&self, at: MaskAt) -> Option<&Mask> {
        self.masks_of(at.0).iter().find(|m| m.id == at.1)
    }
    pub fn mask_mut(&mut self, at: MaskAt) -> Option<&mut Mask> {
        self.masks_mut(at.0)?.iter_mut().find(|m| m.id == at.1)
    }
    pub fn add_mask(&mut self, effect: Id, shape: Form, size: [f32; 2]) -> Option<MaskAt> {
        let all = self.masks_mut(effect)?;
        let id = all.iter().map(|m| m.id).max().unwrap_or(0) + 1;
        all.push(Mask::new(id, shape, size));
        Some((effect, id))
    }
    /// what cuts the picture at frame `t`, empty for nothing
    pub fn masks_at(&self, t: f64) -> Vec<MaskNow> {
        masks_now(&self.masks, t)
    }
}

pub(super) fn masks_now(all: &[Mask], t: f64) -> Vec<MaskNow> {
    all.iter().filter(|m| m.works()).map(|m| m.now(t)).collect()
}
