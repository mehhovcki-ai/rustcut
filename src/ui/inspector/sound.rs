use super::{Sel, param_row, transition};
use crate::model::*;
use crate::ui::Editor;
use crate::ui::widgets::fold;
use eframe::egui::{self, Ui, UiBuilder};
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
    source(ed, ui, &sel);
    fold(ui, "More", "Audio", |ui| {
        level(ed, ui, &sel);
        param_row::show(ed, ui, &sel, "Pan", &[Param::Pan]);
    });
}

/// which part of the file's sound is heard: one of its tracks, one of its channels
fn source(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let p = ed.p.clone();
    let sounds = sel.clips().filter_map(|c| p.media_of(c)).map(|m| &m.sounds).min_by_key(|s| s.len());
    let Some(sounds) = sounds.filter(|s| !s.is_empty()) else { return };
    let (now, mixed) = sel.same(|c| c.sound);
    if sounds.len() > 1 {
        let mut row = Row::new(ui, "Track");
        let area = row.wide();
        let shown = if mixed { "mixed" } else { sounds.get(now as usize).map_or("", |s| &s.name) };
        let mut pick = None;
        row.ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            egui::ComboBox::from_id_salt("sound").width(area.width()).truncate().selected_text(shown).show_ui(ui, |ui| {
                for (i, s) in sounds.iter().enumerate() {
                    if ui.selectable_label(!mixed && now as usize == i, &s.name).clicked() {
                        pick = Some(i as u8);
                    }
                }
            })
        });
        if let Some(i) = pick {
            sel.change(ed, |c| c.sound = i);
        }
    }
    if mixed || sounds.get(now as usize).is_some_and(|s| s.channels > 1) {
        let (side, mixed) = sel.same(|c| c.side);
        let all = [("Both", Channel::Both), ("Left", Channel::Left), ("Right", Channel::Right)];
        let mut row = Row::new(ui, "Channel");
        let area = row.wide();
        if let Some(i) = row.choice(area, &all.map(|(name, s)| (name, "", !mixed && s == side))) {
            sel.change(ed, |c| c.side = all[i].1);
        }
    }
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
