use crate::media::Thumbs;
use crate::model::*;
use crate::render::shape_picture;
use crate::ui::library::ready;
use crate::ui::thumbs::Strip;
use crate::ui::widgets::{CARD_NAME, Card, empty, grid, icons};
use crate::ui::{Action, Editor, theme};
use eframe::egui::{Color32, ColorImage, Painter, Rect, TextEdit, TextureHandle, Ui, pos2};
use std::collections::HashMap;

/// what the clip shows, the size of the pictures, and how long the clip is and what was cut off its front
type Made = (Kind, (u32, u32), (i64, i64));

/// Pictures of materials, all of them drawn by the renderer of the player.
#[derive(Default)]
pub struct Swatches {
    cards: HashMap<&'static str, TextureHandle>,
    /// the one under the mouse, and since when
    moving: Option<(&'static str, TextureHandle, f64)>,
    /// by clip, with what they were made of
    clips: HashMap<Id, (Made, Strip)>,
}

impl Swatches {
    pub fn of(&self, c: &Clip) -> Option<&Strip> {
        self.clips.get(&c.id).filter(|_| c.material().is_some() || c.shape().is_some()).map(|s| &s.1)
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
    // no picture of its own, but people look for it among the things to insert
    let adjust = word.to_lowercase().split_whitespace().all(|w| "adjustment layer effect on everything below".contains(w));
    ui.data_mut(|d| d.insert_temp(id, word));
    if all.is_empty() && !adjust {
        let area = ui.available_rect_before_wrap();
        return empty(ui, area, "", "No material with that name", "Try another word, such as white, pattern or clock");
    }
    let (mut add, mut over) = (None, false);
    // a few each time, so opening the tab does not stop the window
    let mut left = 3;
    grid(ui, all.len() + adjust as usize, 104.0, |w| (w * 9.0 / 16.0).round() + CARD_NAME, &mut |ui, i, rect| {
        let Some(&what) = all.get(i) else { return adjustment(ed, ui, rect) };
        let card = Card::new(ui, rect, what.name);
        over |= card.over;
        let mut tex = still(ed, ui, what, &mut left);
        if card.over && tex.is_some() {
            tex = Some(moving(ed, ui, what));
        }
        let draw = |paint: &Painter, r: Rect| {
            if let Some(t) = &tex {
                paint.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        };
        draw(ui.painter(), card.pic);
        if card.plus(
            ui,
            ed.settings.one_click,
            if what.top { "Add on top at the playhead" } else { "Add at the playhead, behind what is there" },
        ) {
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

/// a clip whose effects work on everything below it
fn adjustment(ed: &mut Editor, ui: &mut Ui, rect: Rect) {
    let card = Card::new(ui, rect, "Adjustment layer");
    let draw = |paint: &Painter, r: Rect| {
        paint.rect_filled(r, theme::ROUND, theme::ADJUST_CLIP);
        icons::paint(paint, r.center(), icons::CIRCLE_HALF, 28.0, theme::TEXT, false);
    };
    draw(ui.painter(), card.pic);
    if card.plus(ui, ed.settings.one_click, "Add over everything, its effects work on all that is below") {
        ed.act(Action::AddAdjustment);
    }
    let clip = Clip::new(0, Kind::Adjust, 0, (ed.p.fps.f64() * 5.0).round() as i64);
    card.drag(ui, (TrackKind::Video, clip), "Adjustment layer", draw);
}

pub fn put(ed: &mut Editor, what: &MaterialPreset) {
    let head = ed.head();
    let mut c = what.clip(ed.p.fps, ed.p.duration() - head);
    let p = ed.edit();
    (c.id, c.start) = (p.id(), head);
    let id = c.id;
    if what.top {
        p.place_on_top(c);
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
        let kind = what.clip(Fps { num: 30, den: 1 }, 0).material_at(0.0).map(|m| m.kind);
        if !ready(ed, ui, kind.into_iter()) {
            return None;
        }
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

/// Have a picture of every material and shape on the timeline, drawn again after it was changed.
pub fn refresh(ed: &mut Editor) {
    let p = ed.p.clone();
    let clips = || p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.material().is_some() || c.shape().is_some());
    ed.swatches.clips.retain(|id, _| clips().any(|c| c.id == *id));
    // as high as a tall track, in the shape of the canvas
    let wide = (96.0 * p.w as f32 / p.h as f32).clamp(16.0, 400.0) as u32;
    let size = (wide, 96);
    let mut left = 4;
    for c in clips() {
        let made = (c.kind.clone(), size, (c.len, c.done));
        if ed.swatches.clips.get(&c.id).is_some_and(|s| s.0 == made) {
            continue;
        }
        if left == 0 {
            ed.ctx.request_repaint();
            break;
        }
        left -= 1;
        let Some(m) = c.material() else {
            // all of it, not the moment before it is drawn, in its own shape as the details lay it where it is
            let t = c.drawn_in().unwrap_or(0) as f64;
            let own = c.shape_at(t, p.w as f32 / p.h as f32).map_or([1.0; 2], |s| s.size());
            let size = ((96.0 * own[0] / own[1]).clamp(24.0, 800.0) as u32, 96);
            let mut f = shape_picture(c, t, size, false);
            f.data.chunks_exact_mut(4).for_each(|p| {
                let a = p[3].max(1) as u32;
                (0..3).for_each(|i| p[i] = (p[i] as u32 * 255 / a).min(255) as u8);
            });
            let strip = Strip::new(&ed.ctx, &Thumbs { w: size.0, h: size.1, every: 1e9, frames: vec![f.data] });
            ed.swatches.clips.insert(c.id, (made, strip));
            continue;
        };
        let (all, still) = (p.fps.secs(c.done + c.len), p.fps.secs(c.done) + STILL.min(p.fps.secs(c.len / 2)));
        // clocks show what they say at every moment, of anything else one picture is enough
        let clock = ["mat_leader", "mat_timer", "mat_progress"].contains(&m.kind.as_str());
        let every = if clock { (all / 20.0).ceil().max(1.0) } else { 1e9 };
        let moments = (0..).map(|i| i as f64 * every).take_while(|s| *s < all);
        let moments: Vec<f64> = if clock { moments.map(|s| (s + every * 0.2).min(all)).collect() } else { vec![still] };
        let draw = |secs: f64| {
            let now = c.material_at(secs * p.fps.f64() - c.done as f64)?;
            Some(ed.renderer.material_picture(&now, secs, size).data)
        };
        let Some(frames) = moments.into_iter().map(draw).collect::<Option<Vec<_>>>() else { continue };
        let strip = Strip::new(&ed.ctx, &Thumbs { w: size.0, h: size.1, every, frames });
        ed.swatches.clips.insert(c.id, (made, strip));
    }
}
