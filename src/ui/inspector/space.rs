//! What stands in space: turning a layer there, the camera that films it and the lights around it.
use super::row::{self, Row, changed, group, keys, line, now, reset, set, take};
use super::{Sel, follow, picture};
use crate::model::*;
use crate::render::{Aff, Eye};
use crate::ui::widgets::{choice, dropdown, fold, icons, toggle, toggle_room};
use crate::ui::{Editor, theme};
use eframe::egui::{self, CursorIcon, Pos2, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, vec2};

const TURNS: [Param; 2] = [Param::TurnX, Param::TurnY];

pub fn is_camera(_: &Track, c: &Clip, _: Option<&Media>) -> bool {
    c.camera().is_some()
}
pub fn is_light(_: &Track, c: &Clip, _: Option<&Media>) -> bool {
    c.light().is_some()
}

/// The switch, and once it is on the way a layer stands.
pub fn layer(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(|_, c, _| c.can_stand()) else { return };
    let (on, _) = sel.same(|c| c.space.is_some());
    let moved = [Param::Z, Param::TurnX, Param::TurnY];
    if group(ui, "3D", on && changed(&sel, &moved)) {
        reset(ed, &sel, &moved);
    }
    let mut rest = line(ui, theme::ROW);
    let hint = t!("It stands in space: with depth, turned to any side, seen by a camera and lit by lights");
    if toggle(ui, take(&mut rest, toggle_room(ui, "3D", 72.0)), icons::CUBE, "3D", on).on_hover_text(hint).clicked() {
        stand(ed, &sel, !on);
    }
    if !on {
        return;
    }
    let shown = [Param::TurnX, Param::TurnY, Param::Rotation].map(|p| now(ed, &sel, p).0);
    if let Some(to) = ball(ui, shown, false) {
        turn(ed, &sel, to);
    }
    row::show(ed, ui, &sel, "Turn", Param::TurnY);
    row::show(ed, ui, &sel, "Lean", Param::TurnX);
    row::show(ed, ui, &sel, "Depth", Param::Z);
    thickness(ed, ui, &sel);
    if ed.p.lights_at(ed.head()).next().is_none() || sel.clips().all(|c| c.unseen()) {
        return;
    }
    // they only mean something once there is a light
    let (takes, _) = sel.same(|c| c.space.map(|s| s.takes));
    let mut row = Row::new(ui, "Light");
    let area = row.all();
    let of = [
        (t!("Lit"), t!("Lights make it brighter and darker"), Takes::Light),
        (t!("Not lit"), t!("It looks the same in any light"), Takes::Nothing),
        (t!("Shadows"), t!("Only the shadows on it are seen, so something can stand on filmed ground"), Takes::Shadows),
    ];
    let change = |ed: &mut Editor, f: &dyn Fn(&mut Standing)| sel.change(ed, |c| c.space.iter_mut().for_each(f));
    if let Some(i) = choice(&row.ui, area, &of.map(|(name, hint, t)| (name, hint, takes == Some(t)))) {
        change(ed, &|s| s.takes = of[i].2);
    }
    row.ui.advance_cursor_after_rect(area);
    let (shine, mixed) = sel.same(|c| (c.space.map_or(0.0, |s| s.shine) as f64 * 100.0).round());
    let num = row::Num { min: 0.0, max: 100.0, slide: (0.0, 100.0), log: false, step: 0.5, decimals: 0, unit: "%" };
    if takes == Some(Takes::Light)
        && let Some(v) = row::plain(ui, "Shine", (shine, mixed), &num, 0.0)
    {
        change(ed, &|s| s.shine = v as f32 / 100.0);
    }
    let mut throws = sel.same(|c| c.space.is_some_and(|s| s.throws)).0;
    if ui.checkbox(&mut throws, t!("Throws a shadow")).changed() {
        change(ed, &|s| s.throws = throws);
    }
}

