//! Things that need no file, under one tab: they are all put on the video the same way.
use super::{choose, emoji, layouts, materials, shapes, space};
use crate::ui::Editor;
use crate::ui::widgets::icons;
use eframe::egui::Ui;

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
    let (open, new) = choose(ui, "elements", &PARTS.map(|p| (p.0, p.1, p.2)));
    if new {
        ed.draw.tool = None;
        ed.layouts.open = None;
    }
    ui.push_id(open, |ui| PARTS[open].3(ed, ui));
}
