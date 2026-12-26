//! Shapes and drawings: pictures made of lines. What can be set on one is an entry of the tables that describe effects, and
//! the outline of a shape is that of a mask, so points, keys and handles are the same code for both. Lengths are parts of the
//! canvas height.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// the number of the look of a shape, where its effects count from 1. Its outline is the first mask of it.
pub const SHAPE: Id = 1 << 42;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Figure {
    pub look: VisualEffect,
    /// what was drawn by hand, the last one on top
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strokes: Vec<Arc<Ink>>,
}

/// one line drawn by hand
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Ink {
    pub colour: [u8; 4],
    pub width: f32,
    /// it takes away what was drawn before it
    #[serde(default)]
    pub erase: bool,
    /// flat ends, like a highlighter
    #[serde(default)]
    pub flat: bool,
    /// x and y, and how much of the width is there, for pens that feel how hard they are pressed
    pub points: Vec<[f32; 3]>,
}

const fn hex(c: u32) -> [f32; 4] {
    [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, 1.0]
}
const RED: [f32; 4] = hex(0xff3b30);
const YELLOW: [f32; 4] = hex(0xffd60a);
const WHITE: [f32; 4] = hex(0xffffff);
const DARK: [f32; 4] = hex(0x1c1c1e);

const FROM: Value = Value::share("start", "Drawn from", 0.0);
const TO: Value = Value::share("end", "Drawn to", 1.0);

const fn kind(key: &'static str, name: &'static str, values: &'static [Value]) -> EffectKind {
    EffectKind { key, name, group: "Shape", search: "", values, passes: &[], room: Room::No, shader: "" }
}

/// Keys start with "shape_", they share their names with those of effects.
pub static SHAPES: [EffectKind; 2] = [
    kind(
        "shape_form",
        "Shape",
        &[
            Value::choice("fill", "Fill", &["None", "Colour", "Gradient", "Round gradient"]),
            Value::colour("colour", "Fill colour", WHITE),
            Value::colour("second", "Second colour", RED),
            Value::angle("angle", "Direction", 90.0),
            Value::colour("ink", "Line colour", RED),
            Value::length("thick", "Line width", 0.5, 0.012),
            Value::length("dash", "Dashes", 1.0, 0.0),
            Value::length("gap", "Gaps", 1.0, 0.02),
            Value::switch("ends", "Round ends", true),
            Value::choice("head", "Arrow", &["None", "End", "Start", "Both"]),
            Value::choice("tip", "Arrowhead", &["Filled", "Open"]),
            Value::share("size", "Head size", 1.0).upto(5.0),
            FROM,
            TO,
            Value { min: -10.0, ..Value::share("shift", "Begins at", 0.0).upto(10.0) }.more(),
        ],
    ),
    kind("shape_drawing", "Drawing", &[FROM, TO]),
];

/// an arrowhead is this many times as long as its line is wide
const HEAD: f32 = 4.0;
/// a corner sharper than this is cut off, in half widths
const MITER: f32 = 6.0;

/// a shape at one moment, ready to be drawn
#[derive(Clone, PartialEq, Debug)]
pub struct ShapeNow {
    pub what: Lines,
    pub from: f32,
    pub to: f32,
    /// half of the size of the picture, its middle is where the clip is
    pub half: [f32; 2],
}

#[derive(Clone, PartialEq, Debug)]
pub enum Lines {
    Form(Box<FormNow>),
    /// the strokes, and the place among them that is the middle of the picture
    Ink(Vec<Arc<Ink>>, [f32; 2]),
}

#[derive(Clone, PartialEq, Debug)]
pub struct FormNow {
    pub outline: MaskNow,
    /// size of the outline without its line
    pub size: [f32; 2],
    /// 0 none, 1 a colour, 2 a gradient, 3 a round one
    pub fill: u8,
    pub colours: [[f32; 4]; 2],
    pub angle: f32,
    pub ink: [f32; 4],
    pub width: f32,
    pub dash: [f32; 2],
    pub round: bool,
    /// at the start and at the end
    heads: [bool; 2],
    pub filled: bool,
    head: f32,
    shift: f32,
}

/// a line of points that is seen
#[derive(Clone, PartialEq, Debug)]
pub struct Run {
    pub points: Vec<[f32; 2]>,
    pub closed: bool,
    /// how much of the outline is drawn before it, so dashes stay where they are while it is drawn
    pub at: f32,
}

// points are x and y, and more where a line has it
fn far<const N: usize>(a: [f32; N], b: [f32; N]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn toward<const N: usize>(a: [f32; N], b: [f32; N], x: f32) -> [f32; N] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * x)
}
/// how long a line of points is
pub fn length<const N: usize>(line: &[[f32; N]]) -> f32 {
    line.windows(2).map(|w| far(w[0], w[1])).sum()
}

