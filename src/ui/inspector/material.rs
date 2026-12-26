mod title;

use super::row::{self, Row, group};
use super::{Sel, picture};
use crate::model::*;
use crate::ui::library::materials::still;
use crate::ui::widgets::{clock, dropdown, elide};
use crate::ui::{Editor, theme};
use eframe::egui::{Button, Color32, Rect, Ui, UiBuilder, pos2, vec2};

pub fn fits(_: &Track, c: &Clip, _: Option<&Media>) -> bool {
    c.material().is_some()
}

/// which material it is, and everything one can set about it
pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(fits) else { return };
    let Some(first) = sel.clips().next().cloned() else { return };
    let Some(m) = first.material() else { return };
    ui.add_space(8.0);
    choose(ed, ui, &sel);
    if sel.ids.len() == 1 {
        title::show(ed, ui, &first);
    }
    let Some(kind) = m.kind() else {
        ui.weak("This version does not know this material. It stays in the project for one that does.");
        return;
    };
    group(ui, "Look", false);
    let now = |ed: &Editor, key: &str| {
        kind.values.iter().find(|v| v.key == key).map_or(0.0, |v| row::now(ed, &sel, Slot::Effect(MATERIAL, v, 0)).0)
    };
    let (shape, count) = (now(ed, "shape"), now(ed, "count"));
    let paint = now(ed, "paint");
    let style = now(ed, "style");
    let vertices = now(ed, "vertices").round() as usize;
    let line = shape >= 4.0 || kind.key == "mat_path" && (vertices < 3 || now(ed, "closed") == 0.0);
    // only what does something at the moment
    let idle = |key: &str| match (kind.key, key) {
        ("mat_gradient", "three") => count < 1.0,
        ("mat_gradient", "four") => count < 2.0,
        ("mat_gradient", "angle") => shape == 1.0,
        ("mat_gradient", "centre") => shape == 0.0,
        ("mat_pattern", "thick") => shape == 3.0,
        ("mat_leader", "worn") => style != 0.0,
        // Material plates keep their geometry. New shapes are created in Elements.
        ("mat_shape", "shape") => true,
        ("mat_shape", "centre") => shape >= 4.0,
        ("mat_shape", "wide" | "high" | "frame_size") => shape >= 2.0,
        ("mat_shape", "rounded") => shape != 0.0,
        ("mat_shape", "sides" | "diameter") => shape != 2.0 && shape != 3.0,
        ("mat_shape", "inner") => shape != 3.0,
        ("mat_shape", "tail" | "tip") => shape < 4.0,
        ("mat_shape", "head") => shape != 5.0,
        ("mat_shape" | "mat_path", "paint") => line,
        ("mat_shape" | "mat_path", "colour") => line || paint == 3.0,
        ("mat_shape" | "mat_path", "second") => line || paint == 0.0 || paint == 3.0,
        ("mat_shape" | "mat_path", "angle") => line || paint != 1.0,
        ("mat_path", key) => key.strip_prefix('p').and_then(|i| i.parse::<usize>().ok()).is_some_and(|i| i > vertices),
        _ => false,
    };
    let mut slots = m.slots();
    if kind.key == "mat_path" {
        ui.weak("Move the points in the player or set their positions below.");
        slots.sort_by_key(|s| matches!(s, Slot::Effect(_, value, _) if value.kind == ValueKind::Point));
    }
    for s in slots {
        match s {
            Slot::Effect(_, v, _) if idle(v.key) => {}
            Slot::Effect(id, v, 0) if v.kind == ValueKind::Point => {
                let both = [0, 1].map(|i| (["X ", "Y "][i as usize], Slot::Effect(id, v, i)));
                picture::pair(ed, ui, &sel, v.name, both, true);
                ed.points.push((first.id, s));
            }
            Slot::Effect(_, v, _) if v.kind == ValueKind::Point => {}
            _ => row::show(ed, ui, &sel, &s.name(), s),
        }
    }
    if kind.key == "mat_leader" || kind.key == "mat_timer" && now(ed, "way") == 1.0 {
        let start = now(ed, "start");
        fit(ed, ui, &sel, start);
    }
}

/// A count and its clip are rarely of one length by themselves.
fn fit(ed: &mut Editor, ui: &mut Ui, sel: &Sel, start: f64) {
    let want = (start * sel.p.fps.f64()).round() as i64;
    if want < 1 || sel.clips().all(|c| c.done + c.len == want) {
        return;
    }
    ui.add_space(6.0);
    let hint = "It ends with the last number then";
    // an id of its own: the rows above have more parts while the mouse is on them, which would make it another button
    let button = ui.push_id("fit", |ui| ui.button(format!("Make the clip {} long", clock(start)))).inner;
    if button.on_hover_text(hint).clicked() {
        for c in sel.clips().filter(|c| want > c.done) {
            let p = ed.edit();
            // on the magnetic track what follows makes room, elsewhere nothing moves
            let main = p.magnetic && p.find(c.id).map(|x| x.0) == p.of_kind(TrackKind::Video).first().copied();
            p.trim_end(c.id, c.start + want - c.done, main);
        }
    }
}

/// All presets with their pictures. The player shows the one under the mouse.
fn choose(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (name, mixed) = sel.same(|c| c.material().map_or(String::new(), |m| m.material_name().into()));
    let row = Row::new(ui, "Material");
    let area = row.wide();
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area).id_salt("material"));
    let mut pick = None;
    dropdown("materials", area.width() - 8.0, if mixed { "mixed" } else { &name }).height(420.0).show_ui(&mut ui, |ui| {
        let mut left = 3;
        for what in &MATERIAL_PRESETS {
            let r = ui.add(Button::selectable(!mixed && what.name == name, "").min_size(vec2(200.0, 32.0)));
            let pic = Rect::from_min_size(r.rect.min + vec2(4.0, 2.0), vec2(50.0, 28.0));
            if ui.is_rect_visible(r.rect) {
                if let Some(t) = still(ed, ui, what, &mut left) {
                    ui.painter().image(t.id(), pic, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                let at = pos2(pic.right() + 8.0, r.rect.center().y);
                elide(ui.painter(), at, r.rect.right() - at.x, what.name, theme::BODY, theme::TEXT);
            }
            if r.hovered() {
                ed.try_on(&sel.ids, |c| what.put(c));
            }
            if r.clicked() {
                pick = Some(what);
            }
        }
    });
    if let Some(what) = pick {
        sel.change(ed, |c| what.put(c));
    }
}
