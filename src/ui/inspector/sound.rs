use super::row::{self, GAP, Num, Row, changed, group, inside, keys, line, number, take};
use super::{Sel, strip, transition};
use crate::model::*;
use crate::ui::Editor;
use crate::ui::theme;
use crate::ui::widgets::{dropdown, icon_at, icons};
use eframe::egui::{Align2, Ui, UiBuilder, vec2};

const QUIET: f64 = -60.0;

pub fn fits(_: &Track, c: &Clip, m: Option<&Media>) -> bool {
    m.is_some_and(|m| m.audio) && !c.freeze
}

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(fits) else { return };
    let fades = sel.clips().any(|c| c.fade_in > 0 || c.fade_out > 0);
    // pictures fade together with their sound
    if group(ui, "Volume and fade", changed(&sel, &[Param::Volume]) || fades || sel.clips().any(|c| c.muted)) {
        sel.change(ed, |c| {
            c.params.remove(&Param::Volume);
            (c.fade_in, c.fade_out, c.muted) = (0, 0, false);
        });
    }
    strip::sound(ed, ui, &sel);
    lengths(ed, ui, &sel);
    volume(ed, ui, &sel);

    if let [c] = sel.clips().collect::<Vec<_>>()[..] {
        if !c.takes.is_empty() {
            group(ui, "Takes", false);
            crate::ui::record::takes(ed, ui, c);
        }
        if let Some(m) = sel.p.media_of(c).filter(|m| !m.video || !m.beats.at.is_empty()) {
            group(ui, "Beats", false);
            crate::ui::music::details(ed, ui, m);
        }
    }

    if group(ui, "Left and right", changed(&sel, &[Param::Pan]) || sel.clips().any(|c| c.side != Channel::Both)) {
        sel.change(ed, |c| {
            c.params.remove(&Param::Pan);
            c.side = Channel::Both;
        });
    }
    row::show(ed, ui, &sel, "Balance", Param::Pan);
    source(ed, ui, &sel);
    // pictures have theirs in the video tab
    if let Some(sound) = sel.only(|t, _, _| t.kind == TrackKind::Audio) {
        transition::show(ed, ui, &sound);
    }
}

/// the length of both fades under their corners
fn lengths(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let rect = line(ui, theme::ROW);
    let (w, paint) = (58.0, ui.painter().clone());
    let (left, right) = (rect.with_max_x(rect.left() + w), rect.with_min_x(rect.right() - w));
    strip::length(ed, ui, left, sel, true);
    strip::length(ed, ui, right, sel, false);
    paint.text(left.right_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, "fade in", theme::SMALL, theme::DIM);
    paint.text(right.left_center() - vec2(6.0, 0.0), Align2::RIGHT_CENTER, "fade out", theme::SMALL, theme::DIM);
}

/// The speaker mutes, then a slider and the number in decibels.
fn volume(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let all = line(ui, theme::ROW);
    let mut rest = all;
    let (muted, _) = sel.same(|c| c.muted);
    let (sign, name) = if muted { (icons::SPEAKER_SLASH, "Unmute") } else { (icons::SPEAKER_HIGH, "Mute") };
    if icon_at(ui, take(&mut rest, 26.0), ui.scope_id().with("mute"), sign, Some(muted), name).on_hover_text(name).clicked() {
        sel.change(ed, |c| c.muted = !muted);
    }
    let side = if all.width() < 300.0 { 18.0 } else { 60.0 };
    let head = ed.head();
    let (v, mixed) = sel.same(|c| c.get(Param::Volume, inside(c, head) as f64));
    let most = Param::Volume.info().max as f64;
    let top = most.log10() * 20.0;
    let n = Num { min: QUIET, max: top, slide: (QUIET, top), log: false, step: 0.1, decimals: 1, unit: " dB" };
    let db = ((v as f64).max(1e-9).log10() * 20.0).max(QUIET);
    let wide = (rest.width() - 64.0 - side - 2.0 * GAP).min(206.0);
    let slid = row::slider(ui, take(&mut rest, wide), db, &n);
    let field = take(&mut rest, 64.0);
    let typed = number(ui, field, "", (db, mixed), &n);
    if let Some(db) = typed.or(slid) {
        // zero is easy to find again
        let db = if typed.is_none() && db.abs() < 0.8 { 0.0 } else { db };
        row::set(ed, sel, Param::Volume, if db <= QUIET { 0.0 } else { 10f64.powf(db / 20.0).min(most) as f32 });
    }
    let hint = format!("{:.0}%. Can also be typed that way", v * 100.0);
    ui.interact(field, ui.scope_id().with("percent"), eframe::egui::Sense::HOVER).on_hover_text(hint);
    keys(ed, ui, take(&mut rest, side), all, sel, &[Param::Volume]);
}

/// which part of the file's sound is heard: one of its tracks, one of its channels
fn source(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let p = ed.p.clone();
    let sounds = sel.clips().filter_map(|c| p.media_of(c)).map(|m| &m.sounds).min_by_key(|s| s.len());
    let Some(sounds) = sounds.filter(|s| !s.is_empty()) else { return };
    let (now, mixed) = sel.same(|c| c.sound);
    if mixed || sounds.get(now as usize).is_some_and(|s| s.channels > 1) {
        let (side, mixed) = sel.same(|c| c.side);
        let all = [
            ("Both", "As it was recorded", Channel::Both),
            ("Left", "Only the left channel, out of both speakers", Channel::Left),
            ("Right", "Only the right channel, out of both speakers", Channel::Right),
        ];
        let row = Row::new(ui, "Listen to");
        if let Some(i) = crate::ui::widgets::choice(&row.ui, row.wide(), &all.map(|(name, hint, s)| (name, hint, !mixed && s == side))) {
            sel.change(ed, |c| c.side = all[i].2);
        }
    }
    if sounds.len() > 1 {
        let mut row = Row::new(ui, "Track");
        let area = row.wide();
        let shown = if mixed { "mixed" } else { sounds.get(now as usize).map_or("", |s| &s.name) };
        let mut pick = None;
        row.ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            dropdown("sound", area.width(), shown).show_ui(ui, |ui| {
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
}
