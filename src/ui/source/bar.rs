//! The bar under the source player: look along the whole file, and mark a part with the grips.
use crate::audio::{PEAK, Pcm};
use crate::model::*;
use crate::ui::{Editor, theme};
use eframe::egui::{self, Color32, CursorIcon, Rect, Sense, Shape, Stroke, pos2, vec2};

/// width of the grips at the in and out point
const GRIP: f32 = 9.0;

/// loudness of `from..to` seconds, centred in `rect`
pub fn wave(paint: &egui::Painter, rect: Rect, pcm: &Pcm, from: f64, to: f64, color: Color32) {
    let per = (to - from).max(1e-6) * (SR / PEAK) as f64 / rect.width().max(1.0) as f64;
    let first = from * (SR / PEAK) as f64;
    let lines = (0..rect.width() as usize).filter_map(|x| {
        let a = (first + x as f64 * per) as usize;
        let b = ((first + (x + 1) as f64 * per) as usize).max(a + 1).min(pcm.peaks.len());
        let top = *pcm.peaks.get(a..b)?.iter().max()? as f32 / 255.0;
        let half = (top * rect.height() / 2.0).max(0.5);
        let y = rect.center().y;
        Some(Shape::vline(rect.left() + x as f32 + 0.5, y - half..=y + half, Stroke::new(1.0, color)))
    });
    paint.extend(lines);
}

/// The whole file from left to right: click or drag to look at a place, drag the grips to mark a part.
pub fn show(ed: &mut Editor, ui: &mut egui::Ui, all: Rect, p: &Project) {
    let m = &p.media[0];
    let len = p.duration();
    // the grips sit outside the marked part, so there has to be room for them at both ends
    let rect = all.shrink2(vec2(GRIP, 0.0));
    let x_of = |f: f64| rect.left() + (f / len as f64) as f32 * rect.width();
    let at = |x: f32| ((x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * len as f64;

    let bar = ui.interact(all, ui.scope_id().with("scrub"), Sense::click_and_drag());
    let mouse = bar.interact_pointer_pos().or(bar.hover_pos());
    let frame = mouse.map(|m| (at(m.x) as i64).min(len - 1));
    if let Some(f) = frame.filter(|_| bar.is_pointer_button_down_on()) {
        if f != ed.source_head() || ed.viewer.skim.is_some() {
            ed.source_scrub(f);
        }
    } else if !bar.hovered() || ed.viewer.rate != 0.0 {
        ed.viewer.skim = None;
    } else if ui.input(|i| i.pointer.is_moving()) {
        ed.viewer.skim = frame;
    }

    let (from, to) = ed.viewer.marks();
    let mut a = from.map_or(0, |s| (s * p.fps.f64()).round() as i64).clamp(0, len);
    let mut b = to.map_or(len, |s| (s * p.fps.f64()).round() as i64).clamp(0, len);
    let mut hot = [false; 2];
    for (i, hot) in hot.iter_mut().enumerate() {
        let x = if i == 0 { x_of(a as f64) - GRIP } else { x_of(b as f64) };
        let grip = Rect::from_min_size(pos2(x, all.top()), vec2(GRIP, all.height()));
        let r = ui.interact(grip, ui.scope_id().with(("grip", i)), Sense::click_and_drag());
        *hot = r.hovered() || r.dragged();
        if let Some(m) = r.interact_pointer_pos().filter(|_| r.dragged()) {
            if i == 0 {
                a = (at(m.x + GRIP / 2.0).round() as i64).clamp(0, b - 1);
            } else {
                b = (at(m.x - GRIP / 2.0).round() as i64).clamp(a + 1, len);
            }
            let secs = |f: i64, edge: i64| (f != edge).then(|| p.fps.secs(f));
            ed.viewer.mark(secs(a, 0), secs(b, len), true);
            ed.viewer.skim = Some(if i == 0 { a } else { b - 1 });
        } else if r.drag_stopped() {
            ed.viewer.skim = None;
        } else if r.clicked() {
            ed.source_seek(if i == 0 { a } else { b - 1 });
        }
        r.on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
    }

    let paint = ui.painter_at(all);
    paint.rect_filled(rect, 0.0, theme::BACK);
    let (mut top, mut low) = rect.split_top_bottom_at_fraction(0.6);
    if !m.audio {
        top = rect;
    } else if !m.video {
        low = rect;
    }
    if m.video
        && let Some(strip) = ed.strip_of(m)
    {
        let paint = paint.with_clip_rect(top);
        let w = top.height() * strip.aspect;
        for i in 0..(top.width() / w).ceil() as usize {
            let r = Rect::from_min_size(top.min + vec2(i as f32 * w, 0.0), vec2(w, top.height()));
            let secs = p.fps.secs(at(r.center().x) as i64);
            let (tex, uv) = ed.picture_of(m, secs, 0.0, w).unwrap_or((strip.tex.id(), strip.uv(secs)));
            paint.image(tex, r, uv, Color32::WHITE);
        }
    }
    if m.audio {
        paint.rect_filled(low, 0.0, theme::body(theme::AUDIO_CLIP));
        match ed.bank.get(&p, m, crate::audio::Heard::plain()) {
            Some(pcm) => wave(&paint, low, &pcm, 0.0, p.fps.secs(len), theme::GOOD),
            None if ed.bank.error(m, crate::audio::Heard::plain()).is_none() => {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(200))
            }
            None => {}
        }
    }

    let marked = (from, to) != (None, None);
    let (xa, xb) = (x_of(a as f64), x_of(b as f64));
    let shade = theme::BACK.gamma_multiply(0.7);
    paint.rect_filled(Rect::from_min_max(rect.min, pos2(xa, rect.bottom())), 0.0, shade);
    paint.rect_filled(Rect::from_min_max(pos2(xb, rect.top()), rect.max), 0.0, shade);
    for (i, x) in [xa - GRIP, xb].into_iter().enumerate() {
        let grip = Rect::from_min_size(pos2(x, all.top()), vec2(GRIP, all.height()));
        let color = if marked || hot[i] { theme::TEXT } else { theme::ON };
        paint.rect_filled(grip, theme::ROUND, color);
        let c = grip.center();
        paint.vline(c.x, c.y - 5.0..=c.y + 5.0, Stroke::new(1.0, theme::BACK));
    }
    if marked {
        for y in [all.top() + 1.0, all.bottom() - 1.0] {
            paint.hline(xa..=xb, y, Stroke::new(2.0, theme::TEXT));
        }
    }
    // in the middle of its frame, so the first and the last one can be seen
    let line = |f: i64, s: Stroke| paint.vline(x_of(f as f64 + 0.5), all.y_range(), s);
    if let Some(f) = ed.viewer.skim {
        line(f, Stroke::new(1.0, theme::TEXT));
    }
    line(ed.source_head(), Stroke::new(2.0, theme::accent()));
}
