//! Speed that changes on the way: ready-made curves, the editor for them, and what is shown between two frames.
use super::Sel;
use super::row::{self, GAP, Num, group, line, number, take};
use crate::model::*;
use crate::ui::widgets::{dropdown, elide, icon_at, icons, readout, ring, toggle, toggle_room, under};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align2, CursorIcon, Id as Name, Painter, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

const HIGH: f32 = 150.0;
const TILE: f32 = 34.0;

/// how high a speed stands between the slowest and `top`, from 0 to 1. Twice as fast is the same way up everywhere.
pub fn height(v: f64, top: f64) -> f32 {
    ((v / SLOWEST).ln() / (top / SLOWEST).ln()) as f32
}
pub fn at_height(h: f32, top: f64) -> f64 {
    (SLOWEST * (h as f64 * (top / SLOWEST).ln()).exp()).clamp(SLOWEST, FASTEST)
}
/// Most curves stay below ten times the speed, only the others get room up to the fastest.
pub fn ceiling(r: &Ramp) -> f64 {
    if r.range().1 > 10.0 { FASTEST } else { 10.0 }
}

/// a speed the way people say it
pub fn times(v: f64) -> String {
    tf!("{}x", crate::lang::point(if v < 9.95 { (v * 100.0).round() / 100.0 } else { v.round() }))
}

/// the curve of a ramp over the part `from..to` of the source
fn draw(paint: &Painter, rect: Rect, r: &Ramp, (from, to): (f64, f64), stroke: Stroke) {
    let n = (rect.width() / 2.0).max(8.0) as usize;
    let top = ceiling(r);
    let points = (0..=n).map(|i| {
        let x = i as f32 / n as f32;
        pos2(rect.left() + rect.width() * x, rect.bottom() - rect.height() * height(r.speed(from + (to - from) * x as f64), top))
    });
    paint.line(points.collect(), stroke);
}

/// Give all selected clips this curve, each over the part of its source it uses.
pub fn set(ed: &mut Editor, sel: &Sel, bend: &Bend, keep: bool) {
    ed.redo_drag(|p| {
        for id in &sel.ids {
            let Some(part) = p.clip(*id).map(|c| c.part(p.fps)) else { continue };
            p.set_ramp(*id, Some(Ramp::new(bend, part, keep)));
        }
    });
}

