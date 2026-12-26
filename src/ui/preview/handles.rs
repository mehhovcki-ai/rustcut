use super::space::{Deep, Hold};
use crate::model::*;
use crate::render::{Leads, Renderer, Uniform, carry, carry_in_space, eye, outline, own, place, placed, room_around};
use crate::ui::inspector::effects::point;
use crate::ui::inspector::place::{lock, unstretch};
use crate::ui::inspector::text::is_emoji;
use crate::ui::{Editor, layouts, theme};
use eframe::egui::epaint::Vertex;
use eframe::egui::{
    Color32, CursorIcon, Mesh, Painter, PointerButton, Pos2, Rect, Response, Shape, Stroke, StrokeKind, TextureId, Ui, Vec2, pos2, vec2,
};
use std::collections::BTreeSet;

/// Where the canvas is on the screen. Everything here is counted in canvas pixels until it is painted.
#[derive(Clone, Copy)]
pub struct View {
    pub canvas: Rect,
    /// screen points per canvas pixel
    pub k: f32,
    /// the frame it shows
    pub head: i64,
    /// Clicks choose a clip. Not in the small picture of the details, which is only about the selected ones.
    pub pick: bool,
}

impl View {
    pub fn show(&self, p: Vec2) -> Pos2 {
        self.canvas.min + p * self.k
    }
    pub fn find(&self, p: Pos2) -> Vec2 {
        (p - self.canvas.min) / self.k
    }
}

/// a clip under the playhead: its corners, clockwise from the top left one
struct Seen {
    id: Id,
    natural: Vec2,
    lock: bool,
    /// lies over everything without being seen, so a click does not mean it
    adjust: bool,
    /// a line has its ends to be pulled at, and no box around it
    line: bool,
    quad: [Vec2; 4],
    /// the clips it follows
    leads: Leads,
    /// a controller, which only the handles show
    hidden: bool,
    /// for what stands in space
    deep: Option<Deep>,
}

impl Seen {
    /// a camera and a light have no edges
    fn unboxed(&self, p: &Project) -> bool {
        p.clip(self.id).is_some_and(|c| c.camera().is_some() || c.light().is_some())
    }
    fn has(&self, p: Vec2, v: View) -> bool {
        // a thin line can be held a little beside it
        let quad = if self.line { self.wide(5.0 / v.k) } else { self.quad };
        let side = |i: usize| {
            let (a, b) = (quad[i], quad[(i + 1) % 4]);
            (b - a).rot90().dot(p - a)
        };
        let s = [side(0), side(1), side(2), side(3)];
        s.iter().all(|s| *s >= 0.0) || s.iter().all(|s| *s <= 0.0)
    }
    fn wide(&self, by: f32) -> [Vec2; 4] {
        let [a, b, _, d] = self.quad;
        let (x, y) = ((b - a).normalized() * by, (d - a).normalized() * by);
        let [p, q, r, s] = self.quad;
        [p - x - y, q + x - y, r + x + y, s - x + y]
    }
    fn bounds(&self) -> Rect {
        Rect::from_points(&self.quad.map(|v| v.to_pos2()))
    }
}

