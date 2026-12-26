//! The clip as a strip, its pictures or its sound, with the fades on its corners and the line of its volume.
use super::Sel;
use super::row::{GAP, Num, inside, line, number, seconds, take};
use crate::audio::Heard;
use crate::model::*;
use crate::ui::timeline::{Level, thumbs, wave};
use crate::ui::{Editor, keys, theme};
use eframe::egui::{self, CursorIcon, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

/// what of the volume is dragged: all of it, or one key
#[derive(Clone, Copy, PartialEq)]
enum Held {
    Line,
    Key(i64),
}

/// The pictures of the clip between the lengths of its fades.
pub fn picture(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let mut all = line(ui, 44.0);
    all.max.x = all.right().min(all.left() + 420.0);
    let w = if all.width() < 300.0 { 48.0 } else { 58.0 };
    let field = |rect: Rect| Rect::from_center_size(rect.center(), vec2(w, theme::ROW));
    let left = take(&mut all, w);
    let right = all.with_min_x(all.right() - w);
    all.max.x -= w + GAP;
    let c = sel.clips().next().unwrap().clone();
    let paint = ui.painter_at(all);
    paint.rect_filled(
        all,
        0.0,
        theme::body(match c.kind {
            Kind::Text(_) => theme::TEXT_CLIP,
            Kind::Visual(_) => theme::AUDIO_CLIP,
            Kind::Controller | Kind::Camera(_) | Kind::Light(_) => theme::CONTROLLER,
            Kind::Material(_) | Kind::Shape(_) => theme::MATERIAL_CLIP,
            Kind::Adjust => theme::ADJUST_CLIP,
            Kind::Media(_) => theme::VIDEO_CLIP,
        }),
    );
    let scale = all.width() / c.len as f32;
    if let Some(s) = ed.strip(&c) {
        thumbs(&paint, &c, s, all, all.x_range(), scale, ed.p.fps);
    }
    corners(ed, ui, &paint, all, sel, &c);
    length(ed, ui, field(left), sel, true);
    length(ed, ui, field(right), sel, false);
}

/// How long a fade is, as a number.
pub fn length(ed: &mut Editor, ui: &mut Ui, rect: Rect, sel: &Sel, start: bool) {
    let fps = sel.p.fps;
    let longest = fps.secs(sel.clips().map(|c| c.len).max().unwrap_or(1));
    let n = Num { min: 0.0, max: longest, slide: (0.0, longest), log: false, step: 0.02, decimals: 2, unit: " s" };
    let now = seconds(sel.same(|c| if start { c.fade_in } else { c.fade_out }), fps);
    if let Some(s) = number(ui, rect, "", now, &n) {
        fade(ed, sel, start, (s * fps.f64()).round() as i64);
    }
}

fn fade(ed: &mut Editor, sel: &Sel, start: bool, frames: i64) {
    sel.change(ed, |c| {
        let len = frames.clamp(0, c.len);
        if start { c.fade_in = len } else { c.fade_out = len }
    });
}

/// The two upper corners of `rect`, dragged inwards they make the clip come and go slowly.
fn corners(ed: &mut Editor, ui: &mut Ui, paint: &Painter, rect: Rect, sel: &Sel, c: &Clip) {
    let scale = rect.width() / c.len as f32;
    for (start, len) in [(true, c.fade_in), (false, c.fade_out)] {
        let edge = if start { rect.left() } else { rect.right() };
        let x = if start { edge + len as f32 * scale } else { edge - len as f32 * scale };
        if len > 0 {
            let (low, high) = (pos2(edge, rect.bottom()), pos2(x, rect.top()));
            let shade = theme::BACK.gamma_multiply(0.7);
            paint.add(Shape::convex_polygon(vec![low, pos2(edge, rect.top()), high], shade, Stroke::NONE));
            paint.line_segment([low, high], Stroke::new(1.5, theme::TEXT));
        }
        // inside the strip also without a fade, so it can be seen and held
        let at = pos2(x.clamp(rect.left() + 6.0, rect.right() - 6.0), rect.top() + 6.0);
        let name = if start { t!("Fade in") } else { t!("Fade out") };
        let r = ui.interact(Rect::from_center_size(at, vec2(18.0, 18.0)), ui.scope_id().with(name), Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::slider(true, ed.p.fps.secs(len), name));
        let r = r.on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
        handle(paint, at, &r);
        if let Some(to) = r.interact_pointer_pos().filter(|_| r.dragged()) {
            let way = if start { to.x - rect.left() } else { rect.right() - to.x };
            fade(ed, sel, start, (way / scale).round() as i64);
        } else if r.double_clicked() {
            fade(ed, sel, start, 0);
        }
        r.on_hover_text(tf!("{name}: drag the corner. Double click takes it away"));
    }
}

fn handle(paint: &Painter, at: Pos2, r: &Response) {
    let size = if r.hovered() || r.dragged() { 10.0 } else { 8.0 };
    paint.rect(Rect::from_center_size(at, vec2(size, size)), 1.0, theme::TEXT, Stroke::new(1.0, theme::BACK), StrokeKind::Outside);
}

/// The sound of the clip, large enough to aim: its line is the volume, its corners are the fades.
pub fn sound(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let rect = line(ui, 84.0);
    let r = ui.interact(rect, ui.scope_id().with("sound"), Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, t!("Volume line")));
    let c = sel.clips().next().unwrap().clone();
    let scale = rect.width() / c.len as f32;
    let inner = rect.shrink2(vec2(0.0, 6.0));
    let y = |v: f32| inner.bottom() - Level::share(Param::Volume, v) * inner.height();
    let x = |t: f64| rect.left() + t as f32 * scale;

    let hit = |at: Pos2| {
        let a = c.params.get(&Param::Volume);
        let key = a.and_then(|a| a.keys.iter().find(|k| pos2(x(k.t as f64), y(k.v)).distance(at) <= 8.0));
        let t = ((at.x - rect.left()) / scale) as f64;
        let near = (y(c.get(Param::Volume, t)) - at.y).abs() <= 6.0;
        key.map(|k| Held::Key(k.t)).or(near.then_some(Held::Line))
    };
    let alt = ui.input(|i| i.modifiers.alt);
    let under = r.hover_pos().and_then(hit);
    let held: Option<(Held, f32)> = ui.data(|d| d.get_temp(r.id)).flatten();
    if let Some(at) = ui.input(|i| i.pointer.press_origin()).filter(|_| r.drag_started()) {
        ui.data_mut(|d| d.insert_temp(r.id, hit(at).filter(|_| !alt).map(|h| (h, at.y))));
    } else if let (true, Some((held, from)), Some(to)) = (r.dragged(), held, r.interact_pointer_pos()) {
        let to_value = |v: f32| {
            let at = y(v) + to.y - from;
            // 100% is easy to find again
            let one = (at - y(1.0)).abs() < 4.0 && !ui.input(|i| i.modifiers.shift);
            if one { 1.0 } else { Level::at_share(Param::Volume, (inner.bottom() - at) / inner.height()) }
        };
        let ids = sel.ids.clone();
        ed.redo_drag(|p| {
            for id in &ids {
                let Some(a) = p.clip_mut(*id).map(|c| c.anim(Param::Volume)) else { continue };
                match held {
                    Held::Line => {
                        a.v = to_value(a.v);
                        a.keys.iter_mut().for_each(|k| k.v = to_value(k.v));
                    }
                    Held::Key(t) => a.keys.iter_mut().filter(|k| k.t == t).for_each(|k| k.v = to_value(k.v)),
                }
            }
        });
    } else if r.drag_stopped() {
        ui.data_mut(|d| d.insert_temp(r.id, None::<(Held, f32)>));
    }
    if r.clicked()
        && let Some(at) = r.interact_pointer_pos()
    {
        let t = (((at.x - rect.left()) / scale) as i64).clamp(0, c.len - 1);
        match under.filter(|_| alt) {
            Some(Held::Key(k)) => sel.change(ed, |c| c.anim(Param::Volume).keys.retain(|x| x.t != k)),
            Some(Held::Line) => sel.change(ed, |c| {
                let v = c.get(Param::Volume, t as f64);
                c.anim(Param::Volume).key(t, v);
            }),
            None => ed.seek(c.start + t),
        }
    }
    match under {
        Some(Held::Line) if alt => ui.set_cursor_icon(CursorIcon::Copy),
        Some(_) => ui.set_cursor_icon(CursorIcon::ResizeVertical),
        None => {}
    }

    let paint = ui.painter_at(rect);
    paint.rect_filled(rect, theme::ROUND, theme::body(theme::AUDIO_CLIP));
    let Some(c) = ed.p.clip(c.id).cloned() else { return };
    if let Some(m) = ed.p.media_of(&c) {
        match ed.bank.get(&ed.p, m, Heard::by(&c)) {
            Some(pcm) => wave(&paint, &c, &pcm, inner, rect.x_range(), scale, ed.p.fps),
            None if ed.bank.error(m, Heard::by(&c)).is_none() => {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
            }
            None => {}
        }
    }
    let n = (rect.width() / 3.0).ceil() as usize;
    let at = |i: usize| c.len as f64 * i as f64 / n as f64;
    let color = if c.muted { theme::DIM } else { theme::TEXT };
    let width = if under.is_some() || held.is_some() { 2.0 } else { 1.5 };
    paint.line((0..=n).map(|i| pos2(x(at(i)), y(c.get(Param::Volume, at(i))))).collect(), Stroke::new(width, color));
    for k in c.params.get(&Param::Volume).iter().flat_map(|a| &a.keys) {
        paint.circle(pos2(x(k.t as f64), y(k.v)), 4.0, theme::KEY, Stroke::new(1.0, theme::BACK));
    }
    if (c.start..c.end()).contains(&ed.head()) {
        paint.vline(x(inside(&c, ed.head()) as f64), rect.y_range(), Stroke::new(1.5, theme::accent()));
    }
    corners(ed, ui, &paint, rect, sel, &c);
    if under.is_some() && held.is_none() {
        r.on_hover_text_at_pointer(tf!("Drag it to change the volume. {}+click adds a key or takes it away", keys::ALT));
    }
}