/// a point that is being dragged: which one, the curve when it was grabbed, how far the mouse was from it, and the
/// height of the editor, which must not change under the mouse
#[derive(Clone)]
struct Held {
    i: usize,
    bend: Bend,
    off: egui::Vec2,
    top: f64,
}

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let fps = sel.p.fps;
    let Some(c) = sel.clips().next().cloned() else { return };
    let Some(ramp) = c.ramp.clone() else { return };
    let part = c.part(fps);
    // a stretched clip plays all of its curve faster or slower
    let mut bend = ramp.shape(part);
    bend.iter_mut().for_each(|p| p.1 = (p.1 * c.speed).clamp(SLOWEST, FASTEST));
    let now = Ramp::new(&bend, part, ramp.keep);

    if group(ui, "Curve", bend.iter().any(|p| p.1 != 1.0)) {
        bend = vec![(0.0, 1.0, Ease::InOut), (1.0, 1.0, Ease::InOut)];
        set(ed, sel, &bend, ramp.keep);
    }
    ready(ed, ui, sel, &bend, ramp.keep);
    ui.add_space(6.0);
    let chosen = editor(ed, ui, sel, &c, &now, &bend, part);

    let mut rest = line(ui, theme::ROW);
    let (at, v, ease) = bend[chosen];
    let n = Num { min: SLOWEST, max: FASTEST, slide: (SLOWEST, FASTEST), log: true, step: 0.01, decimals: 2, unit: "x" };
    let mut new = bend.clone();
    if let Some(v) = number(ui, take(&mut rest, 62.0), "", (v, false), &n) {
        new[chosen].1 = v;
    }
    let last = chosen + 1 == bend.len();
    if !last {
        let ways = [(Ease::InOut, t!("Smooth")), (Ease::Linear, t!("Even")), (Ease::Hold, t!("Sudden"))];
        let shown = ways.iter().find(|w| w.0 == ease).map_or(t!("Smooth"), |w| w.1);
        let area = take(&mut rest, 92.0);
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            dropdown("way", area.width(), shown).show_ui(ui, |ui| {
                for (e, name) in ways {
                    if ui.selectable_label(e == ease, name).clicked() {
                        new[chosen].2 = e;
                    }
                }
            })
        })
        .response
        .on_hover_text(t!("How the speed gets to the next point"));
    }
    let hint = t!("Remove this point, a double click on it does the same");
    let area = take(&mut rest, theme::ROW);
    if chosen > 0 && !last && icon_at(ui, area, ui.scope_id().with("remove point"), icons::X, None, hint).on_hover_text(hint).clicked() {
        new.remove(chosen);
    }
    let secs = c.frame_at(part.0 + at * (part.1 - part.0), fps).map_or(0.0, |k| fps.secs(k.round() as i64));
    elide(ui.painter(), rest.left_center(), rest.width(), &tf!("at {secs:.2} s"), theme::BODY, theme::DIM);
    if new != bend {
        set(ed, sel, &new, ramp.keep);
    }

    let mut rest = line(ui, theme::BAR);
    let hint = t!(
        "The clip stays as long as it is and shows more or less of the footage. Off: it shows the same footage and gets longer or shorter"
    );
    let area = take(&mut rest, toggle_room(ui, "Keep length", 116.0));
    if toggle(ui, area, icons::LOCK_SIMPLE, "Keep length", ramp.keep).on_hover_text(hint).clicked() {
        sel.change(ed, |c| c.ramp.iter_mut().for_each(|r| r.keep = !ramp.keep));
    }
}

/// tiles with a small picture of each curve, and the place to save one
fn ready(ed: &mut Editor, ui: &mut Ui, sel: &Sel, now: &Bend, keep: bool) {
    let own: Vec<(String, Bend)> = ed.settings.curves.iter().map(|(n, b)| (n.clone(), b.clone())).collect();
    let made = Ramp::ready().into_iter().map(|(n, b)| (t!(n).to_string(), b));
    let all: Vec<(String, Bend)> = made.chain(own.iter().cloned()).collect();
    let first_own = all.len() - own.len();
    let columns = ((ui.available_width() + GAP) / (62.0 + GAP)).floor().clamp(3.0, 5.0) as usize;
    let alike =
        |a: &Bend, b: &Bend| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a.0 - b.0).abs() < 0.02 && (a.1 / b.1 - 1.0).abs() < 0.02);
    for (n, tiles) in (0..=all.len()).collect::<Vec<_>>().chunks(columns).enumerate() {
        let area = line(ui, TILE + 16.0);
        let w = (area.width() + GAP) / columns as f32;
        for (i, k) in tiles.iter().enumerate() {
            let rect = Rect::from_min_size(area.min + vec2(w * i as f32, 0.0), vec2(w - GAP, TILE));
            let r = ui.interact(rect, ui.scope_id().with(("curve", n * columns + i)), Sense::click());
            let Some((name, bend)) = all.get(*k) else {
                let color = under(ui.painter(), rect, &r, false, theme::RAISED);
                icons::paint(ui.painter(), rect.center(), icons::PLUS, icons::SIZE, color, false);
                ui.painter().text(rect.center_bottom() + vec2(0.0, 9.0), Align2::CENTER_CENTER, t!("Save"), theme::SMALL, theme::DIM);
                save(ed, &r.on_hover_text(t!("Keep this curve for other clips")), now);
                continue;
            };
            let on = alike(bend, now);
            under(ui.painter(), rect, &r, false, theme::BACK);
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
            let stroke = Stroke::new(1.5, if on || r.hovered() { theme::TEXT } else { theme::DIM });
            draw(ui.painter(), rect.shrink2(vec2(6.0, 5.0)), &Ramp::new(bend, (0.0, 1.0), false), (0.0, 1.0), stroke);
            if on {
                ring(ui.painter(), rect, true);
            }
            let font = theme::SMALL;
            let wide = ui.painter().layout_no_wrap(name.clone(), font.clone(), theme::DIM).size().x.min(rect.width());
            let left = pos2(rect.center().x - wide / 2.0, rect.bottom() + 9.0);
            elide(ui.painter(), left, rect.width(), name, font, if on { theme::TEXT } else { theme::DIM });
            if r.clicked() {
                set(ed, sel, bend, keep);
            }
            if *k >= first_own {
                r.context_menu(|ui| {
                    if ui.button(t!("Delete this curve")).clicked() {
                        ed.settings.curves.remove(name);
                        keep_settings(ed);
                    }
                });
            }
        }
    }
}

