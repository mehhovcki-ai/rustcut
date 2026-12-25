use super::drag::{Drag, Grip};
use super::{Lanes, View, timecode};
use crate::model::*;
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, pos2, vec2};

/// marker colours to pick from
const COLORS: [[u8; 3]; 6] = [[255, 214, 92], [232, 84, 72], [110, 190, 110], [90, 160, 220], [180, 120, 210], [222, 222, 218]];

/// marker or end of the range under the mouse
fn hit(p: &Project, l: &Lanes, x: f32) -> Option<Grip> {
    let far = |f: i64| (l.x(f) - x).abs();
    let marker = (0..p.markers.len()).min_by(|a, b| far(p.markers[*a].t).total_cmp(&far(p.markers[*b].t)));
    if let Some(i) = marker.filter(|i| far(p.markers[*i].t) <= 6.0) {
        return Some(Grip::Marker(i));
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
    let Some(Grip::Marker(i)) = under else {
        return if under.is_some() { bar.on_hover_cursor(CursorIcon::ResizeHorizontal) } else { bar };
    };
    let m = ed.p.markers[i].clone();
    if bar.double_clicked() || bar.secondary_clicked() {
        v.marker = Some((i, pos2(l.x(m.t), bar.rect.bottom()), true));
    } else if bar.clicked() {
        ed.seek(m.t);
    }
    if v.marker.is_some() || v.drag.is_some() {
        return bar;
    }
    bar.on_hover_cursor(CursorIcon::Grab).on_hover_ui_at_pointer(|ui| {
        ui.label(if m.name.is_empty() { "Marker" } else { &m.name });
        ui.colored_label(theme::DIM, timecode(m.t, ed.p.fps));
        if !m.note.is_empty() {
            ui.label(&m.note);
        }
    })
}

/// name, note and colour of a marker
pub(super) fn edit_marker(ed: &mut Editor, v: &mut View, bar: &Response) {
    let Some((i, at, focus)) = v.marker else { return };
    let Some(old) = ed.p.markers.get(i).cloned() else {
        v.marker = None;
        return;
    };
    let (mut m, mut open, mut delete) = (old.clone(), true, false);
    egui::Popup::from_response(bar)
        .id(egui::Id::unique("marker"))
        .at_position(at)
        .open_bool(&mut open)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(220.0);
            let name = ui.add(egui::TextEdit::singleline(&mut m.name).hint_text("Name").desired_width(f32::INFINITY));
            if focus {
                name.request_focus();
                v.marker = Some((i, at, !name.has_focus()));
            }
            ui.add(egui::TextEdit::multiline(&mut m.note).hint_text("Note").desired_rows(3).desired_width(f32::INFINITY));
            ui.horizontal(|ui| {
                for c in COLORS {
                    let (r, dot) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::CLICK);
                    ui.painter().rect_filled(r.shrink(2.0), 2.0, color(c));
                    if c == m.color {
                        ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, theme::TEXT), egui::StrokeKind::Inside);
                    }
                    if dot.clicked() {
                        m.color = c;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| delete = ui.button("Delete").clicked());
            });
        });
    if delete {
        ed.edit().markers.remove(i);
    } else if m != old {
        ed.edit().markers[i] = m;
    }
    if delete || !open {
        v.marker = None;
    }
}

fn color([r, g, b]: [u8; 3]) -> Color32 {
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

pub(super) fn paint(ed: &Editor, l: &Lanes, ui: &egui::Ui, rect: Rect) {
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
    let mut f = l.scroll as i64 / big * big;
    while l.x(f) <= rect.right() {
        let x = l.x(f);
        let label = f % big == 0;
        let y = rect.bottom() - if label { 10.0 } else { 5.0 };
        paint.vline(x, y..=rect.bottom(), Stroke::new(1.0, theme::DIM.gamma_multiply(if label { 0.9 } else { 0.5 })));
        if label {
            let at = pos2(x + 4.0, rect.top() + 2.0);
            paint.text(at, Align2::LEFT_TOP, timecode(f, ed.p.fps), FontId::proportional(10.5), theme::DIM);
        }
        f += small;
    }
    paint.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, theme::LINE));
    for m in &ed.p.markers {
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
    assert_eq!(timecode(3661 * 30 + 7, Fps { num: 30000, den: 1001 }), "01:01:01:07");
}
