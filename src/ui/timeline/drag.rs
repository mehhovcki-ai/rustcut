use super::speed::Speed;
use super::{Lanes, Row, View, ZOOM, overview};
use crate::freesound::Found;
use crate::model::*;
use crate::ui::inspector::effects::TAB;
use crate::ui::inspector::ramp::times;
use crate::ui::library::effects::Dragged;
use crate::ui::library::luts;
use crate::ui::{Action, Editor, Swap, theme};
use eframe::egui::{self, CursorIcon, Modifiers, PointerButton, Pos2, Rect, Response, Stroke, pos2};
use std::collections::BTreeSet;
use std::sync::Arc;

/// how close in points an edge has to be to snap
const REACH: f32 = 8.0;
/// name bar of a clip, the fade handles sit in it
pub(super) const BAR: f32 = 15.0;

/// what the mouse is dragging
#[derive(Clone, PartialEq)]
pub(super) enum Grip {
    Playhead,
    /// box around clips, on top of what was selected before
    Around(BTreeSet<Id>),
    /// the selection, held by this clip
    Clips(Id),
    /// Edges of `ids` that all are at `at`. `skip` does not count for snapping.
    Edge {
        ids: Vec<Id>,
        start: bool,
        at: i64,
        ripple: bool,
        /// change the speed instead of the length of the source
        stretch: bool,
        skip: BTreeSet<Id>,
    },
    Slip,
    Slide(Id),
    /// cut at the end of these clips
    Cut {
        ids: BTreeSet<Id>,
        at: i64,
    },
    Fade {
        id: Id,
        start: bool,
    },
    Marker(Mark),
    /// the end of a marker that has a length
    MarkerEnd(Mark),
    Range {
        start: bool,
    },
    Height(usize),
    /// volume or opacity of a clip, all of it or the keyframe at this time
    Level {
        id: Id,
        key: Option<i64>,
    },
    /// Point `i` of a speed curve. `bend` is the curve with that point in it, which may just have been added.
    Speed {
        id: Id,
        i: usize,
        bend: Bend,
    },
    /// visible part in the overview: the whole window, or its left (-1) or right (1) end
    Window {
        scroll: f64,
        scale: f32,
        side: i32,
        strip: Rect,
    },
}

/// the value that has a line on the clip
pub(super) fn level(kind: TrackKind) -> Param {
    if kind == TrackKind::Audio { Param::Volume } else { Param::Opacity }
}

pub(super) fn remove_key(ed: &mut Editor, id: Id, param: Param, t: i64) {
    if let Some(a) = ed.edit().clip_mut(id).and_then(|c| c.params.get_mut(&param)) {
        a.keys.retain(|k| k.t != t);
    }
}

/// where the volume or opacity line of a clip is on screen
pub struct Level {
    pub param: Param,
    top: f32,
    bottom: f32,
}

impl Level {
    /// `rect` is the clip on screen, small ones have no line
    pub(super) fn new(kind: TrackKind, rect: Rect, l: &Lanes, c: &Clip) -> Option<Level> {
        let on = Level { param: level(kind), top: rect.top() + BAR + 3.0, bottom: rect.bottom() - 4.0 };
        (on.bottom - on.top > 14.0 && c.len as f32 * l.scale > 40.0).then_some(on)
    }
    pub fn y(&self, v: f32) -> f32 {
        self.bottom - Level::share(self.param, v) * (self.bottom - self.top)
    }
    fn value(&self, y: f32) -> f32 {
        Level::at_share(self.param, (self.bottom - y) / (self.bottom - self.top))
    }
    /// How high a value stands, from 0 to 1. 100% volume is in the middle, there is room for louder above it.
    pub fn share(param: Param, v: f32) -> f32 {
        let f = if param == Param::Volume { (v / 4.0).max(0.0).sqrt() } else { v };
        f.clamp(0.0, 1.0)
    }
    pub fn at_share(param: Param, f: f32) -> f32 {
        let f = f.clamp(0.0, 1.0);
        if param == Param::Volume { f * f * 4.0 } else { f }
    }
}

#[derive(Clone)]
pub(super) struct Drag {
    pub grip: Grip,
    /// where the button went down: on screen, in frames, and below the top of the main track
    from: Pos2,
    frame: f64,
    y: f32,
}

impl Drag {
    pub fn new(grip: Grip, l: &Lanes, from: Pos2) -> Drag {
        Drag { grip, from, frame: l.frame(from.x), y: from.y - l.main }
    }

