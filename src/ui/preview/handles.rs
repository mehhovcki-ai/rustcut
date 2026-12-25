use crate::model::*;
use crate::render::{Renderer, outline};
use crate::ui::{Editor, theme};
use eframe::egui::{Color32, CursorIcon, Painter, PointerButton, Pos2, Rect, Response, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use std::collections::BTreeSet;

/// Where the canvas is on the screen. Everything here is counted in canvas pixels until it is painted.
#[derive(Clone, Copy)]
pub struct View {
    pub canvas: Rect,
    /// screen points per canvas pixel
    pub k: f32,
}

impl View {
    fn show(&self, p: Vec2) -> Pos2 {
        self.canvas.min + p * self.k
    }
    fn find(&self, p: Pos2) -> Vec2 {
        (p - self.canvas.min) / self.k
    }
}

/// a clip under the playhead: its corners, clockwise from the top left one
struct Seen {
    id: Id,
    natural: Vec2,
    lock: bool,
    quad: [Vec2; 4],
}

impl Seen {
    fn has(&self, p: Vec2) -> bool {
        let side = |i: usize| {
            let (a, b) = (self.quad[i], self.quad[(i + 1) % 4]);
            (b - a).rot90().dot(p - a)
        };
        let s = [side(0), side(1), side(2), side(3)];
        s.iter().all(|s| *s >= 0.0) || s.iter().all(|s| *s <= 0.0)
    }
    fn bounds(&self) -> Rect {
        Rect::from_points(&self.quad.map(|v| v.to_pos2()))
    }
}

/// all pictures and texts at `head`, bottom to top
fn seen(r: &mut Renderer, p: &Project, head: i64) -> Vec<Seen> {
    let mut out = vec![];
    for t in p.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hide) {
        let Some(c) = t.at(head).map(|i| &t.clips[i]) else { continue };
        if p.media_of(c).is_none_or(|m| m.video) && c.get(Param::Opacity, (head - c.start) as f64) > 0.01 {
            let natural = r.natural(p, c);
            let quad = outline(p, c, head, natural).map(|[x, y]| vec2(x * p.w as f32, y * p.h as f32));
            out.push(Seen { id: c.id, natural: natural.into(), lock: t.lock, quad });
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Grab {
    Move,
    Scale,
    Rotate,
    /// left, top, right, bottom
    Crop(usize),
    /// a keyframe of the position, by its time in the clip
    Key(i64),
}

pub struct Drag {
    grab: Grab,
    id: Id,
    from: Vec2,
    last: Vec2,
    /// degrees turned so far, it can be more than once around
    turn: f32,
    /// the playhead when it began
    head: i64,
    /// where the guides are while snapped, across and down
    snapped: [Option<f32>; 2],
}

/// The handles are for one clip at a time.
struct Handles {
    corners: [Pos2; 4],
    turn: Pos2,
    top: Pos2,
}

const SIDES: [Param; 4] = [Param::CropL, Param::CropT, Param::CropR, Param::CropB];

impl Handles {
    fn new(s: &Seen, v: View, area: Rect) -> Handles {
        let corners = s.quad.map(|q| v.show(q));
        let top = corners[0].lerp(corners[1], 0.5);
        let up = (top - corners[2].lerp(corners[3], 0.5)).normalized() * 26.0;
        // inside the picture when there is no room above it
        let turn = if area.shrink(8.0).contains(top + up) { top + up } else { top - up };
        Handles { corners, turn, top }
    }
    /// ends of the left, top, right and bottom edge
    fn edge(&self, side: usize) -> (Pos2, Pos2) {
        (self.corners[(side + 3) % 4], self.corners[side])
    }
    fn at(&self, p: Pos2, crop: bool, inside: bool) -> Option<Grab> {
        // leave room to move a small clip
        let short = (self.corners[1] - self.corners[0]).length().min((self.corners[3] - self.corners[0]).length());
        let reach = if inside { (short / 4.0).min(10.0) } else { 10.0 };
        if crop {
            let far = |side: usize| {
                let (a, b) = self.edge(side);
                let x = ((p - a).dot(b - a) / (b - a).length_sq().max(1.0)).clamp(0.0, 1.0);
                (a.lerp(b, x) - p).length()
            };
            let near = (0..4).min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap();
            return (far(near) < reach).then_some(Grab::Crop(near));
        }
        if self.turn.distance(p) < 10.0 {
            return Some(Grab::Rotate);
        }
        self.corners.iter().any(|c| c.distance(p) < reach).then_some(Grab::Scale)
    }
}

/// The new values of clip `c` when the mouse went `from` .. `to` in canvas pixels.
pub(super) fn dragged(c: &Clip, t: f64, grab: Grab, natural: Vec2, canvas: Vec2, from: Vec2, to: Vec2, turn: f32) -> Vec<(Param, f32)> {
    let g = |p| c.get(p, t);
    let anchor = anchor(c, t, natural, canvas);
    let mut out = match grab {
        Grab::Move | Grab::Key(_) => {
            vec![(Param::X, g(Param::X) + (to.x - from.x) / canvas.x), (Param::Y, g(Param::Y) + (to.y - from.y) / canvas.y)]
        }
        Grab::Rotate => vec![(Param::Rotation, g(Param::Rotation) + turn)],
        Grab::Scale => {
            // distance from the anchor, along the line to the corner
            let d = from - anchor;
            vec![(Param::Scale, g(Param::Scale) * (to - anchor).dot(d) / d.length_sq().max(1.0))]
        }
        Grab::Crop(side) => {
            let along = Vec2::angled(g(Param::Rotation).to_radians() + if side % 2 == 0 { 0.0 } else { std::f32::consts::FRAC_PI_2 });
            let size = g(Param::Scale) * if side % 2 == 0 { natural.x } else { natural.y };
            let d = (to - from).dot(along) / size.max(1.0) * if side < 2 { 1.0 } else { -1.0 };
            let room = 0.99 - g(SIDES[(side + 2) % 4]);
            vec![(SIDES[side], (g(SIDES[side]) + d).min(room))]
        }
    };
    for (p, v) in &mut out {
        *v = v.clamp(p.info().min, p.info().max);
    }
    out
}

/// where the anchor of the clip is on the canvas
fn anchor(c: &Clip, t: f64, natural: Vec2, canvas: Vec2) -> Vec2 {
    let g = |p| c.get(p, t);
    canvas * (vec2(0.5, 0.5) + vec2(g(Param::X), g(Param::Y))) + natural * vec2(g(Param::AnchorX), g(Param::AnchorY)) / 2.0
}

/// times of the keyframes of the position
pub(super) fn stops(c: &Clip) -> BTreeSet<i64> {
    [Param::X, Param::Y].iter().filter_map(|p| c.params.get(p)).flat_map(|a| &a.keys).map(|k| k.t).collect()
}

/// the smallest way that brings one of `ours` onto one of `lines`, and that line
pub(super) fn snap(ours: [f32; 3], lines: &[f32], reach: f32) -> Option<(f32, f32)> {
    let all = lines.iter().flat_map(|l| ours.map(|o| (l - o, *l)));
    all.filter(|(d, _)| d.abs() <= reach).min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
}

/// degrees from `a` to `b` around `m`, the short way
pub(super) fn angle(m: Vec2, a: Vec2, b: Vec2) -> f32 {
    let (a, b) = (a - m, b - m);
    a.rot90().dot(b).atan2(a.dot(b)).to_degrees() * -1.0
}

/// the one selected clip that gets handles
fn sole<'a>(ed: &Editor, seen: &'a [Seen]) -> Option<&'a Seen> {
    let sel = ed.selected();
    let mut some = seen.iter().filter(|s| !s.lock && sel.contains(&s.id));
    some.next().filter(|_| some.next().is_none())
}

/// Selecting and dragging in the picture. Returns true for a double click beside every clip.
pub fn edit(ed: &mut Editor, drag: &mut Option<Drag>, r: &Response, v: View, ui: &Ui) -> bool {
    let head = ed.head();
    let p = ed.p.clone();
    let seen = seen(&mut ed.renderer, &p, head);
    let top = |at: Pos2| seen.iter().rev().find(|s| !s.lock && s.has(v.find(at)));
    let grab = |ed: &Editor, at: Pos2, alt: bool| {
        let s = sole(ed, &seen).filter(|_| ed.rate == 0.0)?;
        let h = Handles::new(s, v, r.rect).at(at, alt, s.has(v.find(at))).or_else(|| {
            let c = p.clip(s.id).filter(|_| !alt)?;
            let canvas = vec2(p.w as f32, p.h as f32);
            let near = |t: &i64| v.show(anchor(c, *t as f64, s.natural, canvas)).distance(at) < 7.0;
            stops(c).into_iter().find(near).map(Grab::Key)
        });
        Some((h?, s.id))
    };
    let (keys, press) = ui.input(|i| (i.modifiers, i.pointer.press_origin()));

    if r.is_pointer_button_down_on() {
        // a drag leaves the text field alone, and ctrl+z would still go there
        ui.memory_mut(|m| m.focused().map(|id| m.surrender_focus(id)));
    }
    if r.drag_started_by(PointerButton::Primary)
        && let Some(at) = press
        && let Some((grab, id)) = grab(ed, at, keys.alt).or_else(|| Some((Grab::Move, top(at)?.id)))
    {
        if !ed.selected().contains(&id) {
            ed.sel = [id].into();
        }
        if ed.rate != 0.0 {
            ed.play(0.0);
        }
        let from = v.find(at);
        *drag = Some(Drag { grab, id, from, last: from, turn: 0.0, head: ed.head(), snapped: [None; 2] });
    }
    if !r.dragged_by(PointerButton::Primary) {
        *drag = None;
    }
    if let (Some(d), Some(at)) = (drag.as_mut(), r.interact_pointer_pos()) {
        pull(ed, d, v, v.find(at), keys.shift, keys.command);
    }

    let mut beside = false;
    if r.clicked_by(PointerButton::Primary)
        && let Some(at) = r.interact_pointer_pos()
    {
        match top(at).map(|s| s.id) {
            Some(id) if keys.shift || keys.command => {
                if !ed.sel.remove(&id) {
                    ed.sel.insert(id);
                }
            }
            Some(id) => {
                ed.sel = [id].into();
                ed.focus_text |= r.double_clicked() && matches!(p.clip(id), Some(Clip { kind: Kind::Text(_), .. }));
            }
            None => {
                ed.sel.clear();
                beside = r.double_clicked();
            }
        }
    }

    let what = drag.as_ref().map(|d| (d.grab, d.id)).or_else(|| {
        let at = r.hover_pos()?;
        grab(ed, at, keys.alt).or_else(|| Some((Grab::Move, top(at).filter(|s| ed.sel.contains(&s.id))?.id)))
    });
    if let Some((grab, id)) = what
        && let Some(s) = seen.iter().find(|s| s.id == id)
    {
        let middle = (s.quad[0] + s.quad[2]) / 2.0;
        ui.ctx().set_cursor_icon(match grab {
            Grab::Move | Grab::Key(_) => CursorIcon::Move,
            Grab::Rotate if drag.is_some() => CursorIcon::Grabbing,
            Grab::Rotate => CursorIcon::Grab,
            Grab::Scale => arrow(ui.input(|i| i.pointer.latest_pos()).map_or(Vec2::X, |p| v.find(p) - middle)),
            Grab::Crop(side) => arrow((s.quad[side] + s.quad[(side + 3) % 4]) / 2.0 - middle),
        });
    }
    beside
}

/// the double arrow closest to a direction
fn arrow(d: Vec2) -> CursorIcon {
    let i = (d.angle().to_degrees() / 45.0).round() as i32;
    [CursorIcon::ResizeHorizontal, CursorIcon::ResizeNwSe, CursorIcon::ResizeVertical, CursorIcon::ResizeNeSw][i.rem_euclid(4) as usize]
}

fn pull(ed: &mut Editor, d: &mut Drag, v: View, mut to: Vec2, shift: bool, free: bool) {
    let base = ed.base.clone();
    let Some(c) = base.clip(d.id) else { return };
    let canvas = vec2(base.w as f32, base.h as f32);
    let natural: Vec2 = ed.renderer.natural(&base, c).into();
    let at = if let Grab::Key(t) = d.grab { t } else { d.head - c.start };
    let t = at as f64;
    let sel = ed.selected();
    let seen = seen(&mut ed.renderer, &base, d.head);
    d.snapped = [None; 2];
    match d.grab {
        Grab::Move => {
            let way = to - d.from;
            let across = way.x.abs() >= way.y.abs();
            if shift {
                to = d.from + if across { vec2(way.x, 0.0) } else { vec2(0.0, way.y) };
            }
            if let Some(me) = seen.iter().find(|s| s.id == d.id).filter(|_| !free) {
                let b = me.bounds().translate(to - d.from);
                let others: Vec<Pos2> = seen.iter().filter(|s| !sel.contains(&s.id)).map(|s| s.bounds().center()).collect();
                for (i, on) in [!shift || across, !shift || !across].into_iter().enumerate().filter(|x| x.1) {
                    let _ = on;
                    let lines: Vec<f32> = [0.0, canvas[i] / 2.0, canvas[i]].into_iter().chain(others.iter().map(|o| o[i])).collect();
                    if let Some((by, line)) = snap([b.min[i], b.center()[i], b.max[i]], &lines, 6.0 / v.k) {
                        to[i] += by;
                        d.snapped[i] = Some(line);
                    }
                }
            }
        }
        Grab::Rotate => {
            let anchor = anchor(c, t, natural, canvas);
            d.turn += angle(anchor, d.last, to);
            d.last = to;
        }
        Grab::Key(_) if shift => {
            let way = to - d.from;
            to = d.from + if way.x.abs() >= way.y.abs() { vec2(way.x, 0.0) } else { vec2(0.0, way.y) };
        }
        _ => {}
    }
    let mut turn = d.turn;
    if shift {
        let was = c.get(Param::Rotation, t);
        turn = ((was + turn) / 15.0).round() * 15.0 - was;
    }
    let ids: Vec<Id> =
        if d.grab == Grab::Move { seen.iter().filter(|s| !s.lock && sel.contains(&s.id)).map(|s| s.id).collect() } else { vec![d.id] };
    ed.redo_drag(|p| {
        for id in ids {
            let Some(c) = p.clip_mut(id) else { continue };
            let t = if c.id == d.id { at } else { d.head - c.start };
            for (param, value) in dragged(c, t as f64, d.grab, natural, canvas, d.from, to, turn) {
                c.anim(param).set(t, value);
            }
        }
    });
}

pub fn paint(ed: &mut Editor, drag: &Option<Drag>, v: View, area: Rect, ui: &Ui, painter: &Painter) {
    let p = ed.p.clone();
    let head = ed.head();
    let seen = seen(&mut ed.renderer, &p, head);
    let sel = ed.selected();
    let line = Stroke::new(1.5, theme::ACCENT);
    for s in seen.iter().filter(|s| sel.contains(&s.id)) {
        for line in [theme::edge(line.width), line] {
            painter.add(Shape::closed_line(s.quad.map(|q| v.show(q)).to_vec(), line));
        }
    }
    if let Some(d) = drag {
        let line = Stroke::new(1.0, theme::KEY);
        if let Some(x) = d.snapped[0] {
            painter.vline(v.show(vec2(x, 0.0)).x, v.canvas.y_range(), line);
        }
        if let Some(y) = d.snapped[1] {
            painter.hline(v.canvas.x_range(), v.show(vec2(0.0, y)).y, line);
        }
        if d.grab == Grab::Move {
            return;
        }
    }
    let Some(s) = sole(ed, &seen).filter(|_| ed.rate == 0.0) else { return };
    let h = Handles::new(s, v, area);
    let edge = Stroke::new(1.0, theme::BACK);
    if let Some(c) = p.clip(s.id)
        && !stops(c).is_empty()
    {
        path(c, s.natural, vec2(p.w as f32, p.h as f32), v, painter);
    }
    let cropping = drag.as_ref().map_or(ui.input(|i| i.modifiers.alt), |d| matches!(d.grab, Grab::Crop(_)));
    if cropping {
        for side in 0..4 {
            let (a, b) = h.edge(side);
            let (m, d) = (a.lerp(b, 0.5), (b - a).normalized() * ((b - a).length() / 6.0).min(14.0));
            painter.line_segment([m - d, m + d], Stroke::new(6.0, theme::BACK));
            painter.line_segment([m - d, m + d], Stroke::new(4.0, theme::TEXT));
        }
        return;
    }
    painter.line_segment([h.top, h.turn], line);
    painter.circle(h.turn, 5.0, theme::TEXT, edge);
    for c in h.corners {
        painter.rect(Rect::from_center_size(c, Vec2::splat(9.0)), 1.0, theme::TEXT, edge, StrokeKind::Middle);
    }
}

/// The way the clip goes: a dot for every frame, so close dots are slow, and a square for every keyframe.
fn path(c: &Clip, natural: Vec2, canvas: Vec2, v: View, painter: &Painter) {
    let at = |t: i64| v.show(anchor(c, t as f64, natural, canvas));
    let stops = stops(c);
    // after the last keyframe it can go on or repeat
    let (from, to) = (stops.first().copied().unwrap_or(0).max(0), c.len - 1);
    let mut last = None;
    // very long ways get fewer dots, nobody can tell thousands apart
    for t in (from..=to).step_by((to - from).max(0) as usize / 2000 + 1) {
        let p = at(t);
        // the clip stands still here
        if last != Some(p) {
            painter.circle(p, 1.5, theme::TEXT, Stroke::new(0.5, theme::BACK));
        }
        last = Some(p);
    }
    for t in stops {
        painter.rect(Rect::from_center_size(at(t), Vec2::splat(8.0)), 0.0, theme::KEY, Stroke::new(1.0, theme::BACK), StrokeKind::Middle);
    }
}

/// guides that help to place things, chosen in the bar below
pub fn overlays(o: super::Overlay, canvas: Rect, painter: &Painter) {
    let line = |a: f32| Stroke::new(1.0, theme::TEXT.gamma_multiply(a));
    let part = |x: f32, y: f32| canvas.min + canvas.size() * vec2(x, y);
    if o.tall {
        let (w, h) = (canvas.width(), canvas.height());
        let r = Rect::from_center_size(canvas.center(), vec2(w.min(h * 9.0 / 16.0), h.min(w * 16.0 / 9.0)));
        let shade: Color32 = theme::BACK.gamma_multiply(0.6);
        for side in [
            Rect::from_min_max(canvas.min, pos2(r.min.x, canvas.max.y)),
            Rect::from_min_max(pos2(r.max.x, canvas.min.y), canvas.max),
            Rect::from_min_max(canvas.min, pos2(canvas.max.x, r.min.y)),
            Rect::from_min_max(pos2(canvas.min.x, r.max.y), canvas.max),
        ] {
            painter.rect_filled(side, 0.0, shade);
        }
        painter.rect_stroke(r, 0.0, line(0.6), StrokeKind::Middle);
    }
    if o.thirds {
        for i in [1.0 / 3.0, 2.0 / 3.0] {
            painter.vline(part(i, 0.0).x, canvas.y_range(), line(0.45));
            painter.hline(canvas.x_range(), part(0.0, i).y, line(0.45));
        }
    }
    if o.safe {
        // SMPTE ST 2046-1: action inside 93%, titles inside 90%
        for (size, a) in [(0.93, 0.35), (0.9, 0.7)] {
            painter.rect_stroke(Rect::from_center_size(canvas.center(), canvas.size() * size), 0.0, line(a), StrokeKind::Middle);
        }
    }
}
