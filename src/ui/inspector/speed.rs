use super::{Sel, param_row};
use crate::model::*;
use crate::ui::Editor;
use crate::ui::widgets::clock;
use eframe::egui::Ui;
use param_row::{Num, Row};

pub fn fits(_: &Track, _: &Clip, m: Option<&Media>) -> bool {
    m.is_some_and(|m| !m.still)
}

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(fits) else { return };
    // grouped clips go along, or a detached sound would run away from its picture
    let sel = Sel::new(&sel.p, &sel.p.with_groups(&sel.ids), fits);
    let Some(sel) = sel.only(|_, c, _| !c.freeze) else {
        let mut row = Row::new(ui, "Freeze");
        return row.text(row.all(), "One frame, held");
    };
    let (speed, mixed) = sel.same(|c| c.speed);
    let n = Num { min: 0.1, max: 100.0, slide: (0.1, 100.0), log: true, step: 0.01, decimals: 2, unit: "x" };
    let mut new = param_row::plain(ui, "Speed", (speed, mixed), &n, 1.0);
    const QUICK: [(&str, f64); 6] = [("0.25", 0.25), ("0.5", 0.5), ("1", 1.0), ("2", 2.0), ("4", 4.0), ("10", 10.0)];
    let mut row = Row::new(ui, "");
    if let Some(i) = row.choice(row.all(), &QUICK.map(|(name, v)| (name, v == speed && !mixed))) {
        new = Some(QUICK[i].1);
    }
    // what these edits are called, both let the pitch go along
    const STYLES: [(&str, f64); 2] = [("Slowed", 0.8), ("Nightcore", 1.2)];
    let (tape, unclear) = sel.same(|c| c.tape);
    let mut row = Row::new(ui, "Style");
    if let Some(i) = row.choice(row.all(), &STYLES.map(|(name, v)| (name, tape && v == speed && !mixed && !unclear))) {
        ed.redo_drag(|p| {
            for id in &sel.ids {
                p.set_speed(*id, STYLES[i].1);
                p.clip_mut(*id).into_iter().for_each(|c| c.tape = true);
            }
        });
    }
    if let Some(v) = new {
        // from the start of the drag, or lengths rounded on the way would add up
        ed.redo_drag(|p| sel.ids.iter().for_each(|id| p.set_speed(*id, v)));
    }
    if speed != 1.0 || mixed {
        let mut row = Row::new(ui, "Pitch");
        if let Some(i) = row.choice(row.all(), &[("Stays", !tape && !unclear), ("Follows the speed", tape && !unclear)]) {
            sel.change(ed, |c| c.tape = i == 1);
        }
    }
    if let Some(on) = Row::new(ui, "Reverse").switch(sel.same(|c| c.reverse)) {
        sel.change(ed, |c| c.reverse = on);
    }
    let (len, mixed) = sel.same(|c| c.len);
    let mut row = Row::new(ui, "Length");
    row.text(row.all(), &if mixed { "mixed".into() } else { clock(sel.p.fps.secs(len)) });
}
