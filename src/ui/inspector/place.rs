//! Where the clip sits on the canvas: a small picture of it to grab, and places it can be sent to.
use super::Sel;
use super::row::{GAP, back, cell, changed, group, inside, keys, line, now, num, number, reset, set, take};
use crate::lock::Mutex;
use crate::model::*;
use crate::render::{place, placed};
use crate::ui::library::text_texture;
use crate::ui::preview::handles::{self, Drag, View};
use crate::ui::widgets::{choice, icon_at, icons, toggle, toggle_room, under};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use std::collections::BTreeSet;
use std::sync::Arc;

const PLACE: [Param; 5] = [Param::X, Param::Y, Param::Scale, Param::Width, Param::Height];
pub const CROP: [Param; 4] = [Param::CropL, Param::CropT, Param::CropR, Param::CropB];

/// a place a clip can be sent to with one click
pub struct Spot {
    pub name: &'static str,
    pub hint: &'static str,
    /// left, top, right and bottom of the area it goes to, as parts of the canvas
    pub area: [f32; 4],
    pub how: How,
    /// which side it leans on when it does not fill the area, from 0 to 1
    pub lean: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum How {
    /// all of it is seen
    Fit,
    /// nothing of the area stays empty, the canvas hides the rest
    Fill,
    /// the same, but what does not fit is cropped, as there is something next to it
    Cut,
}

const SPOTS: [Spot; 5] = [
    Spot { name: "Fit", hint: "All of the picture, as large as it goes", area: [0.0, 0.0, 1.0, 1.0], how: How::Fit, lean: 0.5 },
    Spot { name: "Fill", hint: "No empty borders, the edges may be cut off", area: [0.0, 0.0, 1.0, 1.0], how: How::Fill, lean: 0.5 },
    Spot { name: "Left", hint: "Left half, for two videos next to each other", area: [0.0, 0.0, 0.5, 1.0], how: How::Cut, lean: 0.5 },
    Spot { name: "Right", hint: "Right half, for two videos next to each other", area: [0.5, 0.0, 1.0, 1.0], how: How::Cut, lean: 0.5 },
    Spot { name: "Corner", hint: "Small in the corner, over another video", area: [0.64, 0.64, 0.96, 0.96], how: How::Fit, lean: 1.0 },
];

pub type Values = Vec<(Param, f32)>;

/// left, top, right and bottom of the clip on the canvas, in canvas pixels, without its animations
pub fn bounds(c: &Clip, t: f64, natural: Vec2, canvas: Vec2) -> Rect {
    let u = place(c, t, &[], natural.into(), canvas.into());
    Rect::from_points(&u.corners().map(Pos2::from))
}

/// put the clip into `area`, leaning on the sides `lean` says
fn align(c: &mut Clip, t: i64, natural: Vec2, canvas: Vec2, area: Rect, lean: Vec2) {
    let b = bounds(c, t as f64, natural, canvas);
    let by = area.min + (area.size() - b.size()) * lean - b.min;
    for (p, d) in [(Param::X, by.x / canvas.x), (Param::Y, by.y / canvas.y)] {
        let v = c.get(p, t as f64) + d;
        c.anim(p).set(t, v);
    }
}

/// the crop that gives a picture the shape `ratio`, width by height, out of its middle
pub fn cut(natural: Vec2, ratio: f32) -> [f32; 4] {
    let own = natural.x / natural.y;
    let (x, y) = ((1.0 - ratio / own).max(0.0) / 2.0, (1.0 - own / ratio).max(0.0) / 2.0);
    [x, y, x, y]
}

fn crop_of(c: &Clip, t: f64) -> [f32; 4] {
    CROP.map(|p| c.get(p, t))
}

fn same(a: &[f32], b: &[f32]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2e-3)
}

