use super::attributes::EffectStack;
use super::row::{self, GAP, line, take};
use super::{Sel, mask, picture};
use crate::model::*;
use crate::ui::widgets::{elide, empty, fold, icon_at, icons};
use crate::ui::{Editor, saved, theme};
use eframe::egui::{self, Button, Popup, PopupCloseBehavior, Rect, Sense, Stroke, Ui, pos2, vec2};
use std::collections::BTreeSet;
use std::sync::Arc;

mod destinations;
mod gallery;
mod grading;
mod lut;
mod scopes;
pub(crate) use gallery::{comparison, update_gallery};
#[cfg(test)]
pub(crate) use scopes::scope_texture;
pub(crate) use scopes::update_scopes;

/// name of the tab
pub const TAB: &str = "Effects";

/// Clips an effect from the library goes to: the selected ones, or the top one at the playhead.
pub fn targets(ed: &Editor) -> BTreeSet<Id> {
    let sel = Sel::new(&ed.p, &ed.sel, picture::fits);
    if !ed.sel.is_empty() {
        return sel.ids;
    }
    let head = ed.head();
    let video = ed.p.tracks.iter().rev().filter(|t| t.kind == TrackKind::Video && !t.lock && !t.hide);
    video.filter_map(|t| Some(&t.clips[t.at(head)?])).filter(|c| !c.off).map(|c| c.id).take(1).collect()
}

/// The effects of the selected clips, from the first to the last that is drawn.
pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(picture::fits) else { return };
    let Some(first) = sel.clips().next().cloned() else { return };
    ui.add_space(8.0);
    bar(ed, ui, &sel, &first);
    fold(ui, "Colour scopes", "Colour scopes", |ui| scopes::show(ed, ui));
    fold(ui, "Still gallery", "Still gallery", |ui| gallery::show(ed, ui));
    if first.effects.is_empty() {
        let area = line(ui, 120.0);
        empty(ui, area, icons::SPARKLE, "No effects yet", "Add one here, or drag one onto the clip");
        return;
    }
    let mut heads = vec![];
    let mut held = None;
    for (i, e) in first.effects.iter().enumerate() {
        let (rect, drag) = head(ed, ui, &sel, &first, e);
        heads.push(rect);
        if drag.0 {
            held = Some((i, drag.1));
        }
    }
    let Some((from, dropped)) = held else { return };
    let Some(at) = ui.input(|i| i.pointer.latest_pos()) else { return };
    // before the first one whose head is below the mouse
    let to = heads.iter().position(|r| at.y < r.center().y).unwrap_or(heads.len());
    let y = heads.get(to).map_or(ui.min_rect().bottom() + 2.0, |r| r.top() - 2.0);
    ui.painter().hline(heads[from].x_range(), y, Stroke::new(2.0, theme::TEXT));
    if dropped {
        let kinds = |c: &Clip| c.effects.iter().map(|e| e.kind.clone()).collect::<Vec<_>>();
        // other clips only follow when they have the same ones
        sel.change(ed, |c| {
            if kinds(c) == kinds(&first) {
                reorder(&mut c.effects, from, to);
            }
        });
    }
}

/// `to` counts before the thing is taken out
fn reorder<T>(all: &mut Vec<T>, from: usize, to: usize) {
    let e = all.remove(from);
    all.insert(if to > from { to - 1 } else { to }, e);
}

