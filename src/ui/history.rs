//! Everything that was done since the project was opened, one line a step. A click goes there, forwards too.
use crate::ui::widgets::{elide, empty, icons, under};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Color32, Role, Sense, Ui, WidgetInfo, vec2};

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let (names, now) = ed.steps();
    if names.len() == 1 {
        empty(
            ui,
            ui.available_rect_before_wrap(),
            icons::ARROW_COUNTER_CLOCKWISE,
            "Nothing was changed yet",
            "Every step shows up here, and a click goes back to it",
        );
        return;
    }
    let (mut go, mut look) = (None, None);
    let id = ui.make_persistent_id("last step");
    // the step one is at stays in view, also when it was reached with a key
    let moved = ui.data(|d| d.get_temp::<(usize, usize)>(id)) != Some((now, names.len()));
    ui.data_mut(|d| d.insert_temp(id, (now, names.len())));
    ui.spacing_mut().item_spacing.y = 1.0;
    let mut area = egui::ScrollArea::vertical().auto_shrink(false);
    if moved {
        let line = theme::ROW + 1.0;
        area = area.vertical_scroll_offset((now as f32 * line - ui.available_height() + 2.0 * line).max(0.0));
    }
    area.show_rows(ui, theme::ROW, names.len(), |ui, rows| {
        for i in rows {
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::Button, true, i == now, &names[i]));
            under(ui.painter(), rect, &r, i == now, Color32::TRANSPARENT);
            // what was undone is still there until something else is done
            let color = if i > now { theme::DIM } else { theme::TEXT };
            elide(ui.painter(), rect.left_center() + vec2(8.0, 0.0), rect.width() - 16.0, &names[i], theme::BODY, color);
            if r.clicked() {
                go = Some(i);
            } else if r.hovered() && i != now {
                look = Some(i);
            }
        }
    });
    if let Some(i) = go {
        ed.go_to_step(i);
    } else if let Some(i) = look {
        ed.trial = ed.step(i); // the player shows it, nothing is changed
        if !ed.tried {
            ed.ctx.request_repaint();
        }
    }
}
