use super::row::{self, GAP, line, take};
use super::{Sel, mask, picture};
use crate::model::*;
use crate::ui::settings::config_dir;
use crate::ui::widgets::{elide, empty, fold, icon_at, icons};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Button, Popup, PopupCloseBehavior, Rect, Sense, Stroke, TextEdit, Ui, pos2, vec2};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
    video.filter_map(|t| Some(t.clips[t.at(head)?].id)).take(1).collect()
}

/// The effects of the selected clips, from the first to the last that is drawn.
pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(picture::fits) else { return };
    let Some(first) = sel.clips().next().cloned() else { return };
    ui.add_space(8.0);
    bar(ed, ui, &sel, &first);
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
            each(ed, sel, first, e.id, |c, i| {
                let id = c.effects.iter().map(|e| e.id).max().unwrap_or(0) + 1;
                c.effects.insert(i + 1, VisualEffect { id, ..c.effects[i].clone() });
            });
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
    ui.push_id(id, |ui| {
        let show = |ui: &mut Ui, ed: &mut Editor, s: Slot| match s {
            Slot::Effect(id, v, 0) if v.kind == ValueKind::Point => {
                let both = [0, 1].map(|i| (["X ", "Y "][i as usize], Slot::Effect(id, v, i)));
                picture::pair(ed, ui, sel, v.name, both, true);
                if !e.off {
                    ed.points.push((first.id, s));
                }
            }
            Slot::Effect(_, v, _) if v.kind == ValueKind::Point => {}
            _ => row::show(ed, ui, sel, &s.name(), s),
        };
        let (rare, usual): (Vec<Slot>, Vec<Slot>) = e.slots().into_iter().partition(|s| matches!(s, Slot::Effect(_, v, _) if v.more));
        usual.into_iter().for_each(|s| show(ui, ed, s));
        if !rare.is_empty() {
            fold(ui, "More", &format!("effect {}", e.kind), |ui| rare.into_iter().for_each(|s| show(ui, ed, s)));
        }
        mask::show(ed, ui, sel, e.id);
    });
    ui.add_space(4.0);
    (all, drag)
}

/// Change the effect `id` of `first`, and the same one on the other selected clips. `f` gets its place in the stack.
fn each(ed: &mut Editor, sel: &Sel, first: &Clip, id: Id, f: impl Fn(&mut Clip, usize)) {
    sel.change(ed, |c| {
        let Some(id) = c.twin(first, id) else { return };
        if let Some(i) = c.effects.iter().position(|e| e.id == id) {
            f(c, i);
        }
    });
}

/// put a copied or saved stack below what is there
fn append(c: &mut Clip, stack: &[VisualEffect]) {
    for e in stack {
        let id = c.effects.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        c.effects.push(VisualEffect { id, ..e.clone() });
    }
}

/// add, copy, paste, and the saved stacks
fn bar(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip) {
    let mut rest = line(ui, theme::BAR);
    let id = ui.scope_id();
    let add = ui.put(take(&mut rest, 104.0), Button::new("Add effect"));
    let mut pick = None;
    Popup::menu(&add).show(|ui| {
        let all: Vec<&'static EffectKind> = EffectKind::all().collect();
        for group in all.chunk_by(|a, b| a.group == b.group) {
            ui.menu_button(group[0].group, |ui| {
                for k in group {
                    let r = ui.button(k.name);
                    if r.hovered() {
                        ed.try_on(&sel.ids, |c| _ = c.add_effect(k));
                    }
                    if r.clicked() {
                        pick = Some(*k);
                    }
                }
            });
        }
    });
    if let Some(k) = pick {
        sel.change(ed, |c| _ = c.add_effect(k));
    }
    rest.min.x = rest.max.x - 3.0 * 30.0;
    let clip = egui::Id::unique("copied effects");
    let copied: Option<Arc<Vec<VisualEffect>>> = ui.data(|d| d.get_temp(clip));
    let mut button = |ui: &mut Ui, sign: &str, on: bool, name: &str| {
        let rect = take(&mut rest, 30.0 - GAP);
        ui.add_enabled_ui(on, |ui| icon_at(ui, rect, id.with(name), sign, None, name).on_hover_text(name)).inner
    };
    let some = !first.effects.is_empty();
    if button(ui, icons::COPY, some, "Copy all effects of this clip").clicked() {
        ui.data_mut(|d| d.insert_temp(clip, Arc::new(first.effects.clone())));
        ed.say("copied, now select other clips and paste");
    }
    if button(ui, icons::CLIPBOARD, copied.is_some(), "Paste the copied effects below these").clicked()
        && let Some(stack) = copied
    {
        sel.change(ed, |c| append(c, &stack));
    }
    let saved = button(ui, icons::BOOKMARK_SIMPLE, true, "Saved effects");
    Popup::menu(&saved).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| presets(ed, ui, sel, first));
}

