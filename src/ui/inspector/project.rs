use super::{more, param_row};
use crate::model::*;
use crate::ui::widgets::{clock, elide};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align2, FontId, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, vec2};
use param_row::{Num, Row};

const CANVAS: [(&str, u32, u32); 5] =
    [("16:9", 1920, 1080), ("9:16", 1080, 1920), ("1:1", 1080, 1080), ("4:5", 1080, 1350), ("21:9", 2560, 1080)];

/// Shown while nothing is selected.
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    elide(ui.painter(), rect.left_center(), rect.width(), "Project", 14.0, theme::TEXT);
    let old = (ed.p.w, ed.p.h);
    let mut new = shapes(ui, old).unwrap_or(old);
    ui.add_space(4.0);
    rate(ed, ui);
    let mut row = Row::new(ui, "Length");
    row.text(row.all(), &clock(ed.p.fps.secs(ed.p.duration())));
    more(ui, "Project", |ui| {
        new = size(ui, old).unwrap_or(new);
        ui.add_space(4.0);
        markers(ed, ui);
    });
    if new != old {
        let p = ed.edit();
        (p.w, p.h) = new;
    }
}

fn shapes(ui: &mut Ui, now: (u32, u32)) -> Option<(u32, u32)> {
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
    let w = (area.width() + 4.0) / CANVAS.len() as f32;
    let mut new = None;
    for (i, (name, pw, ph)) in CANVAS.into_iter().enumerate() {
        let rect = Rect::from_min_size(area.min + vec2(w * i as f32, 0.0), vec2(w - 4.0, area.height()));
        let r = ui.interact(rect, ui.scope_id().with(name), Sense::click());
        // any size of the same shape counts
        let on = pw * now.1 == ph * now.0 || (pw, ph) == now;
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
        ui.painter().rect_filled(rect, 3.0, if on { theme::LINE } else { theme::BACK });
        let color = if on || r.hovered() { theme::TEXT } else { theme::DIM };
        let k = 28.0 / pw.max(ph) as f32;
        let shape = Rect::from_center_size(rect.center() - vec2(0.0, 9.0), vec2(pw as f32 * k, ph as f32 * k));
        ui.painter().rect_stroke(shape, 2.0, Stroke::new(1.3, color), StrokeKind::Middle);
        ui.painter().text(rect.center_bottom() - vec2(0.0, 10.0), Align2::CENTER_CENTER, name, FontId::proportional(11.5), color);
        if r.on_hover_text(format!("{pw} x {ph}")).clicked() {
            new = Some((pw, ph));
        }
    }
    new
}

fn size(ui: &mut Ui, (w, h): (u32, u32)) -> Option<(u32, u32)> {
    let n = Num { min: 16.0, max: 7680.0, slide: (0.0, 0.0), log: false, step: 2.0, decimals: 0, unit: "" };
    let mut row = Row::new(ui, "Size");
    let area = row.wide();
    let half = vec2((area.width() - 6.0) / 2.0, area.height());
    // encoders want even numbers
    let even = |v: f64| v as u32 / 2 * 2;
    let wide = row.number(Rect::from_min_size(area.min, half), "W ", (w as f64, false), &n);
    let high = row.number(Rect::from_min_size(area.min + vec2(half.x + 6.0, 0.0), half), "H ", (h as f64, false), &n);
    (wide.is_some() || high.is_some()).then(|| (wide.map_or(w, even), high.map_or(h, even)))
}

fn rate(ed: &mut Editor, ui: &mut Ui) {
    let mut row = Row::new(ui, "Frame rate");
    let area = row.wide();
    let name = |f: Fps| if f.den == 1 { f.num.to_string() } else { format!("{:.3}", f.f64()) };
    let old = ed.p.fps;
    let mut pick = old;
    row.ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        egui::ComboBox::from_id_salt("fps").width(area.width()).height(320.0).selected_text(format!("{} fps", name(old))).show_ui(
            ui,
            |ui| {
                for f in Fps::usual() {
                    ui.selectable_value(&mut pick, f, format!("{} fps", name(f)));
                }
            },
        )
    });
    if pick != old {
        let head = ed.head();
        ed.edit().set_fps(pick);
        // stay at the same moment
        ed.seek((head as f64 * pick.f64() / old.f64()).round() as i64);
    }
}

fn markers(ed: &mut Editor, ui: &mut Ui) {
    let p = ed.p.clone();
    if p.markers.is_empty() {
        ui.label(RichText::new("Press M to add a marker at the playhead.").size(12.0).color(theme::DIM));
    }
    let mut remove = None;
    for (i, m) in p.markers.iter().enumerate() {
        // by time, so typing goes on in the right marker when another one is removed
        ui.push_id(m.t, |ui| {
            let mut now = m.clone();
            let mut row = Row::new(ui, "");
            let (left, mid) = (row.name.rect, row.all());
            let swatch = Rect::from_min_size(left.min + vec2(0.0, 2.0), vec2(16.0, left.height() - 4.0));
            let [r, g, b] = m.color;
            if let Some([r, g, b, _]) = row.color(swatch, [r, g, b, 255]) {
                now.color = [r, g, b];
            }
            let time = Rect::from_min_max(egui::pos2(swatch.right() + 6.0, left.top()), left.max);
            let at = stamp(p.fps, m.t);
            if row.icon(time, "Go to this marker", |paint, r, c| elide(paint, r.left_center(), r.width(), &at, 12.0, c)).clicked() {
                ed.seek(m.t);
            }
            let close = Rect::from_min_max(egui::pos2(mid.right() - 18.0, mid.top()), mid.max);
            if row.icon(close, "Remove the marker", param_row::cross).clicked() {
                remove = Some(i);
            }
            let field = Rect::from_min_max(mid.min, egui::pos2(close.left() - 4.0, mid.bottom()));
            row.ui.put(field, TextEdit::singleline(&mut now.name).hint_text("Name").margin(vec2(5.0, 2.0)));
            let mut row = Row::new(ui, " ");
            let field = Rect::from_min_max(egui::pos2(mid.left(), row.control.top()), egui::pos2(field.right(), row.control.bottom()));
            row.ui.put(field, TextEdit::singleline(&mut now.note).hint_text("Note").margin(vec2(5.0, 2.0)).text_color(theme::DIM));
            ui.add_space(4.0);
            if now != *m {
                ed.edit().markers[i] = now;
            }
        });
    }
    if let Some(i) = remove {
        ed.edit().markers.remove(i);
    }
}

/// minutes, seconds and frames
fn stamp(fps: Fps, frame: i64) -> String {
    let secs = fps.secs(frame).floor();
    let first = (secs * fps.f64()).ceil() as i64;
    format!("{}:{:02}", clock(secs), frame - first)
}
