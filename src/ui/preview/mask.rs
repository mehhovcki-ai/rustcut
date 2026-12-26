//! Masks and shapes in the player: their outlines are drawn, moved and bent with the mouse.
use super::handles::{View, angle, arrow};
use crate::model::plane::{self, Mat};
use crate::model::*;
use crate::render::{Uniform, placed};
use crate::ui::{Action, Editor, theme};
use eframe::egui::{
    Align2, CursorIcon, Key as Press, Painter, PointerButton, Pos2, Rect, Response, Shape, Stroke, StrokeKind, Ui, Vec2, vec2,
};
use std::collections::BTreeSet;

/// The mask that is worked on, and what of it.
#[derive(Default)]
pub struct State {
    /// its clip and where it is there
    pub on: Option<(Id, MaskAt)>,
    /// chosen points of a path
    points: BTreeSet<usize>,
    drag: Option<Drag>,
    /// points move by as much in every key of the shape
    pub every: bool,
    /// every point of the outline of a shape clip is there to be moved, not only its sides or ends
    pub pen: bool,
}

impl State {
    pub fn open(&mut self, clip: Id, at: MaskAt) {
        *self = State { on: Some((clip, at)), every: self.every, ..Default::default() };
    }
    pub fn close(&mut self) {
        *self = State { every: self.every, ..Default::default() };
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hold {
    Move,
    /// a side or corner of the box, -1 for left and top, 1 for right and bottom
    Side(i8, i8),
    Turn,
    Feather,
    Round,
    Point(usize),
    /// the end of a handle of a point, the one towards the point before or the next one
    Bend(usize, bool),
    /// a line of the path, a click puts a point there
    Line(usize, f32),
    /// a frame around points
    Frame,
    /// the point that was just made, pulling bends it
    Draw(usize),
    // only on shapes
    /// the first or the last point of a line, everything between goes along
    End(bool),
    /// the middle of a line with two points
    Arc,
    /// what a speech bubble points at
    Tail,
}

struct Drag {
    hold: Hold,
    from: Pos2,
    last: Pos2,
    turn: f32,
    /// frame in the clip
    t: i64,
    /// what was chosen before the frame
    before: BTreeSet<usize>,
}

/// how the picture of a clip lies on the screen
#[derive(Clone, Copy)]
struct Place {
    u: Uniform,
    /// of the picture, in canvas heights
    size: [f32; 2],
    v: View,
    t: i64,
    /// a shape is mirrored with its picture, masks are turned over themselves
    flip: [f32; 2],
    /// what a mask goes with takes it there, and the way back
    way: Option<(Mat, Mat)>,
}

impl Place {
    fn new(ed: &mut Editor, p: &Project, c: &Clip, at: MaskAt, v: View) -> Place {
        let natural = ed.renderer.natural(p, c);
        let (h, leads) = (p.h as f32, ed.renderer.leads(p, c));
        let u = placed(p, c, v.head, natural, &leads);
        let flip = [c.flip_h, c.flip_v].map(|f| if f && c.shape().is_some() { -1.0 } else { 1.0 });
        let t = v.head - c.start;
        let way = c.mask(at).and_then(|m| p.stick_way(c, m.stick.as_ref()?, t as f64)).and_then(|m| Some((m, plane::undo(&m)?)));
        Place { u, size: [natural.0 / h, natural.1 / h], v, t, flip, way }
    }
    fn show(&self, [x, y]: [f32; 2]) -> Pos2 {
        let [x, y] = self.way.map_or([x, y], |w| plane::at(&w.0, [x as f64, y as f64]).map(|v| v as f32));
        let [x, y] = [x * self.flip[0], y * self.flip[1]];
        self.v.show(self.u.at(0.5 + x / self.size[0], 0.5 + y / self.size[1]).into())
    }
    /// canvas heights around the middle of the picture
    fn find(&self, p: Pos2) -> Option<[f32; 2]> {
        let p = self.v.find(p);
        let p = self.u.find(p.x, p.y).map(|[x, y]| [(x - 0.5) * self.size[0] * self.flip[0], (y - 0.5) * self.size[1] * self.flip[1]]);
        p.map(|p| self.way.map_or(p, |w| plane::at(&w.1, p.map(f64::from)).map(|v| v as f32)))
    }
    fn box_at(&self, m: &Mask, p: [f32; 2]) -> Pos2 {
        self.show(m.outside(p, self.size, self.t as f64))
    }
    fn outline(&self, m: &Mask) -> Vec<Pos2> {
        // fine enough for the screen
        let k = 1000.0;
        m.now(self.t as f64).outline(self.size, k).into_iter().map(|p| self.show(p.map(|x| x / k))).collect()
    }
}

/// size of a picture in canvas heights, that is what masks are measured in
pub fn size(ed: &mut Editor, c: &Clip) -> [f32; 2] {
    let p = ed.p.clone();
    let (w, h) = ed.renderer.natural(&p, c);
    [w / p.h as f32, h / p.h as f32]
}

/// Where the handles are. Those a shape does not have are missing.
struct Handles {
    /// clockwise from the top left one
    corners: Option<[Pos2; 4]>,
    turn: Pos2,
    /// where its stick begins
    root: Pos2,
    bottom: Pos2,
    feather: Pos2,
    round: Option<Pos2>,
}

/// on the screen from a point to a handle that sits beside the shape
const STICK: f32 = 24.0;

impl Handles {
    fn new(m: &Mask, at: &Place) -> Handles {
        let t = at.t as f64;
        let half = m.shape == Form::Half;
        // for half a picture this is the middle of its line
        let [left, top, right, bottom] = if half { [0.0; 4] } else { m.bounds(t) };
        let mid = (left + right) / 2.0;
        let show = |x: f32, y: f32| at.box_at(m, [x, y]);
        let up = (show(mid, top - 0.1) - show(mid, bottom + 0.1)).normalized();
        let soft = m.get("feather", 0, t) / 2.0 * at.scale();
        let corners = (!half).then(|| [show(left, top), show(right, top), show(right, bottom), show(left, bottom)]);
        let round = corners.filter(|_| m.shape == Form::Rectangle).map(|c| {
            let (x, y) = (c[1] - c[0], c[3] - c[0]);
            let r = m.get("round", 0, t) * x.length().min(y.length()) / 2.0;
            c[0] + (x.normalized() + y.normalized()) * r.max(14.0).min(x.length().min(y.length()) / 2.0)
        });
        Handles {
            corners,
            turn: show(mid, top) + up * STICK,
            root: show(mid, top),
            bottom: show(mid, bottom),
            feather: show(mid, bottom) - up * (STICK + soft),
            round,
        }
    }
    fn at(&self, p: Pos2) -> Option<Hold> {
        let near = |q: Pos2| q.distance(p) < 10.0;
        if near(self.turn) {
            return Some(Hold::Turn);
        }
        if near(self.feather) {
            return Some(Hold::Feather);
        }
        let c = self.corners?;
        // a small one still has to be movable
        let short = (c[1] - c[0]).length().min((c[3] - c[0]).length());
        let reach = (short / 4.0).clamp(4.0, 10.0);
        const CORNERS: [(i8, i8); 4] = [(-1, -1), (1, -1), (1, 1), (-1, 1)];
        if let Some(i) = (0..4).find(|i| c[*i].distance(p) < reach) {
            return Some(Hold::Side(CORNERS[i].0, CORNERS[i].1));
        }
        if self.round.is_some_and(|r| r.distance(p) < reach.min(8.0)) {
            return Some(Hold::Round);
        }
        const SIDES: [(i8, i8); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
        let side = (0..4).find(|i| c[*i].lerp(c[(i + 1) % 4], 0.5).distance(p) < reach);
        side.map(|i| Hold::Side(SIDES[i].0, SIDES[i].1))
    }
}

impl Place {
    /// points on the screen for one canvas height
    fn scale(&self) -> f32 {
        self.show([0.0, 0.0]).distance(self.show([0.0, 1.0]))
    }
}

fn closed(mut line: Vec<Pos2>) -> Vec<Pos2> {
    line.extend(line.first().copied());
    line
}

/// the nearest place on a line, and how far that is
fn closest(line: &[Pos2], p: Pos2) -> Option<(usize, f32, f32)> {
    let far = |i: usize| {
        let (a, b) = (line[i], line[(i + 1) % line.len()]);
        let x = ((p - a).dot(b - a) / (b - a).length_sq().max(1e-6)).clamp(0.0, 1.0);
        (i, x, (a.lerp(b, x) - p).length())
    };
    (0..line.len()).map(far).min_by(|a, b| a.2.total_cmp(&b.2))
}

fn within(line: &[Pos2], p: Pos2) -> bool {
    let cross = |i: usize| {
        let (a, b) = (line[i], line[(i + 1) % line.len()]);
        (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
    };
    (0..line.len()).filter(|i| cross(*i)).count() % 2 == 1
}

/// one curve of a path on the screen
fn segment(m: &Mask, at: &Place, i: usize) -> [Pos2; 4] {
    let t = at.t as f64;
    let (a, b) = (m.point(i, t), m.point((i + 1) % m.path.len(), t));
    [[a[0], a[1]], [a[0] + a[4], a[1] + a[5]], [b[0] + b[2], b[1] + b[3]], [b[0], b[1]]].map(|p| at.box_at(m, p))
}

/// the curve under the mouse, and how far along it
fn line_at(m: &Mask, at: &Place, p: Pos2) -> Option<(usize, f32)> {
    let one = |i: usize| {
        let s = segment(m, at, i).map(|p| [p.x, p.y]);
        let steps: Vec<Pos2> = (0..=32).map(|k| along(s, k as f32 / 32.0).into()).collect();
        let (k, x, far) = closest(&steps[..], p).filter(|c| c.0 < 32)?;
        Some((i, (k as f32 + x) / 32.0, far))
    };
    let best = (0..m.curves()).filter_map(one).min_by(|a, b| a.2.total_cmp(&b.2))?;
    (best.2 < 7.0).then_some((best.0, best.1))
}

/// Where a shape clip can be pulled. Moving, scaling and turning it works as for every other clip.
fn knobs(m: &Mask, at: &Place) -> Vec<(Pos2, Hold)> {
    let t = at.t as f64;
    let point = |i: usize| at.box_at(m, [m.point(i, t)[0], m.point(i, t)[1]]);
    if m.aims(t) {
        let last = m.path.len().saturating_sub(1);
        let arc = (last == 1).then(|| (Pos2::from(along(segment(m, at, 0).map(|p| [p.x, p.y]), 0.5)), Hold::Arc));
        return if last > 0 {
            [(point(0), Hold::End(false)), (point(last), Hold::End(true))].into_iter().chain(arc).collect()
        } else {
            vec![]
        };
    }
    let h = Handles::new(m, at);
    let c = h.corners.expect("only half a picture has none");
    // the sides of something small would lie on its corners
    let sides = [(0, -1), (1, 0), (0, 1), (-1, 0)].into_iter().enumerate();
    let sides =
        sides.filter(|(i, _)| c[*i].distance(c[(i + 1) % 4]) > 30.0).map(|(i, (x, y))| (c[i].lerp(c[(i + 1) % 4], 0.5), Hold::Side(x, y)));
    let tail = (m.shape == Form::Bubble).then(|| (at.box_at(m, [m.get("tail", 0, t), m.get("tail", 1, t)]), Hold::Tail));
    tail.into_iter().chain(h.round.map(|p| (p, Hold::Round))).chain(sides).collect()
}

/// what is under the mouse, `chosen` points of a path show their handles
fn grab(chosen: &BTreeSet<usize>, m: &Mask, at: &Place, p: Pos2, of: Whole) -> Option<Hold> {
    let t = at.t as f64;
    if of == Whole::Clip {
        return knobs(m, at).into_iter().find(|k| k.0.distance(p) < 9.0).map(|k| k.1);
    }
    if m.shape == Form::Path {
        let near = |q: [f32; 2], r: f32| at.box_at(m, q).distance(p) < r;
        for &i in chosen.iter().filter(|i| **i < m.path.len()) {
            let [x, y, a, b, c, d] = m.point(i, t);
            for (out, [dx, dy]) in [(true, [c, d]), (false, [a, b])] {
                if (dx != 0.0 || dy != 0.0) && near([x + dx, y + dy], 8.0) {
                    return Some(Hold::Bend(i, out));
                }
            }
        }
        if let Some(i) = (0..m.path.len()).rev().find(|i| near([m.point(*i, t)[0], m.point(*i, t)[1]], 9.0)) {
            return Some(Hold::Point(i));
        }
        if m.open {
            return None;
        }
    }
    if chosen.is_empty()
        && of == Whole::Mask
        && let Some(h) = Handles::new(m, at).at(p)
    {
        return Some(h);
    }
    let line = at.outline(m);
    if m.shape == Form::Half {
        let (a, b) = (at.box_at(m, [0.0, 0.0]), at.show(m.now(t).outline(at.size, 1.0)[2]));
        let way = (b - a).normalized();
        return ((p - a).dot(way.rot90()).abs() < 10.0).then_some(Hold::Move);
    }
    if m.shape == Form::Path
        && let Some((i, x)) = line_at(m, at, p)
    {
        return Some(Hold::Line(i, x));
    }
    within(&line, p).then_some(Hold::Move)
}

/// what an outline belongs to
#[derive(Clone, Copy, PartialEq)]
enum Whole {
    /// a mask, everything about it is done here
    Mask,
    /// a shape clip whose points are moved
    Points,
    /// a shape clip as it is most of the time: only what other clips do not have is done here
    Clip,
}

impl Whole {
    fn of(ed: &Editor, at: MaskAt, m: &Mask) -> Whole {
        match () {
            _ if at.0 != SHAPE => Whole::Mask,
            _ if m.open || ed.masking.pen => Whole::Points,
            _ => Whole::Clip,
        }
    }
}

/// The mask that is worked on, or the outline of the selected shape, when it can be seen right now.
fn current(ed: &mut Editor, v: View) -> Option<(Place, Clip, MaskAt)> {
    let p = ed.p.clone();
    let sel = ed.selected();
    let on = ed.masking.on.filter(|on| on.1.0 != SHAPE || sel.len() == 1 && sel.contains(&on.0));
    if on.is_none() {
        // a path that somebody went away from ends where it is, or goes when it is nothing yet
        finish(ed);
        if ed.masking.on.is_some() {
            ed.masking.close();
        }
        let p = ed.p.clone();
        let mut shapes = sel.iter().filter(|_| sel.len() == 1).filter_map(|id| Some((*id, p.clip(*id)?.outline_at()?)));
        let free = |id: Id| p.find(id).is_some_and(|(t, _)| !p.tracks[t].lock);
        let (id, at) = shapes.next().filter(|s| free(s.0))?;
        ed.masking.open(id, at);
    }
    let (id, at) = ed.masking.on?;
    let c = p.clip(id).filter(|c| c.mask(at).is_some() && ed.sel.contains(&id));
    let Some(c) = c else {
        // undone, removed, or something else was selected
        ed.masking.close();
        return None;
    };
    if !(c.start..c.end()).contains(&v.head) {
        return None;
    }
    ed.masking.points.retain(|i| c.mask(at).is_some_and(|m| *i < m.path.len()));
    Some((Place::new(ed, &p, c, at, v), c.clone(), at))
}

/// True when the mouse was for the mask, and nothing else should look at it.
pub fn edit(ed: &mut Editor, r: &Response, v: View, ui: &Ui) -> bool {
    let Some((place, c, at)) = current(ed, v) else { return false };
    let m = c.mask(at).unwrap();
    let of = Whole::of(ed, at, m);
    let (keys, press) = ui.input(|i| (i.modifiers, i.pointer.press_origin()));
    if of == Whole::Clip {
        // the clip itself may be on its way with the mouse
        let start = r.drag_started_by(PointerButton::Primary);
        let away = !start && ed.masking.drag.is_none() && ui.input(|i| i.pointer.any_down());
        let mouse = if start { press } else { r.hover_pos() };
        let mine = mouse.is_some_and(|p| grab(&BTreeSet::new(), m, &place, p, of).is_some());
        if r.double_clicked() && m.shape == Form::Path && !mine && mouse.is_some_and(|p| touches(m, &place, p)) {
            ed.masking.pen = true;
            return true;
        }
        if away || ed.rate != 0.0 || !(mine || ed.masking.drag.is_some() && r.dragged_by(PointerButton::Primary)) {
            ed.masking.drag = None;
            return false;
        }
    }
    if r.is_pointer_button_down_on() {
        ui.memory_mut(|m| m.focused().map(|id| m.surrender_focus(id)));
    }
    if m.open && ui.input(|i| i.key_pressed(Press::Enter)) && !ui.ctx().text_edit_focused() {
        finish(ed);
        return true;
    }
    let first = |p: Pos2| {
        let start = || m.point(0, place.t as f64);
        m.path.len() > 2 && place.box_at(m, [start()[0], start()[1]]).distance(p) < 10.0
    };

    if r.drag_started_by(PointerButton::Primary)
        && let Some(from) = press
    {
        if ed.rate != 0.0 {
            ed.play(0.0);
        }
        let hold = match grab(&ed.masking.points, m, &place, from, of) {
            _ if m.open && !first(from) => {
                let i = m.path.len();
                draw(ed, c.id, at, &place, from);
                Hold::Draw(i)
            }
            // the last side bends while the path is closed
            _ if m.open => {
                finish_as(ed, false);
                return true;
            }
            Some(h) => h,
            None if m.shape == Form::Path => Hold::Frame,
            None => {
                ed.masking.close();
                return false;
            }
        };
        let more = keys.shift || keys.command;
        if let Hold::Point(i) | Hold::Draw(i) = hold
            && !ed.masking.points.contains(&i)
        {
            if !more {
                ed.masking.points.clear();
            }
            ed.masking.points.insert(i);
        }
        let before = if more { ed.masking.points.clone() } else { BTreeSet::new() };
        ed.masking.drag = Some(Drag { hold, from, last: from, turn: 0.0, t: place.t, before });
    }
    if !r.dragged_by(PointerButton::Primary) {
        ed.masking.drag = None;
    }
    if let (Some(mut d), Some(to)) = (ed.masking.drag.take(), r.interact_pointer_pos()) {
        pull(ed, &mut d, (c.id, at), &place, to, (keys.shift, keys.command, keys.alt));
        ed.masking.drag = Some(d);
    }

    if r.clicked_by(PointerButton::Primary)
        && let Some(p) = r.interact_pointer_pos()
    {
        let hit = grab(&ed.masking.points, m, &place, p, of);
        let more = keys.shift || keys.command;
        match hit {
            _ if m.open && first(p) => finish_as(ed, false),
            _ if m.open && r.double_clicked() => finish(ed),
            _ if m.open => {
                draw(ed, c.id, at, &place, p);
                ed.masking.points = [m.path.len()].into();
            }
            Some(Hold::Point(i)) if r.double_clicked() || keys.alt => bend(ed, i),
            Some(Hold::Point(i)) if more => {
                if !ed.masking.points.remove(&i) {
                    ed.masking.points.insert(i);
                }
            }
            Some(Hold::Point(i)) => ed.masking.points = [i].into(),
            Some(Hold::Line(i, x)) => {
                change(ed, (c.id, at), place.t, |m| m.split_at(i, x));
                ed.masking.points = [i + 1].into();
            }
            Some(_) => {}
            None if !ed.masking.points.is_empty() => ed.masking.points.clear(),
            None => {
                // another mask of the same clip, or away from masks
                let other = c.masks_of(at.0).iter().rev().filter(|o| o.id != at.1 && !o.open);
                let other = other.map(|o| (o.id, grab(&ed.masking.points, o, &place, p, of))).find(|o| o.1.is_some());
                match other {
                    Some((id, _)) => ed.masking.open(c.id, (at.0, id)),
                    None => {
                        ed.masking.close();
                        return false;
                    }
                }
            }
        }
    }

    let hold = ed.masking.drag.as_ref().map(|d| d.hold).or_else(|| grab(&ed.masking.points, m, &place, r.hover_pos()?, of));
    let icon = match hold {
        _ if m.open => r.hover_pos().map(|p| if first(p) { CursorIcon::PointingHand } else { CursorIcon::Crosshair }),
        Some(Hold::Turn) => Some(if ed.masking.drag.is_some() { CursorIcon::Grabbing } else { CursorIcon::Grab }),
        Some(Hold::Side(x, y)) => {
            let way = place.box_at(m, [x as f32, y as f32]) - place.box_at(m, [0.0, 0.0]);
            Some(arrow(way))
        }
        Some(Hold::Feather | Hold::Round | Hold::Line(..)) => Some(CursorIcon::PointingHand),
        Some(Hold::Frame) | None => None,
        Some(_) => Some(CursorIcon::Move),
    };
    icon.into_iter().for_each(|i| ui.ctx().set_cursor_icon(i));
    true
}

/// is the mouse on a path, or in it
fn touches(m: &Mask, at: &Place, p: Pos2) -> bool {
    line_at(m, at, p).is_some() || !m.aims(at.t as f64) && within(&at.outline(m), p)
}

/// Change an outline. A shape clip goes where the middle of its shape is afterwards.
fn change(ed: &mut Editor, (id, at): (Id, MaskAt), t: i64, f: impl FnOnce(&mut Mask)) {
    let p = ed.p.clone();
    let Some(was) = p.clip(id).map(|c| size(ed, c)) else { return };
    let Some(c) = ed.edit().clip_mut(id) else { return };
    if let Some(m) = c.mask_mut(at) {
        f(m);
    }
    if at.0 == SHAPE {
        c.settle_outline(t as f64, was, p.w as f32 / p.h as f32);
    }
}

/// a new point at the end of an open path
fn draw(ed: &mut Editor, clip: Id, at: MaskAt, place: &Place, p: Pos2) {
    let Some(p) = place.find(p) else { return };
    let t = place.t;
    if let Some(m) = ed.edit().clip_mut(clip).and_then(|c| c.mask_mut(at)) {
        let [x, y] = m.inside(p, place.size, t as f64);
        m.reshape(t, |all| all.push([x, y, 0.0, 0.0, 0.0, 0.0]));
    }
}

fn bend(ed: &mut Editor, i: usize) {
    let Some((id, at)) = ed.masking.on else { return };
    let Some(t) = ed.p.clip(id).map(|c| ed.head() - c.start) else { return };
    change(ed, (id, at), t, |m| {
        let size = [m.get("width", 0, t as f64), m.get("height", 0, t as f64)];
        let line = m.line;
        m.reshape(t, |all| Mask::bend(all, i, size, line));
    });
}

/// The path is drawn: closed when it is a surface, a line when it is a shape, gone when it is nothing.
pub fn finish(ed: &mut Editor) {
    finish_as(ed, true)
}

fn finish_as(ed: &mut Editor, line: bool) {
    let Some((id, at)) = ed.masking.on else { return };
    let p = ed.p.clone();
    let Some(c) = p.clip(id) else { return };
    let Some(m) = c.mask(at).filter(|m| m.open) else { return };
    let line = line && at.0 == SHAPE;
    let (own, enough) = (size(ed, c), m.path.len() > if line { 1 } else { 2 });
    ed.masking.points.clear();
    match enough {
        true if at.0 == SHAPE => change(ed, (id, at), 0, |m| (m.open, m.line) = (false, line)),
        true => ed.edit().clip_mut(id).and_then(|c| c.mask_mut(at)).into_iter().for_each(|m| m.close(own)),
        false => {
            if at.0 == SHAPE {
                ed.edit().delete(&[id].into(), false);
            } else {
                let c = ed.edit().clip_mut(id);
                c.and_then(|c| c.masks_mut(at.0)).into_iter().for_each(|all| all.retain(|m| m.id != at.1));
            }
            ed.masking.close();
        }
    }
}

fn pull(ed: &mut Editor, d: &mut Drag, (id, at): (Id, MaskAt), place: &Place, to: Pos2, (shift, free, alt): (bool, bool, bool)) {
    let base = ed.base.clone();
    let (chosen, every) = (ed.masking.points.clone(), ed.masking.every);
    // a point that was made by this very drag is not in the project before it
    let made = matches!(d.hold, Hold::Draw(_));
    let now = ed.p.clone();
    let from = if made { &now } else { &base };
    let Some((c, m)) = from.clip(id).and_then(|c| Some((c, c.mask(at)?))) else { return };
    // the picture of a shape changes its size with every move
    let place = &if at.0 == SHAPE && !made { Place::new(ed, from, c, at, place.v) } else { *place };
    let (t, size) = (d.t as f64, place.size);
    let (Some(a), Some(b)) = (place.find(d.from), place.find(to)) else { return };
    let (from, into) = (m.inside(a, size, t), m.inside(b, size, t));
    let mut by = [into[0] - from[0], into[1] - from[1]];
    let get = |key: &str, part: u8| m.get(key, part, t);
    let box_ = [get("width", 0), get("height", 0)];
    let mut new = m.clone();
    let mut change = |key: &str, part: u8, v: f32| new.put(key, part, d.t, v);
    match d.hold {
        // one chosen point is no reason to move only that one
        Hold::Move | Hold::Line(..) if chosen.len() < 2 => {
            let mut way = [b[0] - a[0], b[1] - a[1]];
            if shift {
                way[(way[0].abs() > way[1].abs()) as usize] = 0.0;
            }
            for i in 0..2 {
                let v = get("centre", i as u8) + way[i] / size[i];
                // the middle of the picture holds on a little
                let v = if v.abs() * size[i] * place.scale() < 6.0 && !free && way[i] != 0.0 { 0.0 } else { v };
                change("centre", i as u8, v);
            }
        }
        Hold::Move | Hold::Line(..) | Hold::Point(_) => {
            if shift {
                by[(by[0].abs() * box_[0] > by[1].abs() * box_[1]) as usize] = 0.0;
            }
            new.reshape_keys(d.t, every, |all| {
                for (_, p) in all.iter_mut().enumerate().filter(|(i, _)| chosen.contains(i)) {
                    (p[0], p[1]) = (p[0] + by[0], p[1] + by[1]);
                }
            });
        }
        Hold::Bend(i, out) => new.reshape_keys(d.t, every, |all| {
            let k = if out { 4 } else { 2 };
            let other = 6 - k;
            let was = all[i];
            (all[i][k], all[i][k + 1]) = (was[k] + by[0], was[k + 1] + by[1]);
            // two handles in one line stay in one line, unless Alt says otherwise
            let real = |k: usize, p: &[f32; 6]| vec2(p[k] * box_[0], p[k + 1] * box_[1]);
            let (one, two) = (real(k, &was), real(other, &was));
            let line = two.length() > 0.0 && one.normalized().dot(two.normalized()) < -0.999;
            if line && !alt {
                let far = -real(k, &all[i]).normalized() * two.length();
                (all[i][other], all[i][other + 1]) = (far.x / box_[0], far.y / box_[1]);
            }
        }),
        Hold::Draw(i) => new.reshape(d.t, |all| {
            if let Some(p) = all.get_mut(i) {
                let [x, y] = [into[0] - p[0], into[1] - p[1]];
                *p = [p[0], p[1], -x, -y, x, y];
            }
        }),
        Hold::Side(x, y) => {
            let [left, top, right, bottom] = m.bounds(t);
            let (wide, middle) = ([right - left, bottom - top], [(left + right) / 2.0, (top + bottom) / 2.0]);
            let side = [x as f32, y as f32];
            let even = x != 0 && y != 0 && (m.shape == Form::Rectangle) == shift;
            // what stays where it is: the other side, or with Alt the middle
            let part = if alt { 0.0 } else { 0.5 };
            let fix = [0, 1].map(|i| middle[i] - side[i] * wide[i] * part);
            let reach = wide.map(|w| (w * (0.5 + part)).max(1e-4));
            let mut k: [f32; 2] = std::array::from_fn(|i| 1.0 + by[i] * side[i] / reach[i]);
            if even {
                let long = [box_[0] * reach[0], box_[1] * reach[1]];
                let (dx, dy) = (long[0] * k[0], long[1] * k[1]);
                k = [(dx * long[0] + dy * long[1]) / (long[0] * long[0] + long[1] * long[1]).max(1e-9); 2];
            }
            let k = [0, 1].map(|i| (box_[i] * k[i]).max(0.01) / box_[i]);
            let middle = m.outside([0, 1].map(|i| fix[i] * (1.0 - k[i])), size, t);
            change("width", 0, box_[0] * k[0]);
            change("height", 0, box_[1] * k[1]);
            change("centre", 0, middle[0] / size[0]);
            change("centre", 1, middle[1] / size[1]);
        }
        Hold::Turn => {
            let mid = place.box_at(m, [0.0, 0.0]).to_vec2();
            d.turn += angle(mid, d.last.to_vec2(), to.to_vec2());
            d.last = to;
            let v = get("angle", 0) + d.turn;
            let near = (v / 90.0).round() * 90.0;
            let v = match () {
                _ if shift => (v / 15.0).round() * 15.0,
                _ if (v - near).abs() < 2.0 && !free => near,
                _ => v,
            };
            change("angle", 0, v);
        }
        Hold::Feather => {
            let way = (Handles::new(m, place).feather - Handles::new(m, place).turn).normalized();
            change("feather", 0, (get("feather", 0) + 2.0 * (to - d.from).dot(way) / place.scale()).max(0.0));
        }
        Hold::Round => {
            let short = box_[0].min(box_[1]).max(1e-4) / 2.0;
            let far = (by[0] * box_[0] + by[1] * box_[1]) / 2.0;
            change("round", 0, get("round", 0) + far / short);
        }
        Hold::Tail => (0..2).for_each(|i| change("tail", i as u8, get("tail", i as u8) + by[i])),
        Hold::Arc => new.reshape(d.t, |all| {
            let p = |i: usize| [all[i][0] * box_[0], all[i][1] * box_[1]];
            let (a, b) = (p(0), p(1));
            let mouse = [into[0] * box_[0], into[1] * box_[1]];
            let half = [0, 1].map(|i| (a[i] + b[i]) / 2.0);
            let way = [mouse[0] - half[0], mouse[1] - half[1]];
            // a straight line holds on a little
            let straight = vec2(way[0], way[1]).length() * place.scale() < 6.0 && !free;
            // the curve with one bend that goes through the mouse half way
            let top = [0, 1].map(|i| if straight { half[i] } else { half[i] + 2.0 * way[i] });
            for (i, k, from) in [(0, 4, a), (1, 2, b)] {
                for n in 0..2 {
                    all[i][k + n] = if straight { 0.0 } else { (top[n] - from[n]) * 2.0 / 3.0 / box_[n] };
                }
            }
        }),
        Hold::End(last) => new.reshape(d.t, |all| {
            let real = |x: f32, y: f32| vec2(x * box_[0], y * box_[1]);
            let end = all.len() - 1;
            let (moved, fix) = if last { (all[end], all[0]) } else { (all[0], all[end]) };
            let (fix, moved) = (real(fix[0], fix[1]), real(moved[0], moved[1]));
            let was = moved - fix;
            let mut way = real(into[0], into[1]) + (moved - real(from[0], from[1])) - fix;
            if shift {
                // on the canvas, however the clip is turned
                let turn = c.get(Param::Rotation, t);
                let angle = ((way.angle().to_degrees() + turn) / 15.0).round() * 15.0 - turn;
                way = Vec2::angled(angle.to_radians()) * way.length();
            }
            let long = was.length_sq().max(1e-9);
            let (cos, sin) = (was.dot(way) / long, (was.x * way.y - was.y * way.x) / long);
            let turned = |v: Vec2| [(v.x * cos - v.y * sin) / box_[0], (v.x * sin + v.y * cos) / box_[1]];
            for p in all {
                let at = turned(real(p[0], p[1]) - fix);
                let (one, two) = (turned(real(p[2], p[3])), turned(real(p[4], p[5])));
                *p = [at[0] + fix.x / box_[0], at[1] + fix.y / box_[1], one[0], one[1], two[0], two[1]];
            }
        }),
        Hold::Frame => {
            let frame = Rect::from_two_pos(d.from, to);
            let hit = (0..m.path.len()).filter(|i| frame.contains(place.box_at(m, [m.point(*i, t)[0], m.point(*i, t)[1]])));
            ed.masking.points = hit.chain(d.before.iter().copied()).collect();
            return;
        }
    }
    let put = |p: &mut Project| {
        let wide = p.w as f32 / p.h as f32;
        let Some(c) = p.clip_mut(id) else { return };
        if let Some(m) = c.mask_mut(at) {
            *m = new;
        }
        if at.0 == SHAPE {
            c.settle_outline(t, size, wide);
        }
    };
    if made { put(ed.edit()) } else { ed.redo_drag(put) }
}

impl Editor {
    /// Commands that mean the mask while one is worked on.
    pub fn mask_act(&mut self, a: Action) -> bool {
        if a == Action::Deselect
            && (self.tracing.pick.take().is_some()
                || self.pipette.take().is_some()
                || self.draw.tool.take().is_some()
                || self.layouts.open.take().is_some())
        {
            return true;
        }
        let Some((id, at)) = self.masking.on else {
            // the thing that is worked on is let go before its clip is
            return a == Action::Deselect
                && self.tracing.open.filter(|o| self.sel.contains(&o.0)).is_some()
                && self.tracing.open.take().is_some();
        };
        let p = self.p.clone();
        let Some(m) = p.clip(id).and_then(|c| c.mask(at)) else { return false };
        let of = Whole::of(self, at, m);
        if of == Whole::Clip {
            return false;
        }
        match a {
            Action::Deselect if of == Whole::Points && !m.open && self.masking.points.is_empty() => self.masking.pen = false,
            Action::Deselect if eframe::egui::Popup::is_any_open(&self.ctx) => return false,
            Action::Deselect if m.open => finish(self),
            Action::Deselect if !self.masking.points.is_empty() => self.masking.points.clear(),
            Action::Deselect => self.masking.close(),
            Action::SelectAll if m.shape == Form::Path && !m.open => self.masking.points = (0..m.path.len()).collect(),
            Action::Delete => {
                let gone = std::mem::take(&mut self.masking.points);
                let left = m.path.len() - gone.len().min(m.path.len());
                if of == Whole::Points {
                    if gone.is_empty() || left < 2 + !(m.line || m.open) as usize {
                        // without its line nothing is left of the clip
                        return false;
                    }
                    let mut i = 0;
                    let t = self.head() - p.clip(id).map_or(0, |c| c.start);
                    change(self, (id, at), t, |m| m.path.retain(|_| (!gone.contains(&i), i += 1).0));
                    return true;
                }
                let Some(all) = self.edit().clip_mut(id).and_then(|c| c.masks_mut(at.0)) else { return true };
                if gone.is_empty() || left < if m.open { 1 } else { 3 } {
                    // without a surface there is no mask
                    all.retain(|m| m.id != at.1);
                    self.masking.close();
                } else if let Some(m) = all.iter_mut().find(|m| m.id == at.1) {
                    let mut i = 0;
                    m.path.retain(|_| (!gone.contains(&i), i += 1).0);
                }
            }
            _ => return false,
        }
        true
    }
}

pub fn paint(ed: &mut Editor, v: View, area: Rect, ui: &Ui, painter: &Painter) -> bool {
    let Some((place, c, at)) = current(ed, v) else { return false };
    let m = c.mask(at).unwrap();
    let of = Whole::of(ed, at, m);
    let draw = |line: Vec<Pos2>, closed: bool, stroke: Stroke| {
        for s in [theme::edge(stroke.width), stroke] {
            painter.add(if closed { Shape::closed_line(line.clone(), s) } else { Shape::line(line.clone(), s) });
        }
    };
    for other in c.masks_of(at.0).iter().filter(|o| o.id != at.1 && !o.off && !o.open) {
        draw(place.outline(other), true, Stroke::new(1.0, theme::DIM));
    }
    // where it was and will be, to see how far to go
    if m.shape == Form::Path && !m.open && ed.rate == 0.0 {
        let keys = m.shape_keys();
        let (before, after) = (keys.iter().rev().find(|k| **k < place.t), keys.iter().find(|k| **k > place.t));
        for (key, faint) in [(before, 0.7), (after, 0.35)] {
            let Some(key) = key else { continue };
            // the shape of then in the place of now
            let mut then = m.clone();
            then.path.iter_mut().flatten().for_each(|a| *a = Anim { v: a.at(*key as f64), ..Default::default() });
            painter.extend(Shape::dashed_line(&closed(place.outline(&then)), Stroke::new(1.0, theme::KEY.gamma_multiply(faint)), 5.0, 4.0));
        }
    }
    let accent = Stroke::new(1.5, theme::accent());
    let t = place.t as f64;
    if of == Whole::Clip {
        if ed.rate != 0.0 {
            return false;
        }
        for (p, hold) in knobs(m, &place) {
            let edge = Stroke::new(1.0, theme::BACK);
            match hold {
                Hold::End(_) => _ = painter.rect(Rect::from_center_size(p, Vec2::splat(9.0)), 1.0, theme::TEXT, edge, StrokeKind::Middle),
                Hold::Side(x, _) => {
                    let way = (place.box_at(m, [0.5, 0.0]) - place.box_at(m, [-0.5, 0.0])).normalized();
                    let way = if x == 0 { way } else { way.rot90() } * 5.0;
                    painter.line_segment([p - way, p + way], Stroke::new(6.0, theme::BACK));
                    painter.line_segment([p - way, p + way], Stroke::new(4.0, theme::TEXT));
                }
                _ => _ = painter.circle(p, 4.5, theme::BACK, Stroke::new(1.5, theme::TEXT)),
            }
        }
        return false;
    }
    let mouse = ui.input(|i| i.pointer.hover_pos()).filter(|p| area.contains(*p));
    if m.open {
        // what is there, and the way to the mouse
        let n = m.path.len();
        let mut line: Vec<Pos2> = vec![];
        for i in 0..n.saturating_sub(1) {
            let s = segment(m, &place, i).map(|p| [p.x, p.y]);
            line.extend((0..=24).map(|k| Pos2::from(along(s, k as f32 / 24.0))));
        }
        draw(line, false, accent);
        if let Some(p) = mouse.filter(|_| n > 0 && ed.masking.drag.is_none()) {
            let [x, y, _, _, dx, dy] = m.point(n - 1, t);
            let s = [place.box_at(m, [x, y]), place.box_at(m, [x + dx, y + dy]), p, p].map(|p| [p.x, p.y]);
            draw((0..=24).map(|k| along(s, k as f32 / 24.0).into()).collect(), false, Stroke::new(1.0, theme::TEXT));
        }
    } else {
        draw(place.outline(m), !m.line, accent);
    }

    let edge = Stroke::new(1.0, theme::BACK);
    let knob = |p: Pos2| _ = painter.circle(p, 5.0, theme::TEXT, edge);
    let square = |p: Pos2, size: f32, on: bool| {
        let (fill, line) = if on { (theme::accent(), edge) } else { (theme::TEXT, edge) };
        painter.rect(Rect::from_center_size(p, Vec2::splat(size)), 1.0, fill, line, StrokeKind::Middle);
    };
    let playing = ed.rate != 0.0;
    if !m.open && of == Whole::Mask && ed.masking.points.is_empty() && !playing {
        let h = Handles::new(m, &place);
        let stick = |a: Pos2, b: Pos2| {
            for s in [theme::edge(1.0), Stroke::new(1.0, theme::TEXT)] {
                painter.line_segment([a, b], s);
            }
        };
        stick(h.root, h.turn);
        knob(h.turn);
        stick(h.bottom, h.feather);
        // the soft edge has a soft knob
        painter.circle(h.feather, 8.0, theme::TEXT.gamma_multiply(0.35), Stroke::NONE);
        painter.circle(h.feather, 3.5, theme::TEXT, edge);
        if let Some(c) = h.corners {
            if !matches!(m.shape, Form::Rectangle) {
                draw(c.to_vec(), true, Stroke::new(1.0, theme::TEXT.gamma_multiply(0.5)));
            }
            for i in 0..4 {
                square(c[i], 9.0, false);
                square(c[i].lerp(c[(i + 1) % 4], 0.5), 7.0, false);
            }
        }
        h.round.into_iter().for_each(|p| _ = painter.circle(p, 4.0, theme::BACK, Stroke::new(1.5, theme::TEXT)));
    }
    if m.shape == Form::Path && !playing {
        for i in 0..m.path.len() {
            let [x, y, a, b, c, d] = m.point(i, t);
            let p = place.box_at(m, [x, y]);
            let on = ed.masking.points.contains(&i);
            for [dx, dy] in [[a, b], [c, d]].into_iter().filter(|d| on && *d != [0.0; 2]) {
                let q = place.box_at(m, [x + dx, y + dy]);
                draw(vec![p, q], false, Stroke::new(1.0, theme::TEXT));
                painter.circle(q, 4.0, theme::TEXT, edge);
            }
            square(p, if i == 0 && m.open { 10.0 } else { 8.0 }, on);
        }
    }
    if let Some(d) = ed.masking.drag.as_ref().filter(|d| d.hold == Hold::Frame)
        && let Some(p) = mouse
    {
        let frame = Rect::from_two_pos(d.from, p);
        painter.rect(frame, 0.0, theme::TEXT.gamma_multiply(0.08), Stroke::new(1.0, theme::DIM), StrokeKind::Inside);
    }
    let hint = match (m.shape, m.open) {
        (Form::Path, true) if m.path.is_empty() => t!("Click for a corner, press and pull for a curve"),
        (Form::Path, true) if at.0 == SHAPE => t!("Enter or a double click ends the line, a click on the first point closes it"),
        (Form::Path, true) => t!("Click the first point or press Enter to close the shape"),
        (Form::Path, false) => t!("Click the line for a new point, double click a point to bend it"),
        _ => "",
    };
    if !playing {
        say(hint, area, painter);
    }
    true
}

/// what to do now, at the lower edge of the player
pub(super) fn say(hint: &str, area: Rect, painter: &Painter) {
    if !hint.is_empty() {
        let text = painter.layout_no_wrap(t!(hint).into(), theme::BODY, theme::TEXT);
        let spot = Align2::CENTER_BOTTOM.anchor_size(area.center_bottom() - vec2(0.0, 8.0), text.size() + vec2(16.0, 8.0));
        painter.rect_filled(spot, theme::ROUND, theme::PANEL.gamma_multiply(0.9));
        painter.galley(spot.min + vec2(8.0, 4.0), text, theme::TEXT);
    }
}
