use crate::ui::Editor;
use eframe::egui;

/// All keyframes of the selected clip, as rows and as curves.
pub fn show(ed: &mut Editor, ui: &mut egui::Ui) {
    let _ = ed;
    ui.label("keyframes");
}
