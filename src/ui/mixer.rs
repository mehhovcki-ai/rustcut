use crate::ui::Editor;
use eframe::egui;

/// A fader, pan and meter for every track.
pub fn show(ed: &mut Editor, ui: &mut egui::Ui) {
    let _ = ed;
    ui.label("mixer");
}
