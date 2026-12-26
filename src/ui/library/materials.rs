use crate::media::Thumbs;
use crate::model::*;
use crate::ui::thumbs::Strip;
use crate::ui::widgets::{CARD_NAME, Card, empty, grid};
use crate::ui::{Editor, theme};
use eframe::egui::{Color32, ColorImage, Painter, Rect, TextEdit, TextureHandle, Ui, pos2};
use std::collections::HashMap;

/// Pictures of materials, all of them drawn by the renderer of the player.
#[derive(Default)]
pub struct Swatches {
    cards: HashMap<&'static str, TextureHandle>,
    /// the one under the mouse, and since when
    moving: Option<(&'static str, TextureHandle, f64)>,
    /// by clip, with what they were made of
    clips: HashMap<Id, (VisualEffect, (u32, u32), Strip)>,
}

impl Swatches {
    pub fn of(&self, c: &Clip) -> Option<&Strip> {
        self.clips.get(&c.id).filter(|_| c.material().is_some()).map(|s| &s.2)
    }
}

/// the moment cards show: a countdown and a progress bar are on their way then
const STILL: f64 = 2.2;
const CARD: (u32, u32) = (320, 180);

/// everything that can be put into a video without having a file
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let id = ui.scope_id().with("find");
    let mut word: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let wide = ui.available_width() - 4.0;
    ui.add_sized([wide, theme::ROW], TextEdit::singleline(&mut word).hint_text("Search backgrounds, patterns, countdown"));
    ui.add_space(4.0);
    let all: Vec<&'static MaterialPreset> = MATERIAL_PRESETS.iter().filter(|p| p.found(&word)).collect();
    ui.data_mut(|d| d.insert_temp(id, word));
    if all.is_empty() {
        let area = ui.available_rect_before_wrap();
        return empty(ui, area, "", "No material with that name", "Try another word, such as white, pattern or clock");
    }
    let (mut add, mut over) = (None, false);
    // a few each time, so opening the tab does not stop the window
    let mut left = 3;
    grid(ui, all.len(), 104.0, |w| (w * 9.0 / 16.0).round() + CARD_NAME, &mut |ui, i, rect| {
        let what = all[i];
        let card = Card::new(ui, rect, what.name);
        over |= card.over;
        let tex = if card.over { Some(moving(ed, ui, what)) } else { still(ed, ui, what, &mut left) };
        let draw = |paint: &Painter, r: Rect| {
            if let Some(t) = &tex {
                paint.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        };
        draw(ui.painter(), card.pic);
        if card.plus(ui, if what.top { "Add on top at the playhead" } else { "Add at the playhead, behind what is there" }) {
            add = Some(what);
        }
        // the timeline gives it an id and a place
        card.drag(ui, (TrackKind::Video, what.clip(ed.p.fps, ed.p.duration())), what.name, draw);
    });
    if !over {
        ed.swatches.moving = None;
    }
    if let Some(what) = add {
        put(ed, what);
    }
}

fn put(ed: &mut Editor, what: &MaterialPreset) {
    let head = ed.head();
    let mut c = what.clip(ed.p.fps, ed.p.duration() - head);
    let p = ed.edit();
    (c.id, c.start) = (p.id(), head);
    let id = c.id;
    if what.top {
        p.place_above(c);
    } else if p.place_ground(c) && p.of_kind(TrackKind::Video).first().is_some_and(|&t| p.tracks[t].at(head).is_some()) {
        ed.say("It lies behind the video. Make the video smaller to see it.");
    }
    ed.sel = [id].into();
}

fn picture(ed: &mut Editor, what: &MaterialPreset, secs: f64) -> Option<ColorImage> {
    let fps = Fps { num: 30, den: 1 };
    let now = what.clip(fps, 0).material_at(secs * 30.0)?;
    let f = ed.renderer.material_picture(&now, secs, CARD);
    Some(ColorImage::from_rgba_unmultiplied([f.w as usize, f.h as usize], &f.data))
}

/// The picture of a preset. None while others are drawn, `left` says how many more there is time for.
pub fn still(ed: &mut Editor, ui: &Ui, what: &'static MaterialPreset, left: &mut u32) -> Option<TextureHandle> {
    if !ed.swatches.cards.contains_key(what.name) {
        if *left == 0 {
            ui.ctx().request_repaint();
            return None;
        }
        *left -= 1;
        let image = picture(ed, what, STILL)?;
        ed.swatches.cards.insert(what.name, ui.ctx().load_texture("material", image, Default::default()));
    }
    ed.swatches.cards.get(what.name).cloned()
}

/// under the mouse it moves as it will in the video
fn moving(ed: &mut Editor, ui: &Ui, what: &'static MaterialPreset) -> TextureHandle {
    let now = ui.input(|i| i.time);
    let since = ed.swatches.moving.as_ref().filter(|m| m.0 == what.name).map_or(now, |m| m.2);
    let secs = STILL + now - since;
    // those that come to an end begin again
    let image = picture(ed, what, if what.top { secs % 5.0 } else { secs }).expect("presets are of kinds that exist");
    ui.ctx().request_repaint();
    match &mut ed.swatches.moving {
        Some((name, tex, _)) if *name == what.name => {
            tex.set(image, Default::default());
            tex.clone()
        }
        m => {
            let tex = ui.ctx().load_texture("moving material", image, Default::default());
            *m = Some((what.name, tex.clone(), since));
            tex
        }
    }
}

/// Have a picture of every material on the timeline, drawn again after it was changed.
pub fn refresh(ed: &mut Editor) {
    let p = ed.p.clone();
    let clips = || p.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| Some((c, c.material()?)));
    ed.swatches.clips.retain(|id, _| clips().any(|c| c.0.id == *id));
    // as high as a tall track, in the shape of the canvas
    let wide = (96.0 * p.w as f32 / p.h as f32).clamp(16.0, 400.0) as u32;
    let size = (wide, 96);
    let mut left = 4;
    for (c, m) in clips() {
        if ed.swatches.clips.get(&c.id).is_some_and(|s| (&s.0, s.1) == (m, size)) {
            continue;
        }
        if left == 0 {
            ed.ctx.request_repaint();
            break;
        }
        left -= 1;
        let t = ((STILL * p.fps.f64()) as i64).min(c.len / 2);
        let Some(now) = c.material_at(t as f64) else { continue };
        let f = ed.renderer.material_picture(&now, p.fps.secs(t + c.done), size);
        let strip = Strip::new(&ed.ctx, &Thumbs { w: f.w, h: f.h, every: 1e9, frames: vec![f.data] });
        ed.swatches.clips.insert(c.id, (m.clone(), size, strip));
    }
}
