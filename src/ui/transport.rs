use crate::model::{Fps, Project};
use crate::ui::{Action, Editor, keys, theme};
use eframe::egui::{self, Align, Color32, Layout, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2, vec2};

const HEIGHT: f32 = 32.0;

/// The bar under the preview: time on the left, play in the middle, how it looks on the right.
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    ui.add_space(3.0);
    let w = ui.available_width();
    if w < 570.0 {
        ui.horizontal_wrapped(|ui| {
            time(ed, ui);
            buttons(ed, ui);
            looks(ed, ui);
        });
    } else {
        let (row, _) = ui.allocate_exact_size(vec2(w, HEIGHT), Sense::hover());
        let side = (w - 112.0) / 2.0;
        let mut part = |rect, layout, add: &mut dyn FnMut(&mut Ui)| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(layout), add);
        };
        let left = Layout::left_to_right(Align::Center);
        part(row.with_max_x(row.min.x + side), left, &mut |ui| time(ed, ui));
        part(row.shrink2(vec2(side, 0.0)), left, &mut |ui| buttons(ed, ui));
        part(row.with_min_x(row.max.x - side), Layout::right_to_left(Align::Center), &mut |ui| looks(ed, ui));
    }
}

/// a button with a drawn sign, the fonts have only some of these
fn button(ed: &mut Editor, ui: &mut Ui, a: Action, size: Vec2, on: bool) {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let key = keys::bound(&ed.settings.keys, a);
    let tip = if key.is_empty() { a.info().0.to_string() } else { format!("{} ({key})", a.info().0) };
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &tip));
    let hot = r.hovered() || r.has_focus();
    if hot || on {
        ui.painter().rect_filled(rect, 4.0, if hot { theme::LINE } else { theme::RAISED });
    }
    let color = if hot || on || a == Action::Play { theme::TEXT } else { theme::DIM };
    sign(ui.painter(), rect.center(), a, ed.rate != 0.0, color);
    if r.on_hover_text(tip).clicked() {
        ed.act(a);
    }
}

fn buttons(ed: &mut Editor, ui: &mut Ui) {
    button(ed, ui, Action::StepBack, vec2(28.0, 28.0), false);
    button(ed, ui, Action::Play, vec2(44.0, HEIGHT), false);
    button(ed, ui, Action::StepForward, vec2(28.0, 28.0), false);
}

fn sign(p: &Painter, c: Pos2, a: Action, playing: bool, color: Color32) {
    let line = Stroke::new(1.5, color);
    match a {
        Action::Play if playing => {
            for x in [-5.0, 5.0] {
                p.rect_filled(Rect::from_center_size(c + vec2(x, 0.0), vec2(5.0, 18.0)), 1.0, color);
            }
        }
        Action::Play => {
            p.add(Shape::convex_polygon(vec![c + vec2(-7.0, -10.0), c + vec2(10.0, 0.0), c + vec2(-7.0, 10.0)], color, Stroke::NONE));
        }
        Action::StepBack | Action::StepForward => {
            let s = if a == Action::StepBack { -1.0 } else { 1.0 };
            p.line(vec![c + vec2(-4.0 * s, -5.0), c + vec2(1.0 * s, 0.0), c + vec2(-4.0 * s, 5.0)], line);
            p.vline(c.x + 4.5 * s, c.y - 5.0..=c.y + 5.0, line);
        }
        _ => {
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let corner = c + vec2(7.0 * x, 6.0 * y);
                p.line(vec![corner - vec2(4.0 * x, 0.0), corner, corner - vec2(0.0, 4.0 * y)], line);
            }
        }
    }
}