    pub fn rubber_band(&self, l: &Lanes, ui: &egui::Ui) -> Option<Rect> {
        let to = ui.input(|i| i.pointer.latest_pos())?;
        let from = pos2(l.rect.left() + ((self.frame - l.scroll) * l.scale as f64) as f32, l.main + self.y);
        matches!(self.grip, Grip::Around(_)).then(|| Rect::from_two_pos(from, to))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Body,
    Edge {
        start: bool,
    },
    Fade {
        start: bool,
    },
    Level,
    Key(i64),
    /// a marker of the clip
    Mark(usize),
    /// a point of the speed curve, or the line between two
    Speed(Option<usize>),
}

/// clip and part of it under the mouse, nothing on locked tracks
fn hit(ed: &Editor, l: &Lanes, pos: Pos2) -> Option<(Id, Part)> {
    let row = l.rows(&ed.p).into_iter().find(|r| (r.top..r.bottom).contains(&pos.y))?;
    let track = &ed.p.tracks[row.t];
    let c = &track.clips[track.at(l.frame(pos.x).floor() as i64).filter(|_| !track.lock)?];
    let (a, b) = (l.x(c.start), l.x(c.end()));
    let mark = c.marks.iter().position(|m| (0..c.len).contains(&m.t) && (l.x(c.start + m.t) - pos.x).abs() <= 5.0);
    // so many that nobody can aim at one: then the clip is meant, or it could not be taken anywhere
    let many = c.marks.iter().filter(|m| (l.x(c.start + m.t) - pos.x).abs() <= 12.0).count() > 1;
    if let Some(i) = mark.filter(|_| pos.y < row.top + BAR && !many) {
        return Some((c.id, Part::Mark(i)));
    }
    if pos.y < row.top + BAR
        && let Some([x, y]) = fade_handles(c, l)
        && let Some(start) = [(x, true), (y, false)].into_iter().find_map(|(x, s)| ((pos.x - x).abs() <= 5.0).then_some(s))
    {
        return Some((c.id, Part::Fade { start }));
    }
    // the line only takes the mouse on a selected clip, or every second move would change the volume
    let rect = Rect::from_min_max(pos2(a, row.top + 1.0), pos2(b, row.bottom - 2.0));
    if let Some(on) = Speed::new(rect, l, c).filter(|_| ed.sel.contains(&c.id)) {
        let near = on.points(c, ed.p.fps).into_iter().find(|(_, at)| at.distance(pos) <= 7.0);
        // the edges of the clip are for trimming
        let inside = pos.x > a + 8.0 && pos.x < b - 8.0;
        if near.is_some() || (inside && (on.y(on.at(c, pos.x, ed.p.fps)) - pos.y).abs() <= 4.0) {
            return Some((c.id, Part::Speed(near.map(|n| n.0))));
        }
    }
    let on = Level::new(track.kind, rect, l, c).filter(|_| ed.sel.contains(&c.id));
    let anim = on.as_ref().and_then(|on| c.params.get(&on.param));
    if let Some((on, a)) = on.as_ref().zip(anim)
        && let Some(k) = a.keys.iter().find(|k| pos2(l.x(c.start + k.t), on.y(k.v)).distance(pos) <= 6.0)
    {
        return Some((c.id, Part::Key(k.t)));
    }
    let on_line = on.is_some_and(|on| {
        let v = c.get(on.param, l.frame(pos.x) - c.start as f64);
        (on.y(v) - pos.y).abs() <= 4.0
    });
    let near = 8f32.min((b - a) / 4.0);
    let part = match pos.x {
        x if x < a + near => Part::Edge { start: true },
        x if x > b - near => Part::Edge { start: false },
        _ if on_line => Part::Level,
        _ => Part::Body,
    };
    Some((c.id, part))
}

/// x of both fade handles, small clips have none
pub(super) fn fade_handles(c: &Clip, l: &Lanes) -> Option<[f32; 2]> {
    let (a, b) = (l.x(c.start), l.x(c.end()));
    (b - a >= 64.0).then(|| [l.x(c.start + c.fade_in).clamp(a + 13.0, b - 13.0), l.x(c.end() - c.fade_out).clamp(a + 13.0, b - 13.0)])
}

/// the clips left of the cut at one edge of `id`, together with their groups
fn cut_at(p: &Project, id: Id, start: bool) -> Option<(BTreeSet<Id>, i64)> {
    let (t, i) = p.find(id)?;
    let track = &p.tracks[t];
    let i = if start { i.checked_sub(1)? } else { i };
    let left = track.clips.get(i)?;
    let at = left.end();
    track.clips.get(i + 1).filter(|n| n.start == at)?;
    let ids = p.with_groups(&[left.id].into()).into_iter().filter(|id| p.clip(*id).is_some_and(|c| c.end() == at));
    Some((ids.collect(), at))
}

/// selection, cursor and the start of a drag
pub(super) fn begin(ed: &mut Editor, v: &mut View, l: &Lanes, ui: &egui::Ui, area: &Response) {
    let (m, origin) = ui.input(|i| (i.modifiers, i.pointer.press_origin()));
    if !v.dropping {
        v.snap = None;
    }
    let under = area.hover_pos().filter(|_| v.drag.is_none()).and_then(|pos| hit(ed, l, pos));
    v.hover = under.map(|h| h.0);
    let more = m.command || m.shift;

    v.cut = None;
    if v.drag.is_none() && listens(ed, l, area, origin.filter(|_| area.dragged())) {
        v.hover = None;
        if let Some((pos, c)) = area.hover_pos().and_then(|pos| Some((pos, searched(ed, l, pos)?))) {
            v.note = crate::ui::alike::point(ed, ui, area, &c, l.frame(pos.x) - c.start as f64, l.scale);
        }
        return;
    }
    if ed.blade {
        blade(ed, v, l, ui, area, under.map(|h| h.0));
        return;
    }
    if let Some((id, part)) = under {
        let icon = match part {
            Part::Fade { .. } => CursorIcon::PointingHand,
            Part::Mark(_) => CursorIcon::Grab,
            Part::Edge { start } if m.command && !m.shift && !m.alt && cut_at(&ed.p, id, start).is_some() => CursorIcon::ResizeColumn,
            Part::Edge { .. } if m.command && !m.alt => CursorIcon::ResizeEast,
            Part::Edge { .. } if !m.alt => CursorIcon::ResizeHorizontal,
            Part::Key(_) | Part::Speed(Some(_)) => CursorIcon::Move,
            Part::Speed(None) => CursorIcon::ResizeVertical,
            Part::Level if m.alt => CursorIcon::Copy,
            Part::Level => CursorIcon::ResizeVertical,
            _ if m.alt => CursorIcon::AllScroll,
            _ => CursorIcon::Grab,
        };
        ui.set_cursor_icon(icon);
    }
    if let Some((id, Part::Mark(i))) = under
        && (area.double_clicked() || area.secondary_clicked())
    {
        v.marker = area.hover_pos().map(|at| (Mark::Clip(id, i), at + egui::vec2(0.0, 8.0), true));
        return;
    }
    if area.clicked() && ed.p.end() == 0 {
        ed.act(Action::Import);
    }
    if let Some((id, Part::Speed(Some(i)))) = under.filter(|_| area.double_clicked()) {
        if let Some(mut bend) = bend_of(&ed.p, id).filter(|b| i > 0 && i + 1 < b.len()) {
            bend.remove(i);
            set_bend(ed, id, &bend);
        }
        return;
    }
    let line = |c: &Clip| ed.p.media_of(c).is_some_and(|m| m.is_line());
    if let Some(id) = v.hover.filter(|id| area.double_clicked() && ed.p.clip(*id).is_some_and(line)) {
        return ed.enter(id);
    }
    if area.double_clicked() && v.hover.and_then(|id| ed.p.clip(id)).is_some_and(|c| matches!(c.kind, Kind::Text(_))) {
        ed.focus_text = true;
    }
    if let Some((id, part @ (Part::Level | Part::Key(_)))) = under.filter(|_| area.clicked() && m.alt)
        && let Some((t, i)) = ed.p.find(id)
    {
        // Alt+click puts a keyframe on the line or takes it away
        let (param, at) = (level(ed.p.tracks[t].kind), l.frame(area.hover_pos().unwrap_or_default().x).round() as i64);
        match part {
            Part::Key(t) => remove_key(ed, id, param, t),
            _ => {
                let c = &mut ed.edit().tracks[t].clips[i];
                let k = (at - c.start).clamp(0, c.len);
                let v = c.get(param, k as f64);
                c.anim(param).key(k, v);
            }
        }
        return;
    }
    if area.clicked() || area.secondary_clicked() {
        let ids = under.map(|h| ed.p.with_groups(&[h.0].into())).unwrap_or_default();
        let known = under.is_some_and(|h| ed.sel.contains(&h.0));
        if area.secondary_clicked() {
            v.menu = v.hover;
            v.menu_at = area.hover_pos().and_then(|at| {
                let row = l.rows(&ed.p).into_iter().find(|r| (r.top..r.bottom).contains(&at.y))?;
                Some((row.t, l.frame(at.x).floor() as i64))
            });
            v.menu_key = under.and_then(|h| if let Part::Key(t) = h.1 { Some(t) } else { None });
            if !known {
                ed.sel = ids;
            }
        } else if !more {
            ed.clicked = true;
            ed.sel = ids;
        } else if known {
            ed.sel.retain(|id| !ids.contains(id));
        } else {
            ed.sel.extend(ids);
        }
    }

    let Some(pos) = origin.filter(|_| area.drag_started_by(PointerButton::Primary)) else { return };
    let grip = match hit(ed, l, pos) {
        None => Grip::Around(if more { ed.sel.clone() } else { BTreeSet::new() }),
        Some((id, part)) => {
            if !ed.sel.contains(&id) {
                let ids = ed.p.with_groups(&[id].into());
                if more && part == Part::Body && !m.alt { ed.sel.extend(ids) } else { ed.sel = ids }
            }
            match part {
                Part::Fade { start } => Grip::Fade { id, start },
                Part::Mark(i) => Grip::Marker(Mark::Clip(id, i)),
                Part::Edge { start } if !m.alt => match cut_at(&ed.p, id, start).filter(|_| m.command && !m.shift) {
                    Some((ids, at)) => Grip::Cut { ids, at },
                    None => edge(ed, id, start, m.command),
                },
                Part::Key(t) => Grip::Level { id, key: Some(t) },
                Part::Speed(i) if !m.alt => match grab_speed(&ed.p, l, id, i, pos.x) {
                    Some((i, bend)) => Grip::Speed { id, i, bend },
                    None => Grip::Clips(id),
                },
                Part::Level if !m.alt => Grip::Level { id, key: None },
                _ if m.alt && m.shift => Grip::Slide(id),
                _ if m.alt => Grip::Slip,
                _ => Grip::Clips(id),
            }
        }
    };
    v.drag = Some(Drag::new(grip, l, pos));
}

/// the speed curve of a clip, from 0 to 1 over the part of the source it uses
fn bend_of(p: &Project, id: Id) -> Option<Bend> {
    let c = p.clip(id)?;
    let mut bend = c.ramp.as_ref()?.shape(c.part(p.fps));
    bend.iter_mut().for_each(|b| b.1 *= c.speed);
    Some(bend)
}

/// the same curve on a clip and everything grouped with it, or its sound would run away
fn set_bend(ed: &mut Editor, id: Id, bend: &Bend) {
    ed.redo_drag(|p| {
        for id in p.with_groups(&[id].into()) {
            let Some((part, Some(old))) = p.clip(id).map(|c| (c.part(p.fps), c.ramp.clone())) else { continue };
            p.set_ramp(id, Some(Ramp::new(bend, part, old.keep)));
        }
    });
}

/// where a place on the screen is in the source, from 0 to 1 over the part the clip uses
fn share(p: &Project, l: &Lanes, c: &Clip, x: f32) -> f64 {
    let part = c.part(p.fps);
    ((c.moment(l.frame(x) - c.start as f64, p.fps) - part.0) / (part.1 - part.0).max(1e-9)).clamp(0.0, 1.0)
}

/// Point `i` to drag, or a new one where the line was taken.
fn grab_speed(p: &Project, l: &Lanes, id: Id, i: Option<usize>, x: f32) -> Option<(usize, Bend)> {
    let mut bend = bend_of(p, id)?;
    let c = p.clip(id)?;
    let i = i.unwrap_or_else(|| {
        let at = share(p, l, c, x);
        let i = bend.partition_point(|b| b.0 < at).clamp(1, bend.len() - 1);
        bend.insert(i, (at, c.rate(l.frame(x) - c.start as f64, p.fps).abs(), bend[i - 1].2));
        i
    });
    Some((i, bend))
}

/// the wave of a clip in which sounds are looked for, below its name
fn searched(ed: &Editor, l: &Lanes, pos: Pos2) -> Option<Clip> {
    let row = l.rows(&ed.p).into_iter().find(|r| (r.top + BAR..r.bottom).contains(&pos.y))?;
    let track = &ed.p.tracks[row.t];
    track.at(l.frame(pos.x).floor() as i64).map(|i| &track.clips[i]).filter(|c| ed.searched(c)).cloned()
}

/// Such a wave takes the mouse, also for a drag that began on it: a click that slips must not move the music.
fn listens(ed: &Editor, l: &Lanes, area: &Response, from: Option<Pos2>) -> bool {
    [area.hover_pos(), from].into_iter().flatten().any(|pos| searched(ed, l, pos).is_some())
}

/// a line over the clip under the mouse, and a click cuts there
fn blade(ed: &mut Editor, v: &mut View, l: &Lanes, ui: &egui::Ui, area: &Response, id: Option<Id>) {
    let (Some(id), Some(pos)) = (id, area.hover_pos()) else { return };
    ui.set_cursor_icon(CursorIcon::Crosshair);
    let at = l.frame(pos.x).round() as i64;
    let near = |f: &i64| ed.snap && !ui.input(|i| i.modifiers.shift) && (l.x(*f) - pos.x).abs() <= REACH;
    let to = ed.p.marks().into_iter().map(|m| m.0).chain([v.head]).filter(near).min_by_key(|f| (f - at).abs());
    v.snap = to;
    let at = to.unwrap_or(at);
    v.cut = Some((id, at));
    if area.clicked() {
        ed.edit().split(id, at);
    }
}

/// trim everything selected that has an edge at the same place
fn edge(ed: &Editor, id: Id, start: bool, stretch: bool) -> Grip {
    let side = |c: &Clip| if start { c.start } else { c.end() };
    let at = ed.p.clip(id).map_or(0, side);
    let mut ids = vec![];
    let mut skip = BTreeSet::new();
    let mut ripple = ed.ripple;
    for (t, track) in ed.p.tracks.iter().enumerate() {
        let Some(c) = track.clips.iter().find(|c| side(c) == at && ed.sel.contains(&c.id)) else { continue };
        ids.push(c.id);
        // the magnetic track closes gaps anyway. Sound that is trimmed with it has to do the same to stay in place.
        ripple |= ed.p.magnetic && ed.p.of_kind(TrackKind::Video).first() == Some(&t);
        skip.extend(track.clips.iter().filter(|o| o.start >= c.start).map(|c| c.id));
    }
    if !ripple {
        skip = ids.iter().copied().collect();
    }
    Grip::Edge { ids, start, at, ripple, stretch, skip }
}

/// position among the tracks of one kind. Outside of all tracks this is one more than there are.
fn row_at(p: &Project, rows: &[Row], kind: TrackKind, y: f32) -> usize {
    let below = |r: &&Row| if kind == TrackKind::Video { r.top > y } else { r.bottom <= y };
    rows.iter().filter(|r| p.tracks[r.t].kind == kind && !p.tracks[r.t].under).filter(below).count()
}

/// is this below the main track, where backgrounds go
fn under_main(p: &Project, rows: &[Row], y: f32) -> bool {
    let main = p.of_kind(TrackKind::Video).first().copied();
    rows.iter().any(|r| Some(r.t) == main && y > r.bottom)
}

/// one step of the drag that is going on
pub(super) fn update(ed: &mut Editor, v: &mut View, l: &Lanes, ui: &egui::Ui) {
    let Some(d) = v.drag.take() else { return };
    let (pos, down, up, m, stop, dt) = ui.input(|i| {
        let p = &i.pointer;
        (p.latest_pos(), p.primary_down(), p.primary_released(), i.modifiers, i.key_pressed(egui::Key::Escape), i.stable_dt.min(0.1))
    });
    if stop {
        ed.p = ed.base.clone();
        return;
    }
    let Some(pos) = pos.filter(|_| down || up) else { return };
    step(ed, v, l, &d, pos, m);
    if !down {
        v.snap = None;
        return;
    }
    ui.set_cursor_icon(match d.grip {
        Grip::Playhead | Grip::Around(_) => CursorIcon::Default,
        Grip::Fade { .. } => CursorIcon::PointingHand,
        Grip::Clips(_) | Grip::Marker(_) => CursorIcon::Grabbing,
        Grip::Edge { stretch: true, .. } => CursorIcon::ResizeEast,
        Grip::Edge { .. } | Grip::Range { .. } | Grip::MarkerEnd(_) => CursorIcon::ResizeHorizontal,
        Grip::Slip | Grip::Slide(_) => CursorIcon::AllScroll,
        Grip::Level { key: Some(_), .. } | Grip::Speed { .. } => CursorIcon::Move,
        Grip::Window { side: 0, .. } => CursorIcon::Grabbing,
        Grip::Window { .. } => CursorIcon::ResizeHorizontal,
        Grip::Cut { .. } => CursorIcon::ResizeColumn,
        Grip::Height(_) | Grip::Level { .. } => CursorIcon::ResizeVertical,
    });

    // scroll along near both ends, but not for a drag that only started there
    let (left, right) = (l.rect.left() + 24.0, l.rect.right() - 24.0);
    let over =
        (pos.x - right).max(0.0) * (pos.x > d.from.x) as u8 as f32 - (left - pos.x).clamp(0.0, 60.0) * (pos.x < d.from.x) as u8 as f32;
    if over != 0.0 && !matches!(d.grip, Grip::Height(_) | Grip::Level { .. } | Grip::Speed { .. } | Grip::Window { .. }) {
        ed.scroll = (ed.scroll + (over * 20.0 * dt / ed.scale) as f64).max(0.0);
        ui.request_repaint();
    }
    v.drag = Some(d);
}

/// Where the playhead goes when it is dragged to `t`: onto a cut, a marker or a keyframe of a selected clip
/// when one is within `reach` frames.
fn stick(p: &Project, sel: &BTreeSet<Id>, t: i64, reach: i64) -> i64 {
    let keys = sel.iter().filter_map(|id| p.clip(*id)).flat_map(|c| {
        let inside = |k: &Key| (0..=c.len).contains(&k.t);
        c.anims().flat_map(|a| &a.keys).filter(move |k| inside(k)).map(|k| c.start + k.t)
    });
    let cut = p.snap(&[t], &BTreeSet::new(), None, reach).map(|(_, to)| to);
    keys.chain(cut).filter(|to| (to - t).abs() <= reach).min_by_key(|to| (to - t).abs()).unwrap_or(t)
}

#[test]
fn the_playhead_sticks_to_keys_and_cuts() {
    let mut p = Project { magnetic: false, ..Default::default() };
    let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 100, 200);
    c.anim(Param::X).keys = [-20, 50, 90].map(|t| Key { t, v: 0.0, ease: Ease::Linear }).into();
    p.tracks[0].clips.push(c);
    let sel = BTreeSet::from([1]);
    assert_eq!([145, 156, 97, 304, 81].map(|t| stick(&p, &sel, t, 6)), [150, 150, 100, 300, 81]);
    assert_eq!(stick(&p, &sel, 143, 6), 143, "too far away");
    assert_eq!(stick(&p, &BTreeSet::new(), 148, 6), 148, "keys of other clips are not shown");
}