/// what the values of the clip are once it is at `spot`
pub fn sent(c: &Clip, t: i64, natural: Vec2, canvas: Vec2, spot: &Spot) -> Values {
    let mut c = c.clone();
    let [l, top, r, b] = spot.area;
    let area = Rect::from_min_max(pos2(l * canvas.x, top * canvas.y), pos2(r * canvas.x, b * canvas.y));
    let sideways = (c.get(Param::Rotation, t as f64).rem_euclid(180.0) - 90.0).abs() < 45.0;
    let turned = |ratio: f32| if sideways { 1.0 / ratio } else { ratio };
    // the shape it has once it is stretched
    let shape = natural * Vec2::from(c.ratio(t as f64));
    let half = cut(shape, turned(canvas.x / 2.0 / canvas.y));
    // words are never cut
    let whole = c.kind.drawn();
    let crop = match spot.how {
        How::Cut if !whole => Some(cut(shape, turned(area.width() / area.height()))),
        // what "Left" and "Right" cut off comes back
        _ if same(&crop_of(&c, t as f64), &half) => Some([0.0; 4]),
        _ => None,
    };
    for (p, v) in CROP.into_iter().zip(crop.into_iter().flatten()) {
        c.anim(p).set(t, v);
    }
    c.anim(Param::Scale).set(t, 1.0);
    let k = area.size() / bounds(&c, t as f64, natural, canvas).size();
    let k = if spot.how == How::Fit || whole && spot.how == How::Cut { k.min_elem() } else { k.max_elem() };
    c.anim(Param::Scale).set(t, k.clamp(0.01, 10.0));
    align(&mut c, t, natural, canvas, area, Vec2::splat(spot.lean));
    PLACE.into_iter().chain(CROP).map(|p| (p, c.get(p, t as f64))).collect()
}

/// Send every selected clip to where `to` says, which gets the clip, its frame, its size and that of the canvas.
fn send(ed: &mut Editor, sel: &Sel, to: impl Fn(&Clip, i64, Vec2, Vec2) -> Values) {
    let (p, head) = (ed.p.clone(), ed.head());
    let new: Vec<(Id, i64, Values)> = sel
        .clips()
        .map(|c| {
            let t = inside(c, head);
            (c.id, t, to(c, t, ed.renderer.natural(&p, c).into(), vec2(p.w as f32, p.h as f32)))
        })
        .collect();
    for (id, t, values) in new {
        let Some(c) = ed.edit().clip_mut(id) else { continue };
        for (p, v) in values {
            // a value that stays needs no key
            if (c.get(p, t as f64) - v).abs() > 1e-5 {
                c.anim(p).set(t, v);
            }
        }
    }
}

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    if group(ui, "Place and size", changed(sel, &PLACE)) {
        reset(ed, sel, &PLACE);
    }
    let first = sel.clips().next().unwrap().clone();
    let p = ed.p.clone();
    let t = inside(&first, ed.head());
    let natural: Vec2 = ed.renderer.natural(&p, &first).into();
    let canvas = vec2(p.w as f32, p.h as f32);
    let wide = ui.available_width() >= 300.0;

    // the picture with the places beside it, or over them in a narrow panel
    let mut area = line(ui, if wide { 128.0 } else { 126.0 });
    let three = 3.0 * (50.0 + 25.0 * (crate::lang::now().room - 1.0));
    let tiles = if wide {
        let well = (area.width() - three - 2.0 * GAP).min(230.0);
        let left = take(&mut area, well);
        canvas_picture(ed, ui, left, first.start + t);
        area.min.x += GAP;
        area.with_max_x(area.left() + three)
    } else {
        canvas_picture(ed, ui, area, first.start + t);
        ui.add_space(4.0);
        // longer words need two rows
        line(ui, if crate::lang::now().room > 1.2 { 92.0 } else { 46.0 })
    };
    let (columns, high) = if wide { (3, 64.0) } else { ((276.0 / tiles.height()) as usize, 46.0) };
    let size = vec2(tiles.width() / columns as f32, high);
    let tile = |i: usize| {
        let at = tiles.min + vec2((i % columns) as f32, (i / columns) as f32) * size;
        Rect::from_min_size(at, size - vec2(GAP, GAP))
    };
    // on a canvas of its own shape a clip fits and fills, one of them says it
    let mut found = false;
    for (i, spot) in SPOTS.iter().enumerate() {
        let to = sent(&first, t, natural, canvas, spot);
        let on = !found && sel.ids.len() == 1 && to.iter().all(|(p, v)| (first.get(*p, t as f64) - v).abs() < 2e-3);
        found |= on;
        if spot_tile(ui, tile(i), canvas, spot, on) {
            send(ed, sel, |c, t, natural, canvas| sent(c, t, natural, canvas, spot));
        }
    }
    if let Some(lean) = grid(ui, tile(5), canvas, &first, t, natural) {
        send(ed, sel, |c, t, natural, canvas| {
            let mut c = c.clone();
            align(&mut c, t, natural, canvas, Rect::from_min_size(Pos2::ZERO, canvas), lean);
            vec![(Param::X, c.get(Param::X, t as f64)), (Param::Y, c.get(Param::Y, t as f64))]
        });
    }

    ui.add_space(2.0);
    let all = line(ui, theme::ROW);
    let mut rest = all;
    let side = if wide { 60.0 } else { 18.0 };
    let xy = if wide { 62.0 } else { (all.width() - side - 2.0 * GAP) / 2.0 };
    let (x, y) = (take(&mut rest, xy), take(&mut rest, xy));
    cell(ed, ui, x, sel, t!("X "), Param::X);
    cell(ed, ui, y, sel, t!("Y "), Param::Y);
    keys(ed, ui, take(&mut rest, side), all, sel, &[Param::X, Param::Y]);
    let all = line(ui, theme::ROW);
    let mut rest = all;
    let longer = 60.0 * (crate::lang::now().room - 1.0);
    cell(ed, ui, take(&mut rest, longer + if wide { 84.0 } else { 100.0 }), sel, t!("Size "), Param::Scale);
    let open = apart(ui, &first);
    let sign = if open { icons::LOCK_SIMPLE_OPEN } else { icons::LOCK_SIMPLE };
    let hint = if open { t!("Width and height change together again") } else { t!("Stretch it in width or height alone") };
    if icon_at(ui, take(&mut rest, 22.0), ui.scope_id().with("apart"), sign, None, hint).on_hover_text(hint).clicked() {
        for c in sel.clips() {
            ui.data_mut(|d| d.insert_temp(lock(c.id), !open));
        }
    }
    let key = take(&mut rest, if open { 18.0 } else { side });
    if !open {
        return keys(ed, ui, key, all, sel, &[Param::Scale]);
    }
    let line_of_size = all;
    let (all, mut rest) = if rest.width() >= 206.0 { (rest, rest) } else { Some(line(ui, theme::ROW)).map(|r| (r, r)).unwrap() };
    for (name, p) in [(t!("W "), Param::Width), (t!("H "), Param::Height)] {
        cell(ed, ui, take(&mut rest, 62.0), sel, name, p);
    }
    let both = take(&mut rest, 18.0);
    if changed(sel, &STRETCH) && back(ui, rest, t!("Width and height")).clicked() {
        unstretch(ed, ui, &sel.ids);
    }
    // The keys come last. They only show under the mouse, and one more thing before a field takes the click from it
    keys(ed, ui, key, line_of_size, sel, &[Param::Scale]);
    keys(ed, ui, both, all, sel, &STRETCH);
}

