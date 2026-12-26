//! What the details show of colour effects besides sliders.
use super::effects::each;
use super::row::{self, GAP, NARROW, Row, line, take};
use super::{Sel, drive};
use crate::model::*;
use crate::render::grade_to_lut;
use crate::ui::editor::Msg;
use crate::ui::library::luts;
use crate::ui::preview::pipette::{before, spread};
use crate::ui::widgets::{choice, elide, readout, seen};
use crate::ui::{Editor, theme};
use eframe::egui::{
    Button, CursorIcon, Mesh, Popup, PopupCloseBehavior, Pos2, Rect, Role, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2, WidgetInfo, pos2, vec2,
};
use std::f32::consts::TAU;

/// Which LUT it is. The player shows the one under the mouse.
pub fn lut(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, e: &VisualEffect) {
    let table = e.lut.as_ref().and_then(|l| l.table.as_ref());
    let mut row = Row::new(ui, "File");
    let area = row.wide();
    let field = area.with_max_x(area.right() - 26.0 - GAP);
    let name = match (&e.lut, table) {
        (_, Some(t)) if !t.name.is_empty() => t.name.as_str(),
        (_, Some(_)) => t!("Without a name"),
        (Some(_), None) => t!("Missing"),
        (None, _) => t!("Choose"),
    };
    let open = row.opener(field, name);
    let inside = field.shrink2(vec2(8.0, 0.0)).with_max_x(field.right() - 22.0);
    elide(row.ui.painter(), inside.left_center(), inside.width(), name, theme::BODY, theme::TEXT);
    // a table put into this very effect, the clip can have a look besides
    let put = |c: &mut Clip, i: usize, t: &std::sync::Arc<Cube>| c.effects[i].lut = Some(t.clone().into());
    Popup::menu(&open).close_behavior(PopupCloseBehavior::CloseOnClick).show(|ui| {
        ui.set_width(220.0);
        let all = luts::all(ed);
        if all.is_empty() {
            ui.weak(t!("No LUTs yet. Add some with the folder."));
        }
        ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for (name, path) in all {
                let on = table.is_some_and(|t| t.name == name);
                let r = ui.add(Button::selectable(on, seen(&name)).truncate().min_size(vec2(ui.available_width(), theme::ROW)));
                if !r.hovered() && !r.clicked() {
                    continue;
                }
                let Some(t) = luts::table(ed, &path) else { continue };
                if r.clicked() {
                    each(ed, sel, first, e.id, |c, i| put(c, i, &t));
                } else {
                    let id = e.id;
                    ed.try_on(&sel.ids, |c| {
                        let twin = c.twin(first, id);
                        if let Some(i) = c.effects.iter().position(|e| Some(e.id) == twin) {
                            put(c, i, &t);
                        }
                    });
                }
            }
        });
    });
    let folder = area.with_min_x(area.right() - 26.0);
    // a file that is chosen here goes right into this effect
    let (sel, first, id) = (Sel { p: sel.p.clone(), ids: sel.ids.clone() }, first.clone(), e.id);
    luts::button(ed, &row.ui, folder, Some(Box::new(move |ed, _, t| each(ed, &sel, &first, id, |c, i| put(c, i, &t)))));
    if e.lut.is_some() && table.is_none() {
        ui.weak(t!("The project file does not have the table of this LUT any more. Choose it again."));
    }
}