fn step(ed: &mut Editor, v: &mut View, l: &Lanes, drag: &Drag, pos: Pos2, m: Modifiers) {
    let moved = (l.frame(pos.x) - drag.frame).round() as i64;
    let base = ed.base.clone();
    let mut line = None;
    let mut note = None;
    // distance after snapping, for edges that are at `at` without the drag
    let mut snapped = |at: &[i64], skip: &BTreeSet<Id>| {
        let edges: Vec<i64> = at.iter().map(|e| e + moved).collect();
        let reach = (REACH / l.scale) as i64;
        let Some((d, to)) = Some(reach).filter(|_| ed.snap && !m.shift).and_then(|r| base.snap(&edges, skip, Some(v.head), r)) else {
            return moved;
        };
        line = Some(to);
        moved + d
    };
    let none = BTreeSet::new();
    match &drag.grip {
        Grip::Playhead => {
            let to = l.frame(pos.x.clamp(l.rect.left(), l.rect.right())).round() as i64;
            let to = if ed.snap && !m.shift { stick(&ed.p, &ed.sel, to, (REACH / l.scale) as i64) } else { to };
            if to != ed.head() {
                ed.scrub(to);
            }
        }
        Grip::Around(before) => {
            let (y, to) = (pos.y - l.main, l.frame(pos.x));
            let (top, bottom) = (y.min(drag.y) + l.main, y.max(drag.y) + l.main);
            let (from, to) = (to.min(drag.frame), to.max(drag.frame));
            let mut sel = before.clone();
            for r in l.rows(&ed.p).iter().filter(|r| r.top < bottom && r.bottom > top && !ed.p.tracks[r.t].lock) {
                let clips = &ed.p.tracks[r.t].clips;
                let first = clips.partition_point(|c| c.end() as f64 <= from);
                sel.extend(clips[first..].iter().take_while(|c| (c.start as f64) < to).map(|c| c.id));
            }
            ed.sel = ed.p.with_groups(&sel);
        }
        Grip::Clips(id) => {
            let Some((t, i)) = base.find(*id) else { return };
            let kind = base.tracks[t].kind;
            let held = &base.tracks[t].clips[i];
            let all = || base.tracks.iter().filter(|t| !t.lock).flat_map(|t| &t.clips).filter(|c| ed.sel.contains(&c.id));
            let first = all().map(|c| c.start).min().unwrap_or(0);
            let last = all().map(|c| c.end()).max().unwrap_or(0);
            let d = snapped(&[held.start, held.end(), first, last], &ed.sel).max(-first);
            // -1 is below the main track
            let from = base.of_kind(kind).iter().position(|x| *x == t).map_or(-1, |r| r as i32);
            let rows = l.rows(&base);
            let below = kind == TrackKind::Video && under_main(&base, &rows, pos.y);
            let to = if below { -1 } else { row_at(&base, &rows, kind, pos.y) as i32 };
            let sel = ed.sel.clone();
            ed.redo_drag(|p| p.move_clips(&sel, d, kind, to - from));
            // no line when the clips had to go somewhere else
            line = line.filter(|_| ed.p.clip(*id).is_some_and(|c| c.start == held.start + d));
        }
        Grip::Edge { ids, start, at, ripple, stretch, skip } => {
            let to = at + snapped(&[*at], skip);
            ed.redo_drag(|p| {
                for id in ids {
                    match (stretch, start) {
                        (true, _) => p.stretch(*id, *start, to, *ripple),
                        (_, true) => p.trim_start(*id, to, *ripple),
                        _ => p.trim_end(*id, to, *ripple),
                    }
                }
            });
            if let Some(c) = ids.first().and_then(|id| ed.p.clip(*id)) {
                let secs = ed.p.fps.secs(c.len);
                note = Some(if *stretch && !c.bent() { tf!("{:.2}x, {secs:.2} s", c.speed) } else { tf!("{secs:.2} s") });
            }
        }
        Grip::Slip => {
            let sel = ed.sel.clone();
            ed.redo_drag(|p| {
                for id in sel {
                    // the picture follows the mouse, so the source goes the other way
                    let back = p.clip(id).is_some_and(|c| c.reverse);
                    p.slip(id, if back { moved } else { -moved });
                }
            });
        }
        Grip::Slide(id) => {
            let Some(c) = base.clip(*id) else { return };
            let ids = base.with_groups(&[*id].into());
            let d = snapped(&[c.start, c.end()], &ids);
            ed.redo_drag(|p| ids.iter().for_each(|id| p.slide(*id, d)));
        }
        Grip::Cut { ids, at } => {
            let to = at + snapped(&[*at], ids);
            ed.redo_drag(|p| ids.iter().for_each(|id| p.roll(*id, to)));
        }
        Grip::Fade { id, start } => ed.redo_drag(|p| {
            let Some(c) = p.clip_mut(*id) else { return };
            if *start {
                c.fade_in = (c.fade_in + moved).clamp(0, (c.len - c.fade_out).max(0));
            } else {
                c.fade_out = (c.fade_out - moved).clamp(0, (c.len - c.fade_in).max(0));
            }
        }),
        // a click with a shaky hand is no drag
        Grip::Marker(_) | Grip::MarkerEnd(_) | Grip::Range { .. } if (pos.x - drag.from.x).abs() < 3.0 => ed.p = base,
        Grip::Marker(at) => {
            let Some(m) = base.mark(*at) else { return };
            // those of a clip count from its start and stay inside
            let (zero, last) = match at {
                Mark::Clip(id, _) => base.clip(*id).map_or((0, 0), |c| (c.start, c.len - 1)),
                Mark::Line(_) => (0, i64::MAX),
            };
            let to = (m.t + snapped(&[zero + m.t], &none)).clamp(0, last);
            ed.redo_drag(|p| p.mark_mut(*at).into_iter().for_each(|m| m.t = to));
        }
        Grip::MarkerEnd(at) => {
            let Some(m) = base.mark(*at) else { return };
            let len = (m.len + snapped(&[m.t + m.len], &none)).max(0);
            ed.redo_drag(|p| p.mark_mut(*at).into_iter().for_each(|m| m.len = len));
            note = Some(tf!("{:.2} s", base.fps.secs(len)));
        }
        Grip::Range { start } => {
            let Some((a, b)) = base.range else { return };
            let to = if *start { a } else { b };
            let to = to + snapped(&[to], &none);
            ed.redo_drag(|p| p.range = Some(if *start { (to.clamp(0, b - 1), b) } else { (a, to.max(a + 1)) }));
        }
        Grip::Level { id, key } => {
            let Some((t, i)) = base.find(*id) else { return };
            let (track, c) = (&base.tracks[t], &base.tracks[t].clips[i]);
            let Some(row) = l.rows(&base).into_iter().find(|r| r.t == t) else { return };
            let rect = Rect::from_min_max(pos2(l.x(c.start), row.top + 1.0), pos2(l.x(c.end()), row.bottom - 2.0));
            let Some(on) = Level::new(track.kind, rect, l, c) else { return };
            let info = on.param.info();
            let stick = ed.snap && !m.shift;
            let to = |v: f32| {
                let y = on.y(v) + pos.y - drag.from.y;
                // 100% is easy to find again
                if stick && (y - on.y(info.default)).abs() < 4.0 { info.default } else { on.value(y) }
            };
            let mut shown = 0.0;
            ed.redo_drag(|p| {
                let a = p.tracks[t].clips[i].anim(on.param);
                let Some(n) = key.and_then(|t| a.keys.iter().position(|k| k.t == t)) else {
                    a.v = to(a.v);
                    a.keys.iter_mut().for_each(|k| k.v = to(k.v));
                    shown = a.keys.first().map_or(a.v, |k| k.v);
                    return;
                };
                // a keyframe stays between its neighbours
                let low = n.checked_sub(1).map_or(0, |n| a.keys[n].t + 1);
                let high = a.keys.get(n + 1).map_or(c.len, |k| k.t - 1).max(low);
                let k = &mut a.keys[n];
                (k.t, k.v) = ((k.t + moved).clamp(low, high), to(k.v));
                shown = k.v;
            });
            note = Some(format!("{} {:.0}{}", t!(info.name), shown * info.show, t!(info.unit)));
        }
        Grip::Speed { id, i, bend } => {
            let Some((t, n)) = base.find(*id) else { return };
            let c = &base.tracks[t].clips[n];
            let Some(row) = l.rows(&base).into_iter().find(|r| r.t == t) else { return };
            let rect = Rect::from_min_max(pos2(l.x(c.start), row.top + 1.0), pos2(l.x(c.end()), row.bottom - 2.0));
            let Some(on) = Speed::new(rect, l, c) else { return };
            let (i, mut bend) = (*i, bend.clone());
            let y = on.y(bend[i].1) + pos.y - drag.from.y;
            bend[i].1 = if ed.snap && !m.shift && (y - on.y(1.0)).abs() < 4.0 { 1.0 } else { on.value(y) };
            // up and down is what is wanted most, so sideways needs a clear move
            if i > 0 && i + 1 < bend.len() && (pos.x - drag.from.x).abs() > 6.0 {
                let to = bend[i].0 + share(&base, l, c, pos.x) - share(&base, l, c, drag.from.x);
                bend[i].0 = to.clamp(bend[i - 1].0 + 0.005, bend[i + 1].0 - 0.005);
            }
            set_bend(ed, *id, &bend);
            let secs = ed.p.clip(*id).map_or(0.0, |c| ed.p.fps.secs(c.len));
            note = Some(tf!("{}, {secs:.2} s", times(bend[i].1)));
        }
        Grip::Window { scroll, scale, side, strip } => {
            let d = (pos.x - drag.from.x) as f64 * overview::step(&base, *strip);
            let wide = (l.rect.width() / scale) as f64;
            if *side == 0 {
                ed.scroll = (scroll + d).max(0.0);
            } else {
                let least = (l.rect.width() / ZOOM.end()) as f64;
                let (a, b) = if *side < 0 {
                    ((scroll + d).clamp(0.0, scroll + wide - least), scroll + wide)
                } else {
                    (*scroll, scroll + (wide + d).max(least))
                };
                ed.scale = (l.rect.width() / (b - a) as f32).clamp(*ZOOM.start(), *ZOOM.end());
                ed.scroll = a;
                v.scale = ed.scale;
            }
        }
        Grip::Height(t) => ed.redo_drag(|p| {
            // tracks over the main one stand on their lower edge and grow upwards
            let up = p.of_kind(TrackKind::Video).iter().skip(1).any(|x| x == t);
            let more = (pos.y - drag.from.y) * if up { -1.0 } else { 1.0 };
            if let Some(t) = p.tracks.get_mut(*t) {
                t.height = (t.height + more).clamp(28.0, 200.0);
            }
        }),
    }
    (v.snap, v.note) = (line, note);
}