const STRETCH: [Param; 2] = [Param::Width, Param::Height];

/// The picture has its own shape again, and the lock closes.
pub fn unstretch(ed: &mut Editor, ui: &Ui, ids: &BTreeSet<Id>) {
    for id in ids {
        ui.data_mut(|d| d.remove::<bool>(lock(*id)));
        let Some(c) = ed.edit().clip_mut(*id) else { continue };
        STRETCH.into_iter().for_each(|p| c.reset(p.into()));
    }
}

/// where it is kept whether the lock of a clip is open
pub fn lock(id: Id) -> egui::Id {
    egui::Id::unique(("width and height apart", id))
}
/// Can width and height of this clip be changed one by one? Without a choice one that is stretched can, or nobody would see why
/// it looks like that.
fn apart(ui: &Ui, c: &Clip) -> bool {
    ui.data(|d| d.get_temp(lock(c.id))).unwrap_or_else(|| [Param::Width, Param::Height].iter().any(|p| c.params.contains_key(p)))
}

/// The canvas in small, with the clips at `head` on it. The selected one is held and pulled as in the player.
fn canvas_picture(ed: &mut Editor, ui: &mut Ui, well: Rect, head: i64) {
    let p = ed.p.clone();
    let size = vec2(p.w as f32, p.h as f32);
    // room around it, a clip can stand partly outside
    let k = ((well.size() - Vec2::splat(28.0)) / size).min_elem();
    let v = View { canvas: Rect::from_center_size(well.center(), size * k), k, head, pick: false };
    let r = ui.interact(well, ui.scope_id().with("canvas"), Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, t!("Place and size of the clip")));
    let drag = ui.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Option<Drag>>>>(r.id).clone());
    let drag = &mut *drag.lock().unwrap();
    handles::edit(ed, drag, &r, v, ui);

    let p = ed.p.clone();
    let paint = ui.painter_at(well);
    paint.rect_filled(well, theme::ROUND, theme::BACK);
    paint.rect_filled(v.canvas, 0.0, Color32::BLACK);
    let mine = ed.selected();
    // what lies over the selected clip would only hide it here
    let top = p.tracks.iter().rposition(|t| t.kind == TrackKind::Video && t.at(head).is_some_and(|i| mine.contains(&t.clips[i].id)));
    for t in p.tracks.iter().take(top.map_or(0, |t| t + 1)).filter(|t| t.kind == TrackKind::Video) {
        for c in t.at(head).map(|i| &t.clips[i]).into_iter().filter(|c| !(t.hide || c.off) || mine.contains(&c.id)) {
            layer(ed, ui, &paint, c, v);
        }
    }
    paint.rect_stroke(v.canvas, 0.0, Stroke::new(1.0, theme::DIM), StrokeKind::Outside);
    handles::paint(ed, drag, v, well, ui, &paint);
}

