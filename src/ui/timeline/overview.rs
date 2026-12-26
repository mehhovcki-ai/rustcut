use super::drag::{Drag, Grip};
use super::{Lanes, View};
use crate::model::*;
use crate::ui::{Editor, theme};
use eframe::egui::{self, CursorIcon, Mesh, Rect, Response, Stroke, StrokeKind, pos2, vec2};

/// frames per point of the strip, with a little room after the last clip
pub(super) fn step(p: &Project, rect: Rect) -> f64 {
    p.end().max(1) as f64 * 1.02 / rect.width() as f64
}

/// The strip is a map for projects longer than the lanes. When everything is in view it would only repeat
/// the timeline at another scale, so it stays empty.
fn needless(ed: &Editor, l: &Lanes) -> bool {
    ed.p.end() as f64 <= (l.rect.width() / l.scale) as f64
}

/// the part of the strip that the lanes show
fn window(ed: &Editor, l: &Lanes, rect: Rect) -> Rect {
    let x = |f: f64| (rect.left() + (f / step(&ed.p, rect)) as f32).clamp(rect.left(), rect.right());
    let (a, b) = (x(l.scroll), x(l.frame(l.rect.right())));
    Rect::from_x_y_ranges(a.min(rect.right() - 6.0)..=b.max(a + 6.0), rect.y_range())
}

/// Drag the window to scroll, its ends to zoom. A click goes to that place.
pub(super) fn input(ed: &mut Editor, v: &mut View, l: &Lanes, ui: &egui::Ui, bar: &Response) {
    let Some(pos) = bar.hover_pos().filter(|_| !needless(ed, l)) else { return };
    let w = window(ed, l, bar.rect);
    let side = if (pos.x - w.left()).abs() <= 5.0 {
        -1
    } else if (pos.x - w.right()).abs() <= 5.0 {
        1
    } else {
        0
    };
    let icon = match side {
        0 if w.contains(pos) => CursorIcon::Grab,
        0 => CursorIcon::Default,
        _ => CursorIcon::ResizeHorizontal,
    };
    ui.set_cursor_icon(icon);
    let frame = (pos.x - bar.rect.left()) as f64 * step(&ed.p, bar.rect);
    if ui.input(|i| i.pointer.primary_pressed()) {
        if side == 0 && !w.contains(pos) {
            ed.scroll = (frame - (l.rect.width() / l.scale) as f64 / 2.0).max(0.0);
        }
        v.drag = Some(Drag::new(Grip::Window { scroll: ed.scroll, scale: ed.scale, side, strip: bar.rect }, l, pos));
    }
    if bar.clicked() && side == 0 {
        ed.scrub(frame.round() as i64);
    }
}

pub(super) fn paint(ed: &Editor, v: &View, l: &Lanes, ui: &egui::Ui, rect: Rect) {
    let paint = ui.painter().with_clip_rect(rect);
    if needless(ed, l) {
        return;
    }
    paint.rect_filled(rect, 0.0, theme::BACK);
    let step = step(&ed.p, rect);
    let x = |f: i64| rect.left() + (f as f64 / step) as f32;
    let rows = l.rows(&ed.p);
    // the main track is what a scene is found by, so it gets the room
    let main = ed.p.of_kind(TrackKind::Video).first().copied();
    let part = |t: usize| if Some(t) == main { 4.0 } else { 1.0 };
    let all: f32 = rows.iter().map(|r| part(r.t)).sum();
    let mut y = rect.top() + 2.0;
    for row in &rows {
        let track = &ed.p.tracks[row.t];
        let high = (rect.height() - 4.0) / all * part(row.t);
        let mut drawn = f32::MIN;
        for c in &track.clips {
            let (a, b) = (x(c.start), x(c.end()));
            // many clips share one point in a long project
            if b - drawn < 1.0 {
                continue;
            }
            drawn = b;
            let mut paint = paint.clone();
            if c.off {
                paint.set_opacity(0.35);
            }
            let r = Rect::from_min_size(pos2(a, y), vec2((b - a - 0.5).max(0.5), (high - 0.5).max(1.0)));
            let strip = ed.strip(c).filter(|_| track.kind == TrackKind::Video);
            match (&c.kind, strip) {
                _ if ed.sel.contains(&c.id) && high < 6.0 => paint.rect_filled(r, 0.0, theme::accent()),
                (_, None) if c.color.is_some() => paint.rect_filled(r, 0.0, theme::clip(c.color.unwrap())),
                (Kind::Text(_), _) => paint.rect_filled(r, 0.0, theme::TEXT_CLIP),
                (Kind::Adjust, _) => paint.rect_filled(r, 0.0, theme::ADJUST_CLIP),
                (Kind::Visual(_), _) => paint.rect_filled(r, 0.0, theme::AUDIO_CLIP),
                (Kind::Controller | Kind::Camera(_) | Kind::Light(_), _) => paint.rect_filled(r, 0.0, theme::CONTROLLER),
                (Kind::Material(_) | Kind::Shape(_), None) => paint.rect_filled(r, 0.0, theme::MATERIAL_CLIP),
                // the film in its own colours, so a scene is found by how it looks
                (_, Some(s)) => {
                    let mut mesh = Mesh::default();
                    for i in 0..(r.width() / 3.0).ceil() as usize {
                        let part =
                            Rect::from_x_y_ranges(r.left() + i as f32 * 3.0..=r.right().min(r.left() + (i + 1) as f32 * 3.0), r.y_range());
                        let k = (part.center().x - r.left()) as f64 * step;
                        mesh.add_colored_rect(part, s.color(c.moment(k, ed.p.fps)));
                    }
                    paint.add(mesh)
                }
                _ => paint.rect_filled(r, 0.0, if track.kind == TrackKind::Audio { theme::AUDIO_CLIP } else { theme::VIDEO_CLIP }),
            };
            if ed.lit.is_some_and(|m| c.kind == Kind::Media(m)) {
                paint.rect_stroke(r, 0.0, Stroke::new(1.0, theme::TEXT), StrokeKind::Inside);
            }
            if ed.sel.contains(&c.id) {
                paint.rect_stroke(r, 0.0, Stroke::new(1.5, theme::accent()), StrokeKind::Inside);
            }
        }
        y += high;
    }
    super::behind_the_end(&ed.p, &paint, rect, x);
    let w = window(ed, l, rect);
    paint.rect(w, theme::ROUND, theme::TEXT.gamma_multiply(0.06), Stroke::new(1.0, theme::DIM), StrokeKind::Inside);
    paint.vline(x(v.head), rect.y_range(), Stroke::new(1.0, theme::accent()));
}
