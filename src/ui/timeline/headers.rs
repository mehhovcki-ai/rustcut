use super::drag::{Drag, Grip};
use super::{Lanes, View};
use crate::model::*;
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align, Color32, CursorIcon, Layout, Rect, RichText, Sense, Stroke, UiBuilder, pos2, vec2};

type Change = Box<dyn FnOnce(&mut Project)>;

/// names and switches left of the tracks, and the buttons for new tracks above them
pub(super) fn show(ed: &mut Editor, v: &mut View, l: &Lanes, ui: &mut egui::Ui, rect: Rect) {
    let mut change: Option<Change> = None;
    let corner = Rect::from_min_max(pos2(rect.left(), rect.top() - super::RULER), rect.right_top());
    ui.scope_builder(UiBuilder::new().max_rect(corner.shrink2(vec2(4.0, 2.0))).layout(Layout::left_to_right(Align::Center)), |ui| {
        for (text, kind) in [("+ Video", TrackKind::Video), ("+ Audio", TrackKind::Audio)] {
            if ui.small_button(text).on_hover_text("Add a track").clicked() {
                change = Some(Box::new(move |p| drop(p.add_track(kind))));
            }
        }
    });

    let p = ed.p.clone();
    for row in l.rows(ed) {
        if row.bottom < rect.top() || row.top > rect.bottom() {
            continue;
        }
        let (i, t) = (row.t, &p.tracks[row.t]);
        let r = Rect::from_x_y_ranges(rect.x_range(), row.top..=row.bottom);
        let id = egui::Id::unique(("track", i));
        let mut ui = ui.new_child(UiBuilder::new().id_salt(id).max_rect(r.shrink2(vec2(8.0, 2.0))).layout(Layout::right_to_left(Align::Center)));
        ui.set_clip_rect(rect);
        ui.painter().hline(rect.x_range(), row.bottom - 0.5, Stroke::new(1.0, theme::LINE));
        let head = ui.interact(r, id, Sense::CLICK);

        ui.spacing_mut().item_spacing.x = 2.0;
        if switch(&mut ui, "L", t.lock, theme::SNAP, "Lock") {
            change = Some(Box::new(move |p| p.tracks[i].lock ^= true));
        }
        if t.kind == TrackKind::Video && switch(&mut ui, "H", t.hide, theme::BAD, "Hide") {
            change = Some(Box::new(move |p| p.tracks[i].hide ^= true));
        }
        if switch(&mut ui, "M", t.mute, theme::BAD, "Mute") {
            change = Some(Box::new(move |p| p.tracks[i].mute ^= true));
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| match &mut v.rename {
            Some((at, name)) if *at == i => {
                let field = ui.add(egui::TextEdit::singleline(name).desired_width(ui.available_width() - 4.0));
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    v.rename = None;
                } else if field.lost_focus() {
                    let name = name.trim().to_string();
                    if !name.is_empty() {
                        change = Some(Box::new(move |p| p.tracks[i].name = name));
                    }
                    v.rename = None;
                } else if !field.has_focus() {
                    field.request_focus();
                }
            }
            _ => {
                ui.add(egui::Label::new(&t.name).truncate());
            }
        });
        if head.double_clicked() {
            v.rename = Some((i, t.name.clone()));
        }
        head.context_menu(|ui| {
            if ui.button("Rename").clicked() {
                v.rename = Some((i, t.name.clone()));
            }
            // the next track of the same kind, up on the screen is forwards for video and backwards for audio
            let same = p.of_kind(t.kind);
            let at = same.iter().position(|x| *x == i).unwrap_or(0);
            let (before, after) = (at.checked_sub(1).map(|x| same[x]), same.get(at + 1).copied());
            let (up, down) = if t.kind == TrackKind::Video { (after, before) } else { (before, after) };
            for (text, to) in [("Move up", up), ("Move down", down)] {
                if ui.add_enabled(to.is_some(), egui::Button::new(text)).clicked() {
                    change = to.map(|to| Box::new(move |p: &mut Project| p.tracks.swap(i, to)) as Change);
                }
            }
            ui.separator();
            for (text, kind) in [("Add video track", TrackKind::Video), ("Add audio track", TrackKind::Audio)] {
                if ui.button(text).clicked() {
                    change = Some(Box::new(move |p| drop(p.add_track(kind))));
                }
            }
            ui.separator();
            if ui.add_enabled(!t.lock, egui::Button::new("Delete track")).clicked() {
                change = Some(Box::new(move |p| drop(p.tracks.remove(i))));
            }
        });

        let edge = Rect::from_x_y_ranges(rect.x_range(), row.bottom - 4.0..=row.bottom + 1.0);
        let edge = ui.interact(edge, id.with("height"), Sense::DRAG).on_hover_cursor(CursorIcon::ResizeVertical);
        if let Some(pos) = ui.input(|i| i.pointer.press_origin()).filter(|_| edge.drag_started()) {
            v.drag = Some(Drag::new(Grip::Height(i), l, pos));
        }
    }
    drop(p);
    if let Some(change) = change {
        change(ed.edit());
        ui.request_repaint();
    }
}

fn switch(ui: &mut egui::Ui, text: &str, on: bool, color: Color32, tip: &str) -> bool {
    let text = RichText::new(text).size(11.0).color(if on { color } else { theme::DIM });
    let fill = if on { theme::RAISED } else { theme::PANEL };
    ui.add(egui::Button::new(text).fill(fill).min_size(vec2(22.0, 20.0)).small()).on_hover_text(tip).clicked()
}