/// One effect. Gives its line and whether that is being dragged, or was just let go.
fn head(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, e: &VisualEffect) -> (Rect, (bool, bool)) {
    let id = egui::Id::unique(("effect", first.id, e.id));
    let mut open: bool = ui.data(|d| d.get_temp(id)).unwrap_or(first.effects.len() < 4);
    ui.add_space(4.0);
    let all = line(ui, theme::BAR);
    let r = ui.interact(all, id, Sense::click_and_drag());
    let name = e.kind().map_or(e.kind.as_str(), |k| k.name);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, name));
    let hot = r.hovered() || r.dragged() || r.has_focus();
    ui.painter().rect_filled(all, theme::ROUND, if hot { theme::HOVER } else { theme::RAISED });
    let mut rest = all;
    let mut button = |sign: &str, on: Option<bool>, name: &str| {
        let rect = rest.with_min_x(rest.right() - 26.0).shrink2(vec2(0.0, 2.0));
        rest.max.x = rect.left();
        icon_at(ui, rect, id.with(name), sign, on, name).on_hover_text(name).clicked()
    };
    if button(icons::X, None, "Remove") {
        each(ed, sel, first, e.id, |c, i| _ = c.effects.remove(i));
    }
    if button(if e.off { icons::EYE_SLASH } else { icons::EYE }, None, if e.off { "Switch on" } else { "Switch off" }) {
        each(ed, sel, first, e.id, |c, i| c.effects[i].off = !e.off);
    }
    let color = if e.off { theme::DIM } else { theme::TEXT };
    let caret = if open { icons::CARET_DOWN } else { icons::CARET_RIGHT };
    let mut at = all.left_center();
    icons::paint(ui.painter(), at + vec2(11.0, 0.0), if hot { icons::DOTS_SIX_VERTICAL } else { caret }, 12.0, theme::DIM, false);
    at.x += 22.0;
    elide(ui.painter(), at, rest.right() - at.x, name, theme::BODY, color);
    if r.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    let drag = (r.dragged() || r.drag_stopped(), r.drag_stopped());
    if r.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    r.context_menu(|ui| {
        if ui.button("Double").clicked() {
            let mut skipped = 0;
            each(ed, sel, first, e.id, |c, i| {
                if !c.room_for_effects(1) {
                    skipped += 1;
                    return;
                }
                let id = c.effects.iter().map(|e| e.id).max().unwrap_or(0) + 1;
                c.effects.insert(i + 1, VisualEffect { id, ..c.effects[i].clone() });
            });
            report_full(ed, skipped);
        }
        if ui.button("Reset").clicked() {
            each(ed, sel, first, e.id, |c, i| c.effects[i].values.clear());
        }
    });
    if !open {
        return (all, drag);
    }
    if e.kind().is_none() {
        ui.weak("This version does not know this effect. It stays in the project for one that does.");
    }
    if e.kind().is_some_and(|k| k.knows_footage()) {
        footage(ed, ui, first);
    }
    ui.push_id(id, |ui| {
        let wheels = matches!(e.kind.as_str(), "wheels" | "log_wheels");
        if wheels {
            grading::wheels(ed, ui, sel, e);
        } else if e.kind == "balance" {
            grading::balance(ed, ui, sel, first, e);
        } else if e.kind == LUT {
            lut::show(ed, ui, sel, first, e);
        }
        let show = |ui: &mut Ui, ed: &mut Editor, s: Slot| match s {
            Slot::Effect(id, v, 0) if v.kind == ValueKind::Point => {
                let both = [0, 1].map(|i| (["X ", "Y "][i as usize], Slot::Effect(id, v, i)));
                ui.push_id(s, |ui| picture::pair(ed, ui, sel, v.name, both, true));
                if !wheels && !e.off {
                    ed.points.push((first.id, s));
                }
            }
            Slot::Effect(_, v, _) if v.kind == ValueKind::Point => {}
            _ => {
                row::show(ed, ui, sel, &s.name(), s);
                if e.kind == "curves" && Some(s) == e.slot("channel", 0) {
                    grading::curve(ed, ui, sel, e);
                }
            }
        };
        let slots = e.slots().into_iter().filter(|s| grading::visible(ed, sel, e, *s));
        let (rare, usual): (Vec<Slot>, Vec<Slot>) = slots.partition(|s| matches!(s, Slot::Effect(_, v, _) if v.more));
        usual.into_iter().for_each(|s| show(ui, ed, s));
        if !rare.is_empty() {
            fold(ui, "More", &format!("effect {} {}", first.id, e.id), |ui| rare.into_iter().for_each(|s| show(ui, ed, s)));
        }
        mask::show(ed, ui, sel, e.id);
    });
    ui.add_space(4.0);
    (all, drag)
}

