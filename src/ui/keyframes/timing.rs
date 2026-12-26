//! What the keys do when their clip gets longer or shorter: one button, and two grips in the ruler.
use super::View;
use super::ops::open;
use crate::model::*;
use crate::ui::widgets::{elide, under};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Button, Color32, CursorIcon, Painter, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

const WAYS: [(&str, &str, &str); 3] = [
    ("Keys stay", "Stay on the picture", "They keep the moment they were set on"),
    ("Keys stretch", "Stretch along", "Closer together or further apart, like the clip"),
    ("Keys at both ends", "Keep start and end", "Way in and way out stay, however you trim"),
];

fn number(t: Timing) -> usize {
    match t {
        Timing::Picture => 0,
        Timing::Stretch => 1,
        Timing::Ends { .. } => 2,
    }
}

/// a clip with its keys, and below it the same one shorter
fn picture(paint: &Painter, rect: Rect, way: usize, color: Color32) {
    // out of 100 frames 60 are left
    let keys = [8, 20, 80, 92];
    let to = |t: i64| match way {
        0 => t,
        1 => t * 3 / 5,
        _ => {
            if t < 50 {
                t
            } else {
                t - 40
            }
        }
    };
    let row = |y: f32, len: f32, keys: &mut dyn Iterator<Item = i64>| {
        let bar = Rect::from_min_size(pos2(rect.left(), rect.top() + y), vec2(rect.width() * len / 100.0, 13.0));
        paint.rect(bar, 2.0, theme::BACK, Stroke::new(1.0, theme::DIM), StrokeKind::Inside);
        for t in keys.filter(|t| *t < len as i64) {
            let at = pos2(rect.left() + rect.width() * t as f32 / 100.0, bar.center().y);
            paint.add(super::shape(at, 3.6, &super::DIAMOND, color, Stroke::NONE));
        }
    };
    row(1.0, 100.0, &mut keys.into_iter());
    row(18.0, 60.0, &mut keys.into_iter().map(to));
}

impl View {
    pub(super) fn timing(&mut self, ed: &mut Editor, ui: &mut Ui) {
        let Some(first) = self.clips.iter().find_map(|id| ed.p.clip(*id)) else { return };
        let now = number(first.timing);
        let r = ui.add(Button::new(t!(WAYS[now].0)).min_size(vec2(0.0, theme::BAR)));
        let r = r.on_hover_text(t!("What the keys do when the clip gets longer or shorter"));
        egui::Popup::menu(&r).show(|ui| {
            ui.set_width(330.0);
            ui.weak(t!("When the clip gets longer or shorter, its keys"));
            ui.add_space(2.0);
            for (i, (_, name, hint)) in WAYS.iter().enumerate() {
                let (rect, r) = ui.allocate_exact_size(vec2(330.0, 46.0), Sense::click());
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == now, t!(name)));
                let color = under(ui.painter(), rect, &r, i == now, Color32::TRANSPARENT);
                picture(ui.painter(), Rect::from_min_size(rect.min + vec2(8.0, 7.0), vec2(74.0, 32.0)), i, theme::KEY);
                let x = rect.left() + 94.0;
                elide(ui.painter(), pos2(x, rect.top() + 15.0), rect.right() - x - 4.0, t!(name), theme::BODY, color);
                elide(ui.painter(), pos2(x, rect.top() + 32.0), rect.right() - x - 4.0, t!(hint), theme::SMALL, theme::DIM);
                if r.clicked() {
                    self.set_timing(ed, i);
                    ui.close();
                }
            }
        });
    }

    fn set_timing(&self, ed: &mut Editor, way: usize) {
        let p = ed.edit();
        for id in &self.clips {
            let Some(c) = open(p, *id) else { continue };
            c.timing = match way {
                0 => Timing::Picture,
                1 => Timing::Stretch,
                _ => c.ends(),
            };
        }
    }

    /// Where the parts end that keep their length, to be moved with the mouse. `x` says where a frame of the timeline is.
    pub(super) fn grips(&self, ed: &mut Editor, ui: &Ui, ruler: Rect, body: Rect, x: impl Fn(i64) -> f32, frame: impl Fn(f32) -> i64) {
        // with several clips on top of each other nobody could tell whose they are
        let [id] = self.clips[..] else { return };
        let Some(c) = ed.p.clip(id) else { return };
        let Timing::Ends { intro, outro } = c.timing else { return };
        let (start, end) = (c.start, c.end());
        let paint = ui.painter_at(ruler.union(body).intersect(ui.clip_rect()));
        for (left, at) in [(true, start + intro), (false, end - outro)] {
            let to = if left { start } else { end };
            let part = Rect::from_x_y_ranges(x(at).min(x(to))..=x(at).max(x(to)), body.y_range());
            paint.rect_filled(part, 0.0, theme::KEY.gamma_multiply(0.05));
            paint.vline(x(at), body.y_range(), Stroke::new(1.0, theme::KEY.gamma_multiply(0.35)));
            // a flag that points at its end of the clip
            let d = if left { -1.0 } else { 1.0 };
            let flag = [pos2(x(at), ruler.top() + 2.0), pos2(x(at) + 9.0 * d, ruler.top() + 2.0), pos2(x(at), ruler.top() + 11.0)];
            let grip = Rect::from_center_size(pos2(x(at) + 3.0 * d, ruler.top() + 7.0), vec2(18.0, 14.0));
            // clicks too, or they would go to the ruler below and move the playhead
            let r = ui.interact(grip.intersect(ruler), ui.scope_id().with(("grip", left)), Sense::click_and_drag());
            let held = r.hovered() || r.dragged();
            paint.vline(x(at), ruler.y_range(), Stroke::new(1.0, theme::KEY.gamma_multiply(0.35)));
            paint.add(egui::Shape::convex_polygon(
                flag.to_vec(),
                if held { theme::KEY } else { theme::KEY.gamma_multiply(0.7) },
                Stroke::NONE,
            ));
            if let (true, Some(at)) = (r.dragged(), r.interact_pointer_pos()) {
                let len = end - start;
                let t = (frame(at.x) - start).clamp(0, len);
                let new = if left { (t.min(len - outro), outro) } else { (intro, (len - t).min(len - intro)) };
                ed.redo_drag(|p| {
                    if let Some(c) = open(p, id) {
                        c.timing = Timing::Ends { intro: new.0, outro: new.1 };
                    }
                });
            }
            let what = if left {
                t!("Keys up to here keep their distance to the start")
            } else {
                t!("Keys from here on keep their distance to the end")
            };
            r.on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal).on_hover_text(what);
        }
    }
}