/// the part of a line between two distances from its start
fn part<const N: usize>(line: &[[f32; N]], from: f32, to: f32) -> Vec<[f32; N]> {
    let (mut out, mut at) = (vec![], 0.0);
    for w in line.windows(2) {
        let len = far(w[0], w[1]);
        if len > 0.0 && at + len >= from && at <= to {
            if out.is_empty() {
                out.push(toward(w[0], w[1], ((from - at) / len).max(0.0)));
            }
            out.push(toward(w[0], w[1], ((to - at) / len).min(1.0)));
        }
        at += len;
    }
    out.dedup();
    out
}

impl FormNow {
    /// The outline in pixels around the middle when a canvas height has `unit` of them. A closed one ends where it began.
    pub fn line(&self, unit: f32) -> Vec<[f32; 2]> {
        let mut line = self.outline.outline([0.0; 2], unit);
        if !self.outline.line {
            line.extend(line.first().copied());
        }
        line.dedup();
        line
    }
    /// what is seen of the outline, and its arrowheads as tip in the middle and both corners behind it
    pub fn seen(&self, unit: f32, from: f32, to: f32) -> (Vec<Run>, Vec<[[f32; 2]; 3]>) {
        let line = self.line(unit);
        let (all, amount) = (length(&line), to - from);
        if amount <= 0.0 || all <= 0.0 || self.width <= 0.0 {
            return (vec![], vec![]);
        }
        let closed = !self.outline.line;
        // where a closed line without gaps begins nobody can see
        let mut runs = if amount >= 1.0 && (closed && self.dash[0] <= 0.0 || self.shift.rem_euclid(1.0) == 0.0) {
            vec![Run { points: line, closed, at: 0.0 }]
        } else {
            let a = (from + self.shift).rem_euclid(1.0);
            let b = a + amount;
            let first = Run { points: part(&line, a * all, b.min(1.0) * all), closed: false, at: from * all };
            // over the end of the line and on from its start
            let rest = if b > 1.0 { part(&line, 0.0, (b - 1.0) * all) } else { vec![] };
            match closed {
                true => vec![Run { points: first.points.into_iter().chain(rest.into_iter().skip(1)).collect(), ..first }],
                false => vec![Run { at: (from + 1.0 - a) * all, points: rest, closed: false }, first].into_iter().rev().collect(),
            }
        };
        runs.retain(|r| r.points.len() > 1);
        let mut tips = vec![];
        if runs.first().is_some_and(|r| !r.closed) {
            let both = (self.heads[0] && self.heads[1]) as u8 as f32;
            for start in [true, false].into_iter().filter(|s| self.heads[!*s as usize]) {
                let run = if start { runs.first_mut() } else { runs.last_mut() }.expect("one is left");
                let long = length(&run.points);
                // it grows out of the start of a line that is being drawn
                let head = (self.head * unit).min(long / (1.0 + both));
                let at = |x: f32| if start { x } else { long - x };
                let back = *part(&run.points, at(head).min(long * 0.999), long).first().unwrap_or(&run.points[0]);
                let tip = if start { run.points[0] } else { run.points[run.points.len() - 1] };
                let way = [tip[0] - back[0], tip[1] - back[1]];
                let k = head / far(tip, back).max(1e-6);
                let (x, y) = (way[0] * k, way[1] * k);
                let base = [tip[0] - x, tip[1] - y];
                tips.push([[base[0] - y * 0.5, base[1] + x * 0.5], tip, [base[0] + y * 0.5, base[1] - x * 0.5]]);
                if self.filled {
                    let cut = head * 0.6;
                    run.points = if start { part(&run.points, cut, long) } else { part(&run.points, 0.0, long - cut) };
                    run.at += if start { cut } else { 0.0 };
                }
            }
        }
        runs.retain(|r| r.points.len() > 1);
        (runs, tips)
    }
    /// The points of sharp corners, each a surface that lies on the line around it: beside the line, the tip, beside it again,
    /// and the corner itself. `line` has `unit` pixels in a canvas height, a closed one ends where it began.
    pub fn corners(&self, line: &[[f32; 2]], closed: bool, unit: f32) -> Vec<[[f32; 2]; 4]> {
        let mut out = vec![];
        if self.round || self.width <= 0.0 || line.len() < 3 {
            return out;
        }
        let (n, thick) = (line.len() - 1, self.width / 2.0 * unit);
        for i in !closed as usize..n {
            let (a, p, b) = (line[(i + n - 1) % n], line[i], line[i + 1]);
            let way = |a: [f32; 2], b: [f32; 2]| [0, 1].map(|k| (b[k] - a[k]) / far(a, b).max(1e-9));
            let (u, v) = (way(a, p), way(p, b));
            let out_way = [u[0] - v[0], u[1] - v[1]];
            // sine and cosine of half of what the line turns by
            let sin = (out_way[0].hypot(out_way[1]) / 2.0).clamp(0.0, 1.0);
            let cos = (1.0 - sin * sin).sqrt();
            // curves turn a little everywhere
            if sin < 0.1 || cos * MITER < 1.0 {
                continue;
            }
            let long = thick / cos;
            let tip = [0, 1].map(|k| p[k] + out_way[k] / (2.0 * sin) * long);
            // from the tip back along the outer side of both lines, past the corner
            let beside = |way: [f32; 2], len: f32, side: f32| {
                let by = long * sin + (len / 2.0).min(thick);
                [0, 1].map(|k| tip[k] + way[k] * side * by)
            };
            let mut all = [beside(u, far(a, p), -1.0), tip, beside(v, far(p, b), 1.0), p];
            // all of them the same way around, or two that lie on each other would make a hole
            if u[0] * v[1] < u[1] * v[0] {
                all.reverse();
            }
            out.push(all);
        }
        out
    }
    /// half the width and height it needs around its middle, whatever part of it is seen
    fn half(&self) -> [f32; 2] {
        const FINE: f32 = 1000.0;
        let line = self.line(FINE);
        let has_line = self.width > 0.0;
        let thick = if has_line { self.width / 2.0 } else { 0.0 };
        let head = if has_line && self.heads.contains(&true) { self.head * 0.5 + self.width / 2.0 } else { 0.0 };
        let mut most = [0f32; 2];
        let mut reach = |p: [f32; 2], more: f32| (0..2).for_each(|i| most[i] = most[i].max(p[i].abs() / FINE + more));
        line.iter().for_each(|p| reach(*p, thick.max(head)));
        self.corners(&line, !self.outline.line, FINE).iter().flatten().for_each(|p| reach(*p, 0.0));
        most
    }
}

