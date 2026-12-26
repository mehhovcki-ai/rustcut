use super::row::{self, GAP, Row, cell, changed, group, keys, line, take};
use super::{Sel, mask, place, ramp, strip, transition};
use crate::model::*;
use crate::ui::widgets::{dropdown, fold};
use crate::ui::{Editor, theme};
use eframe::egui::{Ui, UiBuilder};

pub fn fits(t: &Track, c: &Clip, m: Option<&Media>) -> bool {
    // a camera and a light have tabs of their own
    let staged = c.camera().is_some() || c.light().is_some();
    t.kind == TrackKind::Video && !staged && (c.kind.drawn() || m.is_some_and(|m| m.video))
}

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(fits) else { return };
    // first, or nobody sees it after dropping one on a cut
    transition::show(ed, ui, &sel);
    super::globe::show(ed, ui, &sel);
    place::show(ed, ui, &sel);
    place::turn(ed, ui, &sel);
    super::space::layer(ed, ui, &sel);
    super::follow::show(ed, ui, &sel);
    if sel.clips().all(|c| c.unseen()) {
        return;
    }
    place::crop(ed, ui, &sel);
    mask::show(ed, ui, &sel, 0);

    let fades = sel.clips().any(|c| c.fade_in > 0 || c.fade_out > 0);
    let blends = sel.clips().any(|c| c.blend != Blend::Normal);
    if group(ui, "Opacity and fade", fades || blends || changed(&sel, &[Param::Opacity])) {
        sel.change(ed, |c| {
            c.params.remove(&Param::Opacity);
            (c.fade_in, c.fade_out, c.blend) = (0, 0, Blend::Normal);
        });
    }
    row::show(ed, ui, &sel, "Opacity", Param::Opacity);
    blend(ed, ui, &sel);
    strip::picture(ed, ui, &sel);

    ui.add_space(8.0);
    fold(ui, "Motion blur", "motion blur", |ui| ramp::blur(ed, ui, &sel));
    fold(ui, "Exact numbers", "Video", |ui| {
        let [l, r, t, b] = if ui.available_width() < 300.0 {
            ["← ", "→ ", "↑ ", "↓ "]
        } else {
            [t!("Left "), t!("Right "), t!("Top "), t!("Bottom ")]
        };
        pair(ed, ui, &sel, "Crop", [(l, Param::CropL), (r, Param::CropR)], false);
        pair(ed, ui, &sel, "", [(t, Param::CropT), (b, Param::CropB)], false);
        pair(ed, ui, &sel, "Turns around", [("X ", Param::AnchorX), ("Y ", Param::AnchorY)], true);
    });
}

/// How it mixes with what is below. The player shows the one under the mouse.
fn blend(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (now, mixed) = sel.same(|c| c.blend);
    let mut row = Row::new(ui, "Blend");
    let name = Blend::GROUPS.iter().flat_map(|g| g.iter()).find(|b| b.0 == now).map_or("", |b| crate::lang::text_in("blend", b.1));
    let area = row.wide();
    let mut new = None;
    let mut ui = row.ui.new_child(UiBuilder::new().max_rect(area).id_salt("blend"));
    dropdown("modes", area.width() - 8.0, if mixed { "mixed" } else { name }).height(420.0).show_ui(&mut ui, |ui| {
        for (i, group) in Blend::GROUPS.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            for (mode, name) in *group {
                let r = ui.selectable_label(*mode == now && !mixed, *name);
                if r.hovered() {
                    ed.try_on(&sel.ids, |c| c.blend = *mode);
                }
                if r.clicked() {
                    new = Some(*mode);
                }
            }
        }
    });
    if let Some(mode) = new {
        sel.change(ed, |c| c.blend = mode);
    }
}

/// two numbers on a line, with a key for both or one for each
pub(super) fn pair<S: Into<Slot> + Copy>(ed: &mut Editor, ui: &mut Ui, sel: &Sel, name: &str, both: [(&str, S); 2], one: bool) {
    let all = line(ui, theme::ROW);
    let mut rest = all;
    let wide = all.width() >= 300.0;
    let label = take(&mut rest, if wide { 84.0 * (0.4 + 0.6 * crate::lang::now().room) } else { 44.0 });
    let name = t!(name);
    let short = name.split_whitespace().next().unwrap_or("");
    let font = if wide { crate::ui::widgets::fitting(ui.painter(), name, label.width()) } else { theme::SMALL };
    crate::ui::widgets::elide(ui.painter(), label.left_center(), label.width(), if wide { name } else { short }, font, theme::DIM);
    let key = 18.0;
    let w = ((rest.width() - 2.0 * key - 3.0 * GAP) / 2.0).min(96.0);
    for (i, (prefix, p)) in both.into_iter().enumerate() {
        cell(ed, ui, take(&mut rest, w), sel, prefix, p);
        if !one {
            keys(ed, ui, take(&mut rest, key), all, sel, &[p]);
        } else if i == 1 {
            keys(ed, ui, take(&mut rest, key), all, sel, &both.map(|b| b.1));
        }
    }
}
