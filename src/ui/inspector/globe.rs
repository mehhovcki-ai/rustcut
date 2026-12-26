//! What is seen of a 360° clip.
use super::Sel;
use super::row::{self, changed, group, line, reset, take};
use crate::model::*;
use crate::ui::widgets::{icons, toggle, toggle_room};
use crate::ui::{Editor, theme};
use eframe::egui::Ui;

fn fits(_: &Track, c: &Clip, m: Option<&Media>) -> bool {
    matches!(c.kind, Kind::Media(_)) && (c.globe.is_some() || m.is_some_and(|m| m.globe || m.may_be_globe()))
}

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(fits) else { return };
    let (on, _) = sel.same(|c| c.is_globe());
    let slots = sel.clips().next().and_then(|c| c.globe.as_ref()).filter(|_| on).map_or(vec![], |g| g.slots());
    if group(ui, "360°", on && changed(&sel, &slots)) {
        reset(ed, &sel, &slots);
        // in a timeline that is 360° itself all of it is what one starts with
        whole(ed, &sel);
    }
    let mut rest = line(ui, theme::ROW);
    let hint = t!("The file has everything around the camera, and you choose what is seen of it");
    if toggle(ui, take(&mut rest, toggle_room(ui, "Look around", 118.0)), icons::ARROWS_OUT_CARDINAL, "Look around", on)
        .on_hover_text(hint)
        .clicked()
    {
        sel.change(ed, |c| c.look_around(!on));
        whole(ed, &sel);
        if !on {
            // it was not known of this file, the next clip of it need not be asked again
            let of: Vec<Id> = sel.clips().filter_map(|c| c.media()).collect();
            ed.edit().media.iter_mut().filter(|m| of.contains(&m.id)).for_each(|m| m.globe = true);
        }
    }
    if !on {
        if sel.clips().any(|c| sel.p.media_of(c).is_some_and(|m| !m.globe)) {
            ui.weak(t!("Twice as wide as high: this may be a 360° video."));
        }
        return;
    }
    let value = |key: &str| VIEW.values.iter().find(|v| v.key == key).map(|v| Slot::Effect(GLOBE, v, 0)).expect("it is in the table");
    let view = row::now(ed, &sel, value("view")).0;
    for s in slots {
        let Slot::Effect(_, v, _) = s else { continue };
        let idle = match v.key {
            "angle" => view != 0.0,
            "size" => view == 0.0 || view == WHOLE as f64,
            _ => false,
        };
        if !idle {
            row::show(ed, ui, &sel, v.name, s);
        }
    }
}

fn whole(ed: &mut Editor, sel: &Sel) {
    if ed.p.globe {
        let s = Slot::Effect(GLOBE, &VIEW.values[0], 0);
        sel.change(ed, |c| c.anim_mut(s).into_iter().for_each(|a| a.v = WHOLE));
    }
}