fn save(ed: &mut Editor, r: &egui::Response, now: &Bend) {
    let id = r.id.with("name");
    let menu = egui::Popup::menu(r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    menu.show(|ui| {
        let mut name: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        let field = ui.add(egui::TextEdit::singleline(&mut name).hint_text(t!("Name of the curve")).desired_width(150.0));
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ok = !name.trim().is_empty() && !Ramp::ready().iter().any(|r| r.0 == name.trim());
        if ui.add_enabled(ok, egui::Button::new(t!("Save"))).clicked() || (enter && ok) {
            ed.settings.curves.insert(name.trim().into(), now.clone());
            keep_settings(ed);
            name.clear();
            ui.close();
        }
        ui.data_mut(|d| d.insert_temp(id, name));
    });
}

fn keep_settings(ed: &mut Editor) {
    if let Err(e) = ed.settings.save() {
        ed.complain(e);
    }
}

/// The curve to grab. Returns the chosen point.
fn editor(ed: &mut Editor, ui: &mut Ui, sel: &Sel, c: &Clip, now: &Ramp, bend: &Bend, part: (f64, f64)) -> usize {
    let area = line(ui, HIGH);
    let (id, held_id) = (Name::unique("speed curve"), Name::unique("speed curve held"));
    let r = ui.interact(area, ui.scope_id().with("speed curve"), Sense::click_and_drag());
    let mut held: Option<Held> = ui.data(|d| d.get_temp::<Option<Held>>(held_id)).flatten();
    let mut chosen: usize = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    let top = held.as_ref().map_or(ceiling(now), |h| h.top);
    // the points at both ends stay whole
    let rect = Rect::from_min_max(area.min + vec2(8.0, 8.0), area.max - vec2(34.0, 8.0));
    let to_x = |x: f64| rect.left() + rect.width() * x as f32;
    let to_y = |v: f64| rect.bottom() - rect.height() * height(v, top);
    let place = |p: &(f64, f64, Ease)| pos2(to_x(p.0), to_y(p.1));
    let near = |at: Pos2| {
        let far = |p: &(f64, f64, Ease)| place(p).distance(at);
        bend.iter().enumerate().map(|(i, p)| (i, far(p))).filter(|p| p.1 < 11.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|p| p.0)
    };
    let share = |x: f32| (((x - rect.left()) / rect.width()) as f64).clamp(0.0, 1.0);
    let secs = |x: f64| part.0 + x * (part.1 - part.0);
    // a new point where the curve is, so nothing changes until it is moved
    let with_point = |x: f64| {
        let mut b = bend.clone();
        let i = b.partition_point(|p| p.0 < x).clamp(1, b.len() - 1);
        let ease = b[i - 1].2;
        b.insert(i, (x, now.speed(secs(x)), ease));
        (i, b)
    };

    let shift = ui.input(|i| i.modifiers.shift);
    if let Some(at) = ui.input(|i| i.pointer.press_origin()).filter(|_| r.drag_started()) {
        let (x, on) = (share(at.x), to_y(now.speed(secs(share(at.x)))));
        let grab = near(at).map(|i| (i, bend.clone())).or_else(|| ((at.y - on).abs() < 9.0).then(|| with_point(x)));
        held = grab.map(|(i, bend)| Held { off: place(&bend[i]) - at, i, bend, top });
    }
    if r.double_clicked()
        && let Some(at) = r.interact_pointer_pos()
    {
        let mut b;
        match near(at) {
            Some(i) if i > 0 && i + 1 < bend.len() => {
                b = bend.clone();
                b.remove(i);
                chosen = i - 1;
            }
            Some(_) => b = bend.clone(),
            None => {
                (chosen, b) = with_point(share(at.x));
                b[chosen].1 = at_height((rect.bottom() - at.y) / rect.height(), top);
            }
        }
        if b != *bend {
            set(ed, sel, &b, now.keep);
        }
    } else if r.clicked()
        && let Some(i) = r.interact_pointer_pos().and_then(near)
    {
        chosen = i;
    }
    let mut note = None;
    if let (Some(h), Some(mouse)) = (&held, r.interact_pointer_pos()) {
        let at = mouse + h.off;
        let mut b = h.bend.clone();
        let (i, last) = (h.i, b.len() - 1);
        let mut v = at_height((rect.bottom() - at.y) / rect.height(), top);
        // normal speed is easy to find again
        if !shift && (at.y - to_y(1.0)).abs() < 5.0 {
            v = 1.0;
        }
        b[i].1 = v;
        if i > 0 && i < last {
            b[i].0 = share(at.x).clamp(b[i - 1].0 + 0.005, b[i + 1].0 - 0.005);
        }
        chosen = i;
        note = Some((mouse, times(v)));
        if r.dragged() {
            set(ed, sel, &b, now.keep);
        }
    }
    if !r.dragged() {
        held = None;
    }
    chosen = chosen.min(bend.len() - 1);
    ui.data_mut(|d| {
        d.insert_temp(id, chosen);
        d.insert_temp(held_id, held);
    });

    let paint = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    paint.rect_filled(area, theme::ROUND, theme::BACK);
    for v in [0.1, 0.5, 1.0, 2.0, 5.0, 10.0, 100.0].into_iter().filter(|v| *v <= top && (top < 50.0 || ![0.5, 2.0, 5.0].contains(v))) {
        paint.hline(rect.x_range(), to_y(v), Stroke::new(1.0, if v == 1.0 { theme::ON } else { theme::RAISED }));
        paint.text(pos2(area.right() - 5.0, to_y(v)), Align2::RIGHT_CENTER, times(v), theme::SMALL, theme::DIM);
    }
    // the change that was just made is on the clip already
    let shown = ed.p.clip(c.id).and_then(|n| n.ramp.clone().map(|r| (r, n.part(ed.p.fps))));
    let (ramp, part) = shown.unwrap_or((now.clone(), part));
    let mut ramp = ramp;
    let speed = ed.p.clip(c.id).map_or(1.0, |c| c.speed);
    ramp.points.iter_mut().for_each(|p| p.v = (p.v * speed).clamp(SLOWEST, FASTEST));
    let k = ed.head() - c.start;
    if (0..c.len).contains(&k) {
        let x = (c.source_at(k as f64, ed.p.fps) - part.0) / (part.1 - part.0).max(1e-9);
        paint.vline(to_x(x), area.y_range(), Stroke::new(1.0, theme::accent()));
    }
    let n = rect.width() as usize / 2;
    let curve = (0..=n).map(|i| i as f64 / n.max(1) as f64).map(|x| pos2(to_x(x), to_y(ramp.speed(part.0 + x * (part.1 - part.0)))));
    paint.line(curve.collect(), Stroke::new(2.0, theme::TEXT));
    let over = r.hover_pos().and_then(near);
    for (i, p) in ramp.shape(part).iter().enumerate() {
        let size = if over == Some(i) { 5.5 } else { 4.5 };
        paint.circle(place(p), size, if i == chosen { theme::KEY } else { theme::TEXT }, Stroke::new(1.5, theme::BACK));
    }
    if over.is_some() || r.dragged() {
        ui.set_cursor_icon(if r.dragged() { CursorIcon::Grabbing } else { CursorIcon::Grab });
    }
    match note {
        Some((mouse, text)) => readout(&paint, mouse, area, text),
        None => drop(r.on_hover_text(t!("Drag a point, or the line to bend it there. Double click adds a point or removes it"))),
    }
    chosen
}

/// What is seen when a moment lies between two frames of the footage.
pub fn between(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(|t, c, m| t.kind == TrackKind::Video && !c.freeze && m.is_some_and(|m| m.video && !m.still && !m.is_line()))
    else {
        return;
    };
    let (now, mixed) = sel.same(|c| c.between);
    if group(ui, "Slow motion", now != Between::Repeat || mixed) {
        sel.change(ed, |c| c.between = Between::Repeat);
    }
    let all = [
        (Between::Repeat, t!("Repeat frames"), t!("Every frame of the footage stays up until the next one. Sharp, but it can stutter")),
        (Between::Blend, t!("Blend frames"), t!("Two frames on top of each other. Softer and quick to make")),
        (
            Between::Flow,
            t!("Make new frames"),
            t!(
                "Finds out how everything moves and draws what was in between (optical flow). Smoothest. While it plays you see blended frames, stop to see the real ones, an export has them all"
            ),
        ),
    ];
    let area = line(ui, theme::ROW);
    let area = area.with_max_x(area.right().min(area.left() + 200.0));
    let shown = if mixed { "mixed" } else { all.iter().find(|a| a.0 == now).map_or("", |a| a.1) };
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        dropdown("between", area.width(), shown).show_ui(ui, |ui| {
            for (b, name, hint) in all {
                if ui.selectable_label(b == now && !mixed, name).on_hover_text(hint).clicked() {
                    sel.change(ed, |c| c.between = b);
                }
            }
        })
    });
}