fn layer(ed: &mut Editor, ui: &Ui, paint: &egui::Painter, c: &Clip, v: View) {
    let p = ed.p.clone();
    let t = (v.head - c.start) as f64;
    let natural = ed.renderer.natural(&p, c);
    let leads = ed.renderer.leads(&p, c);
    let u = placed(&p, c, v.head, natural, &leads);
    let c = &*leads.live(&p, c, t);
    // the selected one can be seen also where it is transparent, or there would be nothing to hold
    let least = if ed.sel.contains(&c.id) { 0.4 } else { 0.0 };
    let tint = Color32::WHITE.gamma_multiply(u.more[0].max(least));
    match &c.kind {
        Kind::Text(style) => {
            let tex = text_texture(ed, ui, ui.scope_id().with(("words", c.id)), c.style(t).as_deref().unwrap_or(style));
            let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            handles::quad(&u, u.crop, tex.id(), whole, (c.flip_h, c.flip_v), v, paint, tint);
        }
        Kind::Media(_) => handles::picture_part(ed, &p, c, t, &u, u.crop, v, paint, tint),
        Kind::Controller | Kind::Camera(_) | Kind::Light(_) => {}
        Kind::Material(_) | Kind::Shape(_) => {
            if let Some(s) = ed.strip(c) {
                handles::quad(&u, u.crop, s.tex.id(), s.uv(0.0), (c.flip_h, c.flip_v), v, paint, tint);
            }
        }
        // the moving picture is in the player, here only its place matters
        Kind::Visual(_) | Kind::Adjust => {
            // one can look through an adjustment layer
            let adjust = c.kind == Kind::Adjust;
            let fill = if adjust { theme::ADJUST_CLIP.gamma_multiply(0.4) } else { theme::AUDIO_CLIP.gamma_multiply(0.8) };
            let q = u.corners().map(|[x, y]| v.canvas.min + vec2(x, y) * v.k);
            paint.add(egui::Shape::convex_polygon(q.to_vec(), fill, Stroke::NONE));
        }
    }
}

/// a small drawing of the canvas that shows what the click does
fn spot_tile(ui: &Ui, rect: Rect, canvas: Vec2, spot: &Spot, on: bool) -> bool {
    let r = ui.interact(rect, ui.scope_id().with(spot.name), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, crate::lang::text_in("place", spot.name)));
    let color = under(ui.painter(), rect, &r, on, theme::RAISED);
    // the canvas drawn into the upper part of the tile
    let room = Rect::from_min_max(rect.min + vec2(8.0, 6.0), rect.max - vec2(8.0, 20.0));
    let screen = Rect::from_center_size(room.center(), canvas * (room.size() / canvas).min_elem());
    let [l, t, right, b] = spot.area;
    let mut part = Rect::from_min_max(screen.lerp_inside(vec2(l, t)), screen.lerp_inside(vec2(right, b)));
    if spot.name == "Fit" {
        // borders at both sides, that is what it means
        part = part.shrink2(vec2(part.width() * 0.2, 0.0));
    }
    let paint = ui.painter();
    paint.rect_filled(part, 0.0, color);
    paint.rect_stroke(screen, 0.0, Stroke::new(1.0, color), StrokeKind::Outside);
    label(ui, rect, crate::lang::text_in("place", spot.name), color);
    r.on_hover_text(t!(spot.hint)).clicked()
}