/// Everything that only changes colours becomes a table that other programs can read too.
pub fn export(ed: &mut Editor, ui: &mut Ui, first: &Clip) {
    let hint = t!("The colour effects of this clip at the playhead as a .cube file, for other clips and other programs");
    if !ui.button(t!("Save the colours as a LUT")).on_hover_text(hint).clicked() {
        return;
    }
    let t = row::inside(first, ed.head()) as f64;
    let now = ed.renderer.leads(&ed.p, first).live(&ed.p, first, t).effects_at(t);
    let (steps, rest): (Vec<_>, Vec<_>) = now.into_iter().partition(|e| e.kind.group == COLOUR);
    if steps.is_empty() {
        return ed.say("Nothing changes the colours of this clip yet, so there is nothing to save");
    }
    if steps.iter().any(|e| !e.masks.is_empty()) {
        return ed.complain("A LUT is the same everywhere in the picture. Take the masks off the colour effects first");
    }
    let left: Vec<&str> = rest.iter().map(|e| t!(e.kind.name)).collect();
    let left = left.join(", ");
    let name: String = ed.p.called(first).chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { ' ' }).collect();
    let gpu = ed.renderer.gpu.clone();
    ed.spawn(move || {
        let file = format!("{}.cube", name.trim());
        let Some(mut to) = rfd::FileDialog::new().add_filter("LUT", &["cube"]).set_file_name(file).save_file() else {
            return Msg::Do(Box::new(|_| {}));
        };
        if !luts::is_lut(&to) {
            // nobody was asked about the file with this name
            to.as_mut_os_string().push(".cube");
            if to.exists() {
                return Msg::Said(Err(tf!("not saved: there already is a file {}", to.display())));
            }
        }
        let name = to.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let made = grade_to_lut(&gpu, &steps, &name, 33);
        let made = made.and_then(|c| replace_file(&to, c.text().as_bytes()).map_err(|e| plain(&e)));
        Msg::Said(
            made.map(
                |()| if left.is_empty() { tf!("Saved {name}") } else { tf!("Saved {name}, without {left}, a LUT only knows colours") },
            )
            .map_err(|e| tf!("not saved: {e}")),
        )
    });
}

/// and what they are for
const WHEELS: [(&str, &str); 4] =
    [("lift", "The dark tones"), ("gamma", "The tones in the middle"), ("gain", "The bright tones"), ("offset", "All tones alike")];

/// Four wheels, each with the brightness of the same tones below it.
pub fn wheels(ed: &mut Editor, ui: &mut Ui, sel: &Sel, e: &VisualEffect) {
    let gap = 16.0;
    let width = ui.available_width().max(NARROW);
    let columns = if width >= 560.0 { 4 } else { 2 };
    let cell = (width - gap * (columns as f32 - 1.0)) / columns as f32;
    let radius = (cell / 2.0 - 4.0).min(49.0);
    for names in WHEELS.chunks(columns) {
        let all = line(ui, theme::ROW + 2.0 * radius + 12.0 + theme::ROW);
        ui.add_space(6.0);
        let places = |i: usize| Rect::from_min_size(all.min + vec2(i as f32 * (cell + gap), 0.0), vec2(cell, all.height()));
        for (i, name) in names.iter().enumerate() {
            wheel(ed, ui, sel, e, *name, places(i), radius);
        }
    }
}

