use super::{Lanes, Row, View};
use crate::model::*;
use crate::ui::{Action, Editor};
use eframe::egui::{self, CursorIcon, Modifiers, PointerButton, Pos2, Rect, Response, pos2};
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
    Marker(usize),
    Range {
        start: bool,
    },
    Height(usize),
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
    Edge { start: bool },
    Fade { start: bool },
}

/// clip and part of it under the mouse, nothing on locked tracks
fn hit(ed: &Editor, l: &Lanes, pos: Pos2) -> Option<(Id, Part)> {
    let row = l.rows(&ed.p).into_iter().find(|r| (r.top..r.bottom).contains(&pos.y))?;
    let track = &ed.p.tracks[row.t];
    let c = &track.clips[track.at(l.frame(pos.x).floor() as i64).filter(|_| !track.lock)?];
    let (a, b) = (l.x(c.start), l.x(c.end()));
    if pos.y < row.top + BAR
        && let Some([x, y]) = fade_handles(c, l)
        && let Some(start) = [(x, true), (y, false)].into_iter().find_map(|(x, s)| ((pos.x - x).abs() <= 5.0).then_some(s))
    {
        return Some((c.id, Part::Fade { start }));
    }
    let near = 8f32.min((b - a) / 4.0);
    let part = match pos.x {
        x if x < a + near => Part::Edge { start: true },
        x if x > b - near => Part::Edge { start: false },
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
    if ed.blade {
        blade(ed, v, l, ui, area, under.map(|h| h.0));
        return;
    }
    if let Some((id, part)) = under {
        let icon = match part {
            Part::Fade { .. } => CursorIcon::PointingHand,
            Part::Edge { start } if m.command && !m.alt && cut_at(&ed.p, id, start).is_some() => CursorIcon::ResizeColumn,
            Part::Edge { .. } if !m.alt => CursorIcon::ResizeHorizontal,
            _ if m.alt => CursorIcon::ResizeEast,
            _ => CursorIcon::Grab,
        };
        ui.set_cursor_icon(icon);
    }
    if area.clicked() && ed.p.duration() == 0 {
        ed.act(Action::Import);
    }
    if area.double_clicked() && v.hover.and_then(|id| ed.p.clip(id)).is_some_and(|c| matches!(c.kind, Kind::Text(_))) {
        ed.focus_text = true;
    }
    if area.clicked() || area.secondary_clicked() {
        let ids = under.map(|h| ed.p.with_groups(&[h.0].into())).unwrap_or_default();
        let known = under.is_some_and(|h| ed.sel.contains(&h.0));
        if area.secondary_clicked() {
            v.menu = v.hover;
            if !known {
                ed.sel = ids;
            }
        } else if !more {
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
                if more && !m.alt { ed.sel.extend(ids) } else { ed.sel = ids }
            }
            match part {
                Part::Fade { start } => Grip::Fade { id, start },
                Part::Edge { start } if !m.alt => match cut_at(&ed.p, id, start).filter(|_| m.command) {
                    Some((ids, at)) => Grip::Cut { ids, at },
                    None => edge(ed, id, start),
                },
                _ if m.alt && m.shift => Grip::Slide(id),
                _ if m.alt => Grip::Slip,
                _ => Grip::Clips(id),
            }
        }
    };
    v.drag = Some(Drag::new(grip, l, pos));
}

/// a line over the clip under the mouse, and a click cuts there
fn blade(ed: &mut Editor, v: &mut View, l: &Lanes, ui: &egui::Ui, area: &Response, id: Option<Id>) {
    let (Some(id), Some(pos)) = (id, area.hover_pos()) else { return };
    ui.set_cursor_icon(CursorIcon::Crosshair);
    let at = l.frame(pos.x).round() as i64;
    let near = |f: &i64| ed.snap && !ui.input(|i| i.modifiers.shift) && (l.x(*f) - pos.x).abs() <= REACH;
    let to = ed.p.markers.iter().map(|m| m.t).chain([v.head]).filter(near).min_by_key(|f| (f - at).abs());
    v.snap = to;
    let at = to.unwrap_or(at);
    v.cut = Some((id, at));
    if area.clicked() {
        ed.edit().split(id, at);
    }
}

/// trim everything selected that has an edge at the same place
fn edge(ed: &Editor, id: Id, start: bool) -> Grip {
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
    Grip::Edge { ids, start, at, ripple, skip }
}

