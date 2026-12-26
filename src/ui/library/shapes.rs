//! Shapes, the pen, and drawing by hand.
use crate::model::*;
use crate::render::shape_picture;
use crate::ui::preview::draw::{Brush, Tool};
use crate::ui::widgets::{CARD_NAME, Card, chip, choice, empty, grid, icons, ring, toggle};
use crate::ui::{Editor, inspector::row, theme};
use eframe::egui::{Color32, ColorImage, Painter, Rect, Sense, Stroke, StrokeKind, TextEdit, TextureHandle, Ui, pos2, vec2};
use std::collections::HashMap;

const CARD: (u32, u32) = (320, 180);

/// A click adds a shape, the pencil takes it into the hand, then it is drawn in the player. Where a click only selects, it does
/// that too.
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let id = ui.scope_id().with("find");
    let mut word: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let wide = ui.available_width() - 4.0;
    ui.add_sized([wide, theme::ROW], TextEdit::singleline(&mut word).hint_text(t!("Search arrow, circle, bubble, star")));
    ui.add_space(4.0);
    let all: Vec<&'static ShapePreset> = SHAPE_PRESETS.iter().filter(|p| p.found(&word)).collect();
    let pen = crate::lang::fits(&word, &["Pen", "path free form own points line curve shape"]);
    ui.data_mut(|d| d.insert_temp(id, word));
    if all.is_empty() && !pen {
        let area = ui.available_rect_before_wrap();
        return empty(ui, area, "", "No shape with that name", "Try another word, such as arrow or box, or draw it with the pen");
    }
    let mut add = None;
    grid(ui, all.len() + pen as usize, 88.0, |w| (w * 9.0 / 16.0).round() + CARD_NAME, &mut |ui, i, rect| {
        let Some(&what) = (if pen { i.checked_sub(1).map(|i| &all[i]) } else { all.get(i) }) else { return own(ed, ui, rect) };
        let card = Card::new(ui, rect, t!(what.name));
        let tex = picture(ed, ui, what, card.over);
        let draw = |paint: &Painter, r: Rect| {
            paint.rect_filled(r, theme::ROUND, theme::LINE);
            paint.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        };
        draw(ui.painter(), card.pic);
        let on = matches!(ed.draw.tool, Some(Tool::Shape(s)) if s.name == what.name);
        let one = ed.settings.one_click;
        let added = card.plus(ui, one, "Add in the middle at the playhead");
        let corner = Rect::from_min_size(card.pic.max - vec2(52.0, 26.0), vec2(22.0, 22.0));
        let pencil = card.over
            && chip(ui, ui.painter(), corner, card.r.id.with("draw"), icons::PENCIL_SIMPLE)
                .on_hover_text(t!("Draw it in the player, where and as large as you want it"))
                .clicked();
        if added {
            add = Some(what);
        } else if pencil || !one && card.r.clicked() {
            ed.draw.tool = (!on).then_some(Tool::Shape(what));
        }
        if on {
            ring(ui.painter(), card.pic, true);
        }
        card.drag(ui, (TrackKind::Video, what.clip(ed.p.fps)), t!(what.name), draw);
    });
    if let Some(what) = add {
        put(ed, what.clip(ed.p.fps));
    }
}

/// onto the video at the playhead, where all of it is seen at once
pub fn put(ed: &mut Editor, mut c: Clip) {
    let head = ed.head();
    let p = ed.edit();
    (c.id, c.start) = (p.id(), head);
    let id = c.id;
    p.place_on_top(c);
    ed.draw.tool = None;
    ed.sel = [id].into();
    ed.draw.put(id, head);
}

/// the pen
fn own(ed: &mut Editor, ui: &mut Ui, rect: Rect) {
    let card = Card::new(ui, rect, t!("Pen"));
    let on = matches!(ed.draw.tool, Some(Tool::Pen));
    ui.painter().rect_filled(card.pic, theme::ROUND, theme::LINE);
    icons::paint(ui.painter(), card.pic.center(), icons::PEN_NIB, 26.0, theme::TEXT, on);
    if on || card.over {
        ring(ui.painter(), card.pic, on);
    }
    if card.r.on_hover_text(t!("Any shape or line, point by point in the player")).clicked() {
        ed.draw.tool = (!on).then_some(Tool::Pen);
    }
}