fn label(ui: &Ui, rect: Rect, text: &str, color: Color32) {
    ui.painter().text(rect.center_bottom() - vec2(0.0, 3.0), Align2::CENTER_BOTTOM, text, theme::SMALL, color);
}

/// nine spots the clip can stand at: corners, edges and the middle
fn grid(ui: &Ui, rect: Rect, canvas: Vec2, c: &Clip, t: i64, natural: Vec2) -> Option<Vec2> {
    let b = bounds(c, t as f64, natural, canvas);
    let room = canvas - b.size();
    // a clip as large as the canvas stands at all of them, that is the middle, unless it was pushed aside
    let at = |i: usize| match room[i].abs() < 1.0 {
        true if b.min[i].abs() < 1.0 => 0.5,
        true => f32::INFINITY,
        false => b.min[i] / room[i],
    };
    let at = vec2(at(0), at(1));
    let word = rect.width() > 44.0;
    let step = vec2(rect.width() / 3.0, (rect.height() - if word { 16.0 } else { 4.0 }) / 3.0);
    let mut hit = None;
    ui.painter().rect_filled(rect, theme::ROUND, theme::RAISED);
    for i in 0..9 {
        let lean = vec2((i % 3) as f32, (i / 3) as f32) / 2.0;
        let area = Rect::from_min_size(rect.min + lean * 2.0 * step, step);
        let r = ui.interact(area, ui.scope_id().with(("spot", i)), Sense::click());
        let name = [
            t!("Top left"),
            t!("Top"),
            t!("Top right"),
            t!("Left"),
            t!("Middle"),
            t!("Right"),
            t!("Bottom left"),
            t!("Bottom"),
            t!("Bottom right"),
        ][i];
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let on = (at - lean).length() < 0.02;
        let color = if on || r.hovered() { theme::TEXT } else { theme::DIM };
        ui.painter().rect_filled(
            Rect::from_center_size(area.center() + vec2(0.0, 2.0), Vec2::splat(if on { 6.0 } else { 3.0 })),
            0.0,
            color,
        );
        if r.on_hover_text(name).clicked() {
            hit = Some(lean);
        }
    }
    if word {
        label(ui, rect, t!("Move to"), theme::DIM);
    }
    hit
}

pub fn turn(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let flipped = sel.clips().any(|c| c.flip_h || c.flip_v);
    let along = sel.clips().any(|c| c.orient);
    if group(ui, "Turn and flip", flipped || along || changed(sel, &[Param::Rotation])) {
        sel.change(ed, |c| {
            for (on, over) in [(c.flip_h, false), (c.flip_v, true)] {
                if on {
                    c.flip(over);
                }
            }
            c.params.remove(&Param::Rotation);
            c.orient = false;
        });
    }
    let all = line(ui, theme::ROW);
    let mut rest = all;
    let wide = all.width() >= 300.0;
    let id = ui.scope_id();
    let head = ed.head();
    for (sign, name, by) in [(icons::ARROW_COUNTER_CLOCKWISE, t!("Turn left"), -90.0), (icons::ARROW_CLOCKWISE, t!("Turn right"), 90.0)] {
        if icon_at(ui, take(&mut rest, 26.0), id.with(name), sign, None, name).on_hover_text(name).clicked() {
            sel.change(ed, |c| {
                let t = inside(c, head);
                let v = c.get(Param::Rotation, t as f64) + by;
                // once around is where it was
                c.anim(Param::Rotation).set(t, if v.abs() >= 360.0 { v % 360.0 } else { v });
            });
        }
    }
    let ((h, _), (v, _)) = (sel.same(|c| c.flip_h), sel.same(|c| c.flip_v));
    if icon_at(ui, take(&mut rest, 26.0), id.with("mirror"), icons::FLIP_HORIZONTAL, Some(h), "Mirror")
        .on_hover_text(t!("Mirror"))
        .clicked()
    {
        sel.change(ed, |c| {
            if c.flip_h == h {
                c.flip(false)
            }
        });
    }
    let name = t!("Upside down");
    if icon_at(ui, take(&mut rest, 26.0), id.with("over"), icons::FLIP_VERTICAL, Some(v), name).on_hover_text(name).clicked() {
        sel.change(ed, |c| {
            if c.flip_v == v {
                c.flip(true)
            }
        });
    }
    rest.min.x += if wide { 12.0 } else { 0.0 };
    let now = now(ed, sel, Param::Rotation);
    let new = dial(ui, take(&mut rest, theme::ROW), now.0 as f32).map(f64::from);
    let width = if wide { 60.0 } else { (rest.width() - 18.0 - GAP).min(60.0) };
    let field = take(&mut rest, width);
    super::drive::right_click(ed, ui, sel, field.expand2(vec2(theme::ROW, 0.0)), Param::Rotation.into());
    if let Some(v) = number(ui, field, "", now, &num(Param::Rotation)).or(new) {
        set(ed, sel, Param::Rotation, v as f32);
    }
    let side = if rest.width() >= 60.0 { 60.0 } else { 18.0 };
    keys(ed, ui, take(&mut rest, side), all, sel, &[Param::Rotation]);
    // only of use to something that moves
    let moves = |c: &Clip| [Param::X, Param::Y].iter().any(|p| c.anim_at(*p).is_some_and(|a| a.keys.len() > 1));
    if along || sel.clips().any(moves) {
        let mut on = along;
        let hint = t!("It looks where it is going, like a car or an arrow. The angle above counts on top");
        if ui.checkbox(&mut on, t!("Turn along its path")).on_hover_text(hint).changed() {
            sel.change(ed, |c| c.orient = on);
        }
    }
}

