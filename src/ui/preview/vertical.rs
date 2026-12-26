//! The phone crop and safe zones are player guides. They never enter a project or a rendered frame.
use crate::ui::theme;
use eframe::egui::{self, DragValue, Painter, Rect, Stroke, StrokeKind, Ui, vec2};

#[derive(Clone, Copy, PartialEq)]
struct Margins {
    left: u8,
    top: u8,
    right: u8,
    bottom: u8,
}

// RustCut estimates, in percent of the centered 9:16 frame. Leave more space on the right
// for buttons and at the bottom for text. Actual controls vary by device and post.
const PRESETS: [(&str, Margins); 3] = [
    ("TikTok", Margins { left: 6, top: 12, right: 19, bottom: 28 }),
    ("Reels", Margins { left: 6, top: 14, right: 14, bottom: 25 }),
    ("Shorts", Margins { left: 6, top: 10, right: 17, bottom: 22 }),
];
const MAX: u8 = 45; // even the two largest margins leave a tenth of the picture

impl Margins {
    fn inside(self, phone: Rect) -> Rect {
        let inset = |x: u8, y: u8| phone.size() * vec2(x as f32, y as f32) / 100.0;
        Rect::from_min_max(phone.min + inset(self.left, self.top), phone.max - inset(self.right, self.bottom))
    }
}

/// Like the grid, these choices belong to this window. Switching guides keeps each set of margins.
#[derive(Clone, Copy, PartialEq)]
pub struct Zones {
    active: Option<usize>,
    margins: [Margins; PRESETS.len()],
}

impl Default for Zones {
    fn default() -> Self {
        Self { active: None, margins: PRESETS.map(|(_, margins)| margins) }
    }
}

impl Zones {
    pub fn menu(&mut self, ui: &mut Ui) {
        ui.set_width(216.0);
        ui.weak("9:16 preview only. App layouts vary.");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.active, None, "Off");
            for (i, (name, _)) in PRESETS.iter().enumerate() {
                ui.selectable_value(&mut self.active, Some(i), *name);
            }
        });
        let Some(i) = self.active else { return };
        let m = &mut self.margins[i];
        ui.separator();
        egui::Grid::new(("vertical margins", i)).show(ui, |ui| {
            let field = |ui: &mut Ui, label: &str, value: &mut u8| {
                let name = ui.label(label);
                let number = DragValue::new(value).speed(0.25).range(0..=MAX).suffix("%");
                ui.add(number).labelled_by(name.id).on_hover_text("Drag or type a margin as a percentage of the 9:16 frame");
            };
            field(ui, "Left", &mut m.left);
            field(ui, "Right", &mut m.right);
            ui.end_row();
            field(ui, "Top", &mut m.top);
            field(ui, "Bottom", &mut m.bottom);
        });
        let (name, preset) = PRESETS[i];
        if ui.add_enabled(*m != preset, egui::Button::new(format!("Reset {name} margins"))).clicked() {
            *m = preset;
        }
    }

    pub(super) fn paint(self, canvas: Rect, tall: bool, painter: &Painter) {
        if !tall && self.active.is_none() {
            return;
        }
        let ratio = vec2(9.0, 16.0);
        let phone = Rect::from_center_size(canvas.center(), ratio * (canvas.size() / ratio).min_elem());
        shade(painter, canvas, phone, 0.6);
        painter.rect_stroke(phone, 0.0, Stroke::new(1.0, theme::TEXT.gamma_multiply(0.6)), StrokeKind::Middle);

        let Some(i) = self.active else { return };
        let safe = self.margins[i].inside(phone);
        shade(painter, phone, safe, 0.32);
        painter.rect_stroke(safe, 0.0, theme::edge(1.5), StrokeKind::Middle);
        painter.rect_stroke(safe, 0.0, Stroke::new(1.5, theme::KEY), StrokeKind::Middle);

        // Put the name in the top margin, never over the part the user is composing.
        let label = painter.layout_no_wrap(PRESETS[i].0.into(), theme::SMALL, theme::TEXT);
        let tag = Rect::from_min_size(phone.min + vec2(3.0, 3.0), label.size() + vec2(8.0, 4.0));
        if tag.right() < phone.right() && tag.bottom() + 2.0 < safe.top() {
            painter.rect_filled(tag, theme::ROUND, theme::BACK);
            painter.galley(tag.min + vec2(4.0, 2.0), label, theme::TEXT);
        }
    }
}

/// Four strips with no overlap, so the corners are as dark as the sides.
fn shade(painter: &Painter, outer: Rect, inner: Rect, opacity: f32) {
    let band = outer.with_min_y(inner.top()).with_max_y(inner.bottom());
    for r in
        [outer.with_max_y(inner.top()), outer.with_min_y(inner.bottom()), band.with_max_x(inner.left()), band.with_min_x(inner.right())]
    {
        if r.is_positive() {
            painter.rect_filled(r, 0.0, theme::BACK.gamma_multiply(opacity));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::preview::{Overlay, handles};
    use egui::{Context, Shape, epaint::RectShape, pos2};

    #[test]
    fn margins_are_percentages_of_the_phone_frame() {
        let phone = Rect::from_min_size(pos2(500.0, 80.0), vec2(900.0, 1600.0));
        for (_, m) in PRESETS {
            let r = m.inside(phone);
            assert!(phone.contains_rect(r) && r.is_positive());
            assert!(r.center().x < phone.center().x && r.center().y < phone.center().y);
        }
        let m = Margins { left: 10, top: 15, right: 20, bottom: 35 };
        assert_eq!(m.inside(phone), Rect::from_min_max(pos2(590.0, 320.0), pos2(1220.0, 1120.0)));
        let max = Margins { left: MAX, top: MAX, right: MAX, bottom: MAX };
        assert_eq!(max.inside(phone).size(), vec2(90.0, 160.0));
    }

    fn rectangles(canvas: Rect, o: Overlay) -> Vec<RectShape> {
        let mut frame = Context::default().run_ui(Default::default(), |ui| handles::overlays(o, canvas, ui.painter()));
        frame.textures_delta.clear();
        frame
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Rect(r) => Some(r),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn preview_shares_one_phone_crop_and_leaves_the_safe_zone_clear() {
        let phone = Rect::from_center_size(pos2(820.0, 850.0), vec2(450.0, 800.0));
        for size in [phone.size(), vec2(1440.0, 800.0), vec2(450.0, 1200.0)] {
            let canvas = Rect::from_center_size(phone.center(), size);
            let mut o = Overlay::default();
            assert!(rectangles(canvas, o).is_empty());
            o.vertical.active = Some(0);
            let shapes = rectangles(canvas, o);
            let safe = Rect::from_min_max(pos2(622.0, 546.0), pos2(959.5, 1026.0));
            assert!(shapes.iter().any(|r| r.rect == phone));
            assert!(shapes.iter().any(|r| r.stroke.color == theme::KEY && r.rect == safe));
            for r in shapes.iter().filter(|r| r.fill != egui::Color32::TRANSPARENT) {
                assert!(canvas.contains_rect(r.rect) && !safe.intersect(r.rect).is_positive());
            }
            o.tall = true;
            assert_eq!(rectangles(canvas, o), shapes);
            o.vertical.active = None;
            let plain = rectangles(canvas, o);
            assert!(plain.iter().any(|r| r.rect == phone));
            assert!(plain.iter().all(|r| r.stroke.color != theme::KEY));
        }
    }
}
