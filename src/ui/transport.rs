use crate::model::Fps;
use crate::ui::{Action, Editor, keys, theme};
use eframe::egui::{self, Align, Color32, Layout, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

/// The bar under the preview: timecode, play buttons, sound level, preview quality, guides.
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    ui.add_space(3.0);
    ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
    let w = ui.available_width();
    const MIDDLE: f32 = 9.0 * BUTTON.x + 8.0 * 3.0;
    if w < 820.0 {
        ui.horizontal_wrapped(|ui| {
            time(ed, ui);
            buttons(ed, ui);
            for part in [meter, quality, guides] {
                part(ed, ui);
            }
        });
    } else {
        let (row, _) = ui.allocate_exact_size(vec2(w, BUTTON.y), Sense::hover());
        let side = (w - MIDDLE) / 2.0;
        let mut part = |rect, layout, add: &mut dyn FnMut(&mut Ui)| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(layout), add);
        };
        let left = Layout::left_to_right(Align::Center);
        part(row.with_max_x(row.min.x + side), left, &mut |ui| time(ed, ui));
        part(row.shrink2(vec2(side, 0.0)), left, &mut |ui| buttons(ed, ui));
        part(row.with_min_x(row.max.x - side), Layout::right_to_left(Align::Center), &mut |ui| {
            guides(ed, ui);
            ui.add_space(6.0);
            quality(ed, ui);
            ui.add_space(6.0);
            meter(ed, ui);
        });
    }
    ui.add_space(3.0);
}

const BUTTON: Vec2 = vec2(27.0, 24.0);

/// a button with a drawn sign, the fonts have only some of these
fn button(ui: &mut Ui, on: bool, tip: &str, draw: impl FnOnce(&Painter, Pos2, Color32)) -> bool {
    let (rect, r) = ui.allocate_exact_size(BUTTON, Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, tip));
    let back = if r.hovered() || r.has_focus() { theme::LINE } else { theme::RAISED };
    if on || r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, 3.0, back);
    }
    draw(ui.painter(), rect.center(), if on || r.hovered() { theme::TEXT } else { theme::DIM });
    r.on_hover_text(tip).clicked()
}

fn buttons(ed: &mut Editor, ui: &mut Ui) {
    use Action::*;
    for a in [Start, PrevCut, StepBack, Play, StepForward, NextCut, End, Loop, Fullscreen] {
        let key = keys::bound(&ed.settings.keys, a);
        let tip = if key.is_empty() { a.info().0.to_string() } else { format!("{} ({key})", a.info().0) };
        let playing = ed.rate != 0.0;
        let on = match a {
            Play => true,
            Loop => ed.looping,
            Fullscreen => ed.fullscreen,
            _ => false,
        };
        if button(ui, on, &tip, |p, c, color| sign(p, c, a, playing, color)) {
            ed.act(a);
        }
    }
}

fn sign(p: &Painter, c: Pos2, a: Action, playing: bool, color: Color32) {
    use Action::*;
    // everything is drawn pointing right, `s` = -1 turns it around
    let s = if matches!(a, Start | PrevCut | StepBack) { -1.0 } else { 1.0 };
    let tip = |x: f32, r: f32| {
        let mut points = vec![c + vec2((x - r * 0.8) * s, -r), c + vec2((x + r * 0.8) * s, 0.0), c + vec2((x - r * 0.8) * s, r)];
        if s < 0.0 {
            points.reverse(); // egui wants them clockwise
        }
        p.add(Shape::convex_polygon(points, color, Stroke::NONE));
    };
    let bar = |x: f32, w: f32| {
        p.rect_filled(Rect::from_center_size(c + vec2(x * s, 0.0), vec2(w, 10.0)), 0.0, color);
    };
    let line = Stroke::new(1.5, color);
    match a {
        Play if playing => {
            bar(-3.0, 3.0);
            bar(3.0, 3.0);
        }
        Play => tip(0.5, 6.0),
        StepBack | StepForward => {
            p.line(vec![c + vec2(-2.0 * s, -4.5), c + vec2(2.5 * s, 0.0), c + vec2(-2.0 * s, 4.5)], line);
        }
        PrevCut | NextCut => {
            tip(-1.5, 5.0);
            bar(4.5, 2.0);
        }
        Start | End => {
            tip(-5.0, 4.5);
            tip(1.5, 4.5);
            bar(6.5, 2.0);
        }
        Loop => {
            let at = |deg: f32, r: f32| c + Vec2::angled(deg.to_radians()) * r;
            p.line((0..=14).map(|i| at(-20.0 + i as f32 * 20.0, 5.0)).collect(), line);
            p.add(Shape::convex_polygon(vec![at(-100.0, 8.0), at(-55.0, 6.0), at(-100.0, 2.0)], color, Stroke::NONE));
        }
        _ => {
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let corner = c + vec2(6.0 * x, 5.0 * y);
                p.line(vec![corner - vec2(3.5 * x, 0.0), corner, corner - vec2(0.0, 3.5 * y)], line);
            }
        }
    }
}

