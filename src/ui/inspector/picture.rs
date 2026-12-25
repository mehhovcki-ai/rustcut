use super::{Sel, param_row, transition};
use crate::model::*;
use crate::ui::Editor;
use crate::ui::widgets::fold;
use eframe::egui::Ui;
use param_row::Row;

const DAILY: [Param; 5] = [Param::X, Param::Y, Param::Scale, Param::Rotation, Param::Opacity];

pub fn fits(t: &Track, c: &Clip, m: Option<&Media>) -> bool {
    t.kind == TrackKind::Video && (matches!(c.kind, Kind::Text(_)) || m.is_some_and(|m| m.video))
}

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(fits) else { return };
    let row = |ed: &mut Editor, ui: &mut Ui, p: Param| match p {
        Param::X => param_row::show(ed, ui, &sel, "Position", &[Param::X, Param::Y]),
        Param::AnchorX => param_row::show(ed, ui, &sel, "Anchor", &[Param::AnchorX, Param::AnchorY]),
        Param::Y | Param::AnchorY => {}
        _ => param_row::show(ed, ui, &sel, p.info().name, &[p]),
    };
    for p in DAILY {
        row(ed, ui, p);
    }
    let ((h, h_mixed), (v, v_mixed)) = (sel.same(|c| c.flip_h), sel.same(|c| c.flip_v));
    let flip = Row::new(ui, "Flip");
    match flip.choice(flip.all(), &[("Horizontal", "", h && !h_mixed), ("Vertical", "", v && !v_mixed)]) {
        Some(0) => sel.change(ed, |c| c.flip_h = !h),
        Some(_) => sel.change(ed, |c| c.flip_v = !v),
        None => {}
    }
    transition::show(ed, ui, &sel);
    fold(ui, "More", "Video", |ui| {
        for p in Param::PICTURE.into_iter().filter(|p| !DAILY.contains(p)) {
            row(ed, ui, p);
        }
        param_row::fades(ed, ui, &sel);
    });
}
