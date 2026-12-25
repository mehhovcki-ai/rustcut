use crate::ui::Editor;
use eframe::egui;

/// Tracks, clips, ruler and playhead.
pub fn show(ed: &mut Editor, ui: &mut egui::Ui) {
    let _ = ed;
    ui.label("timeline");
}