/// How far looking at the file is, for effects that have to know all of it.
fn footage(ed: &Editor, ui: &mut Ui, c: &Clip) {
    let film = ed.p.media_of(c).filter(|m| m.video && !m.still && !c.freeze);
    match film.map(|m| crate::media::camera_progress(&m.path)) {
        None => _ = ui.weak("It needs a video that plays, a still picture neither shakes nor flickers."),
        Some(Some(Err(()))) => _ = ui.weak("This file could not be read to its end, so nothing is changed."),
        Some(Some(Ok(x))) => {
            ui.weak(format!("Looking at the whole video, {:.0} %", x * 100.0));
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        Some(None) => {}
    }
}

/// Change the effect `id` of `first`, and the same one on the other selected clips. `f` gets its place in the stack.
fn each(ed: &mut Editor, sel: &Sel, first: &Clip, id: Id, mut f: impl FnMut(&mut Clip, usize)) {
    sel.change(ed, |c| {
        let Some(id) = c.twin(first, id) else { return };
        if let Some(i) = c.effects.iter().position(|e| e.id == id) {
            f(c, i);
        }
    });
}

fn report_full(ed: &mut Editor, skipped: usize) {
    if skipped > 0 {
        let noun = if skipped == 1 { "clip" } else { "clips" };
        ed.say(format!("Skipped {skipped} {noun}. Each clip holds up to {MAX_EFFECTS} effects."));
    }
}

fn paste(ed: &mut Editor, sel: &Sel, apply: impl Fn(&mut Clip) -> bool) {
    let mut skipped = 0;
    sel.change(ed, |c| {
        if !apply(c) {
            skipped += 1;
        }
    });
    report_full(ed, skipped);
}

fn add(c: &mut Clip, kind: &EffectKind) -> bool {
    if !c.room_for_effects(1) {
        return false;
    }
    c.add_effect(kind);
    true
}

/// Put a saved stack below what is there.
fn append(c: &mut Clip, stack: &[VisualEffect]) -> bool {
    if !c.room_for_effects(stack.len()) {
        return false;
    }
    for e in stack {
        let id = c.effects.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        c.effects.push(VisualEffect { id, ..e.clone() });
    }
    true
}

/// add, copy, paste, and the saved stacks
fn bar(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip) {
    let mut rest = line(ui, theme::BAR);
    let id = ui.scope_id();
    let menu = ui.put(take(&mut rest, 104.0), Button::new("Add effect"));
    let mut pick = None;
    Popup::menu(&menu).show(|ui| {
        let all: Vec<&'static EffectKind> = EffectKind::all().collect();
        for group in all.chunk_by(|a, b| a.group == b.group) {
            ui.menu_button(group[0].group, |ui| {
                for k in group {
                    let r = ui.button(k.name);
                    if r.hovered() {
                        ed.try_on(&sel.ids, |c| _ = add(c, k));
                    }
                    if r.clicked() {
                        pick = Some(*k);
                    }
                }
                if group[0].group == "Colour" {
                    destinations::show(ed, ui, first);
                }
            });
        }
    });
    if let Some(k) = pick {
        paste(ed, sel, |c| add(c, k));
    }
    rest.min.x = rest.max.x - 3.0 * 30.0;
    let clip = EffectStack::key();
    let copied: Option<Arc<EffectStack>> = ui.data(|d| d.get_temp(clip));
    let mut button = |ui: &mut Ui, sign: &str, on: bool, name: &str| {
        let rect = take(&mut rest, 30.0 - GAP);
        ui.add_enabled_ui(on, |ui| icon_at(ui, rect, id.with(name), sign, None, name).on_hover_text(name)).inner
    };
    let some = !first.effects.is_empty();
    if button(ui, icons::COPY, some, "Copy all effects of this clip").clicked() {
        ui.data_mut(|d| d.insert_temp(clip, Arc::new(EffectStack::copy(first, &sel.p))));
        ed.say("copied, now select other clips and paste");
    }
    if button(ui, icons::CLIPBOARD, copied.is_some(), "Paste the copied effects below these").clicked()
        && let Some(stack) = copied
    {
        paste(ed, sel, |c| stack.append(c, &sel.p));
    }
    let saved = button(ui, icons::BOOKMARK_SIMPLE, true, "Saved effects");
    Popup::menu(&saved).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| presets(ed, ui, sel, first));
}