fn wheel(ed: &mut Editor, ui: &mut Ui, sel: &Sel, e: &VisualEffect, (name, hint): (&str, &str), all: Rect, radius: f32) {
    let (Some(tint), Some(much)) = (e.slot(&format!("{name}_tint"), 0), e.slot(name, 0)) else { return };
    let mut head = all.with_max_y(all.top() + theme::ROW);
    let title = take(&mut head, all.width() - 54.0 - GAP);
    // the corner beside the wheel is free
    let key = Rect::from_min_size(pos2(all.right() - 18.0, head.bottom() + 2.0), Vec2::splat(18.0));
    let id = ui.scope_id().with(name);
    let heading = ui.interact(title, id.with("name"), Sense::CLICK).on_hover_text(tf!("{hint}. Double click to reset"));
    elide(ui.painter(), title.left_center(), title.width(), &much.name(), theme::BODY, theme::DIM);
    if heading.double_clicked() {
        row::reset(ed, sel, &[tint, much]);
    }

    let slider = all.with_min_y(all.bottom() - theme::ROW).shrink2(vec2(2.0, 0.0));
    let n = row::num(much);
    let now = row::now(ed, sel, much);
    let mut area = ui.new_child(UiBuilder::new().max_rect(all).id_salt(id));
    let typed = row::number(&mut area, head.with_max_x(all.right()), "", now, &n);
    if let Some(v) = typed.or(row::slider(&mut area, slider, now.0, &n)) {
        row::set(ed, sel, much, v as f32 / 100.0);
    }
    drive::right_click(ed, ui, sel, slider, much);

    let centre = pos2(all.center().x, all.top() + theme::ROW + 4.0 + radius);
    let disc = Rect::from_center_size(centre, Vec2::splat(2.0 * radius));
    let r = ui.interact(disc, id, Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::labeled(Role::Slider, true, tf!("{} colour", much.name())));
    let parts = tint.parts();
    let at = |ed: &Editor, sel: &Sel| {
        let [x, y] = [0, 1].map(|i| row::now(ed, sel, parts[i]).0 as f32 / 100.0);
        // red is up, and on a screen up is less
        vec2(x, -y)
    };
    if r.double_clicked() {
        row::reset(ed, sel, &[tint]);
    } else if let Some((from, to)) = ui.input(|i| i.pointer.press_origin()).zip(r.interact_pointer_pos()).filter(|_| r.dragged()) {
        // from where it was before the drag, so nothing jumps under the mouse
        let before = at(ed, &Sel { p: ed.base.clone(), ids: sel.ids.clone() });
        let fine = ui.input(|i| i.modifiers.shift);
        let mut p = before + (to - from) / radius * if fine { 0.2 } else { 1.0 };
        p /= p.length().max(1.0);
        // the middle holds on a little
        if p.length() < 0.04 && !fine {
            p = Vec2::ZERO;
        }
        row::set(ed, sel, parts[0], p.x);
        row::set(ed, sel, parts[1], -p.y);
    }
    if r.hovered() || r.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    let p = at(ed, &Sel { p: ed.p.clone(), ids: sel.ids.clone() });
    let r = if r.dragged() { r } else { r.on_hover_text(t!("Drag towards a colour, Shift is finer. Double click to reset")) };

    // red, green and blue of a push, brighter than the shader has them
    let colour = |p: Vec2, grey: f32| {
        let (x, y) = (p.x, -p.y);
        let push = [0.8487 * y, -0.1009 * x - 0.2523 * y, x];
        theme::rgb(push.map(|v| ((grey + 0.6 * v) * 255.0).clamp(0.0, 255.0) as u8))
    };
    let paint = ui.painter();
    let mut ring = Mesh::default();
    for i in 0..=72u32 {
        let way = Vec2::angled(i as f32 / 72.0 * TAU);
        ring.colored_vertex(centre + way * (radius - 5.0), colour(way, 0.5));
        ring.colored_vertex(centre + way * radius, colour(way, 0.5));
        if i > 0 {
            ring.add_triangle(2 * i - 2, 2 * i - 1, 2 * i);
            ring.add_triangle(2 * i - 1, 2 * i, 2 * i + 1);
        }
    }
    let line = Stroke::new(1.0, theme::LINE);
    paint.circle_filled(centre, radius - 5.0, theme::BACK);
    paint.hline(disc.x_range().shrink(9.0), centre.y, line);
    paint.vline(centre.x, disc.y_range().shrink(9.0), line);
    paint.add(Shape::mesh(ring));
    let puck = centre + p * (radius - 11.0);
    paint.line_segment([centre, puck], Stroke::new(1.0, theme::DIM));
    paint.circle(puck, 5.5, colour(p, 0.55), Stroke::new(1.5, if r.hovered() || r.dragged() { theme::TEXT } else { theme::DIM }));
    row::keys(ed, ui, key, all, sel, &[tint, much]);
}

/// A point of a curve while the mouse has it.
#[derive(Clone, Copy)]
struct Held {
    slot: Slot,
    i: usize,
    from: Pos2,
    /// it was made with this press, at this place
    new: Option<f32>,
}

