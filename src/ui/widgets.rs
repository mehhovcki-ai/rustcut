//! Small parts both side panels are made of.
use crate::ui::theme;
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

pub type Icon = fn(&Painter, Rect, Color32);

/// Tabs over a panel, returns the one that was clicked.
pub fn tabs(ui: &mut Ui, tabs: &[(&str, Option<Icon>)], open: usize) -> Option<usize> {
    let icons = tabs.iter().any(|t| t.1.is_some());
    let font = FontId::proportional(if icons { 11.5 } else { 13.0 });
    let area = ui.allocate_exact_size(vec2(ui.available_width(), if icons { 46.0 } else { 30.0 }), Sense::hover()).0;
    let mut hit = None;
    let mut x = area.left();
    for (i, (name, icon)) in tabs.iter().enumerate() {
        let r = ui.push_id(name, |ui| {
            let w = ui.painter().layout_no_wrap(name.to_string(), font.clone(), theme::TEXT).size().x + 20.0;
            ui.interact(Rect::from_min_size(pos2(x, area.top()), vec2(w.max(48.0), area.height())), ui.scope_id(), Sense::click())
        });
        let (r, on) = (r.inner, i == open);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, *name));
        let color = if on || r.hovered() { theme::TEXT } else { theme::DIM };
        let paint = ui.painter();
        if let Some(icon) = icon {
            icon(paint, Rect::from_center_size(r.rect.center() - vec2(0.0, 9.0), vec2(18.0, 14.0)), color);
        }
        let down = if icon.is_some() { 11.0 } else { 0.0 };
        paint.text(r.rect.center() + vec2(0.0, down), Align2::CENTER_CENTER, name, font.clone(), color);
        if on {
            paint.hline(r.rect.x_range().shrink(8.0), area.bottom() - 1.0, Stroke::new(2.0, theme::TEXT));
        }
        if r.clicked() {
            hit = Some(i);
        }
        x = r.rect.right();
    }
    ui.painter().hline(area.x_range(), area.bottom(), Stroke::new(1.0, theme::LINE));
    hit
}

/// `count` things next to each other, as many per line as fit. Only those on screen are asked for.
pub fn grid(ui: &mut Ui, count: usize, narrowest: f32, height: impl Fn(f32) -> f32, item: &mut dyn FnMut(&mut Ui, usize, Rect)) {
    const GAP: f32 = 8.0;
    let wide = ui.available_width() - 4.0;
    let columns = ((wide + GAP) / (narrowest + GAP)).floor().max(1.0) as usize;
    let w = ((wide + GAP) / columns as f32 - GAP).floor();
    let h = height(w);
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, h, count.div_ceil(columns), |ui, rows| {
        for row in rows {
            let (line, _) = ui.allocate_exact_size(vec2(wide, h), Sense::hover());
            for i in row * columns..((row + 1) * columns).min(count) {
                let left = line.min + vec2((w + GAP) * (i - row * columns) as f32, 0.0);
                item(ui, i, Rect::from_min_size(left, vec2(w, h)));
            }
        }
    });
}

/// A thing of the library with its picture and name.
pub struct Card {
    pub r: Response,
    pub pic: Rect,
    pub over: bool,
}

pub const CARD_NAME: f32 = 20.0;

impl Card {
    pub fn new(ui: &Ui, rect: Rect, name: &str) -> Card {
        let r = ui.interact(rect, ui.scope_id().with(name), Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let pic = rect.with_max_y(rect.bottom() - CARD_NAME);
        elide(ui.painter(), pos2(pic.left() + 1.0, pic.bottom() + 10.0), rect.width(), name, 12.0, theme::TEXT);
        ui.painter().rect_filled(pic, 3.0, theme::BACK);
        Card { over: r.contains_pointer(), r, pic }
    }
    /// goes on top of the picture, true when the thing should be added
    pub fn plus(&self, ui: &Ui, hint: &str) -> bool {
        if !self.over {
            return false;
        }
        ui.painter().rect_stroke(self.pic, 3.0, Stroke::new(1.0, theme::DIM), StrokeKind::Inside);
        let corner = Rect::from_min_size(self.pic.max - vec2(24.0, 24.0), vec2(20.0, 20.0));
        raised(ui, ui.painter(), corner, self.r.id.with("add"), "+").on_hover_text(hint).clicked() || self.r.double_clicked()
    }
    /// carry the thing along with the mouse
    pub fn drag<T: Send + Sync + 'static>(&self, ui: &Ui, what: T, name: &str, draw: impl FnOnce(&Painter, Rect)) {
        self.r.dnd_set_drag_payload(what);
        if self.r.dragged()
            && let Some(at) = ui.ctx().pointer_latest_pos()
        {
            ghost(ui.ctx(), at, name, draw);
        }
    }
}

/// a small copy of what is being dragged, next to the mouse
pub fn ghost(ctx: &egui::Context, at: Pos2, name: &str, draw: impl FnOnce(&Painter, Rect)) {
    let paint = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("dragged thing")));
    let rect = Rect::from_min_size(at + vec2(12.0, 10.0), vec2(96.0, 72.0));
    paint.rect_filled(rect.expand(3.0), 4.0, theme::RAISED);
    let pic = Rect::from_min_size(rect.min, vec2(96.0, 54.0));
    draw(&paint.with_clip_rect(pic), pic);
    elide(&paint, pos2(rect.left() + 2.0, rect.bottom() - 8.0), 92.0, name, 11.0, theme::TEXT);
}

pub fn plus(paint: &Painter, c: Pos2, r: f32, color: Color32) {
    paint.line_segment([c - vec2(r, 0.0), c + vec2(r, 0.0)], Stroke::new(1.5, color));
    paint.line_segment([c - vec2(0.0, r), c + vec2(0.0, r)], Stroke::new(1.5, color));
}

/// a small button on top of a picture, "+" is drawn
pub fn raised(ui: &Ui, paint: &Painter, rect: Rect, id: egui::Id, text: &str) -> Response {
    let r = ui.interact(rect, id, Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    paint.rect_filled(rect, 3.0, if r.hovered() { theme::LINE } else { theme::RAISED });
    if text == "+" {
        plus(paint, rect.center(), 4.5, theme::TEXT);
    } else {
        paint.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(11.5), theme::TEXT);
    }
    r
}

/// 1:02:03, without the hours when there are none
pub fn clock(secs: f64) -> String {
    let s = secs as i64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// one line of text that ends in dots when it does not fit
pub fn elide(paint: &Painter, left_center: Pos2, width: f32, text: &str, size: f32, color: Color32) {
    let mut job = LayoutJob::simple_singleline(text.into(), FontId::proportional(size), color);
    job.wrap = TextWrapping::truncate_at_width(width.max(1.0));
    let galley = paint.layout_job(job);
    paint.galley(left_center - vec2(0.0, galley.size().y / 2.0), galley, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_shows_hours_only_when_needed() {
        assert_eq!([clock(5.9), clock(65.0), clock(3723.0)], ["0:05", "1:05", "1:02:03"]);
    }
}
