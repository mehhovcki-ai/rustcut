use crate::ui::Editor;
use eframe::egui;

/// The imported files.
pub fn show(ed: &mut Editor, ui: &mut egui::Ui) {
    let _ = ed;
    ui.label("media_bin");
}