/// Motion blur of the selected clips. `all` is what the project says about those that say nothing themselves.
pub fn blur(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let all = sel.p.shutter;
    let (now, mixed) = sel.same(|c| c.shutter);
    let on = now.unwrap_or(all) > 0.0;
    let mut rest = line(ui, theme::BAR);
    let hint = t!("Blurs the clip along its way when keyframes or an animation move it, like a camera does");
    if toggle(ui, take(&mut rest, toggle_room(ui, "On", 116.0)), icons::WIND, "On", on && !mixed).on_hover_text(hint).clicked() {
        let to = if on { 0.0 } else { 180.0 };
        // nothing of its own when that is what the project does anyway
        sel.change(ed, |c| c.shutter = Some(to).filter(|t| *t != all));
    }
    if on && let Some(v) = amount(ui, (now.unwrap_or(all) as f64, mixed)) {
        sel.change(ed, |c| c.shutter = Some(v as f32));
    }
}

/// half a frame is what film cameras do
pub fn amount(ui: &mut Ui, v: (f64, bool)) -> Option<f64> {
    let n = Num { min: 0.0, max: 360.0, slide: (0.0, 360.0), log: false, step: 1.0, decimals: 0, unit: "°" };
    row::plain(ui, "Shutter", v, &n, 180.0)
}

#[test]
fn heights_go_both_ways() {
    for top in [10.0, FASTEST] {
        for v in [SLOWEST, 0.5, 1.0, 7.3, top] {
            assert!((at_height(height(v, top), top) / v - 1.0).abs() < 1e-4);
        }
        assert_eq!((height(SLOWEST, top), height(top, top)), (0.0, 1.0));
    }
    assert_eq!([0.5, 1.0, 2.349, 12.4].map(times), ["0.5x", "1x", "2.35x", "12x"]);
}
