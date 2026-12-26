//! Import a table into the stack, or export the selected clip's colour steps.
use super::{Editor, Sel, each, row};
use crate::model::*;
use crate::render::Chain;
use crate::ui::Msg;
use eframe::egui::Ui;
use std::sync::Arc;

fn cancel() -> Msg {
    Msg::Do(Box::new(|_| {}))
}

pub(super) fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, e: &VisualEffect) {
    if let Some(table) = &e.cube {
        ui.label(format!("{} · {}³", table.name(), table.size()));
    } else {
        ui.weak("Choose a 3D .cube file, then use Mix to set its strength.");
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button("Load .cube").clicked() {
            let group = Sel { p: sel.p.clone(), ids: sel.ids.clone() };
            let (clip, id) = (first.id, e.id);
            ed.spawn(move || {
                let Some(path) = rfd::FileDialog::new().add_filter("3D LUT", &["cube"]).pick_file() else { return cancel() };
                let table = match Cube::load(&path) {
                    Ok(table) => Arc::new(table),
                    Err(message) => return Msg::Said(Err(message)),
                };
                Msg::Do(Box::new(move |ed| {
                    // A different project can reuse both the clip and the effect number.
                    if !Arc::ptr_eq(&ed.p, &group.p) {
                        ed.complain("The project changed. Choose the LUT again on the intended clip.");
                        return;
                    }
                    if let Some(first) = group.p.clip(clip) {
                        each(ed, &group, first, id, |c, i| c.effects[i].cube = Some(table.clone()));
                    }
                }))
            });
        }
        if e.cube.is_some() && ui.button("Clear").clicked() {
            each(ed, sel, first, e.id, |c, i| c.effects[i].cube = None);
        }
    });
    export_button(ed, ui, first);
}

pub(super) fn export_button(ed: &mut Editor, ui: &mut Ui, first: &Clip) {
    if !ui.button("Export grade as LUT").on_hover_text(
        "Save the active Colour steps on this clip at the playhead as a 33³ .cube. Spatial effects such as grain and bloom are excluded.",
    ).clicked() {
        return;
    }
    let t = row::inside(first, ed.head()) as f64;
    let leads = ed.renderer.leads(&ed.p, first);
    let steps: Vec<_> = leads.live(&ed.p, first, t).effects_at(t).into_iter().filter(|e| e.kind.group == "Colour").collect();
    if !leads.heard() {
        ed.say("Wait for the sound driving this grade to load, then export again.");
        return;
    }
    if steps.is_empty() {
        ed.say("Add or switch on a colour effect before exporting a grade.");
        return;
    }
    if steps.iter().any(|e| !e.masks.is_empty()) {
        ed.say("A LUT cannot store masks. Switch off masked colour effects first.");
        return;
    }
    let gpu = ed.renderer.gpu.clone();
    ed.spawn(move || {
        let Some(mut path) = rfd::FileDialog::new().add_filter("3D LUT", &["cube"]).set_file_name("grade.cube").save_file() else {
            return cancel();
        };
        if path.extension().is_none() {
            path.set_extension("cube");
        }
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("cube")) {
            return Msg::Said(Err("Use a .cube file name for the grade".into()));
        }
        if path.exists() {
            let replace = rfd::MessageDialog::new()
                .set_title("Replace LUT?")
                .set_description(format!("Replace {} with this grade?", path.display()))
                .set_buttons(rfd::MessageButtons::YesNo)
                .show();
            if replace != rfd::MessageDialogResult::Yes {
                return cancel();
            }
        }
        let result = Chain::grade_lut(&gpu, &steps)
            .and_then(|cube| replace_file(&path, cube.text().as_bytes()).map_err(|e| plain(&e)))
            .map(|()| format!("Saved {}", path.display()));
        Msg::Said(result)
    });
}
