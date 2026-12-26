use super::row::{self, Num, Row, number};
use crate::model::*;
use crate::ui::widgets::{self, big, clock, dropdown, elide, fold, icons, under};
use crate::ui::{Editor, theme, transport};
use eframe::egui::{self, Align2, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, vec2};

/// the last one shows everything around
const CANVAS: [(&str, u32, u32); 6] =
    [("16:9", 1920, 1080), ("9:16", 1080, 1920), ("1:1", 1080, 1080), ("4:5", 1080, 1350), ("21:9", 2560, 1080), (AROUND, 3840, 1920)];
const AROUND: &str = "360°";

/// Shown while nothing is selected.
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), theme::BAR), Sense::hover());
    // size and rate are those of the timeline one is in
    let name = ed.p.media(ed.p.open).filter(|m| m.id != ed.p.main_line()).map_or(t!("Project").into(), |m| m.shown());
    elide(ui.painter(), rect.left_center(), rect.width(), &name, theme::strong(theme::TITLE), theme::TEXT);
    let old = (ed.p.w, ed.p.h);
    let mut new = old;
    if let Some((size, globe)) = shapes(ui, &ed.p.clone()) {
        transport::shape_to(ed, globe, size);
        new = size;
    }
    ui.add_space(4.0);
    rate(ed, ui);
    speakers(ed, ui);
    let mut row = Row::new(ui, "Length");
    row.text(row.all(), &widgets::length(ed.p.fps.secs(ed.p.duration())));
    fold(ui, "More", "Project", |ui| {
        new = size(ui, old).unwrap_or(new);
        ui.add_space(4.0);
        markers(ed, ui);
    });
    fold(ui, "Motion blur", "project motion blur", |ui| {
        ui.weak(t!("For everything that moves by keyframes or animations. A clip can have its own."));
        if let Some(v) = super::ramp::amount(ui, (ed.p.shutter as f64, false)) {
            ed.edit().shutter = v as f32;
        }
    });
    if new != old {
        let p = ed.edit();
        (p.w, p.h) = new;
    }
}

fn shapes(ui: &mut Ui, p: &Project) -> Option<((u32, u32), bool)> {
    let (now, globe) = ((p.w, p.h), p.globe);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
    let w = (area.width() + 4.0) / CANVAS.len() as f32;
    let mut new = None;
    for (i, (name, pw, ph)) in CANVAS.into_iter().enumerate() {
        let rect = Rect::from_min_size(area.min + vec2(w * i as f32, 0.0), vec2(w - 4.0, area.height()));
        let r = ui.interact(rect, ui.scope_id().with(name), Sense::click());
        // any size of the same shape counts
        let around = name == AROUND;
        let on = around == globe && (globe || ((pw * now.1) as f32 / (ph * now.0) as f32 - 1.0).abs() < 0.02);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
        let color = under(ui.painter(), rect, &r, on, theme::BACK);
        let k = 28.0 / pw.max(ph) as f32;
        let shape = Rect::from_center_size(rect.center() - vec2(0.0, 9.0), vec2(pw as f32 * k, ph as f32 * k));
        ui.painter().rect_stroke(shape, 1.0, Stroke::new(1.0, color), StrokeKind::Middle);
        ui.painter().text(rect.center_bottom() - vec2(0.0, 10.0), Align2::CENTER_CENTER, name, theme::SMALL, color);
        let what = if around { t!(", players let people look around. YouTube knows it as such") } else { "" };
        // the same size as from the menu below the player
        let (w, h) = if around { (pw, ph) } else { transport::shaped(p, pw, ph) };
        if r.on_hover_text(tf!("{w} x {h}{what}")).clicked() {
            new = Some(((w, h), around));
        }
    }
    new
}

fn size(ui: &mut Ui, (w, h): (u32, u32)) -> Option<(u32, u32)> {
    let n = Num { min: 16.0, max: 7680.0, slide: (0.0, 0.0), log: false, step: 2.0, decimals: 0, unit: "" };
    let mut row = Row::new(ui, "Size");
    let area = row.wide();
    let half = vec2((area.width() - 6.0) / 2.0, area.height());
    // encoders want even numbers
    let even = |v: f64| v as u32 / 2 * 2;
    let wide = number(&mut row.ui, Rect::from_min_size(area.min, half), t!("W "), (w as f64, false), &n);
    let high = number(&mut row.ui, Rect::from_min_size(area.min + vec2(half.x + 6.0, 0.0), half), t!("H "), (h as f64, false), &n);
    (wide.is_some() || high.is_some()).then(|| (wide.map_or(w, even), high.map_or(h, even)))
}

