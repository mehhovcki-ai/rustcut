//! Ready-made looks and the sets of effects people saved, on the user's own footage. One click puts one on.
use super::effects::{alone, film, moving, offer, still};
use super::luts;
use crate::lang;
use crate::model::*;
use crate::ui::inspector::effects::targets;
use crate::ui::inspector::row::{self, Num};
use crate::ui::widgets::{CARD_NAME, Card, dropdown, empty, grid, icons, ring};
use crate::ui::{Editor, saved, theme};
use eframe::egui::{Color32, Painter, Rect, Sense, TextEdit, Ui, pos2, vec2};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::PathBuf;

/// the group of what people saved themselves
const YOURS: &str = "Yours";

/// one card, without effects it takes the look off
struct Choice {
    /// `VisualEffect::look`
    key: String,
    name: String,
    effects: Vec<VisualEffect>,
    /// where it is in the list of saved ones
    saved: Option<usize>,
    /// of a LUT, its table is read when its card is seen
    file: Option<PathBuf>,
}

/// Clips a look goes to. Without a selection it is the footage at the playhead, not the title above it.
pub fn clips(ed: &Editor) -> BTreeSet<Id> {
    let head = ed.head();
    let footage = |t: &Track| Some(&t.clips[t.at(head)?]).filter(|c| matches!(c.kind, Kind::Media(_))).map(|c| c.id);
    let video = ed.p.tracks.iter().rev().filter(|t| t.kind == TrackKind::Video && !t.lock && !t.hide);
    match video.filter_map(footage).next() {
        Some(id) if ed.sel.is_empty() => [id].into(),
        _ => targets(ed),
    }
}