/// Files dragged in from another program. How long they are is not known yet, so a line shows where they begin.
fn from_outside(ed: &mut Editor, v: &mut View, l: &Lanes, ui: &egui::Ui, area: &Response) -> bool {
    let (pos, path) = ui.input(|i| {
        let hovered = i.raw.hovered_files.first().and_then(|f| f.path.clone());
        (i.pointer.latest_pos().filter(|p| area.rect.contains(*p)), ed.dropped.first().cloned().or(hovered))
    });
    let Some((pos, path)) = pos.zip(path) else {
        ed.over_tracks = false;
        return false;
    };
    if crate::export::captions::is_captions(&path) {
        // Their times count from the start of a video. When the clip under the mouse begins one, from there, and not from
        // a later piece of it.
        let frame = l.frame(pos.x).round() as i64;
        let main = ed.p.of_kind(TrackKind::Video).first().map(|&t| &ed.p.tracks[t]);
        let at = main.and_then(|t| Some(&t.clips[t.at(frame)?])).filter(|c| c.src_in < 0.1).map_or(0, |c| c.start);
        ed.over_tracks = ed.dropped.is_empty();
        (v.dropping, v.snap) = (ed.over_tracks, ed.over_tracks.then_some(at));
        if !ed.over_tracks {
            let files = std::mem::take(&mut ed.dropped);
            ed.import(files, Some(crate::ui::Drop { row: None, frame: at }));
        }
        return true;
    }
    // Alt shows the file in this clip instead of the one that is there
    if ed.dropped.is_empty() {
        v.swap = clip_at(&ed.p, l, pos).filter(|_| ui.input(|i| i.modifiers.alt));
    }
    if let Some(id) = v.swap {
        ed.sel = [id].into();
        ed.over_tracks = ed.dropped.is_empty();
        if ed.over_tracks {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            (v.dropping, v.snap, v.note) = (true, None, Some(tf!("Show {name} here, effects stay")));
        } else {
            v.dropping = false;
            ed.dropped.clear();
            ed.replace_with(Swap::Clip(id), path);
        }
        return true;
    }
    if luts::is_lut(&path) {
        let on = clip_under(&ed.p, l, pos);
        (ed.over_tracks, v.dropping, v.snap, v.target) = (ed.dropped.is_empty(), ed.dropped.is_empty(), None, on);
        if !ed.dropped.is_empty() {
            // the others go the usual way
            let files = ed.dropped.extract_if(.., |f| luts::is_lut(f)).collect();
            v.target = None;
            luts::add(ed, files, luts::on(on.into_iter().collect()));
        }
        return true;
    }
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let sound = ["mp3", "wav", "flac", "ogg", "opus", "m4a", "aac", "wma", "aiff", "aif"].contains(&ext.as_str());
    let kind = if sound { TrackKind::Audio } else { TrackKind::Video };
    let rows = l.rows(&ed.p);
    let row = row_at(&ed.p, &rows, kind, pos.y);
    let mut at = (l.frame(pos.x).round() as i64).max(0);
    let track = ed.p.of_kind(kind).get(row).copied();
    if let Some(t) = track.filter(|_| ed.p.magnetic && kind == TrackKind::Video && row == 0) {
        at = ed.p.tracks[t].gap_at(at);
    } else if ed.snap && !ui.input(|i| i.modifiers.shift) {
        at += ed.p.snap(&[at], &BTreeSet::new(), Some(v.head), (REACH / l.scale) as i64).map_or(0, |s| s.0);
    }
    if ed.dropped.is_empty() {
        (ed.over_tracks, v.dropping, v.snap) = (true, true, Some(at));
        if let Some(r) = rows.iter().find(|r| Some(r.t) == track) {
            let paint = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("dropping")));
            let rect = Rect::from_x_y_ranges(l.rect.x_range(), r.top..=r.bottom).intersect(l.rect);
            paint.rect_stroke(rect, theme::ROUND, Stroke::new(2.0, theme::TEXT), egui::StrokeKind::Inside);
        }
    } else {
        (ed.over_tracks, v.dropping, v.snap) = (false, false, None);
        let files = std::mem::take(&mut ed.dropped);
        ed.import(files, Some(crate::ui::Drop { row: Some((kind, row)), frame: at }));
    }
    true
}