impl ShapeNow {
    pub fn size(&self) -> [f32; 2] {
        self.half.map(|x| (2.0 * x).max(0.002))
    }
    /// what is there of a drawing by now, line after line as they were drawn
    pub fn inked(&self) -> Vec<Arc<Ink>> {
        let Lines::Ink(strokes, _) = &self.what else { return vec![] };
        let all: f32 = strokes.iter().map(|s| s.effort()).sum();
        let (from, to) = (self.from * all, self.to * all);
        let (mut out, mut at) = (vec![], 0.0);
        for s in strokes {
            let (a, long) = (at, s.effort());
            at += long;
            // sums of small numbers are never exact
            if (from <= a && to >= at) || (self.from <= 0.0 && self.to >= 1.0) {
                out.push(s.clone());
            } else if from < at && to > a {
                let points = part(&s.points, (from - a).max(0.0), to - a);
                let points = if points.is_empty() { s.points[..1].to_vec() } else { points };
                out.push(Ink { points, ..(**s).clone() }.into());
            }
        }
        out
    }
}

impl Ink {
    /// where it is, l t r b
    fn bounds(&self) -> [f32; 4] {
        self.points.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, [x, y, k]| {
            let r = self.width * k / 2.0;
            [b[0].min(x - r), b[1].min(y - r), b[2].max(x + r), b[3].max(y + r)]
        })
    }
    /// how long it takes to draw it, a dot takes a moment too
    pub fn effort(&self) -> f32 {
        length(&self.points) + 0.02
    }
    /// The way of a hand, without its shaking. Both ends stay where they are.
    pub fn smooth(raw: &[[f32; 3]]) -> Vec<[f32; 3]> {
        // first at even steps, a slow hand leaves many points close together
        const STEP: f32 = 0.004;
        let mut line: Vec<[f32; 3]> = raw.first().copied().into_iter().collect();
        for w in raw.windows(2) {
            let n = (far(w[0], w[1]) / STEP).ceil().min(1000.0);
            line.extend((1..=n as usize).map(|i| toward(w[0], w[1], i as f32 / n)));
        }
        for _ in 0..12 {
            let was = line.clone();
            for i in 1..line.len().saturating_sub(1) {
                line[i] = std::array::from_fn(|k| (was[i - 1][k] + 2.0 * was[i][k] + was[i + 1][k]) / 4.0);
            }
        }
        // then only as many as it takes, a tenth of a pixel does not matter
        let mut out: Vec<[f32; 3]> = vec![];
        thin(&line, &mut out);
        out.extend(line.last());
        out.iter().map(|p| p.map(|v| (v * 1e5).round() / 1e5)).collect()
    }
}