fn presets(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip) {
    ui.set_width(260.0);
    // menus take the air out of everything in them
    ui.spacing_mut().button_padding = vec2(8.0, 4.0);
    let all = saved::all::<Vec<VisualEffect>>(ui.ctx());
    egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
        for item in all.iter() {
            let mut rect = line(ui, theme::BAR).shrink2(vec2(2.0, 0.0));
            let dots = rect.with_min_x(rect.right() - 26.0);
            rect.max.x = dots.left() - GAP;
            let r = ui.put(rect, Button::selectable(false, "").min_size(rect.size()));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &item.name));
            elide(ui.painter(), rect.left_center() + vec2(8.0, 0.0), rect.width() - 12.0, &item.name, theme::BODY, theme::TEXT);
            if r.clicked() {
                paste(ed, sel, |c| append(c, &item.what));
                ui.close();
            } else if r.hovered() {
                ed.try_on(&sel.ids, |c| _ = append(c, &item.what));
            }
            saved::menu(ui, dots, &r, item);
        }
    });
    if all.is_empty() {
        ui.horizontal_wrapped(|ui| ui.weak("Save the effects of a clip here to use them again on others."));
    }
    ui.separator();
    saved::field(ui, Some(&first.effects).filter(|e| !e.is_empty()));
    if first.effects.iter().any(|e| e.kind().is_some_and(|k| k.group == "Colour")) {
        ui.separator();
        lut::export_button(ed, ui, first);
    }
}

/// where a point of an effect is drawn in the player
pub fn point(c: &Clip, u: &crate::render::Uniform, s: Slot, t: f64) -> Option<egui::Vec2> {
    let Slot::Effect(id, v, _) = s else { return None };
    c.effect(id)?;
    let [x, y] = [0, 1].map(|i| c.get(Slot::Effect(id, v, i), t));
    let [x, y] = u.at(0.5 + x, 0.5 + y);
    Some(pos2(x, y).to_vec2())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stacks_keep_their_order_and_get_own_numbers() {
        let mut a = vec!["a", "b", "c", "d"];
        reorder(&mut a, 0, 3);
        assert_eq!(a, ["b", "c", "a", "d"]);
        reorder(&mut a, 3, 0);
        assert_eq!(a, ["d", "b", "c", "a"]);
        reorder(&mut a, 1, 1);
        reorder(&mut a, 1, 2);
        assert_eq!(a, ["d", "b", "c", "a"]);

        let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 10);
        c.add_effect(EffectKind::find("blur").unwrap());
        c.add_effect(EffectKind::find("glow").unwrap());
        let stack = c.effects.clone();
        append(&mut c, &stack);
        assert_eq!(
            c.effects.iter().map(|e| (e.id, e.kind.as_str())).collect::<Vec<_>>(),
            [(1, "blur"), (2, "glow"), (3, "blur"), (4, "glow")]
        );
        let blur = EffectKind::find("blur").unwrap();
        while c.effects.len() < MAX_EFFECTS - 1 {
            assert!(add(&mut c, blur));
        }
        assert!(!append(&mut c, &stack));
        assert!(add(&mut c, blur));
        assert!(!add(&mut c, blur));
        assert_eq!(c.effects.len(), MAX_EFFECTS);
    }
}