/// view menu, quality, shape and fullscreen, from right to left when there is room
fn looks(ed: &mut Editor, ui: &mut Ui) {
    ui.spacing_mut().button_padding = vec2(6.0, 6.0);
    button(ed, ui, Action::Fullscreen, vec2(28.0, 28.0), ed.fullscreen);
    let small = |s: String| RichText::new(s).color(theme::DIM);

    ui.menu_button(small(shape(&ed.p)), |ui| {
        for (a, b) in SHAPES {
            let (w, h) = reshape(ed.p.w, ed.p.h, a, b);
            if ui.selectable_label((w, h) == (ed.p.w, ed.p.h), format!("{a}:{b}   {w} x {h}")).clicked() {
                if (w, h) != (ed.p.w, ed.p.h) {
                    let p = ed.edit();
                    (p.w, p.h) = (w, h);
                }
                ui.close();
            }
        }
    })
    .response
    .on_hover_text("Shape of the video");

    let h = ed.settings.preview_height;
    ui.menu_button(small(format!("{h}p")), |ui| {
        ui.label(small("Preview only, the export stays sharp".into()));
        for (q, name) in [(1080, "1080p, sharpest"), (720, "720p"), (540, "540p"), (360, "360p, smoothest")] {
            if ui.selectable_label(h == q, name).clicked() {
                ed.settings.preview_height = q;
                ed.settings.save();
                ui.close();
            }
        }
    })
    .response
    .on_hover_text("Preview quality, lower plays smoother");

    let stay = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let (menu, _) = egui::containers::menu::MenuButton::new(small("View".into())).config(stay).ui(ui, |ui| {
        let o = &mut ed.overlay;
        ui.checkbox(&mut o.thirds, "Grid of thirds");
        ui.checkbox(&mut o.safe, "Safe areas").on_hover_text("Keep action inside the outer frame and titles inside the inner one");
        ui.checkbox(&mut o.tall, "9:16 guide").on_hover_text("What a phone would show of this video");
        ui.separator();
        ui.checkbox(&mut o.meter, "Sound level");
        let mut looping = ed.looping;
        if ui.checkbox(&mut looping, format!("Loop   {}", keys::bound(&ed.settings.keys, Action::Loop))).changed() {
            ed.act(Action::Loop);
        }
    });
    menu.on_hover_text("Guides, sound level, loop");
}

const SHAPES: [(u32, u32); 5] = [(16, 9), (9, 16), (1, 1), (4, 5), (21, 9)];

/// another shape with the same short side
fn reshape(w: u32, h: u32, a: u32, b: u32) -> (u32, u32) {
    // 7680 is as big as import goes, and even numbers are what encoders take
    let short = w.min(h).min(7680 * a.min(b) / a.max(b));
    let even = |x: u32| (x / 2 * 2).max(16);
    (even(short * a / a.min(b)), even(short * b / a.min(b)))
}

fn shape(p: &Project) -> String {
    let (w, h) = (p.w as f32, p.h as f32);
    let known = SHAPES.iter().find(|(a, b)| ((w * *b as f32) / (h * *a as f32) - 1.0).abs() < 0.01);
    known.map_or(format!("{} x {}", p.w, p.h), |(a, b)| format!("{a}:{b}"))
}

fn time(ed: &mut Editor, ui: &mut Ui) {
    let id = egui::Id::unique("timecode");
    let now = timecode(ed.p.fps, ed.head());
    // what is being typed, the time goes on under it
    let typing = ui.memory(|m| m.has_focus(id));
    let back = if typing { theme::BACK } else { theme::PANEL };
    let mut text = if typing { ui.data(|d| d.get_temp(id)).unwrap_or(now) } else { now };
    let field = egui::TextEdit::singleline(&mut text)
        .id(id)
        .font(egui::TextStyle::Monospace)
        .desired_width(92.0)
        .margin(vec2(4.0, 4.0))
        .background_color(back);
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
    ui.label(RichText::new(format!("/ {}", timecode(ed.p.fps, ed.p.duration()))).monospace().color(theme::DIM))
        .on_hover_text("Length of the project");
    if ed.rate != 0.0 && ed.rate != 1.0 {
        ui.label(RichText::new(format!("{}x", ed.rate)).strong());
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
        for (text, want) in
            [("1512", Some(15 * 30 + 12)), ("7", Some(7)), ("2:05", Some(65)), (" 1:00:00 ", Some(1800)), ("1;00;00;00", Some(108_000))]
        {
            assert_eq!(parse(fps, text), want, "{text}");
        }
        for bad in ["", "a", "1:2:3:4:5", "-5", "1::2", "99999999999999"] {
            assert_eq!(parse(fps, bad), None, "{bad}");
        }
        assert_eq!(parse(Fps { num: 240, den: 1 }, "1200"), Some(240 + 200));
    }

    #[test]
    fn shapes_keep_the_short_side() {
        assert_eq!(reshape(1920, 1080, 9, 16), (1080, 1920));
        assert_eq!(reshape(1080, 1920, 16, 9), (1920, 1080));
        assert_eq!(reshape(1920, 1080, 4, 5), (1080, 1350));
        assert_eq!(reshape(1920, 1080, 21, 9), (2520, 1080));
        assert_eq!(reshape(3840, 2160, 1, 1), (2160, 2160));
        for (a, b) in SHAPES {
            let (w, h) = reshape(7680, 4320, a, b);
            assert!(w <= 7680 && h <= 7680);
            assert_eq!(shape(&Project { w, h, ..Default::default() }), format!("{a}:{b}"));
        }
    }
}
