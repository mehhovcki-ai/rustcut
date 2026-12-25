use crate::ui::widgets::{self, Icon};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Color32, Painter, Rect, Shape, Stroke, StrokeKind, Ui, vec2};

mod media;
mod text;
mod transitions;

type Show = fn(&mut Editor, &mut Ui);

/// everything that can be added to the timeline, one line per tab
const TABS: [(&str, Icon, Show); 3] =
    [("Media", media_icon, media::show), ("Text", text_icon, text::show), ("Transitions", transition_icon, transitions::show)];

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let all = ui.max_rect();
    let id = egui::Id::unique("library tab");
    let mut open: usize = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    if let Some(i) = widgets::tabs(ui, &TABS.map(|(name, icon, _)| (name, Some(icon))), open) {
        open = i;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    ui.add_space(6.0);
    ui.push_id(open, |ui| TABS[open].2(ed, ui));
    if ui.input(|i| !i.raw.hovered_files.is_empty()) {
        ui.painter().rect_stroke(all, 3.0, Stroke::new(2.0, theme::TEXT), StrokeKind::Inside);
    }
}

fn media_icon(paint: &Painter, r: Rect, color: Color32) {
    paint.rect_stroke(r.shrink2(vec2(1.0, 0.5)), 2.0, Stroke::new(1.3, color), StrokeKind::Middle);
    let c = r.center();
    paint.add(Shape::convex_polygon(vec![c + vec2(-2.0, -3.0), c + vec2(3.0, 0.0), c + vec2(-2.0, 3.0)], color, Stroke::NONE));
}

fn text_icon(paint: &Painter, r: Rect, color: Color32) {
    let (c, line) = (r.center(), Stroke::new(1.6, color));
    paint.line_segment([c + vec2(-6.0, -6.0), c + vec2(6.0, -6.0)], line);
    paint.line_segment([c + vec2(0.0, -6.0), c + vec2(0.0, 7.0)], line);
}

fn transition_icon(paint: &Painter, r: Rect, color: Color32) {
    let c = r.center();
    for side in [-1.0, 1.0] {
        let points = [vec2(8.0, -6.0), vec2(0.5, 0.0), vec2(8.0, 6.0)].map(|v| c + vec2(v.x * side, v.y));
        paint.add(Shape::convex_polygon(points.to_vec(), Color32::TRANSPARENT, Stroke::new(1.3, color)));
    }
}
