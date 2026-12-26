//! Several pictures on one canvas: side by side, a small one in a corner, a webcam with a game. A layout only sets position,
//! size and crop of ordinary clips, and gives small ones effects for round corners, border and shadow. So everything can be
//! changed afterwards, and nothing remembers that there was a layout.
use crate::model::*;
use crate::render::{fit, place};
use crate::ui::inspector::place::{How, Spot, bounds, sent};
use crate::ui::preview::handles::View;
use crate::ui::widgets::{icons, item};
use crate::ui::{Action, Editor, theme};
use eframe::egui::{Align2, Painter, Pos2, Rect, Response, Shape, Stroke, StrokeKind, Ui, Vec2, vec2};
use std::collections::BTreeSet;

/// The effects a layout gives, so the next one finds them. Others are counted from 1 and never get here.
const ROUND: Id = 1 << 38;
const BORDER: Id = ROUND + 1;
const SHADOW: Id = ROUND + 2;

/// where one picture goes
#[derive(Clone, Copy, PartialEq)]
pub enum Field {
    /// left, top, right and bottom as parts of the canvas
    Part([f32; 4]),
    /// a small one over the others: its height as a part of the shorter side of the canvas, width by height, how round it is
    Small { high: f32, ratio: f32, round: f32 },
}

pub struct Layout {
    pub name: &'static str,
    pub hint: &'static str,
    /// the first one is the lowest
    pub fields: &'static [Field],
    /// for a canvas that is wider than high, or the other way round
    pub wide: Option<bool>,
}

const ALL: Field = Field::Part([0.0, 0.0, 1.0, 1.0]);
const A: f32 = 1.0 / 3.0;
const B: f32 = 2.0 / 3.0;

const fn layout(name: &'static str, hint: &'static str, wide: Option<bool>, fields: &'static [Field]) -> Layout {
    Layout { name, hint, fields, wide }
}

pub static LAYOUTS: [Layout; 14] = [
    layout("Side by side", "Two next to each other", None, &[Field::Part([0.0, 0.0, 0.5, 1.0]), Field::Part([0.5, 0.0, 1.0, 1.0])]),
    layout("Top and bottom", "Two on top of each other", None, &[Field::Part([0.0, 0.0, 1.0, 0.5]), Field::Part([0.0, 0.5, 1.0, 1.0])]),
    layout(
        "Small picture",
        "A small one in the corner, over the other",
        None,
        &[ALL, Field::Small { high: 0.32, ratio: 16.0 / 9.0, round: 0.12 }],
    ),
    layout("Small circle", "A round one in the corner, for a face", None, &[ALL, Field::Small { high: 0.36, ratio: 1.0, round: 1.0 }]),
    layout("Small square", "A square one in the corner", None, &[ALL, Field::Small { high: 0.34, ratio: 1.0, round: 0.12 }]),
    layout("Small upright", "A phone video in the corner", None, &[ALL, Field::Small { high: 0.5, ratio: 9.0 / 16.0, round: 0.12 }]),
    layout(
        "Webcam above",
        "The game below, the webcam above it",
        Some(false),
        &[Field::Part([0.0, 0.36, 1.0, 1.0]), Field::Part([0.0, 0.0, 1.0, 0.36])],
    ),
    layout(
        "Webcam below",
        "The game above, the webcam below it",
        Some(false),
        &[Field::Part([0.0, 0.0, 1.0, 0.64]), Field::Part([0.0, 0.64, 1.0, 1.0])],
    ),
    layout(
        "Webcam beside",
        "The game large, the webcam in a strip beside it",
        Some(true),
        &[Field::Part([0.0, 0.0, 0.75, 1.0]), Field::Part([0.75, 0.0, 1.0, 1.0])],
    ),
    layout(
        "Three in a row",
        "Three next to each other",
        Some(true),
        &[Field::Part([0.0, 0.0, A, 1.0]), Field::Part([A, 0.0, B, 1.0]), Field::Part([B, 0.0, 1.0, 1.0])],
    ),
    layout(
        "Three stacked",
        "Three on top of each other",
        Some(false),
        &[Field::Part([0.0, 0.0, 1.0, A]), Field::Part([0.0, A, 1.0, B]), Field::Part([0.0, B, 1.0, 1.0])],
    ),
    layout(
        "One and two",
        "A large one with two small ones beside it",
        Some(true),
        &[Field::Part([0.0, 0.0, B, 1.0]), Field::Part([B, 0.0, 1.0, 0.5]), Field::Part([B, 0.5, 1.0, 1.0])],
    ),
    layout(
        "One over two",
        "A large one with two small ones below it",
        None,
        &[Field::Part([0.0, 0.0, 1.0, 0.5]), Field::Part([0.0, 0.5, 0.5, 1.0]), Field::Part([0.5, 0.5, 1.0, 1.0])],
    ),
    layout(
        "Four",
        "Two by two",
        None,
        &[
            Field::Part([0.0, 0.0, 0.5, 0.5]),
            Field::Part([0.5, 0.0, 1.0, 0.5]),
            Field::Part([0.0, 0.5, 0.5, 1.0]),
            Field::Part([0.5, 0.5, 1.0, 1.0]),
        ],
    ),
];

