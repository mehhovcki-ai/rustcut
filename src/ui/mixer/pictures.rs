//! Pictures of what an effect does, some of them can be grabbed.
use super::dim;
use super::settings::field;
use crate::audio::{Heard, Looker, SPAN, Whose, Worn, apply, curve, eq_db, mono, spread, worn};
use crate::model::{Shape as Band_, *};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align2, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, remap, vec2};

/// the picture that belongs to an effect. `level` goes in right now, `cut` is taken off, both in dB.
pub fn show(ed: &Editor, ui: &mut Ui, whose: Whose, fx: &Fx, (level, cut): (f32, f32)) {
    let mut both = |out: &dyn Fn(f32) -> f32| {
        ui.horizontal(|ui| {
            transfer(ui, out, level);
            reduction(ui, cut, 160.0);
        });
    };
    match fx {
        Fx::Compressor(c) => both(&|i| i - c.cut(i) + c.makeup),
        Fx::Expander(e) => both(&|i| i - e.cut(i)),
        Fx::Gate(g) => both(&|i| if i >= g.threshold { i } else { i + g.floor }),
        Fx::DeEsser(_) | Fx::Transients(_) | Fx::Wind(_) | Fx::Isolate(_) => reduction(ui, cut, 0.0),
        Fx::Noise(n) => spectrum(ed, ui, whose, Some(n)),
        Fx::Hum(_) => spectrum(ed, ui, whose, None),
        Fx::Reverb(r) => room(ui, r),
        Fx::Delay(d) => echoes(ui, d),
        Fx::Distortion(d) => bent(ui, d),
        Fx::Declip(d) => tops(ed, ui, whose, fx, d),
        _ => {}
    }
}

/// how loud the room still is, over time
fn room(ui: &mut Ui, r: &Reverb) {
    let (rect, paint) = field(ui, 90.0);
    let long = r.decay * 1.15 + 0.1;
    let x = |s: f32| rect.left() + s / long * rect.width();
    let y = |db: f32| remap(db.max(-60.0), 0.0..=-60.0, rect.top() + 14.0..=rect.bottom());
    let marks = (1..=(long / 0.5) as usize).map(|k| k as f32 * 0.5);
    grid(&paint, marks.map(|s| ([pos2(x(s), rect.top()), pos2(x(s), rect.bottom())], s.fract() == 0.0)));
    let from = r.before * 0.001;
    let wet = to_db((2.0 * r.mix).min(1.0)).max(-50.0);
    paint.vline(x(0.0) + 1.0, y(0.0)..=rect.bottom(), Stroke::new(2.0, theme::TEXT));
    let line = [
        pos2(x(from), rect.bottom()),
        pos2(x(from), y(wet)),
        pos2(x(from + r.decay), y(wet - 60.0)),
        pos2(x(from + r.decay), rect.bottom()),
    ];
    paint.add(Shape::convex_polygon(line.to_vec(), theme::RAISED, Stroke::new(1.5, theme::TEXT)));
    let text = tf!("{:.1} s", r.decay);
    paint.text(rect.right_top() + vec2(-4.0, 3.0), Align2::RIGHT_TOP, text, theme::SMALL, theme::DIM);
}

/// every echo as a bar, on both sides when they jump
fn echoes(ui: &mut Ui, d: &Delay) {
    let (rect, paint) = field(ui, 90.0);
    let long = 2.5;
    let x = |s: f32| rect.left() + 4.0 + s / long * (rect.width() - 8.0);
    let mid = if d.sides { rect.center().y } else { rect.bottom() };
    let high = mid - rect.top() - 6.0;
    paint.vline(x(0.0), mid - high * (2.0 - 2.0 * d.mix).min(1.0)..=mid, Stroke::new(3.0, theme::TEXT));
    let mut loud = (2.0 * d.mix).min(1.0);
    for k in 1..60 {
        let at = k as f32 * d.time * 0.001;
        if at > long || loud < 0.01 {
            break;
        }
        // to the left goes up, to the right goes down
        let to = if d.sides && k % 2 == 0 { mid + high * loud } else { mid - high * loud };
        paint.line_segment([pos2(x(at), mid), pos2(x(at), to)], Stroke::new(3.0, theme::DIM));
        loud *= d.feedback;
    }
    if d.sides {
        paint.hline(rect.x_range(), mid, Stroke::new(1.0, theme::LINE));
        paint.text(rect.right_top() + vec2(-4.0, 3.0), Align2::RIGHT_TOP, t!("left"), theme::SMALL, theme::DIM);
        paint.text(rect.right_bottom() - vec2(4.0, 3.0), Align2::RIGHT_BOTTOM, t!("right"), theme::SMALL, theme::DIM);
    }
}

