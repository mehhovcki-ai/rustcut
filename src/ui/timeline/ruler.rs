//! The ruler of the timeline: ticks, labels, the range and the markers, and the mouse on them.
use super::drag::{Drag, Grip};
use super::{Lanes, View, tag, timecode};
use crate::model::*;
use crate::ui::widgets::{name_field, ring, seen};
use crate::ui::{Action, Editor, theme};
use eframe::egui::{self, Align2, Color32, CursorIcon, Pos2, Rect, Response, Sense, Shape, Stroke, pos2, vec2};

/// marker, end of a marker that has a length, or end of the range under the mouse
fn hit(p: &Project, l: &Lanes, x: f32) -> Option<Grip> {
    let far = |f: i64| (l.x(f) - x).abs();
    let marks = || p.markers.iter().enumerate();
    let marker = marks().min_by(|a, b| far(a.1.t).total_cmp(&far(b.1.t)));
    if let Some((i, _)) = marker.filter(|(_, m)| far(m.t) <= 6.0) {
        return Some(Grip::Marker(Mark::Line(i)));
    }
    if let Some((i, _)) = marks().find(|(_, m)| m.len > 0 && far(m.t + m.len) <= 5.0) {
        return Some(Grip::MarkerEnd(Mark::Line(i)));
    }
    let (a, b) = p.range?;
    let start = far(a) < far(b);
    (far(a).min(far(b)) <= 5.0).then_some(Grip::Range { start })
}

pub(super) fn input(ed: &mut Editor, v: &mut View, l: &Lanes, ui: &egui::Ui, bar: Response) -> Response {
    let Some(pos) = bar.hover_pos() else { return bar };
    let under = hit(&ed.p, l, pos.x);
    if v.drag.is_none() && bar.contains_pointer() && ui.input(|i| i.pointer.primary_pressed()) {
        v.drag = Some(Drag::new(under.clone().unwrap_or(Grip::Playhead), l, pos));
    }
    let Some(Grip::Marker(at)) = under else {
        if bar.double_clicked() && under.is_none() {
            // the first of the two clicks has moved the playhead here
            ed.act(Action::Marker);
            let new = ed.p.markers.iter().position(|m| m.t == ed.head());
            v.marker = new.map(|i| (Mark::Line(i), pos2(l.x(ed.head()), bar.rect.bottom()), true));
        }
        return if under.is_some() { bar.on_hover_cursor(CursorIcon::ResizeHorizontal) } else { bar };
    };
    let Some(m) = ed.p.mark(at).cloned() else { return bar };
    if bar.double_clicked() || bar.secondary_clicked() {
        v.marker = Some((at, pos2(l.x(m.t), bar.rect.bottom()), true));
    } else if bar.clicked() {
        ed.seek(m.t);
    }
    if v.marker.is_some() || v.drag.is_some() {
        return bar;
    }
    bar.on_hover_cursor(CursorIcon::Grab).on_hover_ui_at_pointer(|ui| about(ui, &m, m.t, ed.p.fps))
}

/// what a marker says while the mouse is on it
pub(super) fn about(ui: &mut egui::Ui, m: &Marker, at: i64, fps: Fps) {
    ui.label(if m.name.is_empty() { t!("Marker").into() } else { seen(&crate::lang::given(&m.name)).into_owned() });
    let until = if m.len > 0 { tf!(" to {}", timecode(fps, at + m.len)) } else { String::new() };
    ui.weak(timecode(fps, at) + &until);
    if !m.note.is_empty() {
        ui.label(seen(&m.note));
    }
}

/// name, note, colour and length of a marker
pub(super) fn edit_marker(ed: &mut Editor, v: &mut View, bar: &Response) {
    let Some((which, at, focus)) = v.marker else { return };
    let Some(old) = ed.p.mark(which).cloned() else {
        v.marker = None;
        return;
    };
    let (mut m, mut open, mut delete) = (old.clone(), true, false);
    let fps = ed.p.fps;
    let mut done = false;
    egui::Popup::from_response(bar)
        .id(egui::Id::unique("marker"))
        .at_position(at)
        .open_bool(&mut open)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(220.0);
            let field = |n: &mut String| ui.add(egui::TextEdit::singleline(n).hint_text(t!("Name")).desired_width(f32::INFINITY));
            let name = name_field(&mut m.name, field);
            if focus {
                name.request_focus();
                v.marker = Some((which, at, !name.has_focus()));
            }
            done = name.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add(egui::TextEdit::multiline(&mut m.note).hint_text(t!("Note")).desired_rows(3).desired_width(f32::INFINITY));
            ui.horizontal(|ui| {
                ui.label(t!("Lasts"));
                let mut secs = fps.secs(m.len);
                if ui.add(egui::DragValue::new(&mut secs).speed(0.05).range(0.0..=36000.0).max_decimals(2).suffix(t!(" s"))).changed() {
                    m.len = (secs * fps.f64()).round() as i64;
                }
            });
            ui.horizontal(|ui| {
                for c in theme::MARKERS {
                    let (r, dot) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::CLICK);
                    ui.painter().rect_filled(r.shrink(3.0), theme::ROUND, color(c));
                    if c == m.color {
                        ring(ui.painter(), r, true);
                    }
                    if dot.clicked() {
                        m.color = c;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| delete = ui.button(t!("Delete")).clicked());
            });
        });
    if delete {
        ed.edit().remove_mark(which);
    } else if m != old
        && let Some(x) = ed.edit().mark_mut(which)
    {
        // what somebody writes on is theirs, the next search leaves it alone
        m.found &= (&m.name, &m.note) == (&old.name, &old.note);
        *x = m;
    }
    if delete || done || !open {
        v.marker = None;
    }
}

