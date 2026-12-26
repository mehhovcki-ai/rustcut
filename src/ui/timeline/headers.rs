use super::drag::{Drag, Grip};
use super::{Lanes, View};
use crate::model::*;
use crate::ui::widgets::{icon_at, icons};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align, CursorIcon, Layout, Rect, Sense, Stroke, UiBuilder, vec2};

type Change = Box<dyn FnOnce(&mut Project)>;

/// switches left of the tracks. The name is in the tooltip, there is always enough to see on the clips.
pub(super) fn show(ed: &mut Editor, v: &mut View, l: &Lanes, ui: &mut egui::Ui, rect: Rect) {
    let mut change: Option<Change> = None;
    let p = ed.p.clone();
    for row in l.rows(&p) {
        if row.bottom < rect.top() || row.top > rect.bottom() {
            continue;
        }
        let (i, t) = (row.t, &p.tracks[row.t]);
        let r = Rect::from_x_y_ranges(rect.x_range(), row.top..=row.bottom);
        let id = egui::Id::unique(("track", i));
        let mut ui =
            ui.new_child(UiBuilder::new().id_salt(id).max_rect(r.shrink2(vec2(5.0, 2.0))).layout(Layout::right_to_left(Align::Center)));
        ui.set_clip_rect(rect);
        ui.painter().hline(rect.x_range(), row.bottom - 0.5, Stroke::new(1.0, theme::BACK));
        let head = ui.interact(r, id, Sense::CLICK);

        ui.spacing_mut().item_spacing.x = 1.0;
        if let Some((_, name)) = v.rename.as_mut().filter(|r| r.0 == i) {
            let field = ui.add(egui::TextEdit::singleline(name).desired_width(ui.available_width() - 8.0));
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
        } else {
            // a narrow panel keeps the most used one, the others are in the menu
            let wide = rect.width() > 60.0;
            if wide && switch(&mut ui, [icons::LOCK_SIMPLE_OPEN, icons::LOCK_SIMPLE], t.lock, ["Lock track", "Unlock track"]) {
                change = Some(Box::new(move |p| p.tracks[i].lock ^= true));
            }
            if wide && t.kind == TrackKind::Video && switch(&mut ui, [icons::EYE, icons::EYE_SLASH], t.hide, ["Hide track", "Show track"]) {
                change = Some(Box::new(move |p| p.tracks[i].hide ^= true));
            }
            if switch(&mut ui, [icons::SPEAKER_HIGH, icons::SPEAKER_SLASH], t.mute, ["Mute track", "Unmute track"]) {
                change = Some(Box::new(move |p| p.tracks[i].mute ^= true));
            }
        }
        let head = head.on_hover_text(crate::lang::given(&t.name));
        if head.double_clicked() {
            v.rename = Some((i, crate::lang::given(&t.name).into()));
        }
        head.container_context_menu(|ui| {
            if ui.button(t!("Rename")).clicked() {
                v.rename = Some((i, crate::lang::given(&t.name).into()));
            }
            let of: [(&str, fn(&mut Track) -> &mut bool); 3] =
                [(t!("Mute"), |t| &mut t.mute), (t!("Hide"), |t| &mut t.hide), (t!("Lock"), |t| &mut t.lock)];
            for (n, (name, of)) in of.into_iter().enumerate() {
                let mut now = [t.mute, t.hide, t.lock][n];
                if (n != 1 || t.kind == TrackKind::Video) && ui.checkbox(&mut now, name).clicked() {
                    change = Some(Box::new(move |p| *of(&mut p.tracks[i]) = now));
                }
            }
            ui.menu_button(t!("Line under the track"), |ui| {
                ui.set_min_width(180.0);
                crate::ui::mixer::lines(ed, ui, i);
            });
            ui.separator();
            // the next track of the same kind, up on the screen is forwards for video and backwards for audio
            let same = p.of_kind(t.kind);
            // one for backgrounds has nowhere to go
            let at = same.iter().position(|x| *x == i);
            let (before, after) = (at.and_then(|x| Some(same[x.checked_sub(1)?])), at.and_then(|x| same.get(x + 1).copied()));
            let (up, down) = if t.kind == TrackKind::Video { (after, before) } else { (before, after) };
            for (text, to) in [(t!("Move up"), up), (t!("Move down"), down)] {
                if ui.add_enabled(to.is_some(), egui::Button::new(text)).clicked() {
                    change = to.map(|to| Box::new(move |p: &mut Project| p.tracks.swap(i, to)) as Change);
                }
            }
            ui.separator();
            for (text, kind) in [(t!("Add video track"), TrackKind::Video), (t!("Add sound track"), TrackKind::Audio)] {
                if ui.button(text).clicked() {
                    change = Some(Box::new(move |p| _ = p.add_track(kind)));
                }
            }
            ui.separator();
            if ui.add_enabled(!t.lock, egui::Button::new(t!("Delete track"))).clicked() {
                change = Some(Box::new(move |p| drop(p.tracks.remove(i))));
            }
        });

        // tracks over the main one grow upwards
        let up = p.of_kind(TrackKind::Video).iter().skip(1).any(|x| *x == i);
        let edge = if up { row.top - 1.0..=row.top + 4.0 } else { row.bottom - 4.0..=row.bottom + 1.0 };
        let edge = Rect::from_x_y_ranges(rect.x_range(), edge);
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

fn switch(ui: &mut egui::Ui, icon: [&str; 2], on: bool, tip: [&str; 2]) -> bool {
    let (tip, (id, rect)) = (t!(tip[on as usize]), ui.allocate_space(vec2(24.0, theme::ROW)));
    icon_at(ui, rect, id, icon[on as usize], Some(on), tip).on_hover_text(tip).clicked()
}