/// The next four seconds of the tape: the line bends with the pitch and gets thin where the sound drops out, the dots are
/// ticks, the grey below is hiss.
pub fn tape(ui: &mut Ui, t: &Aged, from: i64) {
    let (rect, paint) = field(ui, 90.0);
    let hiss = (to_db(t.hiss * t.age) / 40.0 + 1.0).clamp(0.0, 1.0) * 24.0;
    paint.rect_filled(rect.with_min_y(rect.bottom() - hiss), 0.0, theme::RAISED);
    let each = 4 * SR / 360;
    for x in 0..360 {
        let at = (from / each + x) * each;
        let left = rect.left() + (at - from) as f32 / each as f32;
        let [now, next] = [at, at + each].map(|at| worn(t, at, each));
        let y = |w: &Worn| rect.center().y - 6.0 - w.pitch * 900.0;
        paint.line_segment([pos2(left, y(&now)), pos2(left + 1.0, y(&next))], Stroke::new(1.0 + 5.0 * now.level.powi(2), theme::TEXT));
        if now.tick > 0.004 {
            let high = (1.0 + to_db(now.tick) / 50.0).clamp(0.1, 1.0);
            paint.circle_filled(pos2(left, rect.bottom() - 6.0 - high * 20.0), 0.8 + 1.6 * high, theme::KEY);
        }
    }
}

/// a wave going in, and what comes out of it
fn bent(ui: &mut Ui, d: &Distortion) {
    let (rect, paint) = field(ui, 90.0);
    let drive = from_db(d.drive) as f64;
    let y = |v: f32| rect.center().y - v.clamp(-1.1, 1.1) * (rect.height() / 2.0 - 8.0);
    paint.hline(rect.x_range(), rect.center().y, Stroke::new(1.0, theme::LINE));
    let wave = |k: usize| 0.5 * (k as f64 / 90.0 * std::f64::consts::TAU).sin();
    let step = 2f64.powf(1.0 - d.bits as f64);
    let out = |k: usize| match d.kind {
        Dirt::Crush => ((wave(k / 6 * 6) * drive).clamp(-1.0, 1.0) / step).round() * step,
        kind => curve(kind, wave(k) * drive),
    };
    let line = |f: &dyn Fn(usize) -> f64| (0..=180).map(|k| pos2(rect.left() + k as f32 * 2.0, y(f(k) as f32))).collect::<Vec<_>>();
    paint.add(Shape::line(line(&wave), Stroke::new(1.0, theme::DIM)));
    paint.add(Shape::line(line(&out), Stroke::new(2.0, theme::TEXT)));
}

/// so many samples of the sound around the playhead, None where nothing plays
fn around(ed: &Editor, whose: Whose, count: usize) -> Option<Vec<f32>> {
    let head = ed.head();
    let c = match whose {
        Whose::Clip(id) => ed.p.clip(id)?,
        Whose::Strip(i) => {
            let t = ed.p.strip(i)?;
            &t.clips[t.at(head)?]
        }
    };
    let pcm = ed.bank.peek(ed.p.media_of(c)?, Heard::by(c))?;
    let at = c.sample_at((head - c.start).clamp(0, c.len - 1) as f64, ed.p.fps);
    let gain = from_db(c.gain);
    Some((0..count as i64).map(|i| mono(pcm.samples(), at + i) * gain).collect())
}

/// the sound at the playhead as frequencies
fn now(ed: &Editor, whose: Whose) -> Option<Vec<f32>> {
    let v = around(ed, whose, SPAN)?;
    let mut bins = vec![0f32; SPAN / 2];
    Looker::new(SPAN).look(|i| v[i], &mut bins);
    Some(bins)
}

/// the loudest 15 ms at the playhead: where the wave was cut off, and what is drawn over it
fn tops(ed: &Editor, ui: &mut Ui, whose: Whose, fx: &Fx, d: &Declip) {
    const WIDE: usize = 720;
    let (rect, paint) = field(ui, 130.0);
    let Some(v) = around(ed, whose, 3 * SPAN) else {
        paint.text(rect.center(), Align2::CENTER_CENTER, t!("Move the playhead onto the sound"), theme::BODY, theme::DIM);
        return;
    };
    let old: Vec<[f32; 2]> = v.iter().map(|v| [*v; 2]).collect();
    let new = apply(fx, &old);
    let middle = SPAN..2 * SPAN;
    let top = middle.max_by(|a, b| new[*a][0].abs().total_cmp(&new[*b][0].abs())).unwrap_or(SPAN);
    let part = top - WIDE / 2..top + WIDE / 2;
    let high = new[part.clone()].iter().chain(&old[part.clone()]).fold(1e-3, |m, v| v[0].abs().max(m)) * 1.1;
    let y = |v: f32| rect.center().y - v / high * rect.height() / 2.0;
    let line = |v: &[[f32; 2]]| {
        let each = v[part.clone()].iter().enumerate().step_by(2);
        each.map(|(i, v)| pos2(rect.left() + i as f32 / WIDE as f32 * rect.width(), y(v[0]))).collect::<Vec<_>>()
    };
    paint.hline(rect.x_range(), rect.center().y, Stroke::new(1.0, theme::LINE));
    for limit in [d.cut.up, -d.cut.down].into_iter().filter(|l| *l != 0.0) {
        paint.hline(rect.x_range(), y(limit), Stroke::new(1.0, theme::KEY));
    }
    paint.add(Shape::line(line(&new), Stroke::new(2.0, theme::TEXT)));
    paint.add(Shape::line(line(&old), Stroke::new(1.0, theme::DIM)));
}