/// what goes for every layout
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Looks {
    /// space between the pictures and around them, in canvas heights
    pub gap: f32,
    pub round: f32,
    /// of the small ones: which corner, from the top left one in reading order, and whether they have a white border
    pub corner: usize,
    pub border: bool,
}

impl Default for Looks {
    fn default() -> Looks {
        Looks { gap: 0.0, round: 0.0, corner: 3, border: true }
    }
}

/// How one clip sits on the canvas, in canvas pixels. It can be taken from one clip and given to another.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Seat {
    pub area: Rect,
    pub round: f32,
    pub border: f32,
    pub shadow: bool,
}

impl Field {
    pub fn seat(&self, looks: &Looks, canvas: Vec2) -> Seat {
        match *self {
            Field::Part([l, t, r, b]) => {
                let g = looks.gap * canvas.y / 2.0;
                let all = Rect::from_min_size(Pos2::ZERO, canvas);
                // a picture that has the canvas for itself needs no frame
                let g = if [l, t, r, b] == [0.0, 0.0, 1.0, 1.0] { 0.0 } else { g };
                let all = all.shrink(g);
                let area = Rect::from_min_max(all.lerp_inside(vec2(l, t)), all.lerp_inside(vec2(r, b))).shrink(g);
                Seat { area, round: if g > 0.0 { looks.round } else { 0.0 }, border: 0.0, shadow: false }
            }
            Field::Small { high, ratio, round } => {
                let least = canvas.min_elem();
                // an upright canvas has room for a larger one
                let size = vec2(ratio, 1.0) * high * least * if canvas.y > canvas.x { 1.25 } else { 1.0 };
                let edge = Vec2::splat(least * 0.045);
                let lean = vec2((looks.corner % 2) as f32, (looks.corner / 2) as f32);
                let area = Rect::from_min_size(Pos2::ZERO + edge + lean * (canvas - size - edge * 2.0), size);
                Seat { area, round, border: if looks.border { 0.006 } else { 0.0 }, shadow: true }
            }
        }
    }
}

fn canvas(p: &Project) -> Vec2 {
    vec2(p.w as f32, p.h as f32)
}

/// size at 100 %, None for what no layout is for
fn natural(p: &Project, c: &Clip) -> Option<Vec2> {
    let m = p.media_of(c).filter(|m| m.video)?;
    if c.is_globe() {
        return Some(canvas(p));
    }
    Some(fit(m.w as f32, m.h as f32, (p.w as f32, p.h as f32)).into())
}

impl Seat {
    /// how a clip sits now, at frame `t` of it
    pub fn of(p: &Project, c: &Clip, t: f64) -> Option<Seat> {
        let area = bounds(c, t, natural(p, c)?, canvas(p));
        let value = |id: Id, key: &str| {
            let e = c.effect(id).filter(|e| !e.off)?;
            Some(c.get(e.slot(key, 0)?, t))
        };
        let scale = c.get(Param::Scale, t);
        let border = value(BORDER, "width").unwrap_or(0.0) * scale;
        Some(Seat { area, round: value(ROUND, "radius").unwrap_or(0.0), border, shadow: c.effect(SHADOW).is_some() })
    }

