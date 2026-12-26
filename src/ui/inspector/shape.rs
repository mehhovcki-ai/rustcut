use super::row::{self, GAP, group, line, number, take};
use super::{Sel, picture};
use crate::model::*;
use crate::ui::preview::draw::Tool;
use crate::ui::widgets::{elide, fold, icons, toggle, toggle_room};
use crate::ui::{Editor, theme};
use eframe::egui::{Button, Ui};

pub fn fits(_: &Track, c: &Clip, _: Option<&Media>) -> bool {
    c.shape().is_some()
}

/// how a shape or a drawing looks
pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(fits) else { return };
    let Some(first) = sel.clips().next().cloned() else { return };
    let Some(shape) = first.shape() else { return };
    let Some(kind) = shape.look.kind() else {
        ui.add_space(8.0);
        ui.weak(t!("This version does not know this shape. It stays in the project for one that does."));
        return;
    };
    if shape.is_drawing() {
        drawing(ed, ui, &sel, &first, shape);
        return appear(ed, ui, &sel, &first);
    }
    let Some(outline) = shape.outline() else { return };
    if outline.open {
        ui.add_space(8.0);
        ui.weak(t!("Draw it in the player. Click for corners, press and pull for curves."));
        return;
    }
    let value = |key: &str| shape.look.slot(key, 0).filter(|_| kind.values.iter().any(|v| v.key == key));
    let now = |ed: &Editor, key: &str| value(key).map_or(0.0, |s| row::now(ed, &sel, s).0);
    let rows = |ed: &mut Editor, ui: &mut Ui, keys: &[&str]| {
        for (key, s) in keys.iter().filter_map(|k| Some((k, value(k)?))) {
            // under its heading the short name is enough
            let name = match s.info().name {
                "Line colour" | "Fill colour" => t!("Colour"),
                "Second colour" => t!("Second"),
                "Line width" => t!("Width"),
                name => name,
            };
            // two of them are called the same
            ui.push_id(key, |ui| row::show(ed, ui, &sel, name, s));
        }
    };

    group(ui, "Line", false);
    rows(ed, ui, &["ink", "thick"]);
    if now(ed, "thick") > 0.0 {
        if outline.line {
            rows(ed, ui, &["head"]);
            if now(ed, "head") > 0.0 {
                rows(ed, ui, &["tip", "size"]);
            }
        }
        rows(ed, ui, &["dash"]);
        if now(ed, "dash") > 0.0 {
            rows(ed, ui, &["gap"]);
        }
        rows(ed, ui, &["ends"]);
    }

    let fill = now(ed, "fill");
    // nothing is inside of a straight line
    if outline.curves() != 1 || fill > 0.0 {
        group(ui, "Fill", false);
        rows(ed, ui, &["fill"]);
    }
    if fill >= 1.0 {
        rows(ed, ui, &["colour"]);
    }
    if fill >= 2.0 {
        rows(ed, ui, &["second"]);
    }
    if fill == 2.0 {
        rows(ed, ui, &["angle"]);
    }

    group(ui, "Form", false);
    if outline.shape == Form::Path {
        path(ed, ui, &sel, &first, outline);
    }
    let own = |key: &str, part: u8| outline.slot(SHAPE, key, part);
    if let (Some(w), Some(h)) = (own("width", 0), own("height", 0))
        && !outline.line
    {
        picture::pair(ed, ui, &sel, "Size", [("W ", w), ("H ", h)], true);
    }
    for (key, name) in [("round", t!("Corners")), ("points", t!("Points")), ("depth", t!("Inner size"))] {
        if let Some(s) = own(key, 0) {
            row::show(ed, ui, &sel, name, s);
        }
    }
    if let (Some(x), Some(y)) = (own("tail", 0), own("tail", 1)) {
        picture::pair(ed, ui, &sel, "Points at", [("X ", x), ("Y ", y)], true);
    }

    appear(ed, ui, &sel, &first);
}