/// One graph for all curves of the effect. A click on the line makes a point.
pub fn curves(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, e: &VisualEffect) {
    let Some(kind) = e.kind() else { return };
    let shown: Vec<&'static Value> = kind.values.iter().filter(|v| v.kind == ValueKind::Curve).collect();
    let id = ui.scope_id().with("curve");
    let mut open: usize = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    let mut bar = line(ui, theme::ROW);
    let key = bar.with_min_x(bar.right() - 18.0);
    bar.max.x = key.left() - GAP;
    if let Some(i) =
        choice(ui, bar, &shown.iter().enumerate().map(|(i, v)| (crate::lang::text_in("Curves", v.name), "", i == open)).collect::<Vec<_>>())
    {
        open = i;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    let ink = |i: usize| if (1..=3).contains(&i) { theme::AXES[i - 1] } else { theme::TEXT };
    let slot = Slot::Effect(e.id, shown[open], 0);
    let t = row::inside(first, ed.head());

    let width = ui.available_width().max(NARROW);
    let all = line(ui, (width * 0.7).clamp(130.0, 260.0));
    let graph = all.shrink(8.0);
    let to = |p: [f32; 2]| pos2(graph.left() + p[0] * graph.width(), graph.bottom() - p[1] * graph.height());
    let r = ui.interact(all, id.with("graph"), Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::labeled(Role::Slider, true, tf!("Curve, {}", shown[open].name)));
    let points = bends(&first.bends(slot, t as f64));
    let near = |at: Pos2| {
        let far = |i: &usize| to(points[*i]).distance(at);
        (0..points.len()).min_by(|a, b| far(a).total_cmp(&far(b))).filter(|i| far(i) < 12.0)
    };
    let press = ui.input(|i| i.pointer.press_origin());
    let place = |at: Pos2| ((at.x - graph.left()) / graph.width()).clamp(0.0, 1.0);

    // which point the mouse took, or makes
    let mut held: Option<Held> = ui.data(|d| d.get_temp(id.with("held")));
    if r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
        held = press.and_then(|at| match near(at) {
            Some(i) => Some(Held { slot, i, from: at, new: None }),
            None => {
                let x = place(at);
                let i = first.clone().add_bend(slot, t as f64, x);
                if i.is_none() && points.len() >= BENDS {
                    ed.say(tf!("A curve has at most {BENDS} points. A double click on one takes it away"));
                }
                i.map(|i| Held { slot, i, from: at, new: Some(x) })
            }
        });
    }
    let down = ui.input(|i| i.pointer.primary_down());
    if let Some(h) = held.filter(|h| down && h.slot == slot)
        && let Some(at) = ui.input(|i| i.pointer.latest_pos())
    {
        let fine = if ui.input(|i| i.modifiers.shift) { 0.2 } else { 1.0 };
        let by = (at - h.from) / graph.size() * fine;
        // a click that shook a little does not move anything
        let still = (at - h.from).length() < 3.0;
        let (head, ids) = (ed.head(), sel.ids.clone());
        ed.redo_drag(|p| {
            let line = p.clip(first.id).map(|c| bends(&c.bends(slot, t as f64)));
            for c in p.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| ids.contains(&c.id)) {
                let Some(s) = c.like(first, slot) else { continue };
                let t = row::inside(c, head);
                let i = match h.new {
                    Some(x) => c.add_bend(s, t as f64, x),
                    None => Some(h.i),
                };
                let (Some(i), Some(line), false) = (i, &line, still) else { continue };
                let from = match h.new {
                    Some(x) => [x, heights(line, [x].into_iter())[0]],
                    None => line.get(h.i).copied().unwrap_or_default(),
                };
                c.move_bend(s, i, t, [from[0] + by.x, from[1] - by.y]);
            }
        });
    }
    if !down {
        held = None;
    }
    ui.data_mut(|d| match held {
        Some(h) => _ = d.insert_temp(id.with("held"), h),
        None => d.remove::<Held>(id.with("held")),
    });
    // an end goes back to its corner, any other point goes
    let drop = |ed: &mut Editor, i: usize| {
        let last = points.len() - 1;
        row::each(ed, sel, slot, |c, s, t| match i {
            0 => c.move_bend(s, 0, t, [0.0; 2]),
            _ if i == last => c.move_bend(s, last, t, [1.0; 2]),
            _ => c.drop_bend(s, i),
        });
    };
    if r.double_clicked()
        && let Some(i) = r.interact_pointer_pos().and_then(near)
    {
        drop(ed, i);
    }
    let menu = id.with("menu");
    if r.secondary_clicked() {
        ui.data_mut(|d| d.insert_temp(menu, r.interact_pointer_pos().and_then(near)));
    }
    r.context_menu(|ui| {
        let i: Option<usize> = ui.data(|d| d.get_temp(menu)).unwrap_or(None);
        if ui.add_enabled(i.is_some(), Button::new(t!("Remove this point"))).clicked() {
            i.into_iter().for_each(|i| drop(ed, i));
        }
        if ui.button(t!("Reset this curve")).clicked() {
            row::reset(ed, sel, &[slot]);
        }
    });

    // as it is now, the drag above may have changed it
    let now = ed.p.clip(first.id).cloned().unwrap_or(first.clone());
    let paint = ui.painter().with_clip_rect(all.intersect(ui.clip_rect()));
    paint.rect_filled(all, theme::ROUND, theme::BACK);
    for i in 0..=4 {
        let x = i as f32 / 4.0;
        paint.line_segment([to([x, 0.0]), to([x, 1.0])], Stroke::new(1.0, theme::RAISED));
        paint.line_segment([to([0.0, x]), to([1.0, x])], Stroke::new(1.0, theme::RAISED));
    }
    paint.line_segment([to([0.0; 2]), to([1.0; 2])], Stroke::new(1.0, theme::LINE));
    let others = (0..shown.len()).filter(|i| *i != open);
    for i in others.chain([open]) {
        let all = now.bends(Slot::Effect(e.id, shown[i], 0), t as f64);
        if i != open && straight(&all) {
            continue;
        }
        let steps = graph.width() as usize;
        let xs = (0..=steps).map(|i| i as f32 / steps as f32);
        let dots = xs.clone().zip(heights(&bends(&all), xs)).map(|(x, y)| to([x, y])).collect();
        let (wide, color) = if i == open { (2.0, ink(i)) } else { (1.0, ink(i).gamma_multiply(0.5)) };
        paint.line(dots, Stroke::new(wide, color));
    }
    let hot = r.hover_pos().and_then(near);
    let points = bends(&now.bends(slot, t as f64));
    for (i, p) in points.iter().enumerate() {
        let on = held.is_some_and(|h| h.i == i) || held.is_none() && hot == Some(i);
        paint.circle(to(*p), if on { 5.5 } else { 4.0 }, if on { theme::TEXT } else { theme::BACK }, Stroke::new(1.5, ink(open)));
    }
    if let Some((h, at)) = held.zip(r.interact_pointer_pos()) {
        if let Some([x, y]) = points.get(h.i) {
            let text = tf!("{:.0} % becomes {:.0} %", x * 100.0, y * 100.0);
            readout(ui.painter(), at, all.intersect(ui.clip_rect()), text);
        }
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if hot.is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    } else if r.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    if held.is_none() {
        r.on_hover_text(t!(
            "Click for a new point and drag it, Shift is finer. Double click takes a point away. Dark is left, bright is right"
        ));
    }
    row::keys(ed, ui, key, bar.union(all), sel, &[slot]);
}

