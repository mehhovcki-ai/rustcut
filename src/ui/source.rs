use crate::ui::Editor;
use eframe::egui;

/// One media file on its own, to look through it and mark the part that goes on the timeline.
pub fn show(ed: &mut Editor, ui: &mut egui::Ui) {
    let _ = ed;
    ui.label("source");
}
