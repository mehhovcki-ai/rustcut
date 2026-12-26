//! The effects of a strip or a clip as a list: switch, order, add, take away.
use super::{Open, audible};
use crate::audio::Whose;
use crate::model::*;
use crate::ui::widgets::{icon_at, icons, under};
use crate::ui::{Editor, theme};
use eframe::egui::containers::menu::{MenuButton, MenuConfig};
use eframe::egui::{self, Align2, Button, Color32, PopupCloseBehavior, Rect, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};

const ROW: f32 = theme::ROW;
pub(super) const LOWERED: &str = "Lower under others";

/// an effect that is dragged
#[derive(Clone, Copy)]
struct Held(Whose, usize);

/// for strips without room for the list
pub fn button(ed: &mut Editor, ui: &mut Ui, rect: Rect, t: usize) {
    let Some(tr) = ed.p.strip(t) else { return };
    let n = tr.effects.len() + !tr.duck.by.is_empty() as usize;
    let text = RichText::new(if n == 0 { "Fx".into() } else { format!("Fx {n}") });
    let mut ui = ui.new_child(super::place(rect).layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)).id_salt("fx"));
    ui.spacing_mut().button_padding.x = 1.0;
    let config = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let b = MenuButton::from_button(Button::new(text).min_size(rect.size())).config(config).ui(&mut ui, |ui| {
        let rect = ui.allocate_exact_size(vec2(150.0, (n + 1) as f32 * (ROW + 2.0) + 4.0), Sense::hover()).0;
        list(ed, ui, rect, Whose::Strip(t));
    });
    b.0.on_hover_text("Effects");
}

/// The list in the details of a clip, as high as it has to be. True when it was changed.
pub fn for_clip(ed: &mut Editor, ui: &mut Ui, id: Id) {
    let n = ed.p.clip(id).map_or(0, |c| c.sound_effects.len());
    let rect = ui.allocate_exact_size(vec2(ui.available_width(), (n + 1) as f32 * (ROW + 2.0) + 4.0), Sense::hover()).0;
    if !matches!(ed.mixer.open, Some(Open::Effect(Whose::Clip(_), _))) {
        // on the left of the details, the player is there
        ed.mixer.at = pos2((rect.left() - 412.0).max(8.0), 60.0);
    }
    list(ed, ui, rect, Whose::Clip(id));
}

/// All the clips a change to this one is meant for: the selected ones that have the same effects.
pub(super) fn same(ed: &Editor, whose: Whose) -> Vec<Whose> {
    let Whose::Clip(id) = whose else { return vec![whose] };
    let kinds = |id: Id| ed.p.clip(id).map(|c| c.sound_effects.iter().map(|e| e.fx.name()).collect::<Vec<_>>());
    if !ed.sel.contains(&id) {
        return vec![whose];
    }
    ed.sel.iter().copied().filter(|x| kinds(*x) == kinds(id)).map(Whose::Clip).collect()
}

/// change the list of a strip, or of all selected clips that have the same one
pub(super) fn change(ed: &mut Editor, whose: Whose, f: impl Fn(&mut Vec<Effect>)) {
    for w in same(ed, whose) {
        let p = ed.edit();
        if let Some(l) = w.effects_mut(p) {
            f(l);
        }
        if let Whose::Clip(id) = w {
            p.clip_mut(id).into_iter().for_each(Clip::number_sound_effects);
        }
    }
}

pub fn list(ed: &mut Editor, ui: &mut Ui, rect: Rect, whose: Whose) {
    let mut ui = ui.new_child(super::place(rect).id_salt("effects"));
    ui.painter().rect_filled(rect, theme::ROUND, if matches!(whose, Whose::Clip(_)) { theme::BACK } else { theme::PANEL });
    ui.spacing_mut().item_spacing.y = 2.0;
    ScrollArea::vertical().auto_shrink(false).show(&mut ui, |ui| {
        let effects = whose.effects(&ed.p).cloned().unwrap_or_default();
        for (i, e) in effects.iter().enumerate() {
            let open = ed.mixer.open == Some(Open::Effect(whose, i));
            let r = row(ui, i, e.fx.name(), !e.off, open);
            r.main.dnd_set_drag_payload(Held(whose, i));
            if r.main.clicked() {
                ed.mixer.open = (!open).then_some(Open::Effect(whose, i));
            }
            if r.power {
                change(ed, whose, |l| l[i].off = !e.off);
            }
            if r.remove {
                change(ed, whose, |l| drop(l.remove(i)));
                ed.mixer.open = None;
                return;
            }
            // the line shows where it will land
            let low = ui.input(|p| p.pointer.latest_pos()).is_some_and(|p| p.y > r.main.rect.center().y);
            if r.main.dnd_hover_payload::<Held>().is_some() {
                let y = if low { r.main.rect.bottom() + 1.0 } else { r.main.rect.top() - 1.0 };
                ui.painter().hline(r.main.rect.x_range(), y, Stroke::new(2.0, theme::TEXT));
            }
            if let Some(from) = r.main.dnd_release_payload::<Held>() {
                put(ed, *from, (whose, i + low as usize));
                return;
            }
        }
        if let Whose::Strip(t) = whose
            && let Some(tr) = ed.p.strip(t).filter(|tr| !tr.duck.by.is_empty())
        {
            let label = if tr.duck.how.speech { "Under speech" } else { "Lowered" };
            let on = !tr.duck.how.off;
            let r = row(ui, usize::MAX, label, on, ed.mixer.open == Some(Open::Duck(t)));
            if r.remove {
                ed.edit().strip_mut(t).unwrap().duck = Duck::default();
                ed.mixer.open = None;
            } else if r.power {
                ed.edit().strip_mut(t).unwrap().duck.how.off = on;
            } else if r.main.clicked() {
                ed.mixer.open = Some(Open::Duck(t));
            }
        }
        add(ed, ui, whose);
    });
    // an empty list and the space under it take effects from elsewhere
    let r = ui.interact(rect, ui.scope_id().with("end"), Sense::hover());
    if let Some(from) = r.dnd_release_payload::<Held>() {
        let end = whose.effects(&ed.p).map_or(0, |l| l.len());
        put(ed, *from, (whose, end));
    }
}