    /// Put a clip there: it fills the area, and what does not fit is cropped.
    pub fn take(&self, p: &Project, c: &mut Clip) {
        let (Some(natural), canvas) = (natural(p, c), canvas(p)) else { return };
        // it stands still from here on
        for param in [Param::X, Param::Y, Param::Scale, Param::Width, Param::Height, Param::CropL, Param::CropT, Param::CropR, Param::CropB]
        {
            let v = c.get(param, 0.0);
            *c.anim(param) = Anim { v, ..Default::default() };
        }
        // one that stood askew is straight, one that was filmed on its side stays turned
        let turn = (c.get(Param::Rotation, 0.0) / 90.0).round() * 90.0;
        *c.anim(Param::Rotation) = Anim { v: turn, ..Default::default() };
        let area = [self.area.left() / canvas.x, self.area.top() / canvas.y, self.area.right() / canvas.x, self.area.bottom() / canvas.y];
        for (param, v) in sent(c, 0, natural, canvas, &Spot { name: "", hint: "", area, how: How::Cut, lean: 0.5 }) {
            c.anim(param).v = v;
        }
        c.effects.retain(|e| ![ROUND, BORDER, SHADOW].contains(&e.id));
        // lengths of effects are those at 100 %
        let k = 1.0 / c.get(Param::Scale, 0.0).max(0.01);
        let mut add = |id: Id, key: &str, values: &[(&str, f32)]| {
            let Some(kind) = EffectKind::find(key) else { return };
            c.effects.push(VisualEffect::new(id, kind));
            for (key, v) in values {
                let slot = c.effect(id).and_then(|e| e.slot(key, 0));
                slot.and_then(|s| c.anim_mut(s)).into_iter().for_each(|a| a.v = *v);
            }
        };
        if self.round > 0.0 {
            add(ROUND, "rounded", &[("radius", self.round)]);
        }
        if self.border > 0.0 {
            add(BORDER, "outline", &[("width", self.border * k)]);
        }
        if self.shadow {
            add(SHADOW, "shadow", &[("distance", 0.008 * k), ("soft", 0.03 * k), ("angle", 90.0)]);
        }
    }
}

/// a layout with fields that still wait for a clip
pub struct Open {
    layout: &'static Layout,
    clips: Vec<Option<Id>>,
    start: i64,
}

#[derive(Default)]
pub struct State {
    pub looks: Looks,
    pub open: Option<Open>,
}

/// pictures among these clips, the lowest first and then by time
fn pictures(p: &Project, ids: &BTreeSet<Id>) -> Vec<Id> {
    let tracks = p.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.lock);
    tracks.flat_map(|t| &t.clips).filter(|c| ids.contains(&c.id) && natural(p, c).is_some()).map(|c| c.id).collect()
}

/// The clips a layout would be for: the selected ones, or what is at the playhead.
fn chosen(p: &Project, sel: &BTreeSet<Id>, head: i64) -> Vec<Id> {
    let some = pictures(p, sel);
    if !some.is_empty() {
        return some;
    }
    let here = p.tracks.iter().filter(|t| !t.hide).filter_map(|t| Some(t.clips[t.at(head)?].id)).collect();
    pictures(p, &here).into_iter().take(1).collect()
}

/// Give clips their places. Those that came one after the other are seen together from now on, from the start of the first one.
pub fn arrange(p: &mut Project, layout: &Layout, looks: &Looks, clips: &[Id]) {
    let Some(first) = clips.first().and_then(|id| p.clip(*id)).map(|c| (c.start, c.end())) else { return };
    for (id, field) in clips.iter().zip(layout.fields) {
        let Some((t, i)) = p.find(*id) else { continue };
        let c = &p.tracks[t].clips[i];
        if c.start >= first.1 || c.end() <= first.0 {
            let mut c = p.tracks[t].clips.remove(i);
            (c.start, c.trans) = (first.0, None);
            if p.magnetic {
                p.pack_main();
            }
            p.place_on_top(c);
        }
        let seat = field.seat(looks, canvas(p));
        seat_clip(p, *id, &seat);
    }
}

/// a small picture in the corner that was chosen last, over what is there
pub fn in_the_corner(p: &mut Project, looks: &Looks, id: Id) {
    if let Some(field) = LAYOUTS.iter().find(|l| l.name == "Small picture").and_then(|l| l.fields.last()) {
        seat_clip(p, id, &field.seat(looks, canvas(p)));
    }
}