/// The sound of this moment, and the noise that was learned as a line through it.
fn spectrum(ed: &Editor, ui: &mut Ui, whose: Whose, noise: Option<&Noise>) {
    let (rect, paint) = field(ui, 150.0);
    let hz = SR as f32 / SPAN as f32;
    let x = |f: f32| rect.left() + (f / 30.0).ln() / (20000f32 / 30.0).ln() * rect.width();
    let y = |db: f32| remap(db.clamp(-110.0, 0.0), 0.0..=-110.0, rect.y_range());
    grid(
        &paint,
        [50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0]
            .into_iter()
            .map(|f: f32| ([pos2(x(f), rect.top()), pos2(x(f), rect.bottom())], f.log10().fract() == 0.0)),
    );
    for (f, text) in [(100.0, "100"), (1000.0, "1k"), (10000.0, "10k")] {
        paint.text(pos2(x(f) + 3.0, rect.bottom() - 2.0), Align2::LEFT_BOTTOM, text, theme::SMALL, theme::DIM);
    }
    if let Some(bins) = now(ed, whose) {
        // two points wide each, the loudest of the frequencies that share them
        let bin = |x: f32| 30.0 * (20000f32 / 30.0).powf(x / rect.width()) / hz;
        for k in 0..(rect.width() / 2.0) as usize {
            let (from, to) = (bin(k as f32 * 2.0) as usize, bin(k as f32 * 2.0 + 2.0) as usize);
            let top = bins[from.min(bins.len() - 1)..=to.min(bins.len() - 1)].iter().copied().fold(0.0, f32::max);
            let left = rect.left() + k as f32 * 2.0;
            paint.rect_filled(Rect::from_min_max(pos2(left, y(to_db(top))), pos2(left + 2.0, rect.bottom())), 0.0, theme::ON);
        }
    } else {
        paint.text(rect.center(), Align2::CENTER_CENTER, t!("Move the playhead onto the sound"), theme::BODY, theme::DIM);
    }
    if let Some(n) = noise.filter(|n| n.profile.known()) {
        let line = spread(&n.profile).into_iter().enumerate().skip(2);
        let points = line.map(|(i, p)| pos2(x(i as f32 * hz), y(10.0 * p.max(1e-12).log10() + n.more)));
        paint.add(Shape::line(points.collect(), Stroke::new(2.0, theme::KEY)));
        paint.text(rect.right_top() + vec2(-4.0, 3.0), Align2::RIGHT_TOP, t!("noise"), theme::SMALL, theme::KEY);
    }
}

fn grid(paint: &Painter, lines: impl Iterator<Item = ([Pos2; 2], bool)>) {
    for (l, strong) in lines {
        paint.line_segment(l, Stroke::new(1.0, if strong { theme::LINE } else { dim(theme::LINE) }));
    }
}

