use crate::ui::Editor;
use eframe::egui;

/// What is selected and everything that can be changed about it.
pub fn show(ed: &mut Editor, ui: &mut egui::Ui) {
    let _ = ed;
    ui.label("inspector");
}
