use crate::model::*;
use crate::ui::widgets::{CARD_NAME, Card, grid};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Color32, Painter, Rect, TextureId, Ui, pos2, vec2};

/// how one clip can turn into the next
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let id = egui::Id::unique("transition to add");
    let mut picked: usize = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    let all = cuts(&ed.p);
    let (kind, name) = TransKind::ALL[picked];
    let button = egui::Button::new(format!("{name} on all cuts")).min_size(vec2(ui.available_width() - 4.0, 28.0));
    let r = ui.add_enabled(!all.is_empty(), button).on_disabled_hover_text(NO_CUT);
    if r.on_hover_text("Click a transition below to choose another one").clicked() {
        put(ed, kind, &all.iter().map(|c| c.0).collect::<Vec<_>>());
    }
    ui.add_space(4.0);

    let sides = sides(ed);
    let mut add = None;
    grid(ui, TransKind::ALL.len(), 104.0, |w| (w * 9.0 / 16.0).round() + CARD_NAME, &mut |ui, i, rect| {
        let (kind, name) = TransKind::ALL[i];
        let card = Card::new(ui, rect, name);
        let mut x = 0.5;
        if card.over {
            // stands still for a moment at both ends
            let t = ui.input(|i| i.time) % 1.8;
            x = ((t - 0.3) / 1.0).clamp(0.0, 1.0) as f32;
            ui.ctx().request_repaint();
        }
        draw(&ui.painter().with_clip_rect(card.pic.intersect(ui.clip_rect())), card.pic, kind, x, &sides);
        if i == picked {
            ui.painter().rect_stroke(card.pic, 3.0, egui::Stroke::new(1.5, theme::TEXT), egui::StrokeKind::Inside);
        }
        if card.r.clicked() {
            picked = i;
        }
        if card.plus(ui, "Put it on the cut closest to the playhead") {
            add = Some(kind);
        }
        card.drag(ui, kind, name, |paint, r| draw(paint, r, kind, 0.5, &sides));
    });
    ui.data_mut(|d| d.insert_temp(id, picked));

    if let Some(kind) = add {
        let head = ed.head();
        match all.iter().min_by_key(|c| (c.1 - head).abs()) {
            Some(&(clip, _)) => {
                put(ed, kind, &[clip]);
                ed.sel = [clip].into();
            }
            None => ed.say(NO_CUT),
        }
    }
}

const NO_CUT: &str = "A transition goes between two clips that touch. Split a clip or add another one.";

/// every clip that touches the one before it, and where. The main track comes first.
fn cuts(p: &Project) -> Vec<(Id, i64)> {
    let tracks = p.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.lock);
    tracks.flat_map(|t| (0..t.clips.len()).filter(|&i| t.before(i).is_some()).map(|i| (t.clips[i].id, t.clips[i].start))).collect()
}

fn put(ed: &mut Editor, kind: TransKind, clips: &[Id]) {
    let p = ed.edit();
    let usual = (p.fps.f64() / 2.0).round() as i64;
    for id in clips {
        if let Some(c) = p.clip_mut(*id) {
            // another kind keeps the length that was set before
            c.trans = Some(Trans { kind, len: c.trans.map_or(usual, |t| t.len).clamp(1, c.len) });
        }
    }
}

type Side = (Option<(TextureId, Rect)>, Color32);

/// pictures of the first two files, flat colours while there are none
fn sides(ed: &Editor) -> [Side; 2] {
    let pictures = ed.p.media.iter().filter_map(|m| Some((m, ed.strips.get(&m.path)?.as_ref()?)));
    let mut pictures = pictures.map(|(m, s)| (s.tex.id(), s.uv(m.dur * 0.1)));
    match (pictures.next(), pictures.next()) {
        (Some(a), Some(b)) => [(Some(a), Color32::WHITE), (Some(b), Color32::WHITE)],
        _ => [(None, theme::VIDEO_CLIP), (None, theme::TEXT_CLIP)],
    }
}

/// the same movements as in the renderer, which only draws whole projects
fn draw(paint: &Painter, area: Rect, kind: TransKind, x: f32, sides: &[Side; 2]) {
    let ease = x * x * (3.0 - 2.0 * x);
    let (w, h) = (area.width(), area.height());
    let side = |i: usize, rect: Rect, clip: Rect, alpha: f32| {
        let (picture, color) = sides[i];
        let paint = paint.with_clip_rect(clip.intersect(paint.clip_rect()));
        match picture {
            Some((t, uv)) => paint.image(t, rect, uv, color.gamma_multiply(alpha)),
            None => paint.rect_filled(rect, 0.0, color.gamma_multiply(alpha)),
        };
    };
    let push = |dx: f32, dy: f32| {
        side(0, area.translate(vec2(dx * w, dy * h) * ease), area, 1.0);
        side(1, area.translate(vec2(dx * w, dy * h) * (ease - 1.0)), area, 1.0);
    };
    let wipe = |clip: Rect| {
        side(0, area, area, 1.0);
        side(1, area, clip, 1.0);
    };
    match kind {
        TransKind::PushLeft => push(-1.0, 0.0),
        TransKind::PushRight => push(1.0, 0.0),
        TransKind::PushUp => push(0.0, -1.0),
        TransKind::PushDown => push(0.0, 1.0),
        TransKind::WipeLeft => wipe(Rect::from_min_max(pos2(area.right() - w * x, area.top()), area.max)),
        TransKind::WipeRight => wipe(Rect::from_min_max(area.min, pos2(area.left() + w * x, area.bottom()))),
        TransKind::WipeUp => wipe(Rect::from_min_max(pos2(area.left(), area.bottom() - h * x), area.max)),
        TransKind::WipeDown => wipe(Rect::from_min_max(area.min, pos2(area.right(), area.top() + h * x))),
        TransKind::Dissolve => {
            side(0, area, area, 1.0);
            side(1, area, area, x);
        }
        TransKind::Black => {
            // all black in the middle says nothing, so the still picture shows a moment later
            let x = if x == 0.5 { 0.75 } else { x };
            paint.rect_filled(area, 0.0, Color32::BLACK);
            side((x >= 0.5) as usize, area, area, (2.0 * x - 1.0).abs());
        }
        TransKind::Zoom => {
            side(0, Rect::from_center_size(area.center(), area.size() * (1.0 + ease)), area, 1.0);
            side(1, Rect::from_center_size(area.center(), area.size() * (0.5 + ease * 0.5)), area, ease);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_clips_that_touch_have_a_cut() {
        let mut p = Project::default();
        for (id, start) in [(1, 0), (2, 10), (3, 25), (4, 35)] {
            p.tracks[0].clips.push(Clip::new(id, Kind::Text(TextStyle::default()), start, 10));
        }
        assert_eq!(cuts(&p), [(2, 10), (4, 35)]);
        p.tracks[0].lock = true;
        assert_eq!(cuts(&p), []);
    }
}