/// None for clips that differ
fn worn(ed: &Editor, ids: &BTreeSet<Id>) -> Option<String> {
    let mut all = ids.iter().filter_map(|id| ed.p.clip(*id)).map(|c| c.look().unwrap_or_default());
    let first = all.next()?;
    all.all(|l| l == first).then(|| first.into())
}

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let id = ui.scope_id().with("find");
    let (mut word, mut group): (String, &'static str) = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let mine = saved::all::<Vec<VisualEffect>>(ui.ctx());
    let ids = clips(ed);
    ui.horizontal(|ui| {
        let folder = 26.0;
        let list = (ui.available_width() * 0.36).min(124.0);
        let field = (ui.available_width() - list - folder - 22.0).max(60.0);
        ui.add_sized([field, theme::ROW], TextEdit::singleline(&mut word).hint_text(t!("Search looks")));
        dropdown("groups", list, t!(if group.is_empty() { t!("All") } else { group })).show_ui(ui, |ui| {
            ui.selectable_value(&mut group, "", t!("All"));
            for l in Look::ALL.chunk_by(|a, b| a.group == b.group) {
                ui.selectable_value(&mut group, l[0].group, t!(l[0].group));
            }
            ui.selectable_value(&mut group, YOURS, t!(YOURS));
            ui.selectable_value(&mut group, luts::GROUP, t!(luts::GROUP));
        });
        let rect = ui.allocate_exact_size(vec2(folder, theme::ROW), Sense::hover()).0;
        luts::button(ed, ui, rect, luts::on(ids.clone()));
    });
    strength(ed, ui, &ids);
    ui.add_space(4.0);

    let mut all = vec![];
    if word.trim().is_empty() {
        all.push(Choice { key: String::new(), name: t!("None").into(), effects: vec![], saved: None, file: None });
    }
    for (i, item) in mine.iter().enumerate().filter(|_| group.is_empty() || group == YOURS) {
        if has_words(&item.name, YOURS, &word) {
            let (key, effects) = self::mine(item);
            all.push(Choice { key, name: item.name.clone(), effects, saved: Some(i), file: None });
        }
    }
    let files = if group.is_empty() || group == luts::GROUP { luts::all(ed) } else { vec![] };
    let some = !files.is_empty();
    for (name, path) in files.into_iter().filter(|f| has_words(&f.0, luts::GROUP, &word)) {
        all.push(Choice { key: format!("lut {name}"), name, effects: vec![], saved: None, file: Some(path) });
    }
    let ready = Look::found(&word, group);
    all.extend(ready.map(|l| Choice { key: l.key.into(), name: t!(l.name).into(), effects: l.effects(), saved: None, file: None }));
    ui.data_mut(|d| d.insert_temp(id, (word, group)));
    if all.is_empty() || (group == YOURS && mine.is_empty()) || (group == luts::GROUP && !some) {
        let area = ui.available_rect_before_wrap();
        match group {
            luts::GROUP if !some => {
                empty(ui, area, icons::FOLDER_OPEN, "No LUTs yet", "Drop .cube files on the window, or click here to choose some");
                if ui.interact(area, id.with("choose"), Sense::click()).clicked() {
                    luts::choose(ed, luts::on(ids));
                }
            }
            YOURS => empty(ui, area, "", "No looks of your own yet", "Save the effects of a clip with the bookmark in its Effects tab"),
            _ => empty(ui, area, "", "No look with that name", "Try another word, or choose All"),
        }
        return;
    }

    film(ed);
    let on = worn(ed, &ids);
    let (mut put, mut over) = (None, None);
    let lay = Cell::new(None);
    // a few each time, so opening the tab does not stop the window
    let mut left = 3;
    grid(ui, all.len(), 104.0, |w| (w * 9.0 / 16.0).round() + CARD_NAME, &mut |ui, i, rect| {
        let look = &mut all[i];
        let table = look.file.as_ref().and_then(|f| luts::table(ed, f));
        look.effects.extend(table.map(|t| luts::effect(&look.name, t)));
        let look = &all[i];
        // the three dots of a saved one stand at the right of its name
        let dots = Rect::from_min_max(pos2(rect.right() - 22.0, rect.bottom() - CARD_NAME), rect.max);
        let id = ("look", &look.key);
        let card = ui.push_id(id, |ui| Card::new(ui, rect, &look.name)).inner;
        let name = format!("look {}", look.key);
        // not read yet
        let blank = look.file.is_some() && look.effects.is_empty();
        let mut tex = if blank { None } else { still(ed, ui, &name, &look.effects, &mut left) };
        if card.over && tex.is_some() {
            over = Some(i);
            tex = moving(ed, ui, &name, &look.effects);
        }
        let draw = |paint: &Painter, r: Rect| {
            if let Some(t) = &tex {
                paint.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        };
        draw(ui.painter(), card.pic);
        if card.plus(ui, ed.settings.one_click, "Put it on the clip that is selected or at the playhead") && !blank {
            put = Some(i);
        }
        if on.as_ref() == Some(&look.key) {
            ring(ui.painter(), card.pic, true);
        }
        let layer = |ui: &mut Ui| {
            if !look.effects.is_empty() && offer(ui) {
                lay.set(Some(i));
            }
        };
        if let Some(item) = look.saved.map(|i| &mine[i]) {
            saved::menu(ui, dots, &card.r, item, layer);
        } else if let Some(path) = &look.file {
            luts::menu(ed, ui, dots, &card.r, (&look.name, path), layer);
        } else if !look.effects.is_empty() {
            card.r.context_menu(layer);
        }
        if !look.effects.is_empty() {
            card.drag(ui, look.effects.clone(), &look.name, draw);
        }
    });
    if over.is_none() {
        ed.reel.moving = None;
    }
    if let Some(i) = lay.get() {
        alone(ed, &all[i].effects);
    } else if let Some(i) = put {
        wear(ed, ids, &all[i].effects);
    } else if let Some(i) = over.filter(|_| !ui.input(|i| i.pointer.any_down()) && !ids.is_empty()) {
        // the player shows it on the clip itself
        ed.try_on(&ids, |c| change(c, &all[i].effects));
    }
}

/// what was saved under this name, as a look
pub fn mine(item: &saved::Item<Vec<VisualEffect>>) -> (String, Vec<VisualEffect>) {
    let key = format!("saved {}", item.name);
    let effects = item.what.iter().map(|e| VisualEffect { look: key.clone(), ..e.clone() }).collect();
    (key, effects)
}

fn change(c: &mut Clip, look: &[VisualEffect]) {
    if look.is_empty() {
        c.take_look_off();
    } else {
        c.put_effects(look);
    }
}

pub fn wear(ed: &mut Editor, ids: BTreeSet<Id>, look: &[VisualEffect]) {
    if ids.is_empty() {
        return if look.is_empty() { ed.say("Select a clip to take its look off") } else { alone(ed, look) };
    }
    for id in &ids {
        if let Some(c) = ed.edit().clip_mut(*id) {
            change(c, look);
        }
    }
    ed.go_see(&ids);
    ed.sel = ids;
}

fn has_words(name: &str, group: &str, words: &str) -> bool {
    let all = lang::low(name) + " " + &lang::both(group);
    lang::low(words).split_whitespace().all(|w| all.contains(w))
}

/// How much of the look is seen, on all these clips. Always in its place, or the cards would jump.
fn strength(ed: &mut Editor, ui: &mut Ui, ids: &BTreeSet<Id>) {
    let head = ed.head();
    let mut all = ids.iter().filter_map(|id| ed.p.clip(*id)).filter_map(|c| c.look_strength(row::inside(c, head)));
    let first = all.next();
    let mixed = all.any(|v| Some(v) != first);
    let n = Num { min: 0.0, max: 100.0, slide: (0.0, 100.0), log: false, step: 0.5, decimals: 0, unit: "%" };
    ui.add_enabled_ui(first.is_some(), |ui| {
        let now = ((first.unwrap_or(1.0) * 100.0) as f64, mixed);
        if let Some(v) = row::plain(ui, "Strength", now, &n, 100.0) {
            for id in ids {
                if let Some(c) = ed.edit().clip_mut(*id) {
                    c.set_look_strength(row::inside(c, head), v as f32 / 100.0);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Gpu, Renderer};

    #[test]
    fn one_click_is_one_undo_and_goes_to_all_selected() {
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        let mut p = Project { magnetic: false, ..Default::default() };
        p.media.push(Media { id: 9, dur: 10.0, w: 64, h: 36, fps: 30.0, video: true, ..Default::default() });
        for id in [1, 2] {
            let mut c = Clip::new(id, Kind::Media(9), (id as i64 - 1) * 50, 50);
            c.add_effect(EffectKind::find("blur").unwrap());
            p.tracks[0].clips.push(c);
        }
        let title = p.add_track(TrackKind::Video);
        p.tracks[title].clips.push(Clip::new(3, Kind::Text(TextStyle::default()), 0, 50));
        p.next_id = 10;
        ed.replace_project(p, None);

        // nothing selected: the footage and not the title over it
        assert_eq!(clips(&ed), [1].into());
        ed.sel = [3].into();
        assert_eq!(clips(&ed), [3].into());

        ed.sel = [1, 2, 3].into();
        let on = |ed: &Editor| [1, 2, 3].map(|id| ed.p.clip(id).unwrap().look().unwrap_or("").to_string());
        let look = |key: &str| Look::ALL.iter().find(|l| l.key == key).unwrap().effects();
        for key in ["noir", "bw"] {
            let ids = clips(&ed);
            wear(&mut ed, ids, &look(key));
            ed.settle();
            assert_eq!(on(&ed), [key; 3]);
        }
        assert_eq!(ed.p.clip(1).unwrap().effects.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(), ["blur", "colour"]);
        assert_eq!(worn(&ed, &ed.sel), Some("bw".into()));
        ed.undo();
        assert_eq!(on(&ed), ["noir"; 3]);
        ed.undo();
        assert_eq!(on(&ed), [""; 3]);
        assert!(!ed.can_undo() && ed.p.clip(2).unwrap().effects.len() == 1);
    }
}