/// the equaliser as a curve with a point for each band
pub fn equaliser(ui: &mut Ui, eq: &mut Eq, band: &mut usize) {
    let (rect, _) = ui.allocate_exact_size(vec2(360.0, 180.0), Sense::hover());
    let paint = ui.painter_at(rect);
    let all = |f: f32| (f / 20.0).ln() / 1000f32.ln(); // 20 Hz to 20 kHz
    let x = |f: f32| rect.left() + all(f) * rect.width();
    let y = |db: f32| remap(db, 24.0..=-24.0, rect.y_range());
    paint.rect_filled(rect, theme::ROUND, theme::BACK);
    let up = [50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0];
    grid(&paint, up.into_iter().map(|f| ([pos2(x(f), rect.top()), pos2(x(f), rect.bottom())], f.log10().fract() == 0.0)));
    let across = [-18.0, -12.0, -6.0, 0.0, 6.0, 12.0, 18.0];
    grid(&paint, across.into_iter().map(|d| ([pos2(rect.left(), y(d)), pos2(rect.right(), y(d))], d == 0.0)));
    let small = theme::SMALL;
    for (f, text) in [(100.0, "100"), (1000.0, "1k"), (10000.0, "10k")] {
        paint.text(pos2(x(f) + 3.0, rect.bottom() - 2.0), Align2::LEFT_BOTTOM, text, small.clone(), theme::DIM);
    }
    for d in [-12.0, 12.0] {
        paint.text(pos2(rect.left() + 3.0, y(d)), Align2::LEFT_BOTTOM, format!("{d:+}"), small.clone(), theme::DIM);
    }
    let points = (0..=180).map(|i| {
        let f = 20.0 * 1000f32.powf(i as f32 / 180.0);
        pos2(x(f), y(eq_db(eq, f)))
    });
    paint.add(Shape::line(points.collect(), Stroke::new(2.0, theme::TEXT)));

    for (i, shape) in Eq::SHAPES.into_iter().enumerate() {
        let b = &mut eq.bands[i];
        let flat = matches!(shape, Band_::LowCut | Band_::HighCut);
        let at = pos2(x(b.freq), y(if flat { 0.0 } else { b.gain }));
        let r = ui.interact(Rect::from_center_size(at, vec2(18.0, 18.0)), ui.scope_id().with(("band", i)), Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, Eq::NAMES[i]));
        if r.clicked() || r.drag_started() {
            *band = i;
        }
        if r.double_clicked() {
            b.on = !b.on;
        }
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged() && r.drag_delta() != egui::Vec2::ZERO) {
            b.on = true;
            b.freq = (20.0 * 1000f32.powf((p.x - rect.left()) / rect.width())).clamp(20.0, 20000.0);
            if !flat {
                b.gain = remap(p.y, rect.y_range(), 24.0..=-24.0).clamp(-24.0, 24.0);
            }
        }
        if r.hovered() {
            let turn = ui.input(|i| i.smooth_scroll_delta().y);
            if turn != 0.0 {
                b.q = (b.q * (turn * 0.005).exp()).clamp(0.1, 10.0);
            }
        }
        let color = if i == *band { theme::accent() } else { theme::TEXT };
        if b.on {
            paint.circle_filled(at, 5.0, color);
        } else {
            paint.circle(at, 4.5, theme::BACK, Stroke::new(1.0, dim(color)));
        }
        r.on_hover_text(tf!("{}. Wheel: sharpness. Double click: on or off", t!(Eq::NAMES[i])));
    }
}

/// what comes out for what goes in, in dB, with the level of this moment on it
fn transfer(ui: &mut Ui, out: impl Fn(f32) -> f32, level: f32) {
    let rect = ui.allocate_exact_size(vec2(160.0, 160.0), Sense::hover()).0;
    let paint = ui.painter_at(rect);
    let at = |i: f32, o: f32| pos2(remap(i, -60.0..=0.0, rect.x_range()), remap(o, 0.0..=-60.0, rect.y_range()));
    paint.rect_filled(rect, theme::ROUND, theme::BACK);
    let marks = [-48.0, -36.0, -24.0, -12.0];
    grid(&paint, marks.into_iter().flat_map(|d| [([at(d, -60.0), at(d, 0.0)], false), ([at(-60.0, d), at(0.0, d)], false)]));
    grid(&paint, std::iter::once(([at(-60.0, -60.0), at(0.0, 0.0)], true)));
    paint.add(Shape::line(
        (0..=120).map(|i| at(i as f32 / 2.0 - 60.0, out(i as f32 / 2.0 - 60.0))).collect(),
        Stroke::new(2.0, theme::TEXT),
    ));
    if level > -60.0 {
        paint.circle_filled(at(level, out(level)), 4.5, theme::KEY);
    }
    paint.text(rect.right_bottom() - vec2(4.0, 3.0), Align2::RIGHT_BOTTOM, crate::lang::text_in("signal", "in"), theme::SMALL, theme::DIM);
    paint.text(rect.left_top() + vec2(4.0, 3.0), Align2::LEFT_TOP, crate::lang::text_in("signal", "out"), theme::SMALL, theme::DIM);
}

/// how much an effect takes off right now, standing when it has a height
fn reduction(ui: &mut Ui, cut: f32, height: f32) {
    let stand = height > 0.0;
    ui.with_layout(if stand { egui::Layout::top_down(egui::Align::Min) } else { *ui.layout() }, |ui| {
        ui.weak(tf!("Takes off {cut:.1} dB"));
        let size = if stand { vec2(16.0, height - 24.0) } else { vec2(ui.available_width(), 8.0) };
        let rect = ui.allocate_exact_size(size, Sense::hover()).0;
        ui.painter().rect_filled(rect, 0.0, theme::BACK);
        let part = (cut / 24.0).clamp(0.0, 1.0);
        let bar =
            if stand { rect.with_max_y(rect.top() + rect.height() * part) } else { rect.with_max_x(rect.left() + rect.width() * part) };
        ui.painter().rect_filled(bar, 0.0, theme::KEY);
    });
}