fn folder() -> PathBuf {
    config_dir().join("presets").join("effects")
}

/// a name that is a file name on every system
fn file(dir: &Path, name: &str) -> PathBuf {
    let ok = |c: char| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' };
    dir.join(format!("{}.json", name.trim().chars().take(80).map(ok).collect::<String>()))
}

fn save(path: &Path, stack: &[VisualEffect]) -> Result<(), String> {
    let text = serde_json::to_vec(stack).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(path.parent().unwrap_or(path)).and_then(|_| replace_file(path, &text)).map_err(|e| plain(&e))
}

/// these files get handed around, so they are checked like a project
fn load(path: &Path) -> Result<Vec<VisualEffect>, String> {
    let text = std::fs::read(path).map_err(|e| plain(&e))?;
    let mut stack: Vec<VisualEffect> = serde_json::from_slice(&text).map_err(|e| e.to_string())?;
    tidy_effects(&mut stack);
    Ok(stack)
}

fn presets(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip) {
    ui.set_width(240.0);
    // menus take the air out of everything in them
    ui.spacing_mut().button_padding = vec2(8.0, 4.0);
    let dir = folder();
    let id = ui.scope_id().with("name");
    let mut name: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()).collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "json"));
    files.sort();
    egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
        for path in &files {
            let title = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let mut rest = line(ui, theme::BAR).shrink2(vec2(2.0, 0.0));
            let cross = rest.with_min_x(rest.right() - 26.0);
            rest.max.x = cross.left() - GAP;
            let r = ui.put(rest, Button::selectable(false, "").min_size(rest.size()));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &title));
            elide(ui.painter(), rest.left_center() + vec2(8.0, 0.0), rest.width() - 12.0, &title, theme::BODY, theme::TEXT);
            if r.clicked() {
                match load(path) {
                    Ok(stack) => sel.change(ed, |c| append(c, &stack)),
                    Err(e) => ed.complain(format!("{title}: {e}")),
                }
                ui.close();
            } else if r.hovered()
                && let Ok(stack) = load(path)
            {
                ed.try_on(&sel.ids, |c| append(c, &stack));
            }
            // there is no undo for a file, so it takes two clicks
            let sure = egui::Id::unique("preset to delete");
            let armed = ui.data(|d| d.get_temp::<PathBuf>(sure)).is_some_and(|p| p == *path);
            let what = if armed { format!("Click again to delete {title}") } else { format!("Delete {title}") };
            let r = icon_at(ui, cross, ui.scope_id().with(("delete", &title)), icons::TRASH, Some(armed), &what).on_hover_text(&what);
            if r.clicked() && armed {
                let _ = std::fs::remove_file(path);
            } else if r.clicked() {
                ui.data_mut(|d| d.insert_temp(sure, path.clone()));
            } else if armed && !r.hovered() {
                ui.data_mut(|d| d.remove::<PathBuf>(sure));
            }
        }
    });
    if files.is_empty() {
        ui.horizontal_wrapped(|ui| ui.weak("Save the effects of a clip here to use them again on others."));
    }
    ui.separator();
    ui.add_enabled_ui(!first.effects.is_empty(), |ui| {
        let mut rest = line(ui, theme::BAR);
        let field = take(&mut rest, 150.0).shrink2(vec2(0.0, 2.0));
        ui.put(field, TextEdit::singleline(&mut name).hint_text("Name"));
        let path = file(&dir, &name);
        let word = if path.exists() { "Replace" } else { "Save" };
        let on = !name.trim().is_empty();
        if ui.add_enabled_ui(on, |ui| ui.put(rest, Button::new(word))).inner.clicked() {
            match save(&path, &first.effects) {
                Ok(()) => name.clear(),
                Err(e) => ed.complain(format!("could not save: {e}")),
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, name));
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
    }

    #[test]
    fn saved_stacks_come_back_checked() {
        let d = crate::media::tests::dir("presets");
        let path = file(&d.join("new"), " ../My: look ");
        assert_eq!(path, d.join("new").join("___My_ look.json"));
        let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 10);
        let id = c.add_effect(EffectKind::find("blur").unwrap());
        let s = c.effect(id).unwrap().slot("radius", 0).unwrap();
        c.anim_mut(s).unwrap().keys = [9, 2].map(|t| Key { t, v: 0.1, ease: Ease::Linear }).into();
        save(&path, &c.effects).unwrap();
        let back = load(&path).unwrap();
        assert_eq!(back[0].values["radius"][0].keys.iter().map(|k| k.t).collect::<Vec<_>>(), [2, 9]);
        std::fs::write(&path, "{").unwrap();
        assert!(load(&path).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }
}