/// A file or a transition from the library over the tracks. The change is really made while it hovers, so
/// what is seen is what letting go gives, and leaving takes it back.
pub(super) fn from_library(ed: &mut Editor, v: &mut View, l: &Lanes, ui: &egui::Ui, area: &Response) {
    let pos = ui.input(|i| i.pointer.latest_pos());
    v.target = None;
    // held at the upper or lower edge the tracks move, a small window shows no free place over the clips
    if let Some(pos) = pos.filter(|p| v.dropping && l.rect.contains(*p)) {
        let over = (pos.y - l.rect.bottom() + 14.0).max(0.0) - (l.rect.top() + 14.0 - pos.y).max(0.0);
        if over != 0.0 {
            v.y += over * 15.0 * ui.input(|i| i.stable_dt.min(0.1));
            ui.request_repaint();
        }
    }
    if from_outside(ed, v, l, ui, area) {
        return;
    }
    if let Some((kind, pos)) = area.dnd_hover_payload::<&'static TransKind>().zip(pos) {
        let id = transition_target(&ed.base, l, pos);
        let usual = ed.usual_turn();
        ed.redo_drag(|p| {
            if let Some(c) = id.and_then(|id| p.clip_mut(id)) {
                c.turn_into(kind.look.key, usual);
            }
        });
        v.dropping = true;
        if area.dnd_release_payload::<&'static TransKind>().is_some() {
            v.dropping = false;
            ed.sel = id.into_iter().collect();
            crate::ui::library::transitions::show_details(ed);
            id.into_iter().for_each(|id| ed.show_turn(id));
        }
        return;
    }
    // Effects go on the clip under the mouse. Beside the clips they become a clip of their own, an adjustment layer.
    let effects = area.dnd_hover_payload::<Dragged>();
    let on = pos.and_then(|pos| clip_under(&ed.base, l, pos));
    if let Some(kind) = effects.clone().filter(|_| pos.is_some() && (on.is_some() || ed.base.end() == 0)) {
        let id = on;
        v.snap = None;
        ed.redo_drag(|p| {
            if let Some(c) = id.and_then(|id| p.clip_mut(id)) {
                c.put_effects(&kind);
            }
        });
        v.dropping = true;
        if area.dnd_release_payload::<Dragged>().is_some() {
            v.dropping = false;
            if id.is_none() {
                ed.say("Drop an effect on a clip with a picture");
            }
            ed.sel = id.into_iter().collect();
            ed.go_see(&ed.sel.clone());
            ed.open_tab = Some(TAB);
        } else {
            v.target = id;
        }
        return;
    }
    // a file, or a clip that only needs an id and a place on a track of that kind
    let file = area.dnd_hover_payload::<Id>();
    let ready =
        area.dnd_hover_payload::<(TrackKind, Clip)>().or(effects.as_ref().map(|e| Arc::new((TrackKind::Video, Clip::layer(ed.p.fps, e)))));
    // a sound that is fetched once it is let go
    let far = area.dnd_hover_payload::<Found>();
    let Some(pos) = pos.filter(|_| file.is_some() || ready.is_some() || far.is_some()) else {
        if std::mem::take(&mut v.dropping) {
            ed.p = ed.base.clone();
            v.snap = None;
        }
        return;
    };
    let m = ui.input(|i| i.modifiers);
    let reach = if ed.snap && !m.shift { (REACH / l.scale) as i64 } else { -1 };
    let base: Arc<Project> = ed.base.clone();
    let (mut new, mut refused) = (None, None);
    v.snap = None;
    // Alt on a clip shows the file there instead of what it shows now
    if !ui.input(|i| i.pointer.any_released()) {
        // letting go of the key and the mouse at once still does what was shown
        v.swap = clip_at(&base, l, pos).filter(|_| m.alt && !m.command);
    }
    let on = file.as_ref().and_then(|f| Some((**f, v.swap?)));
    if let Some((file, id)) = on {
        let mut said = Err(String::new());
        ed.redo_drag(|p| said = p.replace(&[id].into(), file, false));
        let name = base.media(file).map_or("".into(), |m| m.shown());
        v.note = Some(match said {
            Ok(short) if short.is_empty() => tf!("Show {name} here, effects stay"),
            Ok(_) => tf!("Show {name} here, effects stay, the clip gets shorter"),
            Err(e) => tf!("Not possible: {e}"),
        });
        v.dropping = true;
        if area.dnd_release_payload::<Id>().is_some() {
            v.dropping = false;
            v.note = None;
        }
        // lights up the clip that is meant
        ed.sel = [id].into();
        return;
    }
    ed.redo_drag(|p| {
        let at = l.frame(pos.x).round() as i64;
        let made = match (&file, &ready) {
            (Some(m), _) => p.clip_from(**m, at.max(0)),
            (_, Some(c)) => Some((c.0, Clip { id: p.id(), start: at.max(0), ..c.1.clone() })),
            _ => far.as_ref().and_then(|f| {
                let id = p.id();
                p.media.push(f.soon(id));
                p.clip_from(id, at.max(0))
            }),
        };
        let Some((kind, mut c)) = made else {
            // a timeline that can not lie in this one
            refused = file.as_ref().and_then(|f| p.refuses(**f));
            return;
        };
        new = Some(c.id);
        if let Some((d, line)) = p.snap(&[c.start, c.end()], &BTreeSet::new(), Some(v.head), reach).filter(|s| c.start + s.0 >= 0) {
            c.start += d;
            v.snap = Some(line);
        }
        // text belongs on top of the picture, not into the main track. A material can be anywhere.
        let material = c.material().is_some();
        let lowest = (c.kind.drawn() && !material) as usize;
        let rows = l.rows(&base);
        if material && under_main(&base, &rows, pos.y) {
            return p.place_under(c);
        }
        let row = row_at(&base, &rows, kind, pos.y).max(lowest);
        let how = if m.command {
            Landing::Insert
        } else if m.alt {
            Landing::Overwrite
        } else {
            Landing::Fit
        };
        let gap = p.magnetic && kind == TrackKind::Video && row == 0;
        let start = p.drop_in(kind, c, row, at, how);
        if gap || start.is_none() {
            v.snap = start;
        }
    });
    v.note = refused.map(String::from);
    v.dropping = true;
    if let Some(f) = far {
        if area.dnd_release_payload::<Found>().is_some() {
            let place = new.and_then(|id| Some((ed.p.find(id)?.0, ed.p.clip(id)?.start)));
            let row = place.and_then(|p| ed.p.of_kind(TrackKind::Audio).iter().position(|t| *t == p.0));
            ed.p = base;
            (v.dropping, v.snap, v.note) = (false, None, None);
            if let Some((_, frame)) = place {
                ed.add_found((*f).clone(), Some(crate::ui::Drop { row: row.map(|r| (TrackKind::Audio, r)), frame }));
            }
        }
        return;
    }
    // asking for the wrong type would throw the payload away
    let released = match () {
        _ if file.is_some() => area.dnd_release_payload::<Id>().is_some(),
        _ if effects.is_some() => area.dnd_release_payload::<Dragged>().is_some(),
        _ => area.dnd_release_payload::<(TrackKind, Clip)>().is_some(),
    };
    if released {
        (v.dropping, v.dropped) = (false, true);
        v.snap = None;
        ed.sel = new.into_iter().collect();
        // a new text is typed over at once, wherever it came from
        let text = |id: &Id| ed.p.clip(*id).is_some_and(|c| matches!(c.kind, Kind::Text(_)) && !crate::ui::inspector::text::is_emoji(c));
        ed.focus_text = ed.sel.len() == 1 && ed.sel.iter().all(text);
        if effects.is_some() {
            ed.show_layer();
        }
    }
}