/// What makes the picture neutral on average. Bright places say more about the light than dark ones, and what is burnt says nothing
/// (Shades of Grey, Finlayson and Trezzi 2004).
fn light_of(all: &[[f32; 3]]) -> Option<[f32; 3]> {
    let good: Vec<_> = all.iter().filter(|c| c.iter().all(|v| (0.02..0.98).contains(v))).collect();
    let mean = |i: usize| (good.iter().map(|c| c[i].powi(6)).sum::<f32>() / good.len() as f32).powf(1.0 / 6.0);
    (good.len() >= 16).then(|| std::array::from_fn(mean))
}

/// The pipette is in the row of the colour, this finds a colour by itself.
pub fn balance(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, e: &VisualEffect) {
    let Some(slot) = e.slot("grey", 0).filter(|_| matches!(first.kind, Kind::Media(_))) else { return };
    ui.weak(t!("Take the pipette and click on something that should be grey or white."));
    let mut row = Row::new(ui, "Automatic");
    let hint = t!("Finds the colour of the light in the picture at the playhead");
    if row.ui.new_child(UiBuilder::new().max_rect(row.wide())).button(t!("Find it")).on_hover_text(hint).clicked() {
        let t = row::inside(first, ed.head());
        let all = ed.renderer.source_picture(first.id).filter(|_| first.start + t == ed.head()).map(|f| spread(&f));
        let Some(all) = all else { return ed.say("Move the playhead onto the clip first") };
        let all = before(ed, first, e.id, t, all);
        let Some(light) = light_of(&all) else { return ed.say("This picture is too dark or too bright to tell, try another moment") };
        slot.parts().into_iter().zip(light).for_each(|(s, v)| row::set(ed, sel, s, v));
    }
}