fn put(ed: &mut Editor, Held(from, i): Held, (to, mut at): (Whose, usize)) {
    if from.effects(&ed.p).is_none_or(|l| i >= l.len()) || (from == to && (at == i || at == i + 1)) {
        return;
    }
    let p = ed.edit();
    let mut e = from.effects_mut(p).unwrap().remove(i);
    if from == to && at > i {
        at -= 1;
    }
    if from != to {
        e.id = 0;
        e.lines.clear(); // they count from another start
    }
    if let Some(l) = to.effects_mut(p) {
        l.insert(at, e);
    }
    if let Whose::Clip(id) = to {
        p.clip_mut(id).into_iter().for_each(Clip::number_sound_effects);
    }
    ed.mixer.open = ed.mixer.open.map(|_| Open::Effect(to, at));
}

struct Row {
    main: egui::Response,
    power: bool,
    remove: bool,
}

fn row(ui: &mut Ui, i: usize, name: &str, on: bool, open: bool) -> Row {
    let rect = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover()).0;
    let id = ui.scope_id().with(("effect", i));
    let main = ui.interact(rect, id, Sense::click_and_drag());
    main.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let over = main.contains_pointer();
    let paint = ui.painter_at(rect);
    under(&paint, rect, &main, open, theme::RAISED);
    let color = if on { theme::TEXT } else { theme::DIM };
    paint.text(pos2(rect.left() + 18.0, rect.center().y), Align2::LEFT_CENTER, name, theme::SMALL, color);

    let left = rect.with_max_x(rect.left() + 17.0);
    let power = ui.interact(left, id.with("power"), Sense::click()).on_hover_text(if on { "Switch off" } else { "Switch on" });
    super::parts::power(&paint, left.center(), on);
    let mut remove = false;
    if over {
        let right = rect.with_min_x(rect.right() - 17.0);
        remove = icon_at(ui, right, id.with("remove"), icons::X, None, "Remove").on_hover_text("Remove").clicked();
    }
    Row { main, power: power.clicked(), remove }
}

fn add(ed: &mut Editor, ui: &mut Ui, whose: Whose) {
    ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    // inside the popup of a small strip this opens beside it
    ui.menu_button(RichText::new("+ Effect").weak(), |ui| {
        ui.set_min_width(170.0);
        let mut new = None;
        let mut entry = |ui: &mut Ui, name: &str| {
            let Some(fx) = Fx::by_name(name) else { return };
            if ui.button(name).on_hover_text(fx.hint()).clicked() {
                new = Some(fx);
                ui.close();
            }
        };
        entry(ui, "Enhance voice");
        ui.separator();
        for (group, names) in GROUPS {
            ui.menu_button(group, |ui| {
                ui.set_min_width(150.0);
                names.iter().for_each(|n| entry(ui, n));
            });
        }
        if let Some(fx) = new {
            change(ed, whose, |l| l.push(Effect::new(fx)));
            ed.mixer.open = Some(Open::Effect(whose, whose.effects(&ed.p).map_or(0, |l| l.len().saturating_sub(1))));
        }
        if let Whose::Strip(t) = whose
            && ui.button(LOWERED).on_hover_text("Turns this down while others sound, for music under a voice").clicked()
        {
            ed.mixer.open = Some(Open::Duck(t));
            ui.close();
        }
        ui.separator();
        ui.weak("Ready-made, replaces the list");
        for (group, names) in PRESETS {
            ui.menu_button(group, |ui| {
                ui.set_min_width(150.0);
                for name in names {
                    if ui.button(*name).clicked() {
                        change(ed, whose, |l| *l = preset(name));
                        ed.mixer.open = None;
                        if let (Whose::Strip(t), "Music under voice") = (whose, *name) {
                            // Only guess when there is a single possible voice track.
                            let others = others(ed, t);
                            let p = ed.edit();
                            if let [o] = others.as_slice() {
                                let id = p.track_id(*o);
                                p.strip_mut(t).unwrap().duck.by = vec![id];
                            }
                            let how = &mut p.strip_mut(t).unwrap().duck.how;
                            how.speech = true;
                            how.off = false;
                            ed.mixer.open = Some(Open::Duck(t));
                        }
                        ui.close();
                    }
                }
            });
        }
    });
}

/// tracks that can lower this one: not the ones that are lowered themselves
fn others(ed: &Editor, t: usize) -> Vec<usize> {
    let p = &ed.p;
    let fits = |&o: &usize| o != t && !p.tracks[o].clips.is_empty() && audible(p, &p.tracks[o]) && p.tracks[o].duck.by.is_empty();
    (0..p.tracks.len()).filter(fits).collect()
}
