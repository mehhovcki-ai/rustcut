//! What the details show of colour effects besides sliders.
use super::Sel;
use super::effects::each;
use super::row::{self, GAP, Row};
use crate::model::*;
use crate::render::grade_to_lut;
use crate::ui::editor::Msg;
use crate::ui::library::luts;
use crate::ui::widgets::{elide, seen};
use crate::ui::{Editor, theme};
use eframe::egui::{Button, Popup, PopupCloseBehavior, ScrollArea, Ui, vec2};

/// Which LUT it is. The player shows the one under the mouse.
pub fn lut(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, e: &VisualEffect) {
    let table = e.lut.as_ref().and_then(|l| l.table.as_ref());
    let mut row = Row::new(ui, "File");
    let area = row.wide();
    let field = area.with_max_x(area.right() - 26.0 - GAP);
    let name = match (&e.lut, table) {
        (_, Some(t)) if !t.name.is_empty() => t.name.as_str(),
        (_, Some(_)) => "Without a name",
        (Some(_), None) => "Missing",
        (None, _) => "Choose",
    };
    let open = row.opener(field, name);
    let inside = field.shrink2(vec2(8.0, 0.0)).with_max_x(field.right() - 22.0);
    elide(row.ui.painter(), inside.left_center(), inside.width(), name, theme::BODY, theme::TEXT);
    // a table put into this very effect, the clip can have a look besides
    let put = |c: &mut Clip, i: usize, t: &std::sync::Arc<Cube>| c.effects[i].lut = Some(t.clone().into());
    Popup::menu(&open).close_behavior(PopupCloseBehavior::CloseOnClick).show(|ui| {
        ui.set_width(220.0);
        let all = luts::all(ed);
        if all.is_empty() {
            ui.weak("No LUTs yet. Add some with the folder.");
        }
        ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for (name, path) in all {
                let on = table.is_some_and(|t| t.name == name);
                let r = ui.add(Button::selectable(on, seen(&name)).truncate().min_size(vec2(ui.available_width(), theme::ROW)));
                if !r.hovered() && !r.clicked() {
                    continue;
                }
                let Some(t) = luts::table(ed, &path) else { continue };
                if r.clicked() {
                    each(ed, sel, first, e.id, |c, i| put(c, i, &t));
                } else {
                    let id = e.id;
                    ed.try_on(&sel.ids, |c| {
                        let twin = c.twin(first, id);
                        if let Some(i) = c.effects.iter().position(|e| Some(e.id) == twin) {
                            put(c, i, &t);
                        }
                    });
                }
            }
        });
    });
    let folder = area.with_min_x(area.right() - 26.0);
    // a file that is chosen here goes right into this effect
    let (sel, first, id) = (Sel { p: sel.p.clone(), ids: sel.ids.clone() }, first.clone(), e.id);
    luts::button(ed, &row.ui, folder, Some(Box::new(move |ed, _, t| each(ed, &sel, &first, id, |c, i| put(c, i, &t)))));
    if e.lut.is_some() && table.is_none() {
        ui.weak("The project file does not have the table of this LUT any more. Choose it again.");
    }
}

/// Everything that only changes colours becomes a table that other programs can read too.
pub fn export(ed: &mut Editor, ui: &mut Ui, first: &Clip) {
    let hint = "The colour effects of this clip at the playhead as a .cube file, for other clips and other programs";
    if !ui.button("Save the colours as a LUT").on_hover_text(hint).clicked() {
        return;
    }
    let t = row::inside(first, ed.head()) as f64;
    let now = ed.renderer.leads(&ed.p, first).live(&ed.p, first, t).effects_at(t);
    let (steps, rest): (Vec<_>, Vec<_>) = now.into_iter().partition(|e| e.kind.group == COLOUR);
    if steps.is_empty() {
        return ed.say("Nothing changes the colours of this clip yet, so there is nothing to save");
    }
    if steps.iter().any(|e| !e.masks.is_empty()) {
        return ed.complain("A LUT is the same everywhere in the picture. Take the masks off the colour effects first");
    }
    let left: Vec<&str> = rest.iter().map(|e| e.kind.name).collect();
    let left = if left.is_empty() { String::new() } else { format!(", without {}, a LUT only knows colours", left.join(", ")) };
    let name: String = ed.p.called(first).chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { ' ' }).collect();
    let gpu = ed.renderer.gpu.clone();
    ed.spawn(move || {
        let file = format!("{}.cube", name.trim());
        let Some(mut to) = rfd::FileDialog::new().add_filter("LUT", &["cube"]).set_file_name(file).save_file() else {
            return Msg::Do(Box::new(|_| {}));
        };
        if !luts::is_lut(&to) {
            // nobody was asked about the file with this name
            to.as_mut_os_string().push(".cube");
            if to.exists() {
                return Msg::Said(Err(format!("not saved: there already is a file {}", to.display())));
            }
        }
        let name = to.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let made = grade_to_lut(&gpu, &steps, &name, 33);
        let made = made.and_then(|c| replace_file(&to, c.text().as_bytes()).map_err(|e| plain(&e)));
        Msg::Said(made.map(|()| format!("Saved {name}{left}")).map_err(|e| format!("not saved: {e}")))
    });
}
