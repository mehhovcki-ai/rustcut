use crate::ui::Editor;
use eframe::egui;

/// The bar under the preview: play buttons, timecode, preview quality.
pub fn show(ed: &mut Editor, ui: &mut egui::Ui) {
    let _ = ed;
    ui.label("transport");
}
