use super::{Sel, param_row, section};
use crate::ui::Editor;
use crate::ui::media_bin::clock;
use eframe::egui::Ui;
use param_row::{Num, Row};

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    // grouped clips go along, or a detached sound would run away from its picture
    let ids = sel.p.with_groups(&sel.ids);
    let Some(sel) = sel.only(|_, _, m| m.is_some_and(|m| !m.still)).map(|_| Sel::new(&sel.p, &ids, |_, _, m| m.is_some_and(|m| !m.still)))
    else {
        return;
    };
    section(ui, "Speed", |ui| {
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
        if let Some(v) = new {
            // from the start of the drag, or lengths rounded on the way would add up
            ed.redo_drag(|p| sel.ids.iter().for_each(|id| p.set_speed(*id, v)));
        }
        if let Some(on) = Row::new(ui, "Reverse").switch(sel.same(|c| c.reverse)) {
            sel.change(ed, |c| c.reverse = on);
        }
        let (len, mixed) = sel.same(|c| c.len);
        let mut row = Row::new(ui, "Length");
        row.text(row.all(), &if mixed { "mixed".into() } else { clock(sel.p.fps.secs(len)) });
    });
}
