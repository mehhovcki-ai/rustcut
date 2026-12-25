use super::{Sel, param_row, transition};
use crate::model::*;
use crate::ui::Editor;
use crate::ui::widgets::fold;
use eframe::egui::Ui;
use param_row::{Num, Row};

const QUIET: f64 = -60.0;

pub fn fits(_: &Track, c: &Clip, m: Option<&Media>) -> bool {
    m.is_some_and(|m| m.audio) && !c.freeze
}

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(fits) else { return };
    param_row::show(ed, ui, &sel, "Volume", &[Param::Volume]);
    param_row::fades(ed, ui, &sel);
    if let Some(on) = Row::new(ui, "Mute").switch(sel.same(|c| c.muted)) {
        sel.change(ed, |c| c.muted = on);
    }
    // pictures have theirs in the video tab
    if let Some(sound) = sel.only(|t, _, _| t.kind == TrackKind::Audio) {
        transition::show(ed, ui, &sound);
    }
    fold(ui, "More", "Audio", |ui| {
        level(ed, ui, &sel);
        param_row::show(ed, ui, &sel, "Pan", &[Param::Pan]);
    });
}

/// the volume once more, in decibels
fn level(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let head = ed.head();
    let (v, mixed) = sel.same(|c| c.get(Param::Volume, param_row::inside(c, head) as f64));
    let max = Param::Volume.info().max as f64;
    let n = Num { min: QUIET, max: max.log10() * 20.0, slide: (0.0, 0.0), log: false, step: 0.1, decimals: 1, unit: " dB" };
    let mut row = Row::new(ui, "Decibels");
    let db = (v as f64).log10() * 20.0;
    if let Some(db) = row.number(row.value, "", (db.max(QUIET), mixed), &n) {
        let v = if db <= QUIET { 0.0 } else { 10f64.powf(db / 20.0).min(max) as f32 };
        sel.change(ed, |c| {
            let t = param_row::inside(c, head);
            c.anim(Param::Volume).set(t, v);
        });
    }
}