fn seat_clip(p: &mut Project, id: Id, seat: &Seat) {
    let Some(mut c) = p.clip(id).cloned() else { return };
    seat.take(p, &mut c);
    if let Some(old) = p.clip_mut(id) {
        *old = c;
    }
}

/// Two clips change places. When they lie on each other they also change tracks, or the small one would be gone behind the
/// large one. False when there is no room for that.
pub fn swap(p: &mut Project, [a, b]: [Id; 2], head: i64) -> bool {
    let seat = |p: &Project, id: Id| {
        let c = p.clip(id)?;
        Seat::of(p, c, (head - c.start).clamp(0, c.len - 1) as f64)
    };
    let (Some(one), Some(two)) = (seat(p, a), seat(p, b)) else { return false };
    if one.area.intersect(two.area).is_positive() && covers(one.area, two.area) {
        let (Some((t, i)), Some((u, j))) = (p.find(a), p.find(b)) else { return false };
        let (x, y) = (&p.tracks[t].clips[i], &p.tracks[u].clips[j]);
        let ids = [a, b];
        let free = |t: usize, c: &Clip| !p.tracks[t].clips.iter().any(|o| !ids.contains(&o.id) && o.start < c.end() && c.start < o.end());
        let main = p.of_kind(TrackKind::Video).first().copied().filter(|_| p.magnetic);
        // the main track would close the gap, and everything after it would move
        let same = (x.start, x.len) == (y.start, y.len) || ![Some(t), Some(u)].contains(&main);
        if t == u || !same || !free(t, y) || !free(u, x) {
            return false;
        }
        let y = p.tracks[u].clips.remove(j);
        let x = std::mem::replace(&mut p.tracks[t].clips[i], y);
        p.tracks[u].clips.push(x);
        [t, u].into_iter().for_each(|t| p.tracks[t].sort());
    }
    seat_clip(p, a, &two);
    seat_clip(p, b, &one);
    true
}

/// more than a corner of one lies on the other
fn covers(a: Rect, b: Rect) -> bool {
    a.intersect(b).area().max(0.0) > 0.1 * a.area().min(b.area())
}

/// what the project looks like with it, and which fields are empty then
fn with(ed: &Editor, layout: &'static Layout) -> (Project, Open) {
    let mut p = (*ed.p).clone();
    let mut clips = chosen(&p, &ed.selected(), ed.head());
    clips.truncate(layout.fields.len());
    let start = clips.first().and_then(|id| p.clip(*id)).map_or(ed.head(), |c| c.start);
    arrange(&mut p, layout, &ed.layouts.looks, &clips);
    let mut clips: Vec<Option<Id>> = clips.into_iter().map(Some).collect();
    clips.resize(layout.fields.len(), None);
    (p, Open { layout, clips, start })
}

pub fn choose(ed: &mut Editor, layout: &'static Layout) {
    let head = ed.head();
    let (p, open) = with(ed, layout);
    let some: Vec<Id> = open.clips.iter().copied().flatten().collect();
    *ed.edit() = p;
    if let Some(c) = some.first().and_then(|id| ed.p.clip(*id)).filter(|c| !(c.start..c.end()).contains(&head)) {
        ed.seek(c.start);
    }
    if !some.is_empty() {
        ed.sel = some.iter().copied().collect();
    }
    ed.layouts.open = (some.len() < layout.fields.len()).then_some(open);
}

/// show it in the player while the mouse is on it
pub fn try_on(ed: &mut Editor, layout: &'static Layout) {
    let (p, open) = with(ed, layout);
    if open.clips.iter().any(|c| c.is_some()) {
        ed.trial = Some(p.into());
        if !ed.tried {
            ed.ctx.request_repaint();
        }
    }
}

/// The looks were changed: the clips of the layout that is still open, or the selected ones, follow.
pub fn again(ed: &mut Editor) {
    let Some(open) = &ed.layouts.open else { return };
    let seats: Vec<(Id, Seat)> =
        open.clips.iter().zip(open.layout.fields).filter_map(|(c, f)| Some(((*c)?, f.seat(&ed.layouts.looks, canvas(&ed.p))))).collect();
    let p = ed.edit();
    seats.iter().for_each(|(id, seat)| seat_clip(p, *id, seat));
}