/// a drawing: go on with it, or take the last line back
fn drawing(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, shape: &Figure) {
    group(ui, "Drawing", false);
    let mut rest = line(ui, theme::BAR);
    let on = ed.draw.brushing();
    if toggle(ui, take(&mut rest, toggle_room(ui, "Draw on it", 110.0)), icons::PENCIL_SIMPLE, "Draw on it", on).clicked() {
        ed.draw.tool = (!on).then_some(Tool::Brush);
        if !(first.start..first.end()).contains(&ed.head()) {
            ed.seek(first.start);
        }
    }
    let n = shape.strokes.len();
    if ui.put(take(&mut rest, toggle_room(ui, "Remove last line", 120.0)), Button::new(t!("Remove last line"))).clicked() && n > 0 {
        let wide = sel.p.w as f32 / sel.p.h as f32;
        let t = row::inside(first, ed.head()) as f64;
        ed.edit().clip_mut(first.id).into_iter().for_each(|c| c.undraw(t, n - 1, wide));
    }
    if ed.draw.brushing() {
        ui.add_space(4.0);
        crate::ui::library::shapes::brushes(ed, ui);
    }
}

/// its points can be moved in the player
fn path(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, m: &Mask) {
    let all = line(ui, theme::ROW);
    let mut rest = all;
    let label = take(&mut rest, row::label(all.width()));
    elide(ui.painter(), label.left_center(), label.width(), t!("Outline"), theme::BODY, theme::DIM);
    let on = ed.masking.pen;
    let r = toggle(ui, take(&mut rest, toggle_room(ui, "Edit points", 104.0)), icons::PEN_NIB, "Edit points", on);
    if r.on_hover_text(t!("Move, bend, add and remove points in the player")).clicked() {
        if ed.masking.on.is_none_or(|o| o.0 != first.id)
            && let Some(at) = first.outline_at()
        {
            ed.masking.open(first.id, at);
        }
        ed.masking.pen = !on;
        if !(first.start..first.end()).contains(&ed.head()) {
            ed.seek(first.start);
        }
    }
    if let Some(s) = m.shape_slot(SHAPE) {
        row::keys(ed, ui, rest.with_min_x(rest.right() - 60.0), all, sel, &[s]);
    }
}

/// how it comes: as if somebody drew it, or by keys of one's own
fn appear(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip) {
    group(ui, "Appears", false);
    let fps = sel.p.fps;
    let (now, mixed) = sel.same(|c| c.drawn_in());
    let mut rest = line(ui, theme::ROW);
    let r = toggle(ui, take(&mut rest, toggle_room(ui, "Draws itself", 118.0)), icons::SCRIBBLE, "Draws itself", now.is_some());
    if r.on_hover_text(t!("It is not there at the start of the clip and gets drawn")).clicked() {
        let half = (fps.f64() / 2.0).round() as i64;
        sel.change(ed, |c| {
            // a drawing takes as long as its clip, a hand is not faster
            let long = if c.shape().is_some_and(|s| s.is_drawing()) { c.len } else { half };
            c.draws_itself(now.is_none().then_some(long));
        });
    }
    if let Some(n) = now {
        take(&mut rest, GAP);
        let num = row::Num { min: fps.secs(1), max: 3600.0, slide: (0.0, 5.0), log: false, step: 0.02, decimals: 2, unit: " s" };
        if let Some(v) = number(ui, take(&mut rest, 64.0), "in ", (fps.secs(n), mixed), &num) {
            sel.change(ed, |c| c.draws_itself(Some((v * fps.f64()).round() as i64)));
        }
    }
    let Some(look) = first.shape().map(|s| &s.look) else { return };
    fold(ui, "More", "shape parts", |ui| {
        for s in ["start", "end", "shift"].iter().filter_map(|k| look.slot(k, 0)) {
            row::show(ed, ui, sel, s.info().name, s);
        }
    });
}
