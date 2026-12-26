//! How loud the whole project is over time, the way streaming services and broadcasters measure it.
use crate::audio::Course;
use crate::model::SR;
use crate::ui::mixer::loud;
use crate::ui::widgets::{clock, empty, icons, readout};
use crate::ui::{Editor, theme};
use eframe::egui::{Align2, Mesh, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

/// LUFS at both edges of the graph
const TOP: f32 = 0.0;
const LOW: f32 = -48.0;

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let all = ui.available_rect_before_wrap();
    if ed.p.duration() == 0 {
        empty(ui, all, icons::WAVEFORM, "Here you see how loud the video is over time.", "Put something with sound on the timeline.");
        return;
    }
    loud::follow(ed);
    let (last, busy) = ed.loud.course();
    let c = match last {
        Some(Ok(c)) => c.clone(),
        Some(Err(e)) => return empty(ui, all, icons::WAVEFORM, "The loudness could not be measured", e),
        None => return empty(ui, all, icons::WAVEFORM, "Listening to the whole video", ""),
    };
    let per = SR as f64 / 10.0;
    let now = (ed.p.fps.sample(ed.head()) as f64 / per) as usize;
    let get = |v: &[f32]| v.get(now.min(v.len().saturating_sub(1))).copied().unwrap_or(f32::NEG_INFINITY);
    let show = |v: f32| if v > -100.0 { tf!("{v:.1}") } else { "-inf".into() };
    let target = ed.p.master.match_loudness.then_some(ed.p.master.target);
    ui.horizontal_wrapped(|ui| {
        let cell = |ui: &mut Ui, name: &str, v: String, unit: &str, bad: bool, hint: &str| {
            ui.vertical(|ui| {
                ui.set_width(84.0);
                let color = if bad {
                    theme::BAD
                } else if busy {
                    theme::DIM
                } else {
                    theme::TEXT
                };
                ui.label(RichText::new(v).font(theme::strong(theme::TITLE)).color(color)).on_hover_text(hint);
                ui.label(RichText::new(format!("{name}, {}", t!(unit))).font(theme::SMALL).weak()).on_hover_text(hint);
            });
        };
        cell(ui, t!("Whole"), show(c.total.lufs), "LUFS", false, t!("Integrated loudness, the number streaming services go by"));
        cell(
            ui,
            t!("Range"),
            tf!("{:.1}", c.range),
            "LU",
            false,
            t!("Between the quiet and the loud parts. Under 8 is easy to follow on a phone"),
        );
        let over = c.total.peak > -1.0;
        cell(ui, t!("Peak"), show(c.total.peak), "dBTP", over, t!("True peak, also between the samples. Services ask for at most -1"));
        cell(ui, t!("3 s"), show(get(&c.short)), "LUFS", false, t!("Short term loudness at the playhead"));
        cell(ui, t!("0.4 s"), show(get(&c.momentary)), "LUFS", false, t!("Momentary loudness at the playhead"));
    });
    let area = Rect::from_min_max(pos2(all.left() + 24.0, ui.cursor().top() + 2.0), all.max);
    if area.height() < 40.0 {
        return;
    }
    graph(ed, ui, area, &c, target);
}

fn graph(ed: &mut Editor, ui: &mut Ui, area: Rect, c: &Course, target: Option<f32>) {
    let r = ui.interact(area, ui.scope_id().with("graph"), Sense::click_and_drag());
    let paint = ui.painter_at(area.expand2(vec2(24.0, 0.0)));
    paint.rect_filled(area, 0.0, theme::BACK);
    let n = c.short.len().max(1);
    let y = |v: f32| area.top() + (TOP - v.clamp(LOW, TOP)) / (TOP - LOW) * area.height();
    for v in [-12.0, -24.0, -36.0] {
        paint.hline(area.x_range(), y(v), Stroke::new(1.0, theme::LINE));
        paint.text(pos2(area.left() - 4.0, y(v)), Align2::RIGHT_CENTER, format!("{v}"), theme::SMALL, theme::DIM);
    }
    // one column per point, with the loudest value that falls into it
    let count = area.width() as usize;
    let at = |v: &[f32], x: usize| {
        let (a, b) = (x * n / count, ((x + 1) * n / count).max(x * n / count + 1));
        v[a.min(n - 1)..b.min(n).max(a.min(n - 1) + 1)].iter().fold(f32::NEG_INFINITY, |a, b| a.max(*b))
    };
    let mut fill = Mesh::default();
    for x in 0..count {
        let i = fill.vertices.len() as u32;
        let px = area.left() + x as f32;
        fill.colored_vertex(pos2(px, y(at(&c.short, x))), theme::AUDIO_CLIP);
        fill.colored_vertex(pos2(px, area.bottom()), theme::AUDIO_CLIP);
        if i > 0 {
            fill.add_triangle(i - 2, i - 1, i);
            fill.add_triangle(i - 1, i, i + 1);
        }
    }
    paint.add(fill);
    let line = |v: &[f32]| -> Vec<Pos2> { (0..count).map(|x| pos2(area.left() + x as f32, y(at(v, x)))).collect() };
    paint.line(line(&c.momentary), Stroke::new(1.0, theme::DIM.gamma_multiply(0.6)));
    paint.line(line(&c.short), Stroke::new(1.5, theme::GOOD));
    paint.line(line(&c.whole), Stroke::new(1.5, theme::TEXT));
    if let Some(t) = target {
        paint.extend(eframe::egui::Shape::dashed_line(
            &[pos2(area.left(), y(t)), pos2(area.right(), y(t))],
            Stroke::new(1.0, theme::KEY),
            5.0,
            4.0,
        ));
    }
    // too loud peaks get a mark at the top
    for x in 0..count {
        if at(&c.peak, x) > -1.0 {
            paint.vline(area.left() + x as f32, area.top()..=area.top() + 5.0, Stroke::new(1.0, theme::BAD));
        }
    }
    let secs = |x: f32| ((x - area.left()) / area.width()).clamp(0.0, 1.0) as f64 * n as f64 / 10.0;
    let head = area.left() + (ed.p.fps.secs(ed.head()) * 10.0 / n as f64) as f32 * area.width();
    paint.vline(head, area.y_range(), Stroke::new(1.5, theme::accent()));
    if let Some(p) = r.interact_pointer_pos() {
        let to = (secs(p.x) * ed.p.fps.f64()).round() as i64;
        if to != ed.head() {
            ed.scrub(to);
        }
    }
    // small names for the three lines
    let mut x = area.left() + 6.0;
    for (name, color) in [(t!("3 s"), theme::GOOD), (t!("0.4 s"), theme::DIM), (t!("whole so far"), theme::TEXT)] {
        let g = paint.layout_no_wrap(name.into(), theme::SMALL, color);
        let w = g.size().x;
        paint.galley(pos2(x, area.top() + 6.0), g, color);
        x += w + 12.0;
    }
    if let Some(p) = r.hover_pos() {
        let i = ((secs(p.x) * 10.0) as usize).min(n - 1);
        paint.vline(p.x, area.y_range(), Stroke::new(1.0, theme::DIM));
        readout(ui.painter(), p, area, tf!("{}  {:.1} LUFS, peak {:.1} dB", clock(secs(p.x)), c.short[i], c.peak[i]));
    }
}
