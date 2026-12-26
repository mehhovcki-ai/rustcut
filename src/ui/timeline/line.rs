//! The line of a track or group under its clips: volume, pan, a send or a setting of an effect over time.
use super::{Lanes, View};
use crate::model::*;
use crate::ui::mixer;
use crate::ui::widgets::{elide, icons};
use crate::ui::{Editor, keys, theme};
use eframe::egui::{self, Align2, CursorIcon, Popup, Rect, Sense, Stroke, Ui, pos2, vec2};

pub(super) const HIGH: f32 = 46.0;

/// how much a track needs below its clips
pub(super) fn room(t: &Track) -> f32 {
    if t.shown.is_some() { HIGH } else { 0.0 }
}

/// Every line that is shown: the number of its strip, and from where to where. Groups have no clips, theirs come last.
fn places(p: &Project, l: &Lanes) -> Vec<(usize, f32)> {
    let rows = l.rows(p);
    let mut y = rows.iter().map(|r| r.bottom + room(&p.tracks[r.t])).fold(l.main, f32::max);
    let mut all: Vec<(usize, f32)> = rows.iter().filter(|r| p.tracks[r.t].shown.is_some()).map(|r| (r.t, r.bottom)).collect();
    for (i, _) in p.buses.iter().enumerate().filter(|(_, b)| b.shown.is_some()) {
        all.push((p.tracks.len() + i, y));
        y += HIGH;
    }
    all
}

/// the lower end of everything in the timeline
pub(super) fn end(p: &Project, l: &Lanes) -> f32 {
    let rows = l.rows(p).iter().map(|r| r.bottom + room(&p.tracks[r.t])).fold(l.main, f32::max);
    rows + p.buses.iter().map(room).sum::<f32>()
}

/// what is held: a key, or the whole line
#[derive(Clone, Copy, PartialEq)]
enum Held {
    Key(i64),
    All,
}

pub(super) fn show(ed: &mut Editor, v: &mut View, l: &Lanes, ui: &mut Ui) {
    for (strip, top) in places(&ed.p.clone(), l) {
        let rect = Rect::from_x_y_ranges(l.rect.x_range(), top..=top + HIGH - 1.0);
        if rect.intersects(l.rect) {
            one(ed, v, l, ui, strip, rect);
        }
    }
}