/// position among the tracks of one kind. Outside of all tracks this is one more than there are.
fn row_at(p: &Project, rows: &[Row], kind: TrackKind, y: f32) -> usize {
    let below = |r: &&Row| if kind == TrackKind::Video { r.top > y } else { r.bottom <= y };
    rows.iter().filter(|r| p.tracks[r.t].kind == kind).filter(below).count()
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
        Grip::Edge { .. } | Grip::Range { .. } => CursorIcon::ResizeHorizontal,
        Grip::Slip | Grip::Slide(_) => CursorIcon::ResizeEast,
        Grip::Cut { .. } => CursorIcon::ResizeColumn,
        Grip::Height(_) => CursorIcon::ResizeVertical,
    });

    // scroll along near both ends, but not for a drag that only started there
    let (left, right) = (l.rect.left() + 24.0, l.rect.right() - 24.0);
    let over = (pos.x - right).max(0.0) * (pos.x > d.from.x) as u8 as f32 - (left - pos.x).clamp(0.0, 60.0) * (pos.x < d.from.x) as u8 as f32;
    if over != 0.0 && !matches!(d.grip, Grip::Height(_)) {
        ed.scroll = (ed.scroll + (over * 20.0 * dt / ed.scale) as f64).max(0.0);
        ui.request_repaint();
    }
    v.drag = Some(d);
}

fn step(ed: &mut Editor, v: &mut View, l: &Lanes, drag: &Drag, pos: Pos2, m: Modifiers) {
    let moved = (l.frame(pos.x) - drag.frame).round() as i64;
    let base = ed.base.clone();
    let mut line = None;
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
            if to != ed.head() {
                ed.seek(to);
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
            let from = base.of_kind(kind).iter().position(|x| *x == t).unwrap_or(0);
            let to = row_at(&base, &l.rows(&base), kind, pos.y);
            let sel = ed.sel.clone();
            ed.redo_drag(|p| p.move_clips(&sel, d, kind, to as i32 - from as i32));
            // no line when the clips had to go somewhere else
            line = line.filter(|_| ed.p.clip(*id).is_some_and(|c| c.start == held.start + d));
        }
        Grip::Edge { ids, start, at, ripple, skip } => {
            let to = at + snapped(&[*at], skip);
            ed.redo_drag(|p| {
                for id in ids {
                    if *start { p.trim_start(*id, to, *ripple) } else { p.trim_end(*id, to, *ripple) }
                }
            });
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
        Grip::Marker(_) | Grip::Range { .. } if (pos.x - drag.from.x).abs() < 3.0 => ed.p = base,
        Grip::Marker(i) => {
            let Some(at) = base.markers.get(*i).map(|m| m.t) else { return };
            let to = (at + snapped(&[at], &none)).max(0);
            ed.redo_drag(|p| p.markers[*i].t = to);
        }
        Grip::Range { start } => {
            let Some((a, b)) = base.range else { return };
            let to = if *start { a } else { b };
            let to = to + snapped(&[to], &none);
            ed.redo_drag(|p| p.range = Some(if *start { (to.clamp(0, b - 1), b) } else { (a, to.max(a + 1)) }));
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
    v.snap = line;
}

/// A file from the media bin over the tracks. The clip is really there while it hovers, so what
/// is seen is what letting go gives, and leaving takes it out again.
pub(super) fn from_bin(ed: &mut Editor, v: &mut View, l: &Lanes, ui: &egui::Ui, area: &Response) {
    let over = area.dnd_hover_payload::<Id>().zip(ui.input(|i| i.pointer.latest_pos()));
    let Some((media, pos)) = over else {
        if std::mem::take(&mut v.dropping) {
            ed.p = ed.base.clone();
            v.snap = None;
        }
        return;
    };
    let m = ui.input(|i| i.modifiers);
    let reach = if ed.snap && !m.shift { (REACH / l.scale) as i64 } else { -1 };
    let base: Arc<Project> = ed.base.clone();
    let mut new = None;
    v.snap = None;
    ed.redo_drag(|p| {
        let at = l.frame(pos.x).round() as i64;
        let Some((kind, mut c)) = p.clip_from(*media, at.max(0)) else { return };
        new = Some(c.id);
        if let Some((d, line)) = p.snap(&[c.start, c.end()], &BTreeSet::new(), Some(v.head), reach).filter(|s| c.start + s.0 >= 0) {
            c.start += d;
            v.snap = Some(line);
        }
        let row = row_at(&base, &l.rows(&base), kind, pos.y);
        while p.of_kind(kind).len() <= row {
            p.add_track(kind);
        }
        let t = p.of_kind(kind)[row];
        let track = &mut p.tracks[t];
        if track.lock {
            p.place(kind, c);
        } else if p.magnetic && kind == TrackKind::Video && row == 0 {
            // between two clips, whichever gap is closer
            let end = track.clips.last().map_or(0, |c| c.end());
            c.start = track.clips.iter().find(|o| o.start + o.len / 2 > at).map_or(end, |o| o.start);
            v.snap = Some(c.start);
            p.insert(t, c);
        } else if m.command {
            p.insert(t, c);
        } else if m.alt {
            p.overwrite(t, c);
        } else if track.free(c.start, c.end()) {
            track.clips.push(c);
            track.sort();
        } else {
            v.snap = None;
            p.place(kind, c);
        }
    });
    v.dropping = true;
    if area.dnd_release_payload::<Id>().is_some() {
        v.dropping = false;
        v.snap = None;
        ed.sel = new.into_iter().collect();
    }
}