pub(super) fn color([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// frames between two labels, and between two ticks
fn steps(scale: f32, fps: Fps) -> (i64, i64) {
    let n = (fps.f64().round() as i64).max(1);
    const SECS: [i64; 15] = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 18000];
    // below a second only steps that end on the full second
    let all = (1..n).filter(|d| n % d == 0).chain(SECS.map(|s| s * n));
    let big = all.into_iter().find(|s| *s as f32 * scale >= 90.0).unwrap_or(36000 * n);
    let parts = [10, 6, 5, 4, 3, 2].into_iter().find(|d| big % d == 0 && (big / d) as f32 * scale >= 7.0).unwrap_or(1);
    (big, big / parts)
}

pub(super) fn paint(ed: &Editor, v: &View, l: &Lanes, ui: &egui::Ui, rect: Rect) {
    let paint = ui.painter().with_clip_rect(rect);
    paint.rect_filled(rect, 0.0, theme::PANEL);
    if let Some((a, b)) = ed.p.range {
        let r = Rect::from_x_y_ranges(l.x(a)..=l.x(b), rect.y_range());
        paint.rect_filled(r, 0.0, theme::LINE);
        for x in [r.left(), r.right() - 3.0] {
            paint.rect_filled(Rect::from_min_size(pos2(x, r.top()), vec2(3.0, r.height())), 0.0, theme::DIM);
        }
    }
    let (big, small) = steps(l.scale, ed.p.fps);
    let taken = tag(rect, l.x(v.head));
    let mut f = l.scroll as i64 / big * big;
    while l.x(f) <= rect.right() {
        let x = l.x(f);
        let label = f % big == 0;
        let y = rect.bottom() - if label { 10.0 } else { 5.0 };
        paint.vline(x, y..=rect.bottom(), Stroke::new(1.0, theme::DIM.gamma_multiply(if label { 0.9 } else { 0.5 })));
        if label {
            let at = pos2(x + 4.0, rect.top() + 2.0);
            if at.x < taken.right() + 2.0 && at.x + taken.width() - 10.0 > taken.left() {
                f += small;
                continue;
            }
            paint.text(at, Align2::LEFT_TOP, timecode(ed.p.fps, f), theme::SMALL, theme::DIM);
        }
        f += small;
    }
    paint.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, theme::LINE));
    for m in &ed.p.markers {
        if m.len > 0 {
            let r = Rect::from_x_y_ranges(l.x(m.t)..=l.x(m.t + m.len), rect.bottom() - 6.0..=rect.bottom() - 1.0);
            paint.rect_filled(r, 0.0, color(m.color).gamma_multiply(0.6));
            paint.vline(r.right(), r.top() - 4.0..=r.bottom(), Stroke::new(2.0, color(m.color)));
        }
        let at = |dx: f32, dy: f32| -> Pos2 { pos2(l.x(m.t) + dx, rect.bottom() + dy) };
        let flag = vec![at(-5.0, -13.0), at(5.0, -13.0), at(5.0, -6.0), at(0.0, -1.0), at(-5.0, -6.0)];
        paint.add(Shape::convex_polygon(flag, color(m.color), Stroke::new(1.0, theme::BACK)));
    }
}

#[test]
fn ticks_fit_every_zoom() {
    for fps in [Fps { num: 24000, den: 1001 }, Fps { num: 30, den: 1 }, Fps { num: 240, den: 1 }] {
        for scale in [0.002, 0.03, 0.5, 4.0, 60.0] {
            let (big, small) = steps(scale, fps);
            assert!(big % small == 0 && big as f32 * scale >= 50.0, "{big} {small} at {scale}");
            assert!((big as f32) * scale < 700.0, "labels too far apart: {big} at {scale}");
        }
    }
}