/// how thick it is and what it is made of
fn thickness(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(|_, c, _| c.space.is_some() && !c.unseen()) else { return };
    let (on, _) = sel.same(|c| c.is_solid());
    let slots = sel.clips().next().and_then(|c| c.body.as_ref()).filter(|_| on).map_or(vec![], |b| b.slots());
    if group(ui, "Thickness", on && changed(&sel, &slots)) {
        reset(ed, &sel, &slots);
    }
    let mut rest = line(ui, theme::ROW);
    let hint = t!("A thing and not a sheet: letters, shapes, logos and photos get sides, an edge and a material");
    if toggle(ui, take(&mut rest, toggle_room(ui, "Thick", 72.0)), icons::CUBE, "Thick", on).on_hover_text(hint).clicked() {
        sel.change(ed, |c| c.thicken(!on));
    }
    if !on {
        return;
    }
    let row = Row::new(ui, "Look");
    let area = row.wide();
    let (name, mixed) = sel.same(|c| c.solid_name());
    let mut list = ui.new_child(UiBuilder::new().max_rect(area).id_salt("solids"));
    let mut pick = None;
    let shown = t!(if mixed { "mixed" } else { name.unwrap_or(t!("Your own")) });
    dropdown("solid looks", area.width() - 8.0, shown).height(420.0).show_ui(&mut list, |ui| {
        for what in &SOLID_PRESETS {
            let r = ui.selectable_label(!mixed && name == Some(what.name), t!(what.name));
            if r.hovered() {
                ed.try_on(&sel.ids, |c| what.put(c));
            }
            if r.clicked() {
                pick = Some(what);
            }
        }
    });
    if let Some(what) = pick {
        sel.change(ed, |c| what.put(c));
        return;
    }
    body(ed, ui, &sel, &["thick", "edge", "cut", "stuff", "polish", "front", "front_colour", "side", "side_colour", "glow"]);
}

/// Some values of what is thick, here and in the tab of a text.
pub fn body(ed: &mut Editor, ui: &mut Ui, sel: &Sel, keys: &[&str]) {
    let value = |key: &str| SOLID.values.iter().find(|v| v.key == key).map(|v| Slot::Effect(BODY, v, 0)).expect("it is in the table");
    let get = |ed: &Editor, key: &str| now(ed, sel, value(key)).0;
    for key in keys {
        // only what does something at the moment
        let idle = match *key {
            "cut" => get(ed, "edge") <= 0.0,
            "polish" => [0.0, 4.0].contains(&get(ed, "stuff")),
            "front_colour" => get(ed, "front") < 1.0,
            "side_colour" => get(ed, "side") < 1.0,
            _ => false,
        };
        if !idle {
            let s = value(key);
            let name = if key.ends_with("_colour") { t!("Colour") } else { s.info().name };
            ui.push_id(key, |ui| row::show(ed, ui, sel, name, s));
        }
    }
}

/// Into space or back. Who follows something begins anew, so nothing jumps.
pub fn stand(ed: &mut Editor, sel: &Sel, on: bool) {
    let head = ed.head();
    let mut p = (*ed.p).clone();
    for id in &sel.ids {
        let to = p.clip(*id).and_then(|c| c.follow).map(|f| f.to);
        if to.is_some() {
            ed.renderer.follow(&mut p, *id, None, head);
        }
        p.clip_mut(*id).into_iter().for_each(|c| c.stand(on));
        if to.is_some() {
            ed.renderer.follow(&mut p, *id, to, head);
        }
    }
    *ed.edit() = p;
}

fn turn(ed: &mut Editor, sel: &Sel, to: [f64; 2]) {
    for (p, v) in TURNS.into_iter().zip(to) {
        if now(ed, sel, p).0 != v {
            set(ed, sel, p, v as f32);
        }
    }
}