fn one(ed: &mut Editor, v: &mut View, l: &Lanes, ui: &mut Ui, strip: usize, rect: Rect) {
    let p = ed.p.clone();
    let Some((t, lane)) = p.strip(strip).and_then(|t| Some((t, t.shown?))) else { return };
    let (Some(of), Some(a)) = (t.lane_value(lane), t.lane(lane)) else { return };
    let inner = rect.shrink2(vec2(0.0, 5.0));
    let y = |v: f32| inner.bottom() - of.height(v).clamp(0.0, 1.0) * inner.height();
    let paint = ui.painter().with_clip_rect(l.rect.intersect(rect));
    paint.rect_filled(rect, 0.0, theme::PANEL.gamma_multiply(0.5));
    // 0 dB, the middle, or the start value
    paint.hline(rect.x_range(), y(of.default[0]), Stroke::new(1.0, theme::RAISED));

    let id = egui::Id::unique(("line", strip));
    let r = ui.interact(rect.intersect(l.rect), id, if t.lock { Sense::HOVER } else { Sense::CLICK | Sense::DRAG });
    let hit = |at: egui::Pos2| {
        let key = a.keys.iter().find(|k| pos2(l.x(k.t), y(k.v)).distance(at) <= 8.0);
        let near = (y(t.value(lane, l.frame(at.x))) - at.y).abs() <= 6.0;
        key.map(|k| Held::Key(k.t)).or(near.then_some(Held::All))
    };
    let under = r.hover_pos().filter(|_| !t.lock).and_then(hit);
    let held: Option<(Held, egui::Pos2)> = ui.data(|d| d.get_temp(id)).flatten();
    let alt = ui.input(|i| i.modifiers.alt);
    if let Some(at) = ui.input(|i| i.pointer.press_origin()).filter(|_| r.drag_started()) {
        ui.data_mut(|d| d.insert_temp(id, hit(at).filter(|_| !alt).map(|h| (h, at))));
    } else if let (true, Some((held, from)), Some(to)) = (r.dragged(), held, r.interact_pointer_pos()) {
        let fine = if ui.input(|i| i.modifiers.shift) { 0.2 } else { 1.0 };
        let up = (from.y - to.y) / inner.height() * fine;
        let over = ((to.x - from.x) / l.scale).round() as i64;
        let moved = |v: f32| {
            let h = of.height(v) + up;
            // the start value is easy to find again
            let one = (h - of.height(of.default[0])).abs() < 0.04 && fine == 1.0;
            if one { of.default[0] } else { of.from_height(h) }
        };
        ed.redo_drag(|p| {
            let Some(t) = p.strip_mut(strip) else { return };
            let plain = t.plain(lane);
            let Some(a) = t.lane_mut(lane) else { return };
            match held {
                Held::All if a.keys.is_empty() => t.hold(lane, moved(plain)),
                Held::All => a.keys.iter_mut().for_each(|k| k.v = moved(k.v)),
                Held::Key(at) => {
                    let Some(i) = a.keys.iter().position(|k| k.t == at) else { return };
                    // between its neighbours
                    let low = if i > 0 { a.keys[i - 1].t + 1 } else { 0 };
                    let high = a.keys.get(i + 1).map_or(i64::MAX, |k| k.t - 1);
                    a.keys[i].t = (at + over).clamp(low, high.max(low));
                    a.keys[i].v = moved(a.keys[i].v);
                }
            }
        });
        let now = ed.p.strip(strip).map_or(0.0, |t| t.value(lane, l.frame(to.x)));
        v.note = Some(of.text(now));
    } else if r.drag_stopped() {
        ui.data_mut(|d| d.insert_temp(id, None::<(Held, egui::Pos2)>));
    }
    let at = r.interact_pointer_pos();
    if let Some(at) = at.filter(|_| (r.clicked() && alt) || r.double_clicked()) {
        let f = l.frame(at.x).round().max(0.0) as i64;
        let to = if r.double_clicked() { of.from_height((inner.bottom() - at.y) / inner.height()) } else { t.value(lane, f as f64) };
        let ease = if of.scale == Scale::Fader || a.keys.len() > 1 { Ease::Linear } else { Ease::InOut };
        if let Some(a) = ed.edit().strip_mut(strip).and_then(|t| t.lane_mut(lane)) {
            match under {
                Some(Held::Key(k)) => a.keys.retain(|x| x.t != k),
                _ => {
                    a.key(f, to);
                    a.keys.iter_mut().filter(|k| k.t == f).for_each(|k| k.ease = ease);
                }
            }
        }
    }
    match under {
        Some(Held::All) if alt => ui.set_cursor_icon(CursorIcon::Copy),
        Some(Held::Key(_)) => ui.set_cursor_icon(CursorIcon::Move),
        Some(_) => ui.set_cursor_icon(CursorIcon::ResizeVertical),
        None => {}
    }

    let p = ed.p.clone();
    let Some(t) = p.strip(strip) else { return };
    let n = (rect.width() / 3.0).ceil() as usize;
    let at = |i: usize| rect.left() + i as f32 * 3.0;
    let width = if under.is_some() || held.is_some() { 2.0 } else { 1.5 };
    let points = (0..=n).map(|i| pos2(at(i), y(t.value(lane, l.frame(at(i)))))).collect();
    let keys = t.lane(lane).map_or(&[][..], |a| &a.keys);
    paint.line(points, Stroke::new(width, if keys.is_empty() { theme::DIM } else { theme::KEY }));
    for k in keys {
        paint.circle(pos2(l.x(k.t), y(k.v)), 4.0, theme::KEY, Stroke::new(1.0, theme::BACK));
    }
    // what is being recorded right now
    for live in ed.mixer.live.iter().filter(|x| x.strip == strip && x.lane == lane) {
        paint.line(live.points.iter().map(|(t, v)| pos2(l.x(*t), y(*v))).collect(), Stroke::new(2.0, theme::BAD));
    }
    if held.is_none() && under.is_some() {
        r.on_hover_text_at_pointer(tf!("Drag it. A double click or {}+click adds a key or takes it away", keys::ALT));
    }
}

/// the name of each line left of it, a click chooses another one
pub(super) fn heads(ed: &mut Editor, l: &Lanes, ui: &mut Ui, area: Rect) {
    for (strip, top) in places(&ed.p.clone(), l) {
        let rect = Rect::from_x_y_ranges(area.x_range(), top..=top + HIGH - 1.0);
        if !rect.intersects(area) {
            continue;
        }
        let p = ed.p.clone();
        let Some((t, lane)) = p.strip(strip).and_then(|t| Some((t, t.shown?))) else { continue };
        let r = ui.interact(rect.intersect(area), egui::Id::unique(("line name", strip)), Sense::click());
        let name = t.lane_name(&p, lane);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &name));
        let color = if r.hovered() { theme::TEXT } else { theme::DIM };
        let paint = ui.painter().with_clip_rect(area);
        // a long name says the setting, the effect is in the tooltip
        let short = name.rsplit(": ").next().unwrap_or(&name);
        let bus = strip >= p.tracks.len();
        let mid = rect.center().y - if bus { 7.0 } else { 0.0 };
        elide(&paint, pos2(rect.left() + 8.0, mid), rect.width() - 24.0, short, theme::SMALL, color);
        if bus {
            elide(&paint, pos2(rect.left() + 8.0, mid + 14.0), rect.width() - 24.0, &crate::lang::given(&t.name), theme::SMALL, theme::DIM);
        }
        icons::paint(&paint, pos2(rect.right() - 10.0, mid), icons::CARET_DOWN, 12.0, color, false);
        let value = t.lane_value(lane).map_or(String::new(), |of| of.text(ed.strip_value(strip, lane)));
        paint.text(
            pos2(rect.left() + 8.0, rect.bottom() - 3.0),
            Align2::LEFT_BOTTOM,
            if bus { String::new() } else { value },
            theme::SMALL,
            theme::DIM,
        );
        Popup::menu(&r).show(|ui| {
            ui.set_min_width(180.0);
            mixer::lines(ed, ui, strip);
        });
        r.on_hover_text(tf!("{name}. Click to show another line"));
    }
}