fn guides(ed: &mut Editor, ui: &mut Ui) {
    let o = &mut ed.overlay;
    let frame = |p: &Painter, c: Pos2, size: Vec2, color| {
        p.rect_stroke(Rect::from_center_size(c, size), 0.0, Stroke::new(1.0, color), StrokeKind::Middle);
    };
    if button(ui, o.tall, "Show what fits a 9:16 phone screen", |p, c, color| {
        frame(p, c, vec2(16.0, 11.0), color.gamma_multiply(0.6));
        p.rect_filled(Rect::from_center_size(c, vec2(6.0, 11.0)), 0.0, color);
    }) {
        o.tall = !o.tall;
    }
    if button(ui, o.safe, "Show the areas that are safe for action and titles", |p, c, color| {
        frame(p, c, vec2(16.0, 11.0), color);
        frame(p, c, vec2(10.0, 6.0), color);
    }) {
        o.safe = !o.safe;
    }
    if button(ui, o.thirds, "Show a grid of thirds", |p, c, color| {
        frame(p, c, vec2(16.0, 11.0), color);
        for d in [-1.0, 1.0] {
            p.vline(c.x + d * 2.7, c.y - 5.5..=c.y + 5.5, Stroke::new(1.0, color));
            p.hline(c.x - 8.0..=c.x + 8.0, c.y + d * 1.9, Stroke::new(1.0, color));
        }
    }) {
        o.thirds = !o.thirds;
    }
}

fn quality(ed: &mut Editor, ui: &mut Ui) {
    let mut h = ed.settings.preview_height;
    let list = egui::ComboBox::from_id_salt("quality").width(64.0).selected_text(format!("{h}p")).show_ui(ui, |ui| {
        for q in [1080, 720, 540, 360] {
            ui.selectable_value(&mut h, q, format!("{q}p"));
        }
    });
    list.response.on_hover_text("Lines of the preview picture, fewer play smoother. The export is not affected.");
    if h != ed.settings.preview_height {
        ed.settings.preview_height = h;
        ed.settings.save();
    }
}

fn time(ed: &mut Editor, ui: &mut Ui) {
    let id = egui::Id::new("timecode");
    let now = timecode(ed.p.fps, ed.head());
    // what is being typed, the time goes on under it
    let mut text = if ui.memory(|m| m.has_focus(id)) { ui.data(|d| d.get_temp(id)).unwrap_or(now) } else { now };
    let field = egui::TextEdit::singleline(&mut text).id(id).font(egui::TextStyle::Monospace).desired_width(84.0);
    let mut out = field.show(ui);
    if out.response.gained_focus() {
        let all = egui::text::CCursorRange::select_all(&out.galley);
        out.state.cursor.set_char_range(Some(all));
        out.state.store(ui.ctx(), id);
    }
    let r = out.response.response.on_hover_text("Type a time and press Enter to go there. 1512 is 15 seconds and 12 frames.");
    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        match parse(ed.p.fps, &text) {
            Some(f) => ed.seek(f.min(ed.p.duration())),
            None => ed.complain(format!("{text} is not a time")),
        }
    }
    ui.data_mut(|d| d.insert_temp(id, text));
    ui.label(egui::RichText::new(timecode(ed.p.fps, ed.p.duration())).monospace().color(theme::DIM)).on_hover_text("Length of the project");
    if ed.rate != 0.0 && ed.rate != 1.0 {
        ui.label(egui::RichText::new(format!("{}x", ed.rate)).strong());
    }
}