/// all pictures and texts at `head`, bottom to top
fn seen(r: &mut Renderer, p: &Project, v: View) -> Vec<Seen> {
    let head = v.head;
    let mut out = vec![];
    for t in p.tracks.iter().filter(|t| t.kind == TrackKind::Video && !(t.hide && v.pick)) {
        let Some(c) = t.at(head).map(|i| &t.clips[i]).filter(|c| !(c.off && v.pick)) else { continue };
        if p.media_of(c).is_none_or(|m| m.video) && (!v.pick || c.get(Param::Opacity, (head - c.start) as f64) > 0.01) {
            let natural = r.natural(p, c);
            let leads = r.leads(p, c);
            // to know where it stands one has to know its own size too
            let deep = c.space.and_then(|_| Deep::new(p, c, head, natural, &r.leads_with(p, c, Some(c.family()))));
            let quad = outline(p, c, head, natural, &leads).map(|[x, y]| vec2(x * p.w as f32, y * p.h as f32));
            out.push(Seen {
                id: c.id,
                natural: natural.into(),
                lock: t.lock,
                // and a camera is not in the picture it makes
                adjust: c.kind == Kind::Adjust || c.camera().is_some(),
                line: c.shape().and_then(|s| s.outline()).is_some_and(|m| m.aims((head - c.start) as f64)),
                quad,
                leads,
                hidden: c.kind == Kind::Controller || c.light().is_some(),
                deep,
            });
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Grab {
    Move,
    Scale,
    /// one direction alone, by its left, top, right or bottom side
    Stretch(usize),
    Rotate,
    /// left, top, right, bottom
    Crop(usize),
    /// a keyframe of the position, by its time in the clip
    Key(i64),
    /// a point of an effect, its x
    Point(Slot),
    /// an arrow or a ring of something in space
    Deep(Hold),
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
    /// the clip it changes places with when it is let go
    swap: Option<Id>,
    /// the movement so far when it is being recorded: frames of the timeline and what the drag said there
    seen: Option<Vec<(i64, Vec<(Param, f32)>)>>,
}

impl Drag {
    pub fn recording(&self) -> bool {
        self.seen.is_some()
    }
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
        // the small picture has no room for it, there is a dial next to it
        let turn = if !v.pick {
            Pos2::new(-1e4, -1e4)
        } else if area.shrink(8.0).contains(top + up) {
            top + up
        } else {
            top - up
        };
        Handles { corners, turn, top }
    }
    /// ends of the left, top, right and bottom edge
    fn edge(&self, side: usize) -> (Pos2, Pos2) {
        (self.corners[(side + 3) % 4], self.corners[side])
    }
    /// a side that can be pulled
    fn bar(&self, side: usize, painter: &Painter) {
        let ((a, b), m) = (self.edge(side), self.middle(side));
        let d = (b - a).normalized() * ((b - a).length() / 6.0).min(14.0);
        painter.line_segment([m - d, m + d], Stroke::new(6.0, theme::BACK));
        painter.line_segment([m - d, m + d], Stroke::new(4.0, theme::TEXT));
    }
    /// the middle of a side
    fn middle(&self, side: usize) -> Pos2 {
        let (a, b) = self.edge(side);
        a.lerp(b, 0.5)
    }
    /// The sides with a dot in their middle, not when it would lie on the others. A text has none above and below, there it only
    /// gets longer lines.
    fn dots(&self, text: bool) -> impl Iterator<Item = usize> {
        let long = [0, 1].map(|side| (self.edge(side).1 - self.edge(side).0).length());
        (0..4).filter(move |side| long[side % 2] >= 40.0 && long[1 - side % 2] >= 24.0 && !(text && side % 2 == 1))
    }
    fn at(&self, p: Pos2, crop: bool, dots: Option<bool>, inside: bool) -> Option<Grab> {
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
        if self.corners.iter().any(|c| c.distance(p) < reach) {
            return Some(Grab::Scale);
        }
        // smaller than the corners, a clip is also moved by its edge
        dots.and_then(|text| self.dots(text).find(|side| self.middle(*side).distance(p) < reach.min(8.0))).map(Grab::Stretch)
    }
}

/// The new values of clip `c` when the mouse went `from` .. `to` in canvas pixels.
pub(super) fn dragged(c: &Clip, t: f64, grab: Grab, natural: Vec2, canvas: Vec2, from: Vec2, to: Vec2, turn: f32) -> Vec<(Param, f32)> {
    let g = |p| c.get(p, t);
    let anchor = anchor(c, t, natural, canvas);
    // stretching and cropping go along the axes of the clip, not of the canvas
    let along = |side: usize| Vec2::angled(g(Param::Rotation).to_radians() + if side % 2 == 0 { 0.0 } else { std::f32::consts::FRAC_PI_2 });
    let mut out = match grab {
        Grab::Move | Grab::Key(_) => {
            vec![(Param::X, g(Param::X) + (to.x - from.x) / canvas.x), (Param::Y, g(Param::Y) + (to.y - from.y) / canvas.y)]
        }
        Grab::Rotate => vec![(Param::Rotation, g(Param::Rotation) + turn)],
        // not about the place of the clip, see `pull`
        Grab::Point(_) | Grab::Deep(_) => vec![],
        Grab::Scale => {
            // distance from the anchor, along the line to the corner
            let d = from - anchor;
            vec![(Param::Scale, g(Param::Scale) * (to - anchor).dot(d) / d.length_sq().max(1.0))]
        }
        Grab::Stretch(side) => {
            let (way, p) = (along(side), if side % 2 == 0 { Param::Width } else { Param::Height });
            let far = (from - anchor).dot(way);
            // a side the anchor lies on goes nowhere
            let k = if far.abs() < 1.0 { 1.0 } else { (to - anchor).dot(way) / far };
            vec![(p, g(p) * k)]
        }
        Grab::Crop(side) => {
            let along = along(side);
            let size = c.scales(t)[side % 2] * if side % 2 == 0 { natural.x } else { natural.y };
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

/// the same as one sees it, when it follows another clip or stands in space
fn goes(p: &Project, c: &Clip, t: f64, natural: Vec2, canvas: Vec2, leads: &Leads) -> Vec2 {
    if c.space.is_some() {
        let frame = c.start as f64 + t;
        let at = own(c, t, natural.into(), canvas.into());
        let at = carry_in_space(p, c, natural.into(), frame, leads).map_or(at, |m| m.of(at)).axis(3);
        let ([x, y], _) = eye(p, frame, canvas.into(), leads).see(at);
        return vec2(x as f32, y as f32);
    }
    let at = anchor(c, t, natural, canvas);
    carry(p, c, natural.into(), c.start as f64 + t, leads).map_or(at, |m| m.apply(at.into()).into())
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
pub fn angle(m: Vec2, a: Vec2, b: Vec2) -> f32 {
    let (a, b) = (a - m, b - m);
    a.rot90().dot(b).atan2(a.dot(b)).to_degrees() * -1.0
}

/// points of effects that are open in the details, on the screen
fn points(ed: &Editor, p: &Project, s: &Seen, v: View) -> Vec<(Pos2, Slot)> {
    let Some(c) = p.clip(s.id) else { return vec![] };
    let u = placed(p, c, v.head, s.natural.into(), &s.leads);
    let mine = ed.points.iter().filter(|x| x.0 == s.id);
    mine.filter_map(|(_, slot)| Some((v.show(point(p, c, &u, *slot, (v.head - c.start) as f64)?), *slot))).collect()
}

/// the one selected clip that gets handles
fn sole<'a>(ed: &Editor, seen: &'a [Seen]) -> Option<&'a Seen> {
    let sel = ed.selected();
    let mut some = seen.iter().filter(|s| !s.lock && sel.contains(&s.id));
    some.next().filter(|_| some.next().is_none())
}

/// Selecting and dragging in the picture. Returns true for a double click beside every clip.
pub fn edit(ed: &mut Editor, drag: &mut Option<Drag>, r: &Response, v: View, ui: &Ui) -> bool {
    let p = ed.p.clone();
    let seen = seen(&mut ed.renderer, &p, v);
    let mine = ed.selected();
    let top = |at: Pos2| seen.iter().rev().find(|s| !s.lock && (v.pick && !s.adjust || mine.contains(&s.id)) && s.has(v.find(at), v));
    let grab = |ed: &Editor, at: Pos2, alt: bool| {
        let s = sole(ed, &seen).filter(|_| ed.rate == 0.0)?;
        if v.pick
            && let Some((_, slot)) = points(ed, &p, s, v).into_iter().find(|x| x.0.distance(at) < 10.0)
        {
            return Some((Grab::Point(slot), s.id));
        }
        let alt = alt || ed.cropping && v.pick;
        if let Some(h) = s.deep.as_ref().filter(|_| v.pick && !alt && !ed.capture).and_then(|d| d.at(at, v)) {
            return Some((Grab::Deep(h), s.id));
        }
        let own =
            Some(Handles::new(s, v, r.rect)).filter(|_| (!s.line || alt || !v.pick) && p.clip(s.id).is_some_and(|c| c.light().is_none()));
        let h = own.and_then(|h| h.at(at, alt, p.clip(s.id).and_then(dotted), s.has(v.find(at), v))).or_else(|| {
            let c = p.clip(s.id).filter(|_| !alt)?;
            let canvas = vec2(p.w as f32, p.h as f32);
            let near = |t: &i64| v.show(goes(&p, c, *t as f64, s.natural, canvas, &s.leads)).distance(at) < 7.0;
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
        let capture = ed.capture && v.pick && matches!(grab, Grab::Move | Grab::Scale | Grab::Rotate);
        let under = p.clip(id).is_some_and(|c| (c.start..c.end() - 1).contains(&ed.head()));
        let seen = (capture && under).then(Vec::new);
        if seen.is_none() && ed.rate != 0.0 {
            ed.play(0.0);
        }
        if let (Grab::Stretch(_), Some(false)) = (grab, p.clip(id).and_then(dotted)) {
            // the panel shows what is happening
            ui.data_mut(|d| d.insert_temp(lock(id), true));
        }
        let from = v.find(at);
        let head = if v.pick { ed.head() } else { v.head };
        *drag = Some(Drag { grab, id, from, last: from, turn: 0.0, head, snapped: [None; 2], swap: None, seen });
        if capture && under && ed.rate <= 0.0 {
            ed.play_along();
        }
    }
    if let Some(d) = drag.as_ref().filter(|d| d.recording()) {
        // stopped, around the loop, or past the end of the clip
        let end = ed.base.clip(d.id).map_or(0, |c| c.end());
        let last = d.seen.iter().flatten().last().map_or(d.head, |s| s.0);
        let over = ed.rate <= 0.0 || ed.head() >= end || ed.head() < last;
        if over || !r.dragged_by(PointerButton::Primary) {
            let d = drag.take().unwrap();
            let from = d.head;
            written(ed, d);
            // back to where it began, to look at it. One movement at a time, or the next plain drag would replace it
            ed.play(0.0);
            ed.seek(from);
            ed.capture = false;
            return false;
        }
    }
    if !r.dragged_by(PointerButton::Primary)
        && let Some(d) = drag.take()
        && let Some(other) = d.swap
    {
        ed.redo_drag(|p| _ = layouts::swap(p, [d.id, other], d.head));
    }
    if let (Some(d), Some(at)) = (drag.as_mut(), r.interact_pointer_pos()) {
        // a guide that catches the clip would be a jerk in a recorded movement
        let free = keys.command || d.recording();
        pull(ed, d, v, v.find(at), keys.shift, free);
        let alone = v.pick && d.grab == Grab::Move && !free && mine.len() == 1;
        d.swap = alone.then(|| layouts::partner(&ed.base, d.id, d.head, v.find(at))).flatten();
    }

    let dot = r.interact_pointer_pos().filter(|_| r.clicked_by(PointerButton::Primary) && !keys.shift && !keys.command);
    if let Some((Grab::Stretch(_), id)) = dot.and_then(|at| grab(ed, at, keys.alt)) {
        // twice on a dot is the way back, and once is no click on what lies there
        match p.clip(id).and_then(dotted) {
            _ if !r.double_clicked() => {}
            Some(true) => {
                if let Some(Clip { kind: Kind::Text(s), .. }) = ed.edit().clip_mut(id) {
                    s.wide = None;
                }
            }
            _ => unstretch(ed, ui, &[id].into()),
        }
        return false;
    }

    let mut beside = false;
    if v.pick
        && r.clicked_by(PointerButton::Primary)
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
            Grab::Move | Grab::Key(_) | Grab::Point(_) | Grab::Deep(_) => CursorIcon::Move,
            Grab::Rotate if drag.is_some() => CursorIcon::Grabbing,
            Grab::Rotate => CursorIcon::Grab,
            Grab::Scale => arrow(ui.input(|i| i.pointer.latest_pos()).map_or(Vec2::X, |p| v.find(p) - middle)),
            Grab::Crop(side) | Grab::Stretch(side) => arrow((s.quad[side] + s.quad[(side + 3) % 4]) / 2.0 - middle),
        });
    }
    beside
}

/// None for what has no dots at its sides, true for a text, whose lines get longer there
fn dotted(c: &Clip) -> Option<bool> {
    let text = matches!(c.kind, Kind::Text(_)) && !is_emoji(c);
    (c.kind != Kind::Controller).then_some(text)
}

/// How long the lines of a text get when its picture, `natural` large, becomes `k` times as wide.
pub(super) fn lines_of(s: &TextStyle, natural: Vec2, canvas: Vec2, k: f32) -> f32 {
    // as large as `Renderer::natural` has it
    let around = room_around(s, 540.0).0 as f32 * canvas.y / 540.0;
    let mut wide = natural.x * k - 2.0 * around;
    if k >= 1.0 && s.wide.is_none() {
        // Letters need a little more room than one sees. Wider must never break a line that was whole
        wide = wide.max(natural.x - 2.0 * around + s.size * canvas.y / 1080.0 * 0.15);
    }
    (wide / canvas.x).clamp(LINES_FROM, LINES_TO)
}

/// the double arrow closest to a direction
pub(super) fn arrow(d: Vec2) -> CursorIcon {
    let i = (d.angle().to_degrees() / 45.0).round() as i32;
    [CursorIcon::ResizeHorizontal, CursorIcon::ResizeNwSe, CursorIcon::ResizeVertical, CursorIcon::ResizeNeSw][i.rem_euclid(4) as usize]
}

fn pull(ed: &mut Editor, d: &mut Drag, v: View, mut to: Vec2, shift: bool, free: bool) {
    let base = ed.base.clone();
    let Some(c) = base.clip(d.id) else { return };
    // the edges of a crop are where the clip is seen, everything else changes its own numbers
    let leads = ed.renderer.leads(&base, c);
    let live = leads.live(&base, c, (d.head - c.start) as f64);
    let c = if matches!(d.grab, Grab::Crop(_) | Grab::Stretch(_)) { &*live } else { c };
    let canvas = vec2(base.w as f32, base.h as f32);
    let natural: Vec2 = ed.renderer.natural(&base, c).into();
    let at = if let Grab::Key(t) = d.grab { t } else { d.head - c.start };
    let t = at as f64;
    if let Grab::Point(Slot::Effect(id, value, _)) = d.grab {
        let Some(to) = placed(&base, c, d.head, natural.into(), &leads).find(to.x, to.y) else { return };
        // without what takes the effect along
        let to = base.before_going(c, c.effect(id).and_then(|e| e.stick.as_ref()), to.map(|v| v - 0.5), t).map(|v| v + 0.5);
        ed.redo_drag(|p| {
            let Some(c) = p.clip_mut(d.id) else { return };
            for i in 0..2 {
                // the middle holds on a little
                let x = to[i as usize] - 0.5;
                let x = if x.abs() < 0.012 && !free { 0.0 } else { x.clamp(value.min, value.max) };
                if let Some(a) = c.anim_mut(Slot::Effect(id, value, i)) {
                    a.set(at, x);
                }
            }
        });
        return;
    }
    let sel = ed.selected();
    let seen = seen(&mut ed.renderer, &base, View { head: d.head, ..v });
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
            let anchor = goes(&base, c, t, natural, canvas, &leads);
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
    let ids: Vec<Id> = match d.grab {
        // from the details it is for everything selected, wherever that is on the timeline
        _ if !v.pick => sel.into_iter().filter(|id| base.find(*id).is_some_and(|(t, _)| base.tracks[t].kind == TrackKind::Video)).collect(),
        // who follows one that is moved is taken along by it
        Grab::Move => {
            seen.iter().filter(|s| !s.lock && sel.contains(&s.id) && (s.id == d.id || !base.goes_with(s.id, &sel))).map(|s| s.id).collect()
        }
        _ => vec![d.id],
    };
    // From here on in the space of its own numbers, where nobody carries it.
    // ponytail: the others that are moved along use the same one, and a leader that moves during a recording is not seen
    let m = carry(&base, c, natural.into(), c.start as f64 + t, &leads);
    let m = m.filter(|_| c.space.is_none());
    let own = |p: Vec2| m.map_or(p, |m| m.back(p.into()).into());
    let on_canvas = to;
    let (from, to) = (own(d.from), own(to));
    if let Some(seen) = d.seen.as_mut().filter(|s| s.is_empty()) {
        // it begins where the clip was, the mouse is some way ahead by now
        seen.push((d.head, dragged(c, t, d.grab, natural, canvas, from, from, 0.0)));
    }
    let mut new = dragged(c, t, d.grab, natural, canvas, from, to, turn);
    if let Some(deep) = seen.iter().find(|s| s.id == d.id).and_then(|s| s.deep.as_ref()) {
        // what is pulled on the canvas is somewhere else in space
        new = match d.grab {
            Grab::Move | Grab::Key(_) => deep.moved(c, t, canvas, d.from, on_canvas),
            Grab::Deep(h) => deep.pulled(c, t, canvas, h, d.from, on_canvas),
            Grab::Scale => {
                let mid = goes(&base, c, t, natural, canvas, &leads);
                let way = d.from - mid;
                let max = Param::Scale.info().max;
                vec![(Param::Scale, (c.get(Param::Scale, t) * (on_canvas - mid).dot(way) / way.length_sq().max(1.0)).clamp(0.01, max))]
            }
            Grab::Stretch(side) => {
                let p = if side % 2 == 0 { Param::Width } else { Param::Height };
                let mid = goes(&base, c, t, natural, canvas, &leads);
                let way = d.from - mid;
                let k = (on_canvas - mid).dot(way) / way.length_sq().max(1.0);
                vec![(p, (c.get(p, t) * k).clamp(p.info().min, p.info().max))]
            }
            Grab::Crop(side) => {
                let u = placed(&base, c, d.head, natural.into(), &leads);
                let uv = |p: Vec2| u.find(p.x, p.y).map(|q| q[side % 2]);
                let by = uv(on_canvas).zip(uv(d.from)).map_or(0.0, |(a, b)| a - b) * if side < 2 { 1.0 } else { -1.0 };
                let room = 0.99 - c.get(SIDES[(side + 2) % 4], t);
                vec![(SIDES[side], (c.get(SIDES[side], t) + by).clamp(0.0, room.max(0.0)))]
            }
            _ => new,
        };
    }
    if let (Grab::Crop(side), Some(shape)) = (d.grab, ed.crop_shape) {
        let [wide, high] = c.ratio(t);
        let crop = SIDES.map(|p| new.iter().find(|n| n.0 == p).map_or(c.get(p, t), |n| n.1));
        new = SIDES.into_iter().zip(shaped(crop, side, shape * natural.y * high / (natural.x * wide))).collect();
    }
    if let (Grab::Stretch(_), Some(true), Some(s), Some((p, v))) = (d.grab, dotted(c), c.style(t), new.first()) {
        let wide = lines_of(&s, natural, canvas, v / c.get(*p, t).max(1e-4));
        ed.redo_drag(|p| {
            if let Some(Clip { kind: Kind::Text(s), .. }) = p.clip_mut(d.id) {
                s.wide = Some(wide);
            }
        });
        return;
    }
    let was = c.clone();
    let now = ed.head();
    if let Some(seen) = &mut d.seen {
        match seen.last_mut() {
            Some(s) if s.0 == now && now > d.head => s.1 = new.clone(),
            Some(s) if s.0 < now => seen.push((now, new.clone())),
            _ => {}
        }
    }
    let held = d.seen.is_some();
    ed.redo_drag(|p| {
        for id in ids {
            let Some(c) = p.clip_mut(id) else { continue };
            let at = if c.id == d.id { at } else { (d.head - c.start).clamp(0, c.len - 1) };
            for &(param, value) in &new {
                let value = as_far(c, at, &was, t, param, value);
                // while it is recorded only the hand counts, not the keys that are there
                if held { *c.anim(param) = Anim { v: value, ..Default::default() } } else { c.anim(param).set(at, value) }
            }
        }
    });
}

/// The grabbed clip `was` gets `value`, `c` goes as far or grows by as much.
fn as_far(c: &Clip, at: i64, was: &Clip, t: f64, param: Param, value: f32) -> f32 {
    let (old, first) = (c.get(param, at as f64), was.get(param, t));
    let value = if param.grows() { old * value / first.max(1e-4) } else { old + value - first };
    value.clamp(param.info().min, param.info().max)
}

/// A recorded drag is over: its movement becomes keys of every clip that went along, in one undo step.
fn written(ed: &mut Editor, d: Drag) {
    let base = ed.base.clone();
    let (Some(was), Some(seen)) = (base.clip(d.id).cloned(), d.seen) else { return };
    let ids: BTreeSet<Id> = if d.grab == Grab::Move { ed.selected() } else { [d.id].into() };
    let taken = |c: &Clip| c.id != d.id && base.goes_with(c.id, &ids);
    let here = |t: &Track, c: &Clip| {
        t.kind == TrackKind::Video && !t.lock && ids.contains(&c.id) && !taken(c) && (c.start..c.end()).contains(&d.head)
    };
    let ids: Vec<Id> = base.tracks.iter().flat_map(|t| t.clips.iter().filter(|c| here(t, c))).map(|c| c.id).collect();
    let t = (d.head - was.start) as f64;
    ed.redo_drag(|p| {
        let fps = p.fps;
        for id in ids {
            let Some(c) = p.clip_mut(id) else { continue };
            let (from, len, at) = (c.clone(), c.len, d.head - c.start);
            let line = |i: usize| {
                let one = |s: &(i64, Vec<(Param, f32)>)| Some((s.0 - from.start, as_far(&from, at, &was, t, s.1.get(i)?.0, s.1[i].1)));
                seen.iter().filter_map(one).filter(|s| (0..len).contains(&s.0)).collect::<Vec<_>>()
            };
            match seen.first().map(|s| s.1.iter().map(|v| v.0).collect::<Vec<_>>()).as_deref() {
                Some(&[x, y]) => {
                    let both: Vec<Moment<2>> = line(0).into_iter().zip(line(1)).map(|(a, b)| (a.0, [a.1, b.1])).collect();
                    c.record([x, y], &both, fps);
                }
                Some(&[one]) => c.record([one], &line(0).into_iter().map(|a| (a.0, [a.1])).collect::<Vec<_>>(), fps),
                _ => {}
            }
        }
    });
}

/// Keeps the shape while one side of a crop is dragged: the sides across from it follow evenly. `ratio` is width by
/// height of what is left, both counted as parts of the picture.
pub(super) fn shaped([l, t, r, b]: [f32; 4], side: usize, ratio: f32) -> [f32; 4] {
    let (w, h) = (1.0 - l - r, 1.0 - t - b);
    if side % 2 == 0 {
        // as wide as was asked for, unless that needs more height than there is
        let (high, middle) = ((w / ratio).min(1.0), t + h / 2.0);
        let top = (middle - high / 2.0).clamp(0.0, 1.0 - high);
        let less = w - high * ratio;
        let (l, r) = if side == 0 { (l + less, r) } else { (l, r + less) };
        [l, top, r, 1.0 - high - top]
    } else {
        let (wide, middle) = ((h * ratio).min(1.0), l + w / 2.0);
        let left = (middle - wide / 2.0).clamp(0.0, 1.0 - wide);
        let less = h - wide / ratio;
        let (t, b) = if side == 1 { (t + less, b) } else { (t, b + less) };
        [left, t, 1.0 - wide - left, b]
    }
}

pub fn paint(ed: &mut Editor, drag: &Option<Drag>, v: View, area: Rect, ui: &Ui, painter: &Painter) {
    let p = ed.p.clone();
    let seen = seen(&mut ed.renderer, &p, v);
    let sel = ed.selected();
    for s in seen.iter().filter(|s| s.hidden && v.pick && ed.rate == 0.0) {
        if let Some((c, deep)) = p.clip(s.id).filter(|c| c.light().is_some()).zip(s.deep.as_ref()) {
            // its handles are drawn below, when it is the one
            if !sel.contains(&s.id) {
                deep.lamp(c, v, painter);
            }
            continue;
        }
        // nothing else shows where a controller is
        let q = s.quad.map(|q| v.show(q));
        let mid = q[0].lerp(q[2], 0.5);
        for (width, color) in [(3.0, theme::BACK), (1.0, theme::TEXT)] {
            let line = Stroke::new(width, color);
            painter.add(Shape::closed_line(q.to_vec(), line));
            painter.line_segment([mid.lerp(q[0].lerp(q[1], 0.5), 0.5), mid.lerp(q[2].lerp(q[3], 0.5), 0.5)], line);
            painter.line_segment([mid.lerp(q[1].lerp(q[2], 0.5), 0.5), mid.lerp(q[3].lerp(q[0], 0.5), 0.5)], line);
        }
    }
    let line = Stroke::new(1.5, theme::accent());
    for s in seen.iter().filter(|s| sel.contains(&s.id) && !(s.line && v.pick && sel.len() == 1) && !s.unboxed(&p)) {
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
        let mine = seen.iter().find(|s| s.id == d.id).map(|s| (s.natural, &s.leads));
        if let (Some(way), Some(c), Some((natural, leads))) = (&d.seen, ed.base.clip(d.id), mine) {
            // the way it went so far
            let canvas = vec2(p.w as f32, p.h as f32);
            for s in way {
                let mut c = c.clone();
                s.1.iter().for_each(|(p, v)| *c.anim(*p) = Anim { v: *v, ..Default::default() });
                let at = goes(&p, &c, (s.0 - c.start) as f64, natural, canvas, leads);
                painter.circle(v.show(at), 1.5, theme::KEY, Stroke::new(0.5, theme::BACK));
            }
        }
        if let Some(other) = d.swap {
            layouts::paint_partner(&ed.base, other, d.head, v, painter);
        }
        if d.grab == Grab::Move {
            return;
        }
    }
    let Some(s) = sole(ed, &seen).filter(|_| ed.rate == 0.0) else { return };
    if let (Some(c), Some(deep), true) = (p.clip(s.id).filter(|c| c.camera().is_none()), &s.deep, v.pick && !ed.cropping) {
        let held = drag.as_ref().and_then(|d| if let Grab::Deep(h) = d.grab { Some(h) } else { None });
        let over = ui.input(|i| i.pointer.hover_pos()).and_then(|at| deep.at(at, v));
        if drag.is_none() || held.is_some() {
            deep.paint(c, held, v, over, painter);
        }
    }
    if s.unboxed(&p) {
        return;
    }
    let h = Handles::new(s, v, area);
    let edge = Stroke::new(1.0, theme::BACK);
    if let Some(c) = p.clip(s.id)
        && v.pick
        && !stops(c).is_empty()
    {
        path(&p, c, s, vec2(p.w as f32, p.h as f32), v, painter);
    }
    if v.pick {
        for (at, _) in points(ed, &p, s, v) {
            for line in [Stroke::new(4.0, theme::BACK), Stroke::new(1.5, theme::TEXT)] {
                painter.circle_stroke(at, 7.0, line);
                painter.line_segment([at - vec2(3.0, 0.0), at + vec2(3.0, 0.0)], line);
                painter.line_segment([at - vec2(0.0, 3.0), at + vec2(0.0, 3.0)], line);
            }
        }
    }
    let alt = ed.cropping || ui.input(|i| i.modifiers.alt);
    let cropping = v.pick && drag.as_ref().map_or(alt, |d| matches!(d.grab, Grab::Crop(_)));
    if cropping {
        let c = p.clip(s.id).unwrap();
        rest(ed, c, &s.leads, s.natural, vec2(p.w as f32, p.h as f32), v, painter);
        for side in 0..4 {
            h.bar(side, painter);
        }
        return;
    }
    if s.line && v.pick {
        return;
    }
    if v.pick {
        painter.line_segment([h.top, h.turn], line);
        painter.circle(h.turn, 5.0, theme::TEXT, edge);
    }
    let dots = p.clip(s.id).and_then(dotted).into_iter().flat_map(|text| h.dots(text)).map(|side| h.middle(side));
    for c in h.corners.into_iter().chain(dots) {
        painter.rect(Rect::from_center_size(c, Vec2::splat(if v.pick { 9.0 } else { 7.0 })), 1.0, theme::TEXT, edge, StrokeKind::Middle);
    }
}

/// what the crop takes away, dark, so there is something to pull the edges back to
fn rest(ed: &Editor, c: &Clip, leads: &Leads, natural: Vec2, canvas: Vec2, v: View, painter: &Painter) {
    let t = (v.head - c.start) as f64;
    let u = place(&leads.live(&ed.p, c, t), t, &[], natural.into(), canvas.into());
    let [l, t0, r, b] = u.crop;
    for part in [[0.0, 0.0, 1.0, t0], [0.0, b, 1.0, 1.0], [0.0, t0, l, b], [r, t0, 1.0, b]] {
        picture_part(ed, &ed.p, c, t, &u, part, v, painter, theme::ON);
    }
}

/// A part of the small pictures of a clip, put where the clip has it on the canvas.
#[allow(clippy::too_many_arguments)]
pub fn picture_part(
    ed: &Editor,
    p: &Project,
    c: &Clip,
    t: f64,
    u: &Uniform,
    [l, t0, r, b]: [f32; 4],
    v: View,
    painter: &Painter,
    tint: Color32,
) {
    let Some(tiles) = p.media_of(c).and_then(|_| ed.tiles(c)) else { return };
    let (tex, uv) = tiles.at(t, t, 0.0);
    quad(u, [l, t0, r, b], tex, uv, (c.flip_h, c.flip_v), v, painter, tint);
}

/// a picture bent into the place a layer has on the canvas
#[allow(clippy::too_many_arguments)]
pub fn quad(u: &Uniform, [l, t, r, b]: [f32; 4], tex: TextureId, uv: Rect, flip: (bool, bool), v: View, painter: &Painter, tint: Color32) {
    if r <= l || b <= t {
        return;
    }
    let mut mesh = Mesh::with_texture(tex);
    for [x, y] in [[l, t], [r, t], [r, b], [l, b]] {
        let from = vec2(if flip.0 { 1.0 - x } else { x }, if flip.1 { 1.0 - y } else { y });
        mesh.vertices.push(Vertex { pos: v.show(u.at(x, y).into()), uv: uv.min + from * uv.size(), color: tint });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

/// The way the clip goes: a dot for every frame, so close dots are slow, and a square for every keyframe.
fn path(p: &Project, c: &Clip, s: &Seen, canvas: Vec2, v: View, painter: &Painter) {
    let at = |t: i64| v.show(goes(p, c, t as f64, s.natural, canvas, &s.leads));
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
