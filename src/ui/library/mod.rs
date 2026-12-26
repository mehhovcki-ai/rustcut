use crate::ui::Editor;
use crate::ui::widgets::{self, icons, ring};
use eframe::egui::{self, Ui};

pub mod effects;
mod elements;
mod emoji;
mod layouts;
mod looks;
pub mod materials;
pub mod media;
pub mod shapes;
mod text;
pub mod transitions;
mod visuals;

pub use text::{pictures, styles, text_texture};

type Show = fn(&mut Editor, &mut Ui);

/// everything that can be added to the timeline, one line per tab
const TABS: [(&str, &str, Show); 6] = [
    ("Media", icons::FILM_STRIP, media::show),
    ("Text", icons::TEXT_T, text::show),
    ("Elements", icons::SHAPES, elements::show),
    ("Effects", icons::SPARKLE, effects::show),
    ("Looks", icons::PALETTE, looks::show),
    ("Transitions", icons::FLIP_HORIZONTAL, transitions::show),
];

pub(super) fn tab_index(name: &str) -> usize {
    TABS.iter().position(|t| t.0 == name).unwrap_or(0)
}

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let all = ui.max_rect();
    let id = egui::Id::unique("library tab");
    let mut open: usize = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    if let Some(i) = widgets::tabs(ui, &TABS.map(|(name, icon, _)| (name, Some(icon))), open) {
        open = i;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    ui.add_space(6.0);
    ui.push_id(open, |ui| TABS[open].2(ed, ui));
    if !ed.over_tracks && ui.input(|i| !i.raw.hovered_files.is_empty()) {
        ring(ui.painter(), all, true);
    }
}