/// leaves out points that lie on the way between others (Douglas and Peucker), without the last one
fn thin(line: &[[f32; 3]], out: &mut Vec<[f32; 3]>) {
    let mut todo = vec![(0, line.len().saturating_sub(1))];
    while let Some((a, b)) = todo.pop() {
        if a >= b {
            continue;
        }
        let off = |i: usize| {
            let (p, q, m) = (line[a], line[b], line[i]);
            let d = [q[0] - p[0], q[1] - p[1]];
            let x = (((m[0] - p[0]) * d[0] + (m[1] - p[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-12)).clamp(0.0, 1.0);
            // a change of the pressure counts too
            far([m[0], m[1]], [p[0] + d[0] * x, p[1] + d[1] * x]) + (m[2] - p[2] - (q[2] - p[2]) * x).abs() * 0.01
        };
        match (a + 1..b).map(|i| (i, off(i))).max_by(|x, y| x.1.total_cmp(&y.1)).filter(|m| m.1 > 1e-4) {
            // the first half is next
            Some((m, _)) => todo.extend([(m, b), (a, m)]),
            None => out.push(line[a]),
        }
    }
}

impl Figure {
    pub fn new(kind: &EffectKind) -> Figure {
        Figure { look: VisualEffect::new(SHAPE, kind), strokes: vec![] }
    }
    pub fn drawing() -> Figure {
        Figure::new(&SHAPES[1])
    }
    pub fn is_drawing(&self) -> bool {
        self.look.kind == SHAPES[1].key
    }
    pub fn outline(&self) -> Option<&Mask> {
        self.look.masks.first()
    }
    pub fn outline_mut(&mut self) -> Option<&mut Mask> {
        self.look.masks.first_mut()
    }
    /// change a value for good
    pub fn set(&mut self, key: &str, v: [f32; 4]) {
        let Some(value) = self.look.kind().and_then(|k| k.values.iter().find(|v| v.key == key)) else { return };
        for i in 0..value.parts() {
            if let Some(a) = self.look.anim(value, i) {
                *a = Anim { v: v[i as usize], ..Default::default() };
            }
        }
    }
    /// what people call it: the preset it still looks like, else its form
    pub fn name(&self) -> &str {
        if self.is_drawing() {
            return SHAPES[1].name;
        }
        let Some(m) = self.outline() else { return SHAPES[0].name };
        // a path that is still about the one of a card, arrows and lines are all the same two points
        let own = |p: &&ShapePreset| {
            let mut both = p.path.iter().flatten().zip(m.path.iter().flatten());
            p.path.len() == m.path.len() && both.all(|(a, b)| (a - b.v).abs() < 0.06)
        };
        match m.shape {
            Form::Path if m.path.len() > 2 && SHAPE_PRESETS.iter().any(|p| own(&p)) => SHAPE_PRESETS.iter().find(own).unwrap().name,
            Form::Path if m.line => {
                let head = self.look.values.get("head").and_then(|a| a.first()).is_some_and(|a| a.v > 0.0);
                if head { "Arrow" } else { "Line" }
            }
            Form::Path => "Shape",
            f => f.name(),
        }
    }
    /// strokes come from strangers too
    pub(super) fn tidy(&mut self) {
        self.look.id = SHAPE;
        self.look.values.values_mut().for_each(|v| v.truncate(16));
        self.look.masks.truncate(1);
        tidy_masks(&mut self.look.masks);
        self.strokes.truncate(20_000);
        for s in &mut self.strokes {
            let ok = |p: &[f32; 3]| p.iter().all(|v| v.is_finite() && v.abs() <= 100.0) && p[2] >= 0.0;
            if !s.points.iter().all(ok) || s.points.len() > 100_000 || !(0.0..=2.0).contains(&s.width) {
                let s = Arc::make_mut(s);
                s.points.truncate(100_000);
                s.points.retain(ok);
                s.width = if s.width.is_finite() { s.width.clamp(0.0, 2.0) } else { 0.01 };
            }
        }
        self.strokes.retain(|s| !s.points.is_empty());
    }
}

impl Clip {
    pub fn shape(&self) -> Option<&Figure> {
        if let Kind::Shape(s) = &self.kind { Some(s) } else { None }
    }
    pub fn shape_mut(&mut self) -> Option<&mut Figure> {
        if let Kind::Shape(s) = &mut self.kind { Some(s) } else { None }
    }
    /// the outline of a shape, by its address
    pub fn outline_at(&self) -> Option<MaskAt> {
        Some((SHAPE, self.shape()?.outline()?.id))
    }
    /// The shape at frame `t`. None also when this version does not know it. `wide` is the width of the canvas in its heights.
    pub fn shape_at(&self, t: f64, wide: f32) -> Option<ShapeNow> {
        let s = self.shape()?;
        let kind = s.look.kind()?;
        let part = |key: &str, i: u8| {
            let v = kind.values.iter().find(|v| v.key == key).expect("a value from the table");
            self.get(Slot::Effect(SHAPE, v, i), t)
        };
        let get = |key: &str| part(key, 0);
        let (from, to) = (get("start"), get("end"));
        // pulled past each other they still mean what is between them
        let (from, to) = (from.min(to), from.max(to));
        if s.is_drawing() {
            let (middle, half) = s.spread();
            return Some(ShapeNow { what: Lines::Ink(s.strokes.clone(), middle), from, to, half });
        }
        let m = s.outline()?;
        let colour = |key: &str| std::array::from_fn(|i| part(key, i as u8));
        let head = get("head") as u8;
        let width = get("thick");
        let mut now = FormNow {
            outline: MaskNow { centre: [0.0; 2], ..m.now(t) },
            size: [m.get("width", 0, t), m.get("height", 0, t)],
            fill: get("fill") as u8,
            colours: [colour("colour"), colour("second")],
            angle: get("angle"),
            ink: colour("ink"),
            width,
            dash: [get("dash"), get("gap")],
            round: get("ends") > 0.5,
            heads: [head >= 2, head == 1 || head == 3],
            filled: get("tip") < 0.5,
            head: HEAD * width * get("size"),
            shift: get("shift"),
        };
        now.heads = now.heads.map(|h| h && m.line);
        let mut half = now.half();
        if m.open {
            // while it is drawn its picture is the canvas
            half = [wide / 2.0, 0.5];
        } else if m.shape == Form::Path {
            // the picture is as large as it ever gets, or things that turn around a point of it would shake
            let at =
                m.shape_keys().into_iter().map(|k| FormNow { outline: MaskNow { centre: [0.0; 2], ..m.now(k as f64) }, ..now.clone() });
            half = at.map(|n| n.half()).fold(half, |a, b| [a[0].max(b[0]), a[1].max(b[1])]);
        }
        Some(ShapeNow { what: Lines::Form(Box::new(now)), from, to, half })
    }

    /// After its middle went `by` in the picture, and the picture was `was` large, both in canvas heights: put the clip where
    /// everything that was there before is still at the same place of the canvas.
    // ponytail: right at frame `t`, with keys on size or rotation other frames shift a little when points are added
    fn hold(&mut self, t: f64, was: [f32; 2], by: [f32; 2], wide: f32) {
        let Some(now) = self.shape_at(t, wide).map(|s| s.size()) else { return };
        let anchor = [self.get(Param::AnchorX, t) / 2.0, self.get(Param::AnchorY, t) / 2.0];
        let grown = [0, 1].map(|i| anchor[i] * (now[i] - was[i]));
        let flip = [self.flip_h, self.flip_v].map(|f| if f { -1.0 } else { 1.0 });
        let way = [0, 1].map(|i| (by[i] * flip[i] + grown[i]) * self.get(Param::Scale, t));
        let (sin, cos) = self.get(Param::Rotation, t).to_radians().sin_cos();
        let way = [way[0] * cos - way[1] * sin - grown[0], way[0] * sin + way[1] * cos - grown[1]];
        for (p, d) in [(Param::X, way[0] / wide), (Param::Y, way[1])] {
            if d.abs() > 1e-7 {
                let a = self.anim(p);
                a.v += d;
                a.keys.iter_mut().for_each(|k| k.v += d);
            }
        }
    }

    /// The outline was pulled: the clip goes where its new middle is, and a path gets a box as large as it is.
    /// `was` is the size of the picture the points were measured in.
    pub fn settle_outline(&mut self, t: f64, was: [f32; 2], wide: f32) {
        let Some(m) = self.shape_mut().and_then(|s| s.outline_mut()).filter(|m| !m.open) else { return };
        let mut by = [0, 1].map(|i| m.get("centre", i as u8, t) * was[i]);
        m.values.remove("centre");
        if m.shape == Form::Path && m.anims().all(|a| a.keys.is_empty()) {
            m.close([1.0; 2]);
            by = [0, 1].map(|i| by[i] + m.get("centre", i as u8, t));
            m.values.remove("centre");
        }
        self.hold(t, was, by, wide);
    }

    /// Put a line on a drawing. Its points are around the middle of the picture as it is now, in canvas heights.
    pub fn draw(&mut self, t: f64, mut ink: Ink, wide: f32) {
        let Some(s) = self.shape_mut() else { return };
        let (middle, half) = s.spread();
        ink.points.iter_mut().for_each(|p| (p[0], p[1]) = (p[0] + middle[0], p[1] + middle[1]));
        s.strokes.push(ink.into());
        self.hold_strokes(t, middle, half, wide);
    }
    /// take the last lines away until `n` are left
    pub fn undraw(&mut self, t: f64, n: usize, wide: f32) {
        let Some(s) = self.shape_mut() else { return };
        let (middle, half) = s.spread();
        s.strokes.truncate(n);
        self.hold_strokes(t, middle, half, wide);
    }
    fn hold_strokes(&mut self, t: f64, middle: [f32; 2], half: [f32; 2], wide: f32) {
        let now = self.shape().expect("it is one").spread().0;
        self.hold(t, half.map(|x| (2.0 * x).max(0.002)), [now[0] - middle[0], now[1] - middle[1]], wide);
    }

    /// Lines appear as if somebody drew them, in this many frames from the start of the clip. None: they are just there.
    pub fn draws_itself(&mut self, frames: Option<i64>) {
        let len = self.len;
        let Some(s) = self.shape_mut() else { return };
        let drawing = s.is_drawing();
        let Some(a) = s.look.anim(&TO, 0) else { return };
        let was = !std::mem::take(&mut a.keys).is_empty();
        a.v = 1.0;
        let Some(n) = frames.map(|n| n.clamp(1, len)) else {
            if was {
                self.timing = Timing::Picture;
            }
            return;
        };
        // a hand goes on at one speed from line to line, a single one looks better when it slows down
        let ease = if drawing { Ease::Linear } else { Ease::Curve(Curve::Cubic, Dir::InOut) };
        a.keys = [(0, 0.0), (n, 1.0)].map(|(t, v)| Key { t, v, ease }).into();
        // however long the clip gets
        self.timing = if n == len { Timing::Stretch } else { Timing::Ends { intro: n, outro: 0 } };
    }
    /// how many frames that takes, None when it does not
    pub fn drawn_in(&self) -> Option<i64> {
        self.anim_at(Slot::Effect(SHAPE, &TO, 0))?.keys.last().map(|k| k.t)
    }
}

impl Figure {
    /// the middle of all strokes, and half of how far they reach
    fn spread(&self) -> ([f32; 2], [f32; 2]) {
        let all = self.strokes.iter().filter(|s| !s.erase).map(|s| s.bounds());
        let b = all.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]).unwrap_or_default();
        ([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], [(b[2] - b[0]) / 2.0, (b[3] - b[1]) / 2.0])
    }
}