/// A sheet that is turned by dragging it, or for a camera the floor and a sheet seen from where it stands. The angles are
/// those of `Param::TurnX`, `TurnY` and the rotation, returned are the first two.
fn ball(ui: &mut Ui, [x, y, z]: [f64; 3], camera: bool) -> Option<[f64; 2]> {
    let area = line(ui, 104.0);
    let r = ui.interact(area, ui.scope_id().with("ball"), Sense::click_and_drag()).on_hover_and_drag_cursor(CursorIcon::Grab);
    r.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Slider,
            true,
            if camera { t!("Where the camera stands") } else { t!("Which way it is turned") },
        )
    });
    let paint = ui.painter_at(area);
    paint.rect_filled(area, theme::ROUND, theme::BACK);
    let high = area.height() as f64;
    let size = (area.width(), area.height());
    let mid = [area.width() as f64 / 2.0, high / 2.0, 0.0];
    let turned = Aff::moved(mid).of(Aff::turned(x, y, z));
    let (eye, sheet) = if camera { (Eye::around(turned, size), Aff::moved(mid)) } else { (Eye::plain(size), turned) };
    let show = |m: &Aff, u: f64, v: f64| -> Option<Pos2> {
        let ([x, y], far) = eye.see(m.at([u * high, v * high, 0.0]));
        (far > 0.05).then(|| area.min + vec2(x as f32, y as f32))
    };
    let line = |m: &Aff, a: [f64; 2], b: [f64; 2], stroke: Stroke| {
        if let (Some(a), Some(b)) = (show(m, a[0], a[1]), show(m, b[0], b[1])) {
            paint.line_segment([a, b], stroke);
        }
    };
    let thin = Stroke::new(1.0, theme::LINE);
    let floor = Aff::moved([mid[0], mid[1] + 0.3 * high, 0.0]).of(Aff::turned(90.0, 0.0, 0.0));
    for i in -4..=4 {
        let at = i as f64 * 0.25;
        line(&floor, [at, -1.0], [at, 1.0], thin);
        line(&floor, [-1.0, at], [1.0, at], thin);
    }
    let corners = [[-0.45, -0.28], [0.45, -0.28], [0.45, 0.28], [-0.45, 0.28]];
    if let [Some(a), Some(b), Some(c), Some(d)] = corners.map(|[u, v]| show(&sheet, u, v)) {
        // the back of it is darker
        let front = (b - a).rot90().dot(d - a) > 0.0;
        let edge = Stroke::new(1.5, if r.hovered() || r.dragged() { theme::TEXT } else { theme::DIM });
        let fill = if front { theme::HOVER } else { theme::RAISED };
        paint.add(Shape::convex_polygon(vec![a, b, c, d], fill, edge));
        for i in 1..3 {
            let at = -0.45 + 0.3 * i as f64;
            line(&sheet, [at, -0.28], [at, 0.28], Stroke::new(1.0, theme::DIM));
        }
        line(&sheet, [-0.45, 0.0], [0.45, 0.0], Stroke::new(1.0, theme::DIM));
        // which side is up
        line(&sheet, [-0.1, -0.2], [0.0, -0.26], edge);
        line(&sheet, [0.1, -0.2], [0.0, -0.26], edge);
    }
    if r.hovered() || r.dragged() {
        paint.rect_stroke(area, theme::ROUND, Stroke::new(1.0, theme::DIM), StrokeKind::Inside);
    }
    let r = r.on_hover_text(t!("Drag to turn, with Shift in steps. A double click turns it back"));
    if r.double_clicked() {
        return Some([0.0; 2]);
    }
    // the exact angles are kept, so steps do not eat slow movements
    let id = r.id.with("exact");
    let from: [f64; 2] = if r.drag_started() { [x, y] } else { ui.data(|d| d.get_temp(id)).unwrap_or([x, y]) };
    if !r.dragged() {
        return None;
    }
    let to = dragged(from, r.drag_delta() * 0.7, camera);
    ui.data_mut(|d| d.insert_temp(id, to));
    let shift = ui.input(|i| i.modifiers.shift);
    let to = to.map(|a| if shift { (a / 15.0).round() * 15.0 } else { (a * 10.0).round() / 10.0 });
    (to != [x, y]).then_some(to)
}

