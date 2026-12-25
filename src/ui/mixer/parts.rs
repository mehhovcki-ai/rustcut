//! The small controls a strip is made of. Each returns the new value only when the mouse changed it.
use crate::audio::Reading;
use crate::model::*;
use crate::ui::theme;
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{Align2, Color32, CursorIcon, DragValue, FontId, Rect, Response, Role, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};
use std::time::Instant;

/// where a level sits on faders and meters: much room around 0 dB, little for the quiet end
const SCALE: [(f32, f32); 8] =
    [(-72.0, 0.0), (-60.0, 0.05), (-40.0, 0.17), (-30.0, 0.29), (-20.0, 0.44), (-10.0, 0.62), (0.0, 0.82), (12.0, 1.0)];
/// below this a fader is closed
const FLOOR: f32 = SCALE[0].0;

fn between(x: f32, from: impl Fn((f32, f32)) -> (f32, f32)) -> f32 {
    let mut out = from(SCALE[0]).1;
    for w in SCALE.windows(2) {
        let ((a, u), (b, v)) = (from(w[0]), from(w[1]));
        out += (v - u) * ((x - a) / (b - a)).clamp(0.0, 1.0);
    }
    out
}
pub fn place(db: f32) -> f32 {
    between(db, |s| s)
}
fn level(place: f32) -> f32 {
    between(place, |(db, p)| (p, db))
}

pub fn title(ui: &Ui, rect: Rect, text: &str, color: Color32) {
    let mut job = LayoutJob::simple_singleline(text.into(), FontId::proportional(11.5), color);
    job.wrap = TextWrapping::truncate_at_width(rect.width());
    let g = ui.painter().layout_job(job);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, color);
    ui.interact(rect, ui.scope_id().with("title"), Sense::hover()).on_hover_text(text);
}

/// a button that stays pressed
pub fn toggle(ui: &Ui, rect: Rect, text: &str, on: bool, color: Color32, hint: &str) -> Response {
    let name = hint.split(':').next().unwrap_or(text);
    let r = ui.interact(rect, ui.scope_id().with(name), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, name));
    let (back, fore) = match (on, r.hovered()) {
        (true, _) => (color, theme::BACK),
        (false, true) => (theme::LINE, theme::TEXT),
        _ => (theme::RAISED, theme::TEXT),
    };
    ui.painter().rect_filled(rect, 3.0, back);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(11.5), fore);
    r.on_hover_text(hint)
}

/// Follow the mouse from where the handle was taken, so it never jumps to the mouse. Shift is finer.
fn pull(ui: &Ui, r: &Response, now: f32, step: f32) -> Option<f32> {
    if r.drag_started() {
        ui.data_mut(|d| d.insert_temp(r.id, now));
    }
    if !r.dragged() || step == 0.0 {
        return None;
    }
    let fine = if ui.input(|i| i.modifiers.shift) { 0.2 } else { 1.0 };
    let to = ui.data(|d| d.get_temp::<f32>(r.id)).unwrap_or(now) + step * fine;
    // how far outside it went is kept, the handle waits for the mouse to come back
    ui.data_mut(|d| d.insert_temp(r.id, to));
    Some(to)
}

fn small_number(ui: &mut Ui, rect: Rect, number: DragValue) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(2.0, 1.0);
        ui.style_mut().override_font_id = Some(FontId::proportional(11.0));
        ui.put(rect, number.update_while_editing(false))
    })
    .inner
}