/// HH:MM:SS:FF, counting whole frames, so at 29.97 it runs a little behind the clock like everywhere else
pub fn timecode(fps: Fps, frame: i64) -> String {
    let base = fps.f64().round().max(1.0) as i64;
    let s = frame / base;
    format!("{:02}:{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60, frame % base)
}

/// The other way. Fields count from the right, and without colons every two digits are one.
pub fn parse(fps: Fps, text: &str) -> Option<i64> {
    let base = fps.f64().round().max(1.0) as i64;
    let text = text.trim();
    let fields: Vec<i64> = if text.contains([':', ';', '.']) {
        text.split([':', ';', '.']).map(|f| f.trim().parse::<u32>().ok().map(i64::from)).collect::<Option<_>>()?
    } else {
        let mut n = text.parse::<u32>().ok()? as i64;
        let mut cut = |by: i64| (n % by, n /= by).0;
        let (f, s, m) = (cut(if base > 100 { 1000 } else { 100 }), cut(100), cut(100));
        vec![n, m, s, f]
    };
    let units = [1, base, base * 60, base * 3600];
    (fields.len() <= 4).then(|| fields.iter().rev().zip(units).map(|(f, u)| f * u).sum())
}

#[derive(Clone, Copy, Default)]
struct Level {
    /// dB on screen, falling slowly
    db: f32,
    peak: f32,
    /// when the peak was reached, and when it last clipped
    since: f64,
    clipped: Option<f64>,
}

const QUIET: f32 = -60.0;

impl Level {
    fn feed(&mut self, level: f32, now: f64, dt: f32) {
        let db = (20.0 * level.max(1e-6).log10()).max(QUIET);
        self.db = db.max(self.db - 40.0 * dt).clamp(QUIET, 0.0);
        if db >= self.peak {
            (self.peak, self.since) = (db, now);
        } else if now - self.since > 1.5 {
            self.peak = (self.peak - 40.0 * dt).max(QUIET);
        }
        if level > 1.0 {
            self.clipped = Some(now);
        }
        self.clipped = self.clipped.filter(|t| now - t < 2.0);
    }
}

/// left and right, with the loudest moment held for a while, red when it was too loud
fn meter(ed: &mut Editor, ui: &mut Ui) {
    let (rect, r) = ui.allocate_exact_size(vec2(100.0, BUTTON.y), Sense::hover());
    let id = egui::Id::new("level");
    let quiet = Level { db: QUIET, peak: QUIET, ..Default::default() };
    let mut both: [Level; 2] = ui.data(|d| d.get_temp(id)).unwrap_or([quiet; 2]);
    let (now, dt) = ui.input(|i| (i.time, i.stable_dt.min(0.1)));
    let x = |db: f32| egui::remap_clamp(db, QUIET..=0.0, rect.x_range());
    for ((l, level), y) in both.iter_mut().zip(ed.player.level()).zip([rect.center().y - 6.0, rect.center().y + 1.0]) {
        l.feed(level, now, dt);
        let bar = |to: f32| Rect::from_min_max(pos2(rect.min.x, y), pos2(to, y + 5.0));
        let color = if l.clipped.is_some() { theme::BAD } else { theme::GOOD };
        ui.painter().rect_filled(bar(rect.max.x), 1.0, theme::BACK);
        ui.painter().rect_filled(bar(x(l.db)), 1.0, color);
        for db in [-48.0, -36.0, -24.0, -12.0] {
            ui.painter().vline(x(db), y..=y + 5.0, Stroke::new(1.0, theme::PANEL));
        }
        if l.peak > QUIET {
            ui.painter().vline(x(l.peak).min(rect.max.x - 1.0), y..=y + 5.0, Stroke::new(2.0, if l.clipped.is_some() { color } else { theme::TEXT }));
        }
        if l.peak > QUIET || l.clipped.is_some() {
            ui.ctx().request_repaint_after_secs(0.03);
        }
    }
    let peak = both[0].peak.max(both[1].peak);
    r.on_hover_ui(|ui| {
        ui.label(if peak > QUIET { format!("Sound level, peak {peak:.1} dB") } else { "Sound level".into() });
    });
    ui.data_mut(|d| d.insert_temp(id, both));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timecodes_there_and_back() {
        let fps = Fps { num: 30000, den: 1001 };
        assert_eq!(timecode(fps, 30 * 3661 + 7), "01:01:01:07");
        for f in [0, 29, 30, 1799, 107_892, 5_000_000] {
            assert_eq!(parse(fps, &timecode(fps, f)), Some(f));
        }
        for (text, want) in [("1512", Some(15 * 30 + 12)), ("7", Some(7)), ("2:05", Some(65)), (" 1:00:00 ", Some(1800)), ("1;00;00;00", Some(108_000))] {
            assert_eq!(parse(fps, text), want, "{text}");
        }
        for bad in ["", "a", "1:2:3:4:5", "-5", "1::2", "99999999999999"] {
            assert_eq!(parse(fps, bad), None, "{bad}");
        }
        assert_eq!(parse(Fps { num: 240, den: 1 }, "1200"), Some(240 + 200));
    }

    #[test]
    fn level_holds_its_peak_and_shows_clipping() {
        let mut l = Level { db: QUIET, peak: QUIET, ..Default::default() };
        l.feed(1.2, 0.0, 0.1);
        assert!(l.db == 0.0 && l.clipped.is_some());
        l.feed(0.0, 1.0, 0.1);
        assert!(l.peak > 0.0 && l.db < 0.0);
        (0..40).for_each(|i| l.feed(0.0, 2.0 + i as f64 * 0.1, 0.1));
        assert!(l.peak == QUIET && l.clipped.is_none());
    }
}