/// a shape as it is offered
pub struct ShapePreset {
    pub name: &'static str,
    /// what else people call it
    pub search: &'static str,
    form: Form,
    /// how large it is when nobody pulls it
    size: [f32; 2],
    /// what differs from the defaults, also of its outline
    values: &'static [(&'static str, [f32; 4])],
    /// points of a path in its box, with the ends of their handles
    path: &'static [[f32; 6]],
    /// The path has two ends. It is drawn from one to the other and not into a box.
    pub line: bool,
    /// seconds it takes to draw itself
    draws: f32,
}

const fn n(x: f32) -> [f32; 4] {
    [x, 0.0, 0.0, 0.0]
}
const fn at(x: f32, y: f32) -> [f32; 6] {
    [x, y, 0.0, 0.0, 0.0, 0.0]
}
const BOX: ShapePreset =
    ShapePreset { name: "", search: "", form: Form::Rectangle, size: [0.5, 0.3], values: &[], path: &[], line: false, draws: 0.0 };
const STRAIGHT: &[[f32; 6]] = &[at(-0.5, 0.0), at(0.5, 0.0)];
const LINE: ShapePreset = ShapePreset { form: Form::Path, size: [0.5, 0.01], path: STRAIGHT, line: true, draws: 0.5, ..BOX };
const FILLED: [f32; 4] = n(1.0);
const NONE: [f32; 4] = n(0.0);