/// -1 to 1, a slider and the number
pub fn pan(ui: &mut Ui, rect: Rect, now: f32) -> Option<f32> {
    let (slide, text) = (rect.with_max_x(rect.right() - 36.0), rect.with_min_x(rect.right() - 32.0));
    let r = ui.interact(slide, ui.scope_id().with("pan"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
    r.widget_info(|| WidgetInfo::slider(true, now as f64, "Pan"));
    let paint = ui.painter();
    let x = |v: f32| slide.center().x + v * (slide.width() / 2.0 - 3.0);
    let bar = Rect::from_x_y_ranges(slide.x_range(), slide.center().y - 1.5..=slide.center().y + 1.5);
    paint.rect_filled(bar, 1.5, theme::RAISED);
    paint.vline(x(0.0), slide.center().y - 5.0..=slide.center().y + 5.0, Stroke::new(1.0, theme::DIM));
    paint.hline(x(0.0).min(x(now))..=x(0.0).max(x(now)), slide.center().y, Stroke::new(3.0, theme::DIM));
    let handle = Rect::from_center_size(pos2(x(now), slide.center().y), vec2(6.0, 14.0));
    paint.rect_filled(handle, 2.0, if r.hovered() || r.dragged() { Color32::WHITE } else { theme::TEXT });

    let mut new = pull(ui, &r, now, r.drag_delta().x / (slide.width() / 2.0 - 3.0)).map(|v| {
        // the middle holds on a little, unless Shift asks for exact work
        if v.abs() < 0.05 && !ui.input(|i| i.modifiers.shift) { 0.0 } else { v }
    });
    if r.double_clicked() {
        new = Some(0.0);
    }
    r.on_hover_text(super::pan_text(now));
    let mut v = now as f64 * 100.0;
    let show = |v: f64, _: std::ops::RangeInclusive<usize>| match v.round() as i64 {
        0 => "C".into(),
        v if v < 0 => format!("L{}", -v),
        v => format!("R{v}"),
    };
    let read = |s: &str| {
        let s = s.trim().to_lowercase();
        match s.chars().next()? {
            'c' => Some(0.0),
            'l' => s[1..].trim().parse::<f64>().ok().map(|v| -v),
            'r' => s[1..].trim().parse().ok(),
            _ => s.parse().ok(),
        }
    };
    let number = DragValue::new(&mut v).range(-100.0..=100.0).speed(0.5).custom_formatter(show).custom_parser(read);
    if small_number(ui, text, number).changed() {
        new = Some(v as f32 / 100.0);
    }
    new.map(|v| v.clamp(-1.0, 1.0)).filter(|v| *v != now)
}

/// the volume as a number that can be dragged and typed
pub fn decibels(ui: &mut Ui, rect: Rect, now: f32) -> Option<f32> {
    let mut v = to_db(now).max(FLOOR) as f64;
    let show = |v: f64, _: std::ops::RangeInclusive<usize>| if v <= FLOOR as f64 { "-inf dB".into() } else { format!("{:.1} dB", v + 0.0) };
    let read = |s: &str| {
        let s = s.to_lowercase().replace("db", "").replace(',', ".");
        if s.contains("inf") { Some(FLOOR as f64) } else { s.trim().parse().ok().filter(|v: &f64| v.is_finite()) }
    };
    let number = DragValue::new(&mut v).range(FLOOR as f64..=12.0).speed(0.1).custom_formatter(show).custom_parser(read);
    small_number(ui, rect, number).on_hover_text("Click to type, drag to change").changed().then_some(volume(v as f32)).filter(|v| *v != now)
}

fn volume(db: f32) -> f32 {
    if db <= FLOOR { 0.0 } else { from_db(db).min(LOUDEST) }
}

fn color(db: f32) -> Color32 {
    if db > -3.0 {
        theme::BAD
    } else if db > -12.0 {
        theme::KEY
    } else {
        theme::GOOD
    }
}

/// Fader with its scale and the meter on the right.
pub fn fader(ui: &mut Ui, rect: Rect, needle: Option<&mut Needle>, now: f32, name: &str) -> Option<f32> {
    let meter = rect.with_min_x(rect.right() - 13.0);
    let slide = rect.with_max_x(meter.left() - 5.0);
    let run = rect.y_range().shrink(8.0); // half a handle
    let y = |db: f32| run.max - place(db) * run.span();
    let groove = slide.right() - 16.0;
    let paint = ui.painter().clone();

    // unity first, then every mark that has room
    let mut taken: Vec<f32> = vec![];
    for db in [0.0f32, 12.0, -10.0, -20.0, -30.0, -40.0, -60.0, 6.0, -5.0, -50.0] {
        let at = y(db);
        if taken.iter().any(|t| (t - at).abs() < 11.0) {
            continue;
        }
        taken.push(at);
        let tone = if db == 0.0 { theme::TEXT } else { theme::DIM };
        let text = if db > 0.0 { format!("+{db}") } else { format!("{db}") };
        paint.text(pos2(groove - 18.0, at), Align2::RIGHT_CENTER, text, FontId::proportional(9.5), tone);
        paint.hline(groove - 15.0..=groove - 11.0, at, Stroke::new(1.0, tone));
    }
    paint.rect_filled(Rect::from_x_y_ranges(groove - 1.5..=groove + 1.5, run), 1.5, theme::RAISED);
    paint.hline(groove - 11.0..=groove + 11.0, y(0.0), Stroke::new(1.0, theme::DIM));

    let r = ui.interact(slide, ui.scope_id().with("fader"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeVertical);
    let db = to_db(now);
    r.widget_info(|| WidgetInfo::slider(true, db as f64, format!("Volume of {name}")));
    let mut new = pull(ui, &r, place(db), -r.drag_delta().y / run.span()).map(|p| volume(level(p)));
    if r.double_clicked() {
        new = Some(1.0);
    }
    let handle = Rect::from_center_size(pos2(groove, y(db)), vec2(24.0, 14.0));
    paint.rect_filled(handle, 2.0, if r.hovered() || r.dragged() { Color32::WHITE } else { theme::TEXT });
    paint.hline(handle.x_range().shrink(3.0), handle.center().y, Stroke::new(1.5, theme::BACK));
    r.on_hover_text("Drag, with Shift finer. Double click: 0 dB");

    let Some(n) = needle else { return new.filter(|v| *v != now) };
    let light = Rect::from_min_size(meter.min, vec2(meter.width(), 5.0));
    paint.rect_filled(light, 1.0, if n.clipped { theme::BAD } else { theme::RAISED });
    let clip = ui.interact(light.expand(4.0), ui.scope_id().with("clip"), Sense::click());
    if clip.on_hover_text(if n.clipped { "It got over 0 dB. Click to reset" } else { "Lights up over 0 dB" }).clicked() {
        *n = Needle::default();
    }
    for c in 0..2 {
        let bar = Rect::from_min_max(pos2(meter.left() + 7.0 * c as f32, run.min), pos2(meter.left() + 7.0 * c as f32 + 6.0, run.max));
        paint.rect_filled(bar, 0.0, theme::RAISED);
        for (from, to) in [(FLOOR, -12.0), (-12.0, -3.0), (-3.0, 12.0)] {
            let top = n.now[c].min(to);
            if top > from {
                paint.rect_filled(Rect::from_x_y_ranges(bar.x_range(), y(top)..=y(from)), 0.0, color(to));
            }
        }
        if n.top[c] > FLOOR {
            paint.hline(bar.x_range(), y(n.top[c]), Stroke::new(1.5, color(n.top[c])));
        }
        paint.hline(bar.x_range(), y(0.0), Stroke::new(1.0, theme::BACK));
    }
    new.filter(|v| *v != now)
}

/// one meter, in dB, with the fall of a real one
pub struct Needle {
    now: [f32; 2],
    top: [f32; 2],
    since: [Instant; 2],
    clipped: bool,
    pub limited: f32,
    /// the watched effect: level going in and dB taken off
    pub level: f32,
    pub cut: f32,
}

impl Default for Needle {
    fn default() -> Self {
        let low = FLOOR - 1.0;
        Needle { now: [low; 2], top: [low; 2], since: [Instant::now(); 2], clipped: false, limited: 0.0, level: low, cut: 0.0 }
    }
}

impl Needle {
    /// true while it still moves
    pub fn follow(&mut self, r: Reading, dt: f32) -> bool {
        let low = FLOOR - 1.0;
        for c in 0..2 {
            let db = to_db(r.peak[c]);
            self.clipped |= r.peak[c] > 1.0;
            self.now[c] = db.max(self.now[c] - 24.0 * dt).max(low);
            if self.now[c] >= self.top[c] {
                (self.top[c], self.since[c]) = (self.now[c], Instant::now());
            } else if self.since[c].elapsed().as_secs_f32() > 1.5 {
                self.top[c] = (self.top[c] - 24.0 * dt).max(self.now[c]);
            }
        }
        self.limited = r.limited.max(self.limited - 12.0 * dt).max(0.0);
        self.level = to_db(r.level).max(self.level - 60.0 * dt).max(low);
        self.cut = r.cut.max(self.cut - 30.0 * dt).max(0.0);
        self.top.iter().any(|t| *t > low) || self.limited > 0.0 || self.level > low || self.cut > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_goes_both_ways() {
        for db in [-72.0, -45.0, -10.0, 0.0, 3.3, 12.0] {
            assert!((level(place(db)) - db).abs() < 1e-3, "{db}");
        }
        assert_eq!((volume(level(-0.5)), volume(level(2.0))), (0.0, LOUDEST));
    }
}