/// put a file into field `i` of the open layout
fn fill(ed: &mut Editor, i: usize, media: Id) {
    let Some(open) = &ed.layouts.open else { return };
    let (layout, start, clips) = (open.layout, open.start, open.clips.clone());
    if ed.p.media(media).is_none_or(|m| !m.video) {
        return ed.say("Only videos and pictures go into a layout");
    }
    let looks = ed.layouts.looks;
    let id = if ed.p.end() == 0 {
        // the first one goes on the main track, as always
        crate::ui::library::media::add(ed, media);
        ed.sel.first().copied()
    } else {
        let p = ed.edit();
        p.clip_from(media, start).map(|(_, c)| {
            let id = c.id;
            p.place_on_top(c);
            id
        })
    };
    let Some(id) = id else { return };
    let p = ed.edit();
    let seat = layout.fields[i].seat(&looks, canvas(p));
    seat_clip(p, id, &seat);
    // what belongs over it goes back there
    for over in clips.iter().skip(i + 1).flatten() {
        let below = p.find(*over).zip(p.find(id)).is_some_and(|(a, b)| a.0 < b.0);
        if below && let Some((t, k)) = p.find(*over) {
            let c = p.tracks[t].clips.remove(k);
            p.place_on_top(c);
        }
    }
    ed.sel = [id].into();
    if let Some(open) = &mut ed.layouts.open {
        open.clips[i] = Some(id);
        if open.clips.iter().all(|c| c.is_some()) {
            ed.layouts.open = None;
        }
    }
}

/// The empty fields lie over the player and take files from the library.
pub fn fields(ed: &mut Editor, r: &Response, v: View, ui: &Ui, painter: &Painter) {
    let Some(open) = &mut ed.layouts.open else { return };
    // undone, or taken away
    let p = ed.p.clone();
    open.clips.iter_mut().for_each(|c| *c = c.filter(|id| p.clip(*id).is_some()));
    let (canvas, looks) = (canvas(&p), ed.layouts.looks);
    let empty: Vec<(usize, Rect)> = open
        .clips
        .iter()
        .enumerate()
        .filter(|c| c.1.is_none())
        .map(|(i, _)| (i, open.layout.fields[i].seat(&looks, canvas).area))
        .collect();
    let mouse = ui.ctx().pointer_latest_pos().filter(|_| r.contains_pointer());
    let file = r.dnd_hover_payload::<Id>();
    // the small ones lie on top
    let over = mouse.and_then(|m| empty.iter().rev().find(|f| f.1.contains(v.find(m).to_pos2())).map(|f| f.0));
    for (i, area) in &empty {
        let rect = Rect::from_min_max(v.show(area.min.to_vec2()), v.show(area.max.to_vec2())).shrink(2.0);
        let hot = file.is_some() && over == Some(*i);
        painter.rect_filled(rect, theme::ROUND, theme::PANEL.gamma_multiply(if hot { 0.95 } else { 0.8 }));
        let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()];
        let line = Stroke::new(if hot { 2.0 } else { 1.0 }, if hot { theme::TEXT } else { theme::DIM });
        painter.extend(Shape::dashed_line(&corners, line, 6.0, 5.0));
        let small = rect.width() < 130.0;
        icons::paint(painter, rect.center() - vec2(0.0, if small { 0.0 } else { 12.0 }), icons::PLUS, 20.0, theme::TEXT, false);
        if !small {
            painter.text(rect.center() + vec2(0.0, 10.0), Align2::CENTER_CENTER, t!("Drag a video here"), theme::BODY, theme::TEXT);
        }
    }
    if let Some(i) = over.filter(|_| file.is_some())
        && let Some(m) = r.dnd_release_payload::<Id>()
    {
        fill(ed, i, *m);
    }
}