/// Pictures of the shapes. Under the mouse a card draws itself again and again.
pub fn picture(ed: &Editor, ui: &Ui, what: &'static ShapePreset, over: bool) -> TextureHandle {
    let id = ui.scope_id().with("pictures");
    let mut all: HashMap<&'static str, TextureHandle> = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let c = what.clip(Fps { num: 30, den: 1 });
    let since = id.with(what.name);
    let make = |t: f64| {
        let f = shape_picture(&c, t, CARD, true);
        ColorImage::from_rgba_premultiplied([f.w as usize, f.h as usize], &f.data)
    };
    if over {
        let now = ui.input(|i| i.time);
        let from: f64 = ui.data_mut(|d| *d.get_temp_mut_or(since, now));
        // it stands a second before it begins again
        let t = ((now - from) * 30.0) % (c.drawn_in().unwrap_or(0) as f64 + 36.0);
        ui.ctx().request_repaint();
        let mut tex = all.get("").cloned().unwrap_or_else(|| ui.ctx().load_texture("moving shape", make(t), Default::default()));
        tex.set(make(t), Default::default());
        all.insert("", tex.clone());
        ui.data_mut(|d| d.insert_temp(id, all));
        return tex;
    }
    ui.data_mut(|d| d.remove_temp::<f64>(since));
    let _ = ed;
    if let Some(tex) = all.get(what.name) {
        return tex.clone();
    }
    let tex = ui.ctx().load_texture("shape", make(149.0), Default::default());
    all.insert(what.name, tex.clone());
    ui.data_mut(|d| d.insert_temp(id, all));
    tex
}

/// drawing by hand
pub fn draw(ed: &mut Editor, ui: &mut Ui) {
    let on = ed.draw.brushing();
    let rect = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, theme::BAR), Sense::hover()).0;
    let word = if on { t!("Drawing, Escape to stop") } else { t!("Draw on the video") };
    if toggle(ui, rect, icons::PENCIL_SIMPLE, word, on).clicked() {
        ed.draw.tool = (!on).then_some(Tool::Brush);
    }
    ui.add_space(8.0);
    brushes(ed, ui);
    ui.add_space(8.0);
    ui.weak(t!("All lines go onto one clip as long as it is at the playhead. In the details it can draw itself."));
}

const BRUSHES: [(Brush, &str, &str); 4] = [
    (Brush::Pen, icons::PENCIL_SIMPLE, "Pen"),
    (Brush::Marker, icons::PAINT_BRUSH, "Marker"),
    (Brush::Highlighter, icons::HIGHLIGHTER, "Highlighter"),
    (Brush::Eraser, icons::ERASER, "Eraser"),
];

const COLOURS: [[u8; 3]; 10] = [
    [255, 59, 48],
    [255, 149, 0],
    [255, 214, 10],
    [52, 199, 89],
    [0, 199, 190],
    [10, 132, 255],
    [175, 82, 222],
    [255, 45, 85],
    [255, 255, 255],
    [28, 28, 30],
];

/// which brush, how thick and which colour
pub fn brushes(ed: &mut Editor, ui: &mut Ui) {
    let area = row::line(ui, theme::BAR);
    let area = area.with_max_x(area.left() + area.width().min(320.0));
    if let Some(i) = choice(ui, area, &BRUSHES.map(|(b, sign, name)| (sign, name, b == ed.draw.brush))) {
        ed.draw.brush = BRUSHES[i].0;
        // whoever takes a brush wants to draw
        ed.draw.tool = Some(Tool::Brush);
    }
    ui.add_space(4.0);
    let num = row::Num { min: 0.1, max: 50.0, slide: (0.2, 20.0), log: true, step: 0.05, decimals: 1, unit: "%" };
    let wide = ed.draw.style().width as f64 * 100.0;
    if let Some(v) = row::plain(ui, "Width", ((wide * 100.0).round() / 100.0, false), &num, 1.0) {
        ed.draw.style().width = (v / 100.0) as f32;
    }
    if ed.draw.brush == Brush::Eraser {
        return;
    }
    let mut row = row::Row::new(ui, "Colour");
    let now = ed.draw.style().colour;
    if let Some(c) = row.color(row.control.with_max_x(row.control.left() + 48.0), now) {
        ed.draw.style().colour = c;
    }
    let all = row::line(ui, 26.0);
    let w = (all.width() / COLOURS.len() as f32).min(28.0);
    for (i, [r, g, b]) in COLOURS.into_iter().enumerate() {
        let rect = Rect::from_min_size(all.min + vec2(i as f32 * w, 0.0), vec2(w, 26.0)).shrink(3.0);
        let hit = ui.interact(rect, ui.scope_id().with(("colour", i)), Sense::click());
        let line = if now[..3] == [r, g, b] { Stroke::new(2.0, theme::TEXT) } else { Stroke::new(1.0, theme::LINE) };
        ui.painter().rect(rect, theme::ROUND, theme::rgb([r, g, b]), line, StrokeKind::Outside);
        if hit.clicked() {
            // how much one sees through it stays
            ed.draw.style().colour = [r, g, b, now[3]];
        }
    }
}
