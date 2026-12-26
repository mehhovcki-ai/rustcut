//! Which clip this one goes along with.
use super::Sel;
use super::row::{Row, group, line};
use crate::model::*;
use crate::ui::widgets::{choice, dropdown};
use crate::ui::{Editor, theme};
use eframe::egui::{Ui, UiBuilder};

enum Pick {
    Nobody,
    New,
    Clip(Id),
}

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let p = ed.p.clone();
    let (now, mixed) = sel.same(|c| c.follow.map(|f| f.to));
    if group(ui, "Follow", now.is_some() || mixed) {
        set(ed, sel, Pick::Nobody);
        return;
    }
    let head = ed.head();
    let name = |of: Id| p.lead(of, head as f64).map_or("?".into(), |c| p.shown(c).to_string());
    let shown = if mixed { "mixed".into() } else { now.map_or(t!("Nothing").into(), name) };
    let mut pick = None;
    let mut row = Row::new(ui, "Goes with");
    let area = row.wide();
    let mut list = row.ui.new_child(UiBuilder::new().max_rect(area).id_salt("follow"));
    dropdown("clips", area.width() - 8.0, shown).height(360.0).show_ui(&mut list, |ui| {
        if ui.selectable_label(now.is_none() && !mixed, t!("Nothing")).clicked() {
            pick = Some(Pick::Nobody);
        }
        let hint = t!("An invisible point on a track of its own. Move, turn or scale it, and everything that follows goes along");
        if ui.selectable_label(false, t!("New controller")).on_hover_text(hint).clicked() {
            pick = Some(Pick::New);
        }
        ui.separator();
        // those that are there at the same time first
        let mine: Vec<(i64, i64)> = sel.clips().map(|c| (c.start, c.end())).collect();
        let mut all: Vec<(bool, i64, Id)> = vec![];
        for c in p.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.clips) {
            let of = c.family();
            if sel.ids.iter().all(|id| p.can_follow(*id, of)) && !all.iter().any(|a| a.2 == of) {
                all.push((!p.family(of).any(|c| mine.iter().any(|m| m.0 < c.end() && c.start < m.1)), c.start, of));
            }
        }
        all.sort();
        for (_, _, of) in all {
            if ui.selectable_label(now == Some(of), name(of)).clicked() {
                pick = Some(Pick::Clip(of));
            }
        }
    });
    if let Some(pick) = pick {
        set(ed, sel, pick);
    } else if now.is_some() && !mixed {
        let f = sel.clips().next().and_then(|c| c.follow).unwrap();
        let rect = line(ui, theme::ROW);
        let parts = [
            (t!("Position"), t!("Goes where it goes"), f.place),
            (t!("Size"), t!("Grows and shrinks with it"), f.size),
            (t!("Turn"), t!("Turns with it"), f.turn),
        ];
        if let Some(i) = choice(ui, rect, &parts) {
            sel.change(ed, |c| {
                if let Some(f) = &mut c.follow {
                    let part = [&mut f.place, &mut f.size, &mut f.turn].into_iter().nth(i).unwrap();
                    *part = !*part;
                }
            });
        }
    }
}

fn set(ed: &mut Editor, sel: &Sel, pick: Pick) {
    let head = ed.head();
    let mut p = (*ed.p).clone();
    let to = match &pick {
        Pick::Nobody => None,
        Pick::Clip(of) => Some(*of),
        Pick::New => {
            let (from, end) = sel.clips().fold((i64::MAX, 0), |a, c| (a.0.min(c.start), a.1.max(c.end())));
            let id = p.id();
            let mut c = Clip::new(id, Kind::Controller, from, end - from);
            // it begins on the clip itself, where one would look for it
            if let [one] = sel.clips().collect::<Vec<_>>()[..] {
                let t = (head - one.start).clamp(0, one.len - 1) as f64;
                [Param::X, Param::Y].iter().for_each(|v| c.anim(*v).v = one.get(*v, t));
            }
            p.place_above(c);
            Some(id)
        }
    };
    for id in &sel.ids {
        ed.renderer.follow(&mut p, *id, to, head);
    }
    *ed.edit() = p;
    if let (Pick::New, Some(id)) = (pick, to) {
        // the next thing one does is to move it
        ed.sel = [id].into();
    }
}