/// The clip that changes places with `id` when that is let go here: a picture beside it, not one it lies on. Then somebody
/// only moves a small picture over a large one.
pub fn partner(p: &Project, id: Id, head: i64, mouse: Vec2) -> Option<Id> {
    let seat = |c: &Clip| {
        let u = place(c, (head - c.start) as f64, &[], natural(p, c)?.into(), canvas(p).into());
        Some(Rect::from_points(&u.corners().map(Pos2::from)))
    };
    let mine = seat(p.clip(id)?)?;
    let tracks = p.tracks.iter().rev().filter(|t| t.kind == TrackKind::Video && !t.hide);
    let mut here = tracks.filter_map(|t| Some((t, &t.clips[t.at(head)?]))).filter(|(_, c)| c.id != id && !c.off);
    // whatever is on top there, a text too, is what one lets it go on
    let (t, c) = here.find(|(_, c)| seat(c).is_some_and(|r| r.contains(mouse.to_pos2())))?;
    let r = seat(c)?;
    (!t.lock && !covers(mine, r) && r.shrink2(r.size() * 0.15).contains(mouse.to_pos2())).then_some(c.id)
}

/// what happens when it is let go now
pub fn paint_partner(p: &Project, id: Id, head: i64, v: View, painter: &Painter) {
    let Some(seat) = p.clip(id).and_then(|c| Seat::of(p, c, (head - c.start) as f64)) else { return };
    let rect = Rect::from_min_max(v.show(seat.area.min.to_vec2()), v.show(seat.area.max.to_vec2()));
    painter.rect(rect, 0.0, theme::BACK.gamma_multiply(0.5), Stroke::new(2.0, theme::TEXT), StrokeKind::Inside);
    painter.text(rect.center(), Align2::CENTER_CENTER, t!("Swap"), theme::strong(15.0), theme::TEXT);
}

impl Editor {
    pub fn swap_places(&mut self) {
        let two = pictures(&self.p, &self.selected());
        let [a, b] = two[..] else { return self.say("Select two videos or pictures to swap their places") };
        let head = self.head();
        let mut p = (*self.p).clone();
        if swap(&mut p, [a, b], head) {
            *self.edit() = p;
        } else {
            self.say("They lie on each other and can not change tracks. Give both the same start and length first.");
        }
    }
}

/// for menus of clips
pub fn menu(ed: &mut Editor, ui: &mut Ui) {
    let two = pictures(&ed.p, &ed.selected()).len() == 2;
    item(ed, ui, Action::SwapPlaces, two);
}