fn speakers(ed: &mut Editor, ui: &mut Ui) {
    let row = Row::new(ui, "Sound");
    let now = ed.p.speakers;
    let hint = |s: Speakers| match s {
        Speakers::Mono => t!("One speaker"),
        Speakers::Stereo => t!("Left and right, right for nearly everything"),
        Speakers::Five => t!("Five speakers around and a subwoofer. With two speakers you hear it folded down"),
        Speakers::Seven => t!("Seven speakers around and a subwoofer. With two speakers you hear it folded down"),
    };
    if let Some(i) = widgets::choice(&row.ui, row.all(), &Speakers::ALL.map(|(s, name)| (name, hint(s), s == now))) {
        ed.edit().speakers = Speakers::ALL[i].0;
    }
}

fn rate(ed: &mut Editor, ui: &mut Ui) {
    let mut row = Row::new(ui, "Frame rate");
    let area = row.wide();
    let name = |f: Fps| if f.den == 1 { f.num.to_string() } else { tf!("{:.3}", f.f64()) };
    let old = ed.p.fps;
    let mut pick = old;
    row.ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        dropdown("fps", area.width(), tf!("{} fps", name(old))).show_ui(ui, |ui| {
            for f in Fps::usual() {
                ui.selectable_value(&mut pick, f, tf!("{} fps", name(f)));
            }
        })
    });
    if pick != old {
        let head = ed.head();
        ed.edit().set_fps(pick);
        // stay at the same moment
        ed.seek((head as f64 * pick.f64() / old.f64()).round() as i64);
    }
}

fn markers(ed: &mut Editor, ui: &mut Ui) {
    let p = ed.p.clone();
    super::super::alike::list(ed, ui);
    let mut all = p.marks();
    all.retain(|m| !m.2.found);
    if p.marks().is_empty() {
        ui.weak(t!("Press M to add a marker at the playhead, or Shift+M for one that moves with its clip."));
    }
    let mut remove = None;
    for (t, which, m) in all.iter().map(|m| (m.0, m.1, m.2)) {
        // by time, so typing goes on in the right marker when another one is removed
        ui.push_id((t, matches!(which, Mark::Line(_))), |ui| {
            let mut now = m.clone();
            let mut row = Row::new(ui, "");
            let (left, mid) = (row.name.rect, row.all());
            let swatch = Rect::from_min_size(left.min + vec2(0.0, 2.0), vec2(16.0, left.height() - 4.0));
            let [r, g, b] = m.color;
            if let Some([r, g, b, _]) = row.color(swatch, [r, g, b, 255]) {
                now.color = [r, g, b];
            }
            let time = Rect::from_min_max(egui::pos2(swatch.right() + 6.0, left.top()), left.max);
            let at = stamp(p.fps, t);
            if row
                .icon(time, t!("Go to this marker"), |paint, r, c| elide(paint, r.left_center(), r.width(), &at, theme::BODY, c))
                .clicked()
            {
                ed.seek(t);
            }
            let close = Rect::from_min_max(egui::pos2(mid.right() - 18.0, mid.top()), mid.max);
            if row.icon(close, t!("Remove the marker"), row::sign(icons::X)).clicked() {
                remove = Some(which);
            }
            let field = Rect::from_min_max(mid.min, egui::pos2(close.left() - 4.0, mid.bottom()));
            let margin = vec2(5.0, 2.0);
            widgets::name_field(&mut now.name, |n| row.ui.put(field, TextEdit::singleline(n).hint_text(t!("Name")).margin(margin)));
            let mut row = Row::new(ui, " ");
            let field = Rect::from_min_max(egui::pos2(mid.left(), row.control.top()), egui::pos2(field.right(), row.control.bottom()));
            row.ui.put(field, TextEdit::singleline(&mut now.note).hint_text(t!("Note")).margin(vec2(5.0, 2.0)).text_color(theme::DIM));
            ui.add_space(4.0);
            if now != *m
                && let Some(x) = ed.edit().mark_mut(which)
            {
                *x = now;
            }
        });
    }
    if let Some(which) = remove {
        ed.edit().remove_mark(which);
    }
    let chapters = p.chapters(0, p.duration());
    if !chapters.is_empty() {
        let hint = t!("The times and names as a list. Under a video on YouTube it becomes chapters");
        if ui.add(big("Copy for YouTube")).on_hover_text(hint).clicked() {
            let (text, trouble) = youtube(&chapters, p.duration(), p.fps);
            ui.ctx().copy_text(text);
            ed.say(trouble.map_or("Copied, paste it into the description".into(), |t| tf!("Copied. {t}")));
        }
    }
}

/// minutes, seconds and frames
fn stamp(fps: Fps, frame: i64) -> String {
    let secs = fps.secs(frame).floor();
    let first = (secs * fps.f64()).ceil() as i64;
    format!("{}:{:02}", clock(secs), frame - first)
}