/// in the order of the library, what is used most comes first
pub static SHAPE_PRESETS: [ShapePreset; 28] = [
    ShapePreset { name: "Arrow", search: "point pointer line", values: &[("head", n(1.0)), ("thick", n(0.018))], ..LINE },
    ShapePreset {
        name: "Curved arrow",
        search: "point pointer bent line",
        size: [0.5, 0.2],
        path: &[[-0.5, 0.5, 0.0, 0.0, 0.1, -0.9], [0.5, 0.1, -0.35, -0.85, 0.0, 0.0]],
        values: &[("head", n(1.0)), ("thick", n(0.018))],
        ..LINE
    },
    ShapePreset {
        name: "Circle around",
        search: "ring mark highlight hand drawn round here look",
        form: Form::Path,
        size: [0.5, 0.36],
        // once around by hand: it ends a little beside where it began
        path: &[
            [-0.12, -0.44, 0.0, 0.0, -0.22, 0.0],
            [-0.5, 0.02, 0.0, -0.27, 0.0, 0.28],
            [0.02, 0.5, -0.29, 0.0, 0.28, 0.0],
            [0.5, -0.03, 0.0, 0.29, 0.0, -0.28],
            [-0.04, -0.5, 0.3, 0.0, -0.13, 0.0],
            [-0.31, -0.42, 0.1, -0.06, 0.0, 0.0],
        ],
        line: false,
        draws: 0.7,
        ..BOX
    },
    ShapePreset { name: "Box", search: "rectangle frame square mark highlight", values: &[("round", n(0.12))], draws: 0.6, ..BOX },
    ShapePreset {
        name: "Underline",
        search: "line mark highlight text hand drawn",
        size: [0.6, 0.035],
        path: &[[-0.5, 0.1, 0.0, 0.0, 0.3, -0.75], [0.46, -0.35, -0.4, 0.0, 0.08, 0.05], [-0.2, 0.5, 0.35, -0.2, 0.0, 0.0]],
        values: &[("ink", YELLOW)],
        ..LINE
    },
    ShapePreset {
        name: "Highlighter",
        search: "marker mark text yellow line",
        size: [0.6, 0.01],
        values: &[("ink", [1.0, 0.84, 0.04, 0.5]), ("thick", n(0.08)), ("ends", NONE)],
        ..LINE
    },
    ShapePreset {
        name: "Speech bubble",
        search: "comic talk say balloon callout",
        form: Form::Bubble,
        size: [0.55, 0.3],
        values: &[("fill", FILLED), ("ink", DARK), ("thick", n(0.008)), ("round", n(0.45))],
        ..BOX
    },
    ShapePreset {
        name: "Checkmark",
        search: "tick yes right correct ok done",
        size: [0.3, 0.24],
        path: &[at(-0.5, 0.05), at(-0.15, 0.5), at(0.5, -0.5)],
        values: &[("ink", hex(0x34c759)), ("thick", n(0.035))],
        ..LINE
    },
    ShapePreset {
        name: "Cross",
        search: "x no wrong false delete",
        form: Form::Path,
        size: [0.24, 0.24],
        path: &[
            at(-0.5, -0.36),
            at(-0.36, -0.5),
            at(0.0, -0.14),
            at(0.36, -0.5),
            at(0.5, -0.36),
            at(0.14, 0.0),
            at(0.5, 0.36),
            at(0.36, 0.5),
            at(0.0, 0.14),
            at(-0.36, 0.5),
            at(-0.5, 0.36),
            at(-0.14, 0.0),
        ],
        values: &[("fill", FILLED), ("colour", RED), ("thick", n(0.008))],
        ..BOX
    },
    ShapePreset { name: "Line", search: "straight stroke", ..LINE },
    ShapePreset { name: "Double arrow", search: "both ends distance between", values: &[("head", n(3.0))], ..LINE },
    ShapePreset {
        name: "Dashed arrow",
        search: "dotted line point way route",
        values: &[("head", n(1.0)), ("dash", n(0.03)), ("gap", n(0.025)), ("ink", WHITE)],
        ..LINE
    },
    ShapePreset {
        name: "Open arrow",
        search: "point pointer thin line",
        values: &[("head", n(1.0)), ("tip", n(1.0)), ("size", n(1.2))],
        ..LINE
    },
    ShapePreset {
        name: "Dotted line",
        search: "points dashed",
        values: &[("dash", n(0.0002)), ("gap", n(0.028)), ("ink", WHITE), ("thick", n(0.016))],
        ..LINE
    },
    ShapePreset {
        name: "Wave",
        search: "wavy squiggle line underline",
        size: [0.6, 0.05],
        path: &[
            [-0.5, 0.5, 0.0, 0.0, 0.06, 0.0],
            [-0.333, -0.5, -0.06, 0.0, 0.06, 0.0],
            [-0.167, 0.5, -0.06, 0.0, 0.06, 0.0],
            [0.0, -0.5, -0.06, 0.0, 0.06, 0.0],
            [0.167, 0.5, -0.06, 0.0, 0.06, 0.0],
            [0.333, -0.5, -0.06, 0.0, 0.06, 0.0],
            [0.5, 0.5, -0.06, 0.0, 0.0, 0.0],
        ],
        values: &[("ink", YELLOW)],
        ..LINE
    },
    ShapePreset {
        name: "Block arrow",
        search: "thick fat big pointer sign",
        form: Form::Path,
        size: [0.45, 0.3],
        path: &[at(-0.5, -0.2), at(0.05, -0.2), at(0.05, -0.5), at(0.5, 0.0), at(0.05, 0.5), at(0.05, 0.2), at(-0.5, 0.2)],
        values: &[("fill", FILLED), ("colour", RED), ("ink", WHITE)],
        ..BOX
    },
    ShapePreset {
        name: "Circle",
        search: "ring ellipse round oval",
        form: Form::Ellipse,
        size: [0.34, 0.34],
        values: &[],
        draws: 0.6,
        ..BOX
    },
    ShapePreset {
        name: "Dot",
        search: "disc ellipse filled round point",
        form: Form::Ellipse,
        size: [0.3, 0.3],
        values: &[("fill", FILLED), ("colour", RED), ("thick", NONE)],
        ..BOX
    },
    ShapePreset { name: "Rectangle", search: "square box filled", values: &[("fill", FILLED), ("thick", NONE)], ..BOX },
    ShapePreset {
        name: "Round box",
        search: "rectangle pill button filled corners",
        size: [0.5, 0.16],
        values: &[("fill", FILLED), ("colour", DARK), ("thick", NONE), ("round", n(1.0))],
        ..BOX
    },
    ShapePreset {
        name: "Gradient box",
        search: "rectangle square colours filled",
        values: &[
            ("fill", n(2.0)),
            ("colour", hex(0xff9f0a)),
            ("second", hex(0xff375f)),
            ("angle", n(45.0)),
            ("thick", NONE),
            ("round", n(0.25)),
        ],
        ..BOX
    },
    ShapePreset {
        name: "Heart",
        search: "love like",
        form: Form::Heart,
        size: [0.3, 0.3],
        values: &[("fill", FILLED), ("colour", hex(0xff375f)), ("thick", NONE)],
        ..BOX
    },
    ShapePreset {
        name: "Star",
        search: "favourite rating",
        form: Form::Star,
        size: [0.32, 0.304],
        values: &[("fill", FILLED), ("colour", YELLOW), ("thick", NONE)],
        ..BOX
    },
    ShapePreset {
        name: "Burst",
        search: "star boom sale comic badge explosion",
        form: Form::Star,
        size: [0.4, 0.4],
        values: &[("fill", FILLED), ("colour", RED), ("ink", WHITE), ("points", n(16.0)), ("depth", n(0.78)), ("ends", NONE)],
        ..BOX
    },
    ShapePreset {
        name: "Triangle",
        search: "polygon three",
        form: Form::Polygon,
        size: [0.32, 0.277],
        values: &[("fill", FILLED), ("colour", hex(0x0a84ff)), ("thick", NONE), ("points", n(3.0))],
        ..BOX
    },
    ShapePreset {
        name: "Hexagon",
        search: "polygon six",
        form: Form::Polygon,
        size: [0.277, 0.32],
        values: &[("fill", FILLED), ("colour", hex(0x30d158)), ("thick", NONE), ("points", n(6.0))],
        ..BOX
    },
    ShapePreset {
        name: "Focus corners",
        search: "camera viewfinder frame target",
        size: [0.4, 0.4],
        // four pieces with a gap in the middle of each side
        values: &[("ink", WHITE), ("dash", n(0.16)), ("gap", n(0.24)), ("shift", n(-0.05)), ("ends", NONE), ("thick", n(0.01))],
        ..BOX
    },
    ShapePreset {
        name: "Lightning",
        search: "bolt flash energy power",
        form: Form::Path,
        size: [0.22, 0.36],
        path: &[at(0.12, -0.5), at(-0.5, 0.1), at(-0.05, 0.1), at(-0.14, 0.5), at(0.5, -0.14), at(0.05, -0.14)],
        values: &[("fill", FILLED), ("colour", YELLOW), ("thick", NONE)],
        ..BOX
    },
];