fn clip_at(p: &Project, l: &Lanes, pos: Pos2) -> Option<Id> {
    let row = l.rows(p).into_iter().find(|r| (r.top..r.bottom).contains(&pos.y))?;
    let track = p.tracks.get(row.t)?;
    Some(track.clips[track.at(l.frame(pos.x).floor() as i64)?].id)
}

/// the clip with a picture at `pos` that may be changed
fn clip_under(p: &Project, l: &Lanes, pos: Pos2) -> Option<Id> {
    let row = l.rows(p).into_iter().find(|r| (r.top..r.bottom).contains(&pos.y))?;
    let track = p.tracks.get(row.t).filter(|t| !t.lock && t.kind == TrackKind::Video)?;
    Some(track.clips[track.at(l.frame(pos.x).floor() as i64)?].id)
}

/// The clip that gets a transition dropped at `pos`: the one under the mouse, or the next one when
/// the mouse is closer to the cut between them.
fn transition_target(p: &Project, l: &Lanes, pos: Pos2) -> Option<Id> {
    let row = l.rows(p).into_iter().find(|r| (r.top..r.bottom).contains(&pos.y))?;
    let track = p.tracks.get(row.t).filter(|t| !t.lock)?;
    let at = l.frame(pos.x).floor() as i64;
    let i = track.at(at)?;
    let c = &track.clips[i];
    let next = track.clips.get(i + 1).filter(|n| n.start == c.end() && at - c.start > c.len / 2);
    Some(next.unwrap_or(c).id)
}
