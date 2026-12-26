//! The project name in the top bar: a click renames it, and it shows whether it is saved.
use crate::ui::widgets::seen;
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align2, Key, TextEdit, Ui, vec2};

/// The project's name in the middle of the top bar, a click renames it, and whether it is saved.
pub fn title(ed: &mut Editor, ui: &mut Ui) {
    let name = ed.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned());
    let (state, color, hint) = match (&ed.files.trouble, &name) {
        (Some(e), _) => (t!("Not saved"), theme::BAD, tf!("{e}. rustcut keeps trying, and a copy is in its own folder")),
        (None, Some(_)) if ed.unsaved() => (t!("Saving"), theme::DIM, String::new()),
        (None, Some(_)) => (t!("Saved"), theme::DIM, t!("Every change is saved by itself").into()),
        (None, None) if ed.unsaved() => {
            (t!("Draft"), theme::DIM, t!("Kept safe on this computer. Give it a name to save it as a project").into())
        }
        (None, None) => ("", theme::DIM, String::new()),
    };
    // in the middle of the window, or right of the page buttons when there is no room for that
    let free = ui.available_rect_before_wrap();
    let width = 260.0f32.min(free.width());
    let left = (ui.ctx().content_rect().center().x - width / 2.0).clamp(free.left(), free.right() - width);
    let rect = egui::Rect::from_min_size(egui::pos2(left, free.top()), vec2(width, free.height()));
    if let Some(mut text) = ed.files.renaming.take() {
        let edit = ui.put(rect, TextEdit::singleline(&mut text).align(Align2::CENTER_CENTER));
        if ui.input(|i| i.key_pressed(Key::Escape)) {
        } else if edit.lost_focus() {
            if name.as_deref() != Some(text.trim()) && !text.trim().is_empty() {
                ed.rename(&text);
            }
        } else {
            edit.request_focus();
            ed.files.renaming = Some(text);
        }
        return;
    }
    let r = ui.interact(rect, ui.scope_id().with("project name"), egui::Sense::click());
    let mut job = egui::text::LayoutJob::default();
    let format = |font_id, color| egui::TextFormat { font_id, color, ..Default::default() };
    job.append(&seen(name.as_deref().unwrap_or(t!("Untitled"))), 0.0, format(theme::strong(theme::BODY.size), theme::TEXT));
    job.append(state, 10.0, format(theme::BODY, color));
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let text = ui.painter().layout_job(job);
    if r.hovered() {
        ui.painter().rect_filled(rect.shrink2(vec2(0.0, 4.0)), theme::ROUND, theme::RAISED);
    }
    let at = Align2::CENTER_CENTER.align_size_within_rect(text.size(), rect).min;
    ui.painter().galley(at, text, theme::TEXT);
    let r = r.on_hover_cursor(egui::CursorIcon::Text).on_hover_ui(|ui| {
        ui.label(if name.is_some() { t!("Click to rename") } else { t!("Click to name this project") });
        if !hint.is_empty() {
            ui.weak(hint);
        }
    });
    if r.clicked() {
        ed.files.renaming = Some(name.unwrap_or_default());
    }
}
