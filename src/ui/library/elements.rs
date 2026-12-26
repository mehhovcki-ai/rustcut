//! Things that need no file, under one tab: they are all put on the video the same way.
use super::{emoji, layouts, materials, shapes, space};
use crate::ui::widgets::{choice, icons};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Sense, Ui, vec2};

type Show = fn(&mut Editor, &mut Ui);

/// name, sign where there is no room for it, and what is there
const PARTS: [(&str, &str, &str, Show); 6] = [
    ("Shapes", icons::SHAPES, "Arrows, boxes, circles, and a pen for any other form", shapes::show),
    ("Draw", icons::PENCIL_SIMPLE, "Draw on the video by hand", shapes::draw),
    ("Emoji", icons::SMILEY, "All emoji, as large as you like", emoji::show),
    ("Materials", icons::SWATCHES, "Backgrounds, colours, patterns, light, countdowns", materials::show),
    ("3D", icons::CUBE, "Titles, photos and a camera in space, light and shadows", space::show),
    ("Layouts", icons::LAYOUT, "Several videos at once: side by side, one in a corner, a webcam with a game", layouts::show),
];

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let id = egui::Id::unique("elements");
    let mut open: usize = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    let row = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, theme::ROW), Sense::hover()).0;
    let items: Vec<_> = PARTS.iter().enumerate().map(|(i, p)| (if row.width() < 360.0 { p.1 } else { p.0 }, p.2, i == open)).collect();
    if let Some(i) = choice(ui, row, &items) {
        open = i;
        ed.draw.tool = None;
        ed.layouts.open = None;
        ui.data_mut(|d| d.insert_temp(id, i));
    }
    ui.add_space(4.0);
    ui.push_id(open, |ui| PARTS[open].3(ed, ui));
}
