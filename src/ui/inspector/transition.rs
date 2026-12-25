use super::{Sel, param_row, section};
use crate::model::*;
use crate::ui::{Editor, theme};
use eframe::egui::{self, RichText, Ui, UiBuilder};
use param_row::{Num, Row};

/// how the clip takes over from the one before it
pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let p = &sel.p;
    let touches = |c: &Clip| p.find(c.id).is_some_and(|(t, i)| p.tracks[t].before(i).is_some());
    // sound can only cross over from another sound, a picture can also come in from nothing
    let Some(sel) = sel.only(|t, c, _| t.kind == TrackKind::Video || c.trans.is_some() || touches(c)) else { return };
    let sound = sel.only(|t, _, _| t.kind == TrackKind::Video).is_none();
    let fps = p.fps;
    section(ui, "Transition", |ui| {
        let (trans, mixed) = sel.same(|c| c.trans.map(|t| t.kind));
        let name = |k: TransKind| if sound { "Crossfade" } else { TransKind::ALL.iter().find(|x| x.0 == k).map_or("", |x| x.1) };
        let mut row = Row::new(ui, "At the start");
        let shown = if mixed { "mixed" } else { trans.map_or("None", name) };
        let area = row.wide();
        let mut pick = None;
        row.ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            egui::ComboBox::from_id_salt("kind").width(area.width()).height(320.0).truncate().selected_text(shown).show_ui(ui, |ui| {
                let kinds = TransKind::ALL.iter().map(|k| Some(k.0)).take(if sound { 1 } else { TransKind::ALL.len() });
                for k in [None].into_iter().chain(kinds) {
                    if ui.selectable_label(k == trans && !mixed, k.map_or("None", name)).clicked() {
                        pick = Some(k);
                    }
                }
            })
        });
        if sel.clips().any(|c| c.trans.is_some()) && row.icon(remove_area(&row), "Remove the transition", param_row::cross).clicked() {
            pick = Some(None);
        }
        let usual = (fps.f64() / 2.0).round() as i64;
        if let Some(k) = pick.filter(|k| *k != trans || mixed) {
            sel.change(ed, |c| c.trans = k.map(|kind| Trans { kind, len: c.trans.map_or(usual, |t| t.len).clamp(1, c.len) }));
        }

        let Some(with) = sel.only(|_, c, _| c.trans.is_some()) else { return };
        let longest = fps.secs(with.clips().map(|c| c.len).max().unwrap_or(1));
        let shortest = fps.secs(1);
        let n = Num { min: shortest, max: longest, slide: (shortest, longest.min(3.0)), log: false, step: 0.02, decimals: 2, unit: " s" };
        let len = param_row::seconds(with.same(|c| c.trans.map_or(0, |t| t.len)), fps);
        if let Some(s) = param_row::plain(ui, "Length", len, &n, 0.5) {
            let len = (s * fps.f64()).round() as i64;
            with.change(ed, |c| {
                let most = c.len;
                if let Some(t) = &mut c.trans {
                    t.len = len.clamp(1, most);
                }
            });
        }
        if !sound && !with.clips().any(touches) {
            ui.label(RichText::new("No clip ends where this one starts, so it comes in over the tracks below.").size(11.5).color(theme::DIM));
        }
    });
}

fn remove_area(row: &Row) -> egui::Rect {
    egui::Rect::from_min_size(row.keys.min, egui::vec2(16.0, row.keys.height()))
}
