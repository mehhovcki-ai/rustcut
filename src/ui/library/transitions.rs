use crate::media::Frame;
use crate::model::*;
use crate::ui::editor::Msg;
use crate::ui::library::effects::{RATE, landscape};
use crate::ui::library::ready;
use crate::ui::widgets::{CARD_NAME, Card, empty, grid, ring};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Color32, ColorImage, DragValue, Painter, Rect, TextEdit, TextureHandle, Ui, pos2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// files, and the second in them
type Sides = [(PathBuf, i64); 2];

/// Two pieces of the user's own footage, and what the transitions make of them.
#[derive(Default)]
pub struct Cut {
    from: Option<Sides>,
    frames: [Vec<Arc<Frame>>; 2],
    cards: HashMap<&'static str, TextureHandle>,
    /// the one under the mouse, and since when
    moving: Option<(&'static str, TextureHandle, f64)>,
}

/// how one clip can turn into the next
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let id = egui::Id::unique("transition to add");
    let (mut picked, mut word): (&'static str, String) = ui.data(|d| d.get_temp(id)).unwrap_or(("to_dissolve", String::new()));
    let all = cuts(&ed.p);
    ui.horizontal(|ui| {
        let field = (ui.available_width() - 118.0).max(60.0);
        ui.add_sized([field, theme::ROW], TextEdit::singleline(&mut word).hint_text("Search transitions"));
        ui.weak("Length");
        let mut secs = ed.settings.transition;
        let r = ui.add_sized([56.0, theme::ROW], DragValue::new(&mut secs).range(0.04..=10.0).speed(0.01).max_decimals(2).suffix(" s"));
        let r = r.on_hover_text("Of every new transition, however it is added");
        ed.settings.transition = secs;
        if r.drag_stopped() || r.lost_focus() {
            _ = ed.settings.save();
        }
    });
    ui.add_space(2.0);
    let name = TransKind::find(picked).map_or("", |k| k.look.name);
    let size = [ui.available_width() - 4.0, theme::BAR];
    let r = ui.add_enabled_ui(!all.is_empty(), |ui| ui.add_sized(size, egui::Button::new(format!("{name} on all cuts")))).inner;
    let r = r.on_disabled_hover_text(NO_CUT);
    if r.on_hover_text("Click a transition below to choose another one").clicked() {
        put(ed, picked, &all.iter().map(|c| c.0).collect::<Vec<_>>());
    }
    ui.add_space(4.0);

    let kinds: Vec<&'static TransKind> = TransKind::all().filter(|k| k.look.found(&word)).collect();
    if kinds.is_empty() {
        let area = ui.available_rect_before_wrap();
        empty(ui, area, "", "No transition with that name", "Try another word");
    }
    film(ed, &all);
    let (mut add, mut over) = (None, false);
    // a few each time, so opening the tab does not stop the window
    let mut left = 3;
    grid(ui, kinds.len(), 104.0, |w| (w * 9.0 / 16.0).round() + CARD_NAME, &mut |ui, i, rect| {
        let kind = kinds[i];
        let card = Card::new(ui, rect, kind.look.name);
        over |= card.over;
        let mut tex = still(ed, ui, kind, &mut left);
        if card.over && tex.is_some() {
            tex = moving(ed, ui, kind);
        }
        let draw = |paint: &Painter, r: Rect| {
            if let Some(t) = &tex {
                paint.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        };
        draw(ui.painter(), card.pic);
        if kind.look.key == picked {
            ring(ui.painter(), card.pic, true);
        }
        if card.r.clicked() {
            picked = kind.look.key;
        }
        if card.plus(ui, ed.settings.one_click, "Put it before the selected clip, or on the cut closest to the playhead") {
            add = Some(kind);
        }
        card.drag(ui, kind, kind.look.name, draw);
    });
    if !over {
        ed.cut.moving = None;
    }
    ui.data_mut(|d| d.insert_temp(id, (picked, word)));

    if let Some(kind) = add {
        add_one(ed, kind);
    }
}

/// before the selected clip, or on the cut closest to the playhead
pub fn add_one(ed: &mut Editor, kind: &TransKind) {
    let head = ed.head();
    match cuts(&ed.p).iter().min_by_key(|c| (!ed.sel.contains(&c.0), (c.1 - head).abs())) {
        Some(&(clip, _)) => {
            put(ed, kind.look.key, &[clip]);
            ed.sel = [clip].into();
            show_details(ed);
            ed.show_turn(clip);
        }
        None => ed.say(NO_CUT),
    }
}

/// The picture of one for a list. The pieces of footage it shows are looked for first.
pub fn small(ed: &mut Editor, ui: &Ui, kind: &'static TransKind, left: &mut u32) -> Option<TextureHandle> {
    film(ed, &cuts(&ed.p));
    still(ed, ui, kind, left)
}

const NO_CUT: &str = "A transition goes between two clips that touch. Split a clip or add another one.";

/// every clip that touches the one before it, and where. The main track comes first.
fn cuts(p: &Project) -> Vec<(Id, i64)> {
    let tracks = p.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.lock);
    tracks.flat_map(|t| (0..t.clips.len()).filter(|&i| t.before(i).is_some()).map(|i| (t.clips[i].id, t.clips[i].start))).collect()
}

/// Open the tab of the details that has the transition of the selected clip.
pub fn show_details(ed: &mut Editor) {
    let Some((t, i)) = ed.sel.first().and_then(|id| ed.p.find(*id)) else { return };
    let track = &ed.p.tracks[t];
    ed.open_tab = Some(match track.clips[i].kind {
        _ if track.kind == TrackKind::Audio => "Sound",
        Kind::Media(_) => "Video",
        _ => "Position",
    });
}

fn put(ed: &mut Editor, key: &str, clips: &[Id]) {
    let usual = ed.usual_turn();
    let p = ed.edit();
    for id in clips {
        if let Some(c) = p.clip_mut(*id) {
            c.turn_into(key, usual);
        }
    }
}

/// Get what is around the selected cut. Without one the last pieces stay, or they are of the first cut or files there are.
fn film(ed: &mut Editor, cuts: &[(Id, i64)]) {
    let p = ed.p.clone();
    let of = |id: Id| -> Option<Sides> {
        let (t, i) = p.find(id)?;
        let piece = |c: &Clip, at: f64| {
            let m = p.media_of(c).filter(|m| m.video && !m.is_line())?;
            Some((m.path.clone(), if m.still { 0 } else { at.min(m.dur - 1.0).max(0.0) as i64 }))
        };
        let (a, b) = (p.tracks[t].before(i)?, &p.tracks[t].clips[i]);
        Some([piece(a, a.moment(a.len as f64, p.fps) - 1.0)?, piece(b, b.moment(0.0, p.fps))?])
    };
    let any = || {
        let mut files = p.media.iter().filter(|m| m.video && !m.is_line());
        let a = files.next()?;
        let middle = |m: &Media| if m.still { 0 } else { (m.dur / 2.0) as i64 };
        Some([(a.path.clone(), 0), files.next().map_or((a.path.clone(), middle(a)), |b| (b.path.clone(), middle(b)))])
    };
    let have = ed.cut.from.as_ref().is_some_and(|f| f.iter().all(|f| p.media.iter().any(|m| m.path == f.0)));
    let chosen = ed.sel.iter().find_map(|id| of(*id));
    let want = if have { chosen } else { chosen.or_else(|| cuts.iter().find_map(|c| of(c.0))).or_else(any) };
    match want {
        Some(sides) if ed.cut.from.as_ref() != Some(&sides) => {
            ed.cut.from = Some(sides.clone());
            ed.spawn(move || {
                let read = |(path, at): &(PathBuf, i64)| {
                    let m = p.media.iter().find(|m| m.path == *path)?;
                    Some(crate::media::reel(m, *at as f64, RATE)).filter(|f| !f.is_empty())
                };
                let frames = sides.each_ref().map(|s| read(s).unwrap_or_else(|| vec![landscape(false)]));
                Msg::Do(Box::new(move |ed| {
                    // the mouse may have gone on to another cut
                    if ed.cut.from.as_ref() == Some(&sides) {
                        ed.cut.show(frames);
                    }
                }))
            });
        }
        None if !have && (ed.cut.from.is_some() || ed.cut.frames[0].is_empty()) => {
            ed.cut.from = None;
            ed.cut.show([vec![landscape(false)], vec![landscape(true)]]);
        }
        _ => {}
    }
}

impl Cut {
    fn show(&mut self, frames: [Vec<Frame>; 2]) {
        self.frames = frames.map(|f| f.into_iter().map(Arc::new).collect());
        self.cards.clear();
        self.moving = None;
    }
}

/// how it looks when it is added
fn picture(ed: &mut Editor, kind: &TransKind, x: f32, frame: usize) -> Option<ColorImage> {
    let [a, b] = [0, 1].map(|i| ed.cut.frames[i].get(frame % ed.cut.frames[i].len().max(1)).cloned());
    let f = ed.renderer.turn_picture([&a?, &b?], &Trans::new(kind.look.key, 1), x);
    Some(ColorImage::from_rgba_unmultiplied([f.w as usize, f.h as usize], &f.data))
}

fn still(ed: &mut Editor, ui: &Ui, kind: &'static TransKind, left: &mut u32) -> Option<TextureHandle> {
    let key = kind.look.key;
    if !ed.cut.cards.contains_key(key) {
        if !ready(ed, ui, [&kind.look].into_iter()) {
            return None;
        }
        if *left == 0 {
            ui.ctx().request_repaint();
            return None;
        }
        *left -= 1;
        let image = picture(ed, kind, kind.shown, 0)?;
        ed.cut.cards.insert(key, ui.ctx().load_texture("transition", image, Default::default()));
    }
    ed.cut.cards.get(key).cloned()
}

/// Under the mouse it plays, and stands still for a moment at both ends.
fn moving(ed: &mut Editor, ui: &Ui, kind: &'static TransKind) -> Option<TextureHandle> {
    let (now, key) = (ui.input(|i| i.time), kind.look.key);
    let since = ed.cut.moving.as_ref().filter(|m| m.0 == key).map_or(now, |m| m.2);
    let t = now - since;
    let x = ((t % 1.8 - 0.3) / 1.0).clamp(0.0, 1.0);
    let image = picture(ed, kind, x as f32, (t % 1.8 * RATE) as usize)?;
    ui.ctx().request_repaint();
    match &mut ed.cut.moving {
        Some((k, tex, _)) if *k == key => tex.set(image, Default::default()),
        m => *m = Some((key, ui.ctx().load_texture("moving transition", image, Default::default()), since)),
    }
    ed.cut.moving.as_ref().map(|m| m.1.clone())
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