/// The angles after the mouse went `by`: what one sees goes along with it, a layer as well as the world around a camera.
pub fn dragged([x, y]: [f64; 2], by: Vec2, camera: bool) -> [f64; 2] {
    let way = if camera { -1.0 } else { 1.0 };
    [x - way * by.y as f64, y + way * by.x as f64]
}

const LENSES: [(&str, &str, f64); 6] = [
    ("18", "Very wide: near things are huge, far ones tiny", 18.0),
    ("24", "Wide, like a phone", 24.0),
    ("35", "A little wide", 35.0),
    ("50", "As the eye sees it", 50.0),
    ("85", "For portraits, depth looks calmer", 85.0),
    ("135", "From far away, depth looks flat", 135.0),
];

pub fn camera(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(is_camera) else { return };
    let Some(first) = sel.clips().next().cloned() else { return };
    let slot = |key: &str| first.effect(STAGE).and_then(|e| e.slot(key, 0));
    let (Some(lens), Some(distance), Some(blur), Some(focus)) = (slot("lens"), slot("distance"), slot("blur"), slot("focus")) else {
        return;
    };
    if !ed.p.tracks.iter().flat_map(|t| &t.clips).any(|c| c.space.is_some() && !c.unseen()) {
        ui.add_space(8.0);
        ui.weak(t!("Nothing stands in 3D yet, so the camera changes nothing. Select a clip and switch 3D on."));
    }
    let place = [Slot::Clip(Param::TurnX), Slot::Clip(Param::TurnY), Slot::Clip(Param::Rotation), distance];
    if group(ui, "Where it stands", changed(&sel, &place)) {
        reset(ed, &sel, &place);
    }
    let shown = [Param::TurnX, Param::TurnY, Param::Rotation].map(|p| now(ed, &sel, p).0);
    if let Some(to) = ball(ui, shown, true) {
        turn(ed, &sel, to);
    }
    row::show(ed, ui, &sel, "Around", Param::TurnY);
    row::show(ed, ui, &sel, "Above", Param::TurnX);
    row::show(ed, ui, &sel, "Distance", distance);
    moves(ed, ui, &sel);

    if group(ui, "Lens", changed(&sel, &[lens])) {
        reset(ed, &sel, &[lens]);
    }
    let mm = now(ed, &sel, lens).0;
    let area = line(ui, theme::ROW);
    if let Some(i) = choice(ui, area, &LENSES.map(|(name, hint, v)| (name, hint, (v - mm).abs() < 0.5))) {
        set(ed, &sel, lens, LENSES[i].2 as f32);
    }
    row::show(ed, ui, &sel, "Lens", lens);

    let sharp = sel.clips().any(|c| c.space.is_some_and(|s| s.focus != 0));
    if group(ui, "Focus", sharp || changed(&sel, &[blur, focus])) {
        reset(ed, &sel, &[blur, focus]);
        sel.change(ed, |c| c.space.iter_mut().for_each(|s| s.focus = 0));
    }
    row::show(ed, ui, &sel, "Blur", blur);
    if now(ed, &sel, blur).0 > 0.0 {
        sharp_one(ed, ui, &sel);
        row::show(ed, ui, &sel, "Further", focus);
    }

    ui.add_space(8.0);
    fold(ui, "What it looks at", "camera target", |ui| {
        picture::pair(ed, ui, &sel, "Middle", [("X ", Param::X), ("Y ", Param::Y)], true);
        row::show(ed, ui, &sel, "Depth", Param::Z);
        row::show(ed, ui, &sel, "Roll", Param::Rotation);
    });
    follow::show(ed, ui, &sel);
}