/// colours in the order people know them, and skin
const PICKS: [(&str, [u8; 3]); 9] = [
    ("Red", [214, 40, 40]),
    ("Orange", [230, 125, 35]),
    ("Yellow", [225, 200, 40]),
    ("Green", [70, 170, 60]),
    ("Cyan", [40, 175, 180]),
    ("Blue", [45, 95, 215]),
    ("Purple", [125, 70, 205]),
    ("Pink", [215, 65, 165]),
    ("Skin", [205, 150, 120]),
];

/// The colours to choose from, and a look at what is chosen.
pub fn selective(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, e: &VisualEffect) {
    let Some(slot) = e.slot("colour", 0) else { return };
    let now = row::colour(ed, sel, slot).0;
    let all = line(ui, theme::ROW);
    let wide = (all.width() / PICKS.len() as f32).min(36.0);
    for (i, (name, [r, g, b])) in PICKS.into_iter().enumerate() {
        let cell = Rect::from_min_size(all.min + vec2(i as f32 * wide, 0.0), vec2(wide - GAP, all.height()));
        let hit = ui.interact(cell, ui.scope_id().with(name), Sense::click());
        let on = now[..3] == [r, g, b];
        hit.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
        ui.painter().rect_filled(cell.shrink(2.0), theme::ROUND, theme::rgb([r, g, b]));
        if on || hit.hovered() || hit.has_focus() {
            ui.painter().rect_stroke(cell, theme::ROUND, Stroke::new(1.5, if on { theme::TEXT } else { theme::DIM }), StrokeKind::Inside);
        }
        if hit.on_hover_text(name).clicked() {
            row::set_colour(ed, sel, slot, [r, g, b, 255]);
        }
    }
    // never part of the project, or somebody would export it
    let id = ui.scope_id().with("show");
    let mut on: bool = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    let row = Row::new(ui, "Show it");
    let field = row.wide().with_max_x(row.control.left() + 72.0);
    if let Some(i) =
        choice(&row.ui, field, &[("Off", "", !on), ("On", "Everything that is not chosen turns grey, only here in the player", on)])
    {
        on = i == 1;
        ui.data_mut(|d| d.insert_temp(id, on));
    }
    if on && !e.off && ed.pipette.is_none() {
        let effect = e.id;
        ed.try_on(&sel.ids, |c| {
            let show = c.twin(first, effect).and_then(|id| c.effect(id)?.slot(SHOW, 0));
            show.and_then(|s| c.anim_mut(s)).into_iter().for_each(|a| a.v = 1.0);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Gpu, Renderer};
    use eframe::egui::{Context, Event, Modifiers, PointerButton, RawInput};

    /// With the mouse, in a narrow panel, on two clips.
    #[test]
    fn a_drag_on_a_wheel_or_curve_is_one_undo_for_all_clips() {
        let ctx = Context::default();
        theme::apply(&ctx);
        let mut ed = Editor::new(ctx.clone(), Renderer::new(Gpu::headless().unwrap()));
        let mut time = 0.0;
        for (kind, key, radius) in [("wheels", "lift_tint", 48.0), ("curves", "all", 4.0)] {
            let mut p = Project { next_id: 3, magnetic: false, ..Default::default() };
            for id in [1, 2] {
                let mut c = Clip::new(id, Kind::Adjust, (id as i64 - 1) * 50, 50);
                c.add_effect(EffectKind::find(kind).unwrap());
                p.tracks[0].clips.push(c);
            }
            ed.replace_project(p, None);
            ed.sel = [1, 2].into();
            let mut frame = |events: Vec<Event>| {
                time += 0.5;
                let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(240.0, 900.0)));
                let mut out = ctx.run_ui(RawInput { events, screen_rect, time: Some(time), ..Default::default() }, |ui| {
                    ed.tick();
                    let sel = Sel::new(&ed.p, &ed.sel, |_, _, _| true);
                    super::super::effects::show(&mut ed, ui, &sel);
                });
                out.textures_delta.clear();
                ed.settle();
                out.shapes
            };
            let circles = |shapes: Vec<eframe::egui::epaint::ClippedShape>| -> Vec<(Pos2, f32)> {
                let circle =
                    |s: eframe::egui::epaint::ClippedShape| if let Shape::Circle(c) = s.shape { Some((c.center, c.radius)) } else { None };
                shapes.into_iter().filter_map(circle).collect()
            };
            let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            let mut drag = |from: Pos2, to: Pos2| {
                frame(vec![Event::PointerMoved(from)]);
                frame(vec![press(from, true)]);
                frame(vec![Event::PointerMoved(from.lerp(to, 0.5))]);
                frame(vec![Event::PointerMoved(to)]);
                circles(frame(vec![press(to, false)]))
            };
            let seen = drag(Pos2::ZERO, Pos2::ZERO);
            if kind == "wheels" {
                let disc = seen.iter().copied().find(|c| c.1 > 20.0 && c.1 < radius).expect("a wheel");
                drag(disc.0, disc.0 + vec2((disc.1 + 5.0) / 2.0, 0.0));
            } else {
                let ends: Vec<Pos2> = seen.iter().filter(|c| c.1 == radius).map(|c| c.0).collect();
                let middle = ends[0].lerp(ends[1], 0.5);
                drag(middle, middle + vec2(0.0, (ends[1].y - ends[0].y) / 4.0));
            }
            let now = |ed: &Editor, id| {
                let c = ed.p.clip(id).unwrap();
                let s = c.effects[0].slot(key, 0).unwrap();
                s.parts().iter().map(|s| c.get(*s, 0.0)).collect::<Vec<_>>()
            };
            for id in [1, 2] {
                let got = now(&ed, id);
                let want = if kind == "wheels" { vec![0.5, 0.0] } else { vec![0.0, 0.0, 0.5, 0.75, 1.0, 1.0, NOWHERE, NOWHERE] };
                assert!(got.iter().zip(&want).all(|(a, b)| (a - b).abs() < 0.02), "{kind} {got:?}");
            }
            assert!(ed.points.is_empty(), "nothing to grab in the player");
            ed.undo();
            assert!(ed.p.clip(1).unwrap().effects[0].values.is_empty() && ed.p.clip(2).unwrap().effects[0].values.is_empty());
            assert!(!ed.can_undo());
        }
    }

    #[test]
    fn the_light_is_found_without_what_is_burnt_or_black() {
        let wall = |v: f32| [0.8 * v, 0.7 * v, 0.5 * v];
        let mut all: Vec<_> = (1..=20).map(|i| wall(i as f32 / 20.0)).collect();
        all.extend([[1.0; 3]; 50]);
        all.extend([[0.0; 3]; 50]);
        let [r, g, b] = light_of(&all).unwrap();
        assert!((r / g - 8.0 / 7.0).abs() < 1e-3 && (b / g - 5.0 / 7.0).abs() < 1e-3);
        assert!(light_of(&[[1.0; 3]; 99]).is_none());
    }
}