/// a wheel with a mark on it that follows the mouse around, with Shift in steps of 15 degrees
fn dial(ui: &Ui, rect: Rect, now: f32) -> Option<f32> {
    let r = ui.interact(rect, ui.scope_id().with("dial"), Sense::drag()).on_hover_and_drag_cursor(egui::CursorIcon::Grab);
    r.widget_info(|| egui::WidgetInfo::slider(true, now as f64, t!("Rotation")));
    let (c, paint) = (rect.center(), ui.painter());
    let way = Vec2::angled((now - 90.0).to_radians());
    let color = if r.hovered() || r.dragged() { theme::TEXT } else { theme::DIM };
    paint.circle(c, 10.5, theme::BACK, Stroke::new(1.0, color));
    paint.line_segment([c + way * 3.0, c + way * 10.0], Stroke::new(2.0, theme::TEXT));
    let to = r.interact_pointer_pos().filter(|_| r.dragged())?;
    let from = to - r.drag_delta();
    // the exact angle is kept, so steps do not eat slow movements
    let exact = if r.drag_started() { now } else { ui.data(|d| d.get_temp(r.id)).unwrap_or(now) };
    let exact = exact + handles::angle(c.to_vec2(), from.to_vec2(), to.to_vec2());
    ui.data_mut(|d| d.insert_temp(r.id, exact));
    r.on_hover_text(t!("Drag around to turn, with Shift in steps"));
    let v = if ui.input(|i| i.modifiers.shift) { (exact / 15.0).round() * 15.0 } else { exact };
    (v != now).then_some(v)
}

const SHAPES: [(&str, &str, Option<f32>); 5] = [
    ("Free", "Any shape", None),
    ("16:9", "Wide, for YouTube and television", Some(16.0 / 9.0)),
    ("9:16", "Tall, for phones", Some(9.0 / 16.0)),
    ("1:1", "Square", Some(1.0)),
    ("4:5", "A little higher than wide, for posts", Some(0.8)),
];

