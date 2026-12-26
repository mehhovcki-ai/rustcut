use super::Sel;
use super::row::{self, Num, Row, group};
use crate::model::*;
use crate::ui::widgets::{choice, dropdown, icons};
use crate::ui::{Editor, inspector_animation, theme};
use eframe::egui::{self, Ui, UiBuilder};

/// How the clip takes over from the one before it. Shown once it has a transition, they are added on the left.
pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let p = &sel.p;
    let place = |c: &Clip| p.find(c.id).map(|(t, i)| (&p.tracks[t], i));
    let touches = |c: &Clip| place(c).is_some_and(|(t, i)| t.before(i).is_some());
    let Some(sel) = sel.only(|_, c, _| c.trans.is_some()) else { return };
    let sound = sel.only(|t, _, _| t.kind == TrackKind::Video).is_none();
    let fps = p.fps;
    let Some(first) = sel.clips().next().and_then(|c| c.trans.clone()) else { return };
    let kind = first.kind();
    let mixed = sel.clips().any(|c| c.trans.as_ref().is_some_and(|t| t.look.kind != first.look.kind));
    let slots: Vec<Slot> = kind.look.values.iter().flat_map(|v| first.look.slot(v.key, 0)).collect();
    let set = sel.clips().any(|c| c.trans.as_ref().is_some_and(|t| t.ease.is_some() || !t.look.values.is_empty()));
    if group(ui, "Transition", set) {
        change(ed, &sel, |t| (t.ease, t.look.values) = (None, Default::default()));
    }

    let mut row = Row::new(ui, "Type");
    let name = |k: &'static TransKind| if sound { "Crossfade" } else { k.look.name };
    let unknown = TransKind::find(&first.look.kind).is_none();
    let area = row.wide();
    let mut pick = None;
    row.ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        let shown = if mixed { "mixed" } else { name(kind) };
        dropdown("kind", area.width(), if unknown { first.look.kind.as_str() } else { shown }).show_ui(ui, |ui| {
            for k in TransKind::all().take(if sound { 1 } else { usize::MAX }) {
                if ui.selectable_label(k.look.key == first.look.kind && !mixed, name(k)).clicked() {
                    pick = Some(k.look.key);
                }
            }
        })
    });
    if row.icon(remove_area(&row), "Remove the transition", row::sign(icons::X)).clicked() {
        sel.change(ed, |c| c.trans = None);
        return;
    }
    if let Some(key) = pick.filter(|k| *k != first.look.kind || mixed) {
        sel.change(ed, |c| c.turn_into(key, 1));
    }

    let longest = fps.secs(sel.clips().map(|c| c.len).max().unwrap_or(1));
    let shortest = fps.secs(1);
    let n = Num { min: shortest, max: 60.0, slide: (shortest, longest.min(3.0)), log: false, step: 0.02, decimals: 2, unit: " s" };
    let len = row::seconds(sel.same(|c| c.trans.as_ref().map_or(0, |t| t.len)), fps);
    if let Some(s) = row::plain(ui, "Length", len, &n, ed.settings.transition) {
        change(ed, &sel, |t| t.len = ((s * fps.f64()).round() as i64).max(1));
    }
    if sel.clips().any(touches) {
        let (now, mixed) = sel.same(|c| c.trans.as_ref().map(|t| t.sits));
        let row = Row::new(ui, "On the cut");
        let all = Sits::ALL.map(|(s, name)| (name, "", now == Some(s) && !mixed));
        if let Some(i) = choice(&row.ui, row.wide(), &all) {
            change(ed, &sel, |t| t.sits = Sits::ALL[i].0);
        }
    }

    if !sound {
        if !mixed {
            for s in slots {
                row::show(ed, ui, &sel, &s.name(), s);
            }
        }
        let mut row = Row::new(ui, "Easing");
        let mut ease = first.ease.unwrap_or(kind.ease);
        let mut area = row.ui.new_child(UiBuilder::new().max_rect(row.wide().with_max_y(row.wide().top() + theme::BAR)).id_salt("ease"));
        inspector_animation::ease_button(&mut area, &mut ease);
        ui.expand_to_include_y(area.min_rect().bottom());
        if ease != first.ease.unwrap_or(kind.ease) {
            change(ed, &sel, |t| t.ease = Some(ease));
        }
    }

    // what one would wonder about otherwise
    let around = |c: &Clip| place(c).map_or((0, 0), |(t, i)| t.around(i));
    let missing = |c: &Clip| place(c).map_or((0, 0), |(t, i)| p.missing(t, i));
    if unknown {
        ui.weak("This version does not know this transition and shows a dissolve. It stays in the project.");
    }
    if !sound && !sel.clips().any(touches) {
        ui.weak("No clip ends where this one starts, so it comes in over the tracks below.");
    }
    if let Some(c) = sel.clips().find(|c| around(c).0 + around(c).1 < c.trans.as_ref().map_or(0, |t| t.len)) {
        let (a, b) = around(c);
        ui.weak(format!("The clips are too short for all of it, it takes {:.2} s.", fps.secs(a + b)));
    }
    if let Some((comes, goes)) = sel.clips().map(missing).find(|m| m.0 + m.1 > 0).filter(|_| !sound) {
        let which = if goes >= comes { "The clip before ends with its file" } else { "This clip starts with its file" };
        ui.weak(format!("{which}, so its picture stands still for {:.2} s. Trim it, or move the transition.", fps.secs(goes.max(comes))));
    }
}

fn change(ed: &mut Editor, sel: &Sel, f: impl Fn(&mut Trans)) {
    sel.change(ed, |c| c.trans.iter_mut().for_each(&f));
}

fn remove_area(row: &Row) -> egui::Rect {
    egui::Rect::from_min_size(row.keys.min, egui::vec2(16.0, row.keys.height()))
}