/// a small drawing of a layout, `rect` has the shape of the canvas
pub fn sketch(paint: &Painter, rect: Rect, layout: &Layout, looks: &Looks, wide: f32) {
    let canvas = vec2(1000.0 * wide, 1000.0);
    let shades = [theme::HOVER, theme::ON, theme::RAISED, theme::LINE];
    for (i, f) in layout.fields.iter().enumerate() {
        let looks = Looks { gap: looks.gap.max(0.02), ..*looks };
        let seat = f.seat(&looks, canvas);
        let at = |p: Pos2| rect.lerp_inside(p.to_vec2() / canvas);
        let r = Rect::from_min_max(at(seat.area.min), at(seat.area.max));
        let small = matches!(f, Field::Small { .. });
        let round = seat.round * r.size().min_elem() / 2.0;
        let line = if small { Stroke::new(1.5, theme::TEXT) } else { Stroke::NONE };
        paint.rect(r, round, shades[if small { 1 } else { i }], line, StrokeKind::Outside);
        paint.text(r.center(), Align2::CENTER_CENTER, i + 1, theme::SMALL, theme::TEXT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a project with clips of these sizes, each on a track of its own unless `row`
    fn project(size: (u32, u32), films: &[(u32, u32)], row: bool) -> Project {
        let mut p = Project { w: size.0, h: size.1, ..Default::default() };
        for (i, (w, h)) in films.iter().enumerate() {
            let id = i as Id + 100;
            p.media.push(Media { id, w: *w, h: *h, video: true, dur: 10.0, ..Default::default() });
            let c = Clip::new(i as Id + 1, Kind::Media(id), if row { i as i64 * 300 } else { 0 }, 300);
            if row || i == 0 { p.tracks[0].clips.push(c) } else { p.place_on_top(c) }
        }
        p.next_id = 1000;
        p
    }
    fn seen(p: &Project, id: Id) -> [f32; 4] {
        let r = Seat::of(p, p.clip(id).unwrap(), 0.0).unwrap().area;
        [r.left(), r.top(), r.right(), r.bottom()].map(|v| v.round())
    }
    fn find(name: &str) -> &'static Layout {
        LAYOUTS.iter().find(|l| l.name == name).unwrap()
    }

    #[test]
    fn every_field_is_filled_exactly() {
        const FILMS: [(u32, u32); 4] = [(1920, 1080), (1440, 1080), (1080, 1920), (2560, 1080)];
        for size in [(1920, 1080), (1080, 1920), (1080, 1080)] {
            for l in &LAYOUTS {
                for turn in 0..4 {
                    let films: Vec<_> = (0..l.fields.len()).map(|i| FILMS[(i + turn) % 4]).collect();
                    let mut p = project(size, &films, false);
                    let looks = Looks { gap: 0.02, round: 0.1, ..Default::default() };
                    let ids: Vec<Id> = (1..=films.len() as Id).collect();
                    p.clip_mut(1).unwrap().anim(Param::Rotation).v = 83.0 * turn as f32;
                    arrange(&mut p, l, &looks, &ids);
                    for (id, f) in ids.iter().zip(l.fields) {
                        let want = f.seat(&looks, canvas(&p)).area;
                        let r = Seat::of(&p, p.clip(*id).unwrap(), 0.0).unwrap().area;
                        let off = (r.min - want.min).length().max((r.max - want.max).length());
                        assert!(off < 0.6, "{} on {size:?}, picture {id}: {r:?} instead of {want:?}", l.name);
                        // nothing is squeezed, and nothing is cropped on both sides at once
                        let c = p.clip(*id).unwrap();
                        assert!(c.get(Param::CropL, 0.0) == 0.0 || c.get(Param::CropT, 0.0) == 0.0);
                    }
                }
            }
        }
    }

    #[test]
    fn clips_after_each_other_are_seen_together() {
        let mut p = project((1920, 1080), &[(1920, 1080), (1920, 1080), (1920, 1080)], true);
        arrange(&mut p, find("Side by side"), &Looks::default(), &[1, 2]);
        assert_eq!((p.clip(1).unwrap().start, p.clip(2).unwrap().start), (0, 0));
        assert_eq!(p.clip(3).unwrap().start, 300, "the magnet closes the gap");
        assert_eq!((seen(&p, 1), seen(&p, 2)), ([0.0, 0.0, 960.0, 1080.0], [960.0, 0.0, 1920.0, 1080.0]));
        // another one takes the place of the first, with nothing left of it
        arrange(&mut p, find("Small circle"), &Looks::default(), &[1, 2]);
        assert_eq!(p.clip(2).unwrap().effects.len(), 3);
        arrange(&mut p, find("Top and bottom"), &Looks::default(), &[1, 2]);
        assert_eq!((seen(&p, 2), p.clip(2).unwrap().effects.len()), ([0.0, 540.0, 1920.0, 1080.0], 0));
    }

    #[test]
    fn swapping() {
        let mut p = project((1920, 1080), &[(1920, 1080), (1080, 1920), (1920, 1080)], false);
        arrange(&mut p, find("One and two"), &Looks::default(), &[1, 2, 3]);
        let (a, b) = (seen(&p, 1), seen(&p, 2));
        // over the middle of another one, but not over its edge or over itself
        let over = |p: &Project, x: f32, y: f32| partner(p, 1, 0, vec2(x, y));
        assert_eq!((over(&p, 1600.0, 270.0), over(&p, 1600.0, 530.0), over(&p, 600.0, 500.0)), (Some(2), None, None));
        assert!(swap(&mut p, [1, 2], 0));
        assert_eq!((seen(&p, 1), seen(&p, 2)), (b, a));
        // a small one over a large one is only moved, but the command does it, and the small one stays on top
        arrange(&mut p, find("Small square"), &Looks::default(), &[1, 2]);
        let (a, b) = (seen(&p, 1), seen(&p, 2));
        assert_eq!(partner(&p, 2, 0, vec2(600.0, 500.0)), None);
        assert!(swap(&mut p, [1, 2], 0));
        assert_eq!((seen(&p, 1), seen(&p, 2)), (b, a));
        assert!(p.find(1).unwrap().0 > p.find(2).unwrap().0);
        assert!(p.clip(1).unwrap().effect(ROUND).is_some() && p.clip(2).unwrap().effects.is_empty());
        // when that would move something in time nothing happens
        p.trim_end(2, 200, false);
        let was = p.clone();
        assert!(!swap(&mut p, [1, 2], 0) && p == was);
    }
}
