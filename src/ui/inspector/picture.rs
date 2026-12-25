use super::{Sel, param_row, section};
use crate::model::*;
use crate::ui::Editor;
use eframe::egui::Ui;
use param_row::Row;

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let sees = |t: &Track, c: &Clip, m: Option<&Media>| t.kind == TrackKind::Video && (matches!(c.kind, Kind::Text(_)) || m.is_some_and(|m| m.video));
    let Some(sel) = sel.only(sees) else { return };
    section(ui, "Picture", |ui| {
        for p in Param::PICTURE {
            match p {
                Param::X => param_row::show(ed, ui, &sel, "Position", &[Param::X, Param::Y]),
                Param::AnchorX => param_row::show(ed, ui, &sel, "Anchor", &[Param::AnchorX, Param::AnchorY]),
                Param::Y | Param::AnchorY => {}
                _ => param_row::show(ed, ui, &sel, p.info().name, &[p]),
            }
        }
        let ((h, h_mixed), (v, v_mixed)) = (sel.same(|c| c.flip_h), sel.same(|c| c.flip_v));
        let mut row = Row::new(ui, "Flip");
        match row.choice(row.all(), &[("Horizontal", h && !h_mixed), ("Vertical", v && !v_mixed)]) {
            Some(0) => sel.change(ed, |c| c.flip_h = !h),
            Some(_) => sel.change(ed, |c| c.flip_v = !v),
            None => {}
        }
        param_row::fades(ed, ui, &sel);
    });
}