/// The crop is made in the player, where there is room to aim. Here is the switch for it and the usual shapes.
pub fn crop(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    if group(ui, "Crop", changed(sel, &CROP)) {
        reset(ed, sel, &CROP);
        ed.crop_shape = None;
    }
    let mut rest = line(ui, theme::ROW);
    let r = toggle(ui, take(&mut rest, toggle_room(ui, "Crop", 72.0)), icons::CROP, "Crop", ed.cropping);
    let one = sel.ids.len() == 1;
    let start = |ed: &mut Editor| {
        ed.cropping = one;
        // the edges are in the player only while the clip is
        if let Some(c) = sel.clips().next().filter(|c| !(c.start..c.end()).contains(&ed.head())) {
            ed.seek(c.start);
        }
    };
    if r.on_hover_text(if one {
        t!("Pull the edges in the player")
    } else {
        t!("Pulling the edges works with one clip, the shapes with all")
    })
    .clicked()
    {
        if ed.cropping { ed.cropping = false } else { start(ed) }
    }
    let rect = if rest.width() >= 200.0 { rest.with_max_x(rest.left() + rest.width().min(260.0)) } else { line(ui, theme::ROW) };
    let now = ed.crop_shape;
    let live = ed.cropping;
    if let Some(i) = choice(ui, rect, &SHAPES.map(|(name, hint, s)| (name, hint, live && s == now))) {
        ed.crop_shape = SHAPES[i].2;
        start(ed);
        if let Some(shape) = SHAPES[i].2 {
            send(ed, sel, |c, t, natural, _| {
                let natural = natural * Vec2::from(c.ratio(t as f64));
                CROP.into_iter().zip(cut(natural, shape)).collect()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip() -> Clip {
        Clip::new(1, Kind::Media(1), 0, 100)
    }
    fn at(c: &Clip, values: &Values, natural: Vec2, canvas: Vec2) -> Rect {
        let mut c = c.clone();
        values.iter().for_each(|(p, v)| c.anim(*p).set(0, *v));
        bounds(&c, 0.0, natural, canvas)
    }
    fn near(a: Rect, b: [f32; 4]) {
        let a = [a.left(), a.top(), a.right(), a.bottom()];
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.5), "{a:?} is not {b:?}");
    }

    #[test]
    fn spots_are_where_they_say() {
        // a wide video on a wide canvas, then a tall one, with the anchor somewhere else and turned by a quarter
        let canvas = vec2(1920.0, 1080.0);
        let [fit, fill, left, right, corner] = SPOTS;
        let (c, wide) = (clip(), vec2(1920.0, 1080.0));
        near(at(&c, &sent(&c, 0, wide, canvas, &left), wide, canvas), [0.0, 0.0, 960.0, 1080.0]);
        near(at(&c, &sent(&c, 0, wide, canvas, &right), wide, canvas), [960.0, 0.0, 1920.0, 1080.0]);
        near(at(&c, &sent(&c, 0, wide, canvas, &corner), wide, canvas), [1228.8, 691.2, 1843.2, 1036.8]);
        let (mut c, tall) = (clip(), vec2(607.5, 1080.0));
        c.anim(Param::AnchorX).v = 0.5;
        near(at(&c, &sent(&c, 0, tall, canvas, &fill), tall, canvas), [0.0, -1166.7, 1920.0, 2246.7]);
        c.anim(Param::Rotation).v = 90.0;
        near(at(&c, &sent(&c, 0, tall, canvas, &fill), tall, canvas), [0.0, 0.0, 1920.0, 1080.0]);
        near(at(&c, &sent(&c, 0, tall, canvas, &left), tall, canvas), [0.0, 0.0, 960.0, 1080.0]);
        // one that is stretched to a square goes there as a square
        let mut s = clip();
        (s.anim(Param::Width).v, s.anim(Param::Height).v) = (0.75, 4.0 / 3.0);
        near(at(&s, &sent(&s, 0, wide, canvas, &fit), wide, canvas), [420.0, 0.0, 1500.0, 1080.0]);
        near(at(&s, &sent(&s, 0, wide, canvas, &fill), wide, canvas), [0.0, -420.0, 1920.0, 1500.0]);
        near(at(&s, &sent(&s, 0, wide, canvas, &left), wide, canvas), [0.0, 0.0, 960.0, 1080.0]);
        // back from the half: all of the picture is there again
        for (p, v) in sent(&c, 0, tall, canvas, &left) {
            c.anim(p).v = v;
        }
        near(at(&c, &sent(&c, 0, tall, canvas, &fit), tall, canvas), [0.0, 0.0, 1920.0, 1080.0]);
    }

    #[test]
    fn a_crop_of_your_own_survives_fit() {
        let (mut c, size) = (clip(), vec2(1920.0, 1080.0));
        c.anim(Param::CropL).v = 0.3;
        let to = sent(&c, 0, size, size, &SPOTS[0]);
        assert_eq!(to.iter().find(|v| v.0 == Param::CropL).unwrap().1, 0.3);
    }
}
