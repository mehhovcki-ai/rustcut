use crate::ui::Editor;
use eframe::egui;

/// The export window, open while `ed.show_export` is set.
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let _ = (ed, ctx);
}