impl ShapePreset {
    pub fn find(name: &str) -> Option<&'static ShapePreset> {
        SHAPE_PRESETS.iter().find(|p| p.name == name)
    }
    /// five seconds of it, without an id
    pub fn clip(&self, fps: Fps) -> Clip {
        let mut s = Figure::new(&SHAPES[0]);
        let mut m = Mask::new(1, self.form, [1.0; 2]);
        (m.open, m.line) = (false, self.line || self.name == "Circle around");
        m.set("width", 0, self.size[0]);
        m.set("height", 0, self.size[1]);
        m.path = self.path.iter().map(|p| p.map(|v| Anim { v, ..Default::default() })).collect();
        for (key, v) in self.values {
            let own = m.slot(SHAPE, key, 0).is_some();
            if own { m.set(key, 0, v[0]) } else { s.set(key, *v) }
        }
        s.look.masks = vec![m];
        let mut c = Clip::new(0, Kind::Shape(s), 0, (fps.f64() * 5.0).round() as i64);
        if self.draws > 0.0 {
            c.draws_itself(Some((fps.f64() * self.draws as f64).round() as i64));
        }
        c
    }
    /// The same drawn with the mouse, in canvas heights from the top left corner. Lines go from one place to the other, all
    /// else fits into the box between them, `even` keeps its shape.
    pub fn drawn(&self, fps: Fps, from: [f32; 2], to: [f32; 2], even: bool, wide: f32) -> Clip {
        let mut c = self.clip(fps);
        let (a, mut b) = (from, to);
        let d = [to[0] - from[0], to[1] - from[1]];
        let m = c.shape_mut().and_then(|s| s.outline_mut()).expect("shapes have an outline");
        if self.line {
            // first and last point go where the mouse was, everything between turns and grows with them
            let real = |x: f32, y: f32| [x * self.size[0], y * self.size[1]];
            let (p, q) = (self.path[0], self.path[self.path.len() - 1]);
            let (p, q) = (real(p[0], p[1]), real(q[0], q[1]));
            let own = [q[0] - p[0], q[1] - p[1]];
            let all = own[0] * own[0] + own[1] * own[1];
            let (cos, sin) = ((own[0] * d[0] + own[1] * d[1]) / all, (own[0] * d[1] - own[1] * d[0]) / all);
            let turn = |[x, y]: [f32; 2]| [x * cos - y * sin, x * sin + y * cos];
            for (to, from) in m.path.iter_mut().zip(self.path) {
                let mut at = turn(real(from[0], from[1]));
                let first = turn(p);
                at = [0, 1].map(|i| at[i] - first[i] - d[i] / 2.0);
                let (one, two) = (turn(real(from[2], from[3])), turn(real(from[4], from[5])));
                for (a, v) in to.iter_mut().zip([at, one, two].into_iter().flatten()) {
                    a.v = v;
                }
            }
            m.set("width", 0, 1.0);
            m.set("height", 0, 1.0);
        } else {
            let mut size = d.map(|x| x.abs().max(0.005));
            if even {
                let k = (size[0] / self.size[0]).max(size[1] / self.size[1]);
                size = self.size.map(|s| s * k);
                b = [0, 1].map(|i| from[i] + size[i].copysign(d[i]));
            }
            m.set("width", 0, size[0]);
            m.set("height", 0, size[1]);
        }
        c.anim(Param::X).v = (a[0] + b[0]) / 2.0 / wide - 0.5;
        c.anim(Param::Y).v = (a[1] + b[1]) / 2.0 - 0.5;
        if self.line {
            let was = c.shape_at(0.0, wide).map_or([1.0; 2], |s| s.size());
            c.settle_outline(0.0, was, wide);
        }
        c
    }
    pub fn found(&self, words: &str) -> bool {
        let all = format!("{} shape {}", self.name, self.search).to_lowercase();
        words.to_lowercase().split_whitespace().all(|w| all.contains(w))
    }
}
