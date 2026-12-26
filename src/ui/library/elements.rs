//! Things that need no file, under one tab: they are all put on the video the same way.
use super::{emoji, materials, shapes};
use crate::ui::widgets::choice;
use crate::ui::{Editor, theme};
use eframe::egui::{self, Sense, Ui, vec2};

type Show = fn(&mut Editor, &mut Ui);

const PARTS: [(&str, &str, Show); 4] = [
    ("Shapes", "Arrows, boxes, circles, and a pen for any other form", shapes::show),
    ("Draw", "Draw on the video by hand", shapes::draw),
    ("Emoji", "All emoji, as large as you like", emoji::show),
    ("Backgrounds", "Colours, patterns, light, countdowns", materials::show),
];

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let id = egui::Id::unique("elements");
    let mut open: usize = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    let row = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, theme::ROW), Sense::hover()).0;
    let items: Vec<_> = PARTS.iter().enumerate().map(|(i, p)| (p.0, p.1, i == open)).collect();
    if let Some(i) = choice(ui, row, &items) {
        open = i;
        ed.draw.tool = None;
        ui.data_mut(|d| d.insert_temp(id, i));
    }
    ui.add_space(4.0);
    ui.push_id(open, |ui| PARTS[open].2(ed, ui));
}