/// The ready-made ways to move. The player shows the one under the mouse.
fn moves(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let row = Row::new(ui, "Movement");
    let area = row.wide();
    let mut list = ui.new_child(UiBuilder::new().max_rect(area).id_salt("moves"));
    let mut pick = None;
    dropdown("ready", area.width() - 8.0, t!("Choose one")).height(360.0).show_ui(&mut list, |ui| {
        for what in SPACE_PRESETS.iter().filter(|p| p.is_camera()) {
            let r = ui.selectable_label(false, t!(if what.name == "Camera" { t!("None") } else { what.name }));
            if r.hovered() {
                ed.try_on(&sel.ids, |c| what.film(c));
            }
            if r.on_hover_text(t!(what.hint)).clicked() {
                pick = Some(what);
            }
        }
    });
    let rect = row.name.rect.union(row.keys);
    keys(ed, ui, row.keys, rect, sel, &[Param::TurnX, Param::TurnY]);
    if let Some(what) = pick {
        sel.change(ed, |c| what.film(c));
    }
}

/// which layer is sharp
fn sharp_one(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let p = ed.p.clone();
    let head = ed.head();
    let (on, mixed) = sel.same(|c| c.space.map_or(0, |s| s.focus));
    let called = |of: Id| p.lead(of, head as f64).map_or("?".into(), |c| p.shown(c).to_string());
    let shown = match on {
        _ if mixed => t!("mixed").into(),
        0 => t!("What it looks at").into(),
        of => called(of),
    };
    let row = Row::new(ui, "Sharp is");
    let area = row.wide();
    let mut list = ui.new_child(UiBuilder::new().max_rect(area).id_salt("sharp"));
    let mut pick = None;
    dropdown("clips", area.width() - 8.0, shown).height(360.0).show_ui(&mut list, |ui| {
        if ui.selectable_label(on == 0 && !mixed, t!("What it looks at")).clicked() {
            pick = Some(0);
        }
        ui.separator();
        let mut seen = vec![];
        for c in p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.space.is_some() && !c.unseen()) {
            let of = c.family();
            if !seen.contains(&of) && sel.clips().any(|s| c.start < s.end() && s.start < c.end()) {
                seen.push(of);
                if ui.selectable_label(on == of, called(of)).clicked() {
                    pick = Some(of);
                }
            }
        }
    });
    if let Some(of) = pick {
        sel.change(ed, |c| c.space.iter_mut().for_each(|s| s.focus = of));
    }
}

const LIGHTS: [(&str, &str, &str); 3] = [
    ("Lamp", "Bright close by and darker further away", "light_point"),
    ("Sun", "From one side, equally bright everywhere", "light_sun"),
    ("Soft", "A large light with soft shadows", "light_soft"),
];

pub fn light(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(is_light) else { return };
    let Some(first) = sel.clips().next().cloned() else { return };
    let Some(e) = first.light() else { return };
    if !ed.p.tracks.iter().flat_map(|t| &t.clips).any(|c| c.space.is_some() && !c.unseen()) {
        ui.add_space(8.0);
        ui.weak(t!("Nothing stands in 3D yet, so there is nothing to shine on. Select a clip and switch 3D on."));
    }
    group(ui, "Light", false);
    let (kind, mixed) = sel.same(|c| c.light().map(|l| l.kind.clone()));
    let area = line(ui, theme::ROW);
    let shown = LIGHTS.map(|(name, hint, key)| (name, hint, !mixed && kind.as_deref() == Some(key)));
    if let Some(i) = choice(ui, area, &shown) {
        sel.change(ed, |c| {
            if let Kind::Light(e) = &mut c.kind {
                e.kind = LIGHTS[i].2.into();
            }
        });
    }
    for s in e.slots() {
        row::show(ed, ui, &sel, s.info().name, s);
    }
    let place = [Param::X, Param::Y, Param::Z];
    group(ui, if e.kind == "light_point" { t!("Where it is") } else { t!("Where it comes from") }, false);
    for (name, p) in [t!("Across"), t!("Up, down"), t!("Depth")].into_iter().zip(place) {
        row::show(ed, ui, &sel, name, p);
    }
    follow::show(ed, ui, &sel);
}
