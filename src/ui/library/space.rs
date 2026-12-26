//! Things in space: ready scenes, a camera and its ways to move, lights, a floor.
use crate::model::*;
use crate::ui::inspector::place::bounds;
use crate::ui::widgets::{CARD_NAME, Card, empty, grid};
use crate::ui::{Editor, theme};
use eframe::egui::{Color32, ColorImage, Painter, Rect, TextEdit, TextureHandle, Ui, pos2, vec2};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

const CARD: (u32, u32) = (320, 180);
/// how long the little films on the cards are
const LEN: i64 = 90;

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let id = ui.scope_id().with("find");
    let mut word: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let wide = ui.available_width() - 4.0;
    ui.add_sized([wide, theme::ROW], TextEdit::singleline(&mut word).hint_text("Search camera, light, floor, title"));
    ui.add_space(4.0);
    let all: Vec<&'static SpacePreset> = SPACE_PRESETS.iter().filter(|p| p.found(&word)).collect();
    ui.data_mut(|d| d.insert_temp(id, word));
    if all.is_empty() {
        let area = ui.available_rect_before_wrap();
        return empty(ui, area, "", "Nothing with that name", "Try another word, such as camera or light");
    }
    let mut add = None;
    let mut left = 2;
    grid(ui, all.len(), 104.0, |w| (w * 9.0 / 16.0).round() + CARD_NAME, &mut |ui, i, rect| {
        let what = all[i];
        let card = Card::new(ui, rect, what.name);
        let tex = picture(ed, ui, what, card.over, &mut left);
        let draw = |paint: &Painter, r: Rect| {
            if let Some(t) = &tex {
                paint.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        };
        draw(ui.painter(), card.pic);
        if card.plus(ui, what.hint) || card.r.clicked() {
            add = Some(what);
        }
    });
    if let Some(what) = add {
        put(ed, what);
    }
}

/// How far down a clip reaches at the playhead: 0 is the middle of the canvas, 0.5 its lower edge.
fn feet(ed: &mut Editor, p: &Project, c: &Clip) -> f32 {
    let canvas = vec2(p.w as f32, p.h as f32);
    let t = (ed.head() - c.start).clamp(0, c.len - 1) as f64;
    let b = bounds(c, t, ed.renderer.natural(p, c).into(), canvas);
    (b.top() + b.height() * ed.renderer.ground(p, c)) / canvas.y - 0.5
}

/// A text that stands on a floor grows upwards: after `ids` were changed since `was`, their feet are where they have been.
pub fn keep_standing(ed: &mut Editor, was: &Arc<Project>, ids: &BTreeSet<Id>) {
    if Arc::ptr_eq(was, &ed.p) {
        return;
    }
    let now = ed.p.clone();
    for id in ids {
        let (Some(a), Some(b)) = (was.clip(*id), now.clip(*id)) else { continue };
        if b.space.is_none() || a.kind == b.kind && a.params == b.params || now.floor_of(b).is_none() {
            continue;
        }
        let by = feet(ed, was, a) - feet(ed, &now, b);
        if by.abs() > 1e-4
            && let Some(c) = ed.edit().clip_mut(*id)
        {
            let y = c.anim(Param::Y);
            y.v += by;
            y.keys.iter_mut().for_each(|k| k.v += by);
        }
    }
}

/// For the selected clips, or those at the playhead. Where there is nothing for it, it brings a title.
pub fn put(ed: &mut Editor, what: &'static SpacePreset) {
    let head = ed.head();
    let mut ids = ed.p.space_for(what, &ed.selected(), head);
    if what.name == "Photos in space" && ids.len() < 2 {
        ed.say("Put two or more pictures or videos into the timeline and select them, then they fly past the camera");
        return;
    }
    let title = ids.is_empty() && what.wants_a_thing();
    if title {
        let c = Clip::title(&ed.p);
        let p = ed.edit();
        let id = p.id();
        p.place_above(Clip { id, start: head, ..c });
        ids = [id].into();
    }
    // the floor is where the lowest of them ends
    let p = ed.p.clone();
    let low = ids.iter().filter_map(|id| p.clip(*id)).map(|c| feet(ed, &p, c)).fold(f32::MIN, f32::max);
    let low = if ids.is_empty() { 0.35 } else { low.clamp(-1.0, 1.0) };
    let new = ed.edit().put_in_space(what, &ids, head, low);
    let Some(id) = new else { return };
    if title {
        // so one can type over it at once
        (ed.sel, ed.focus_text) = (ids, true);
        return;
    }
    ed.sel = [id].into();
    ed.open_tab = match ed.p.clip(id) {
        Some(c) if c.camera().is_some() => Some("Camera"),
        Some(c) if c.light().is_some() => Some("Light"),
        _ => None,
    };
    if let Some((from, end)) = ed.p.clip(id).map(|c| (c.start, c.end()))
        && !(from..end).contains(&head)
    {
        ed.seek(from);
    }
}

/// a title and some coloured sheets, with the thing done to them
fn film(what: &'static SpacePreset) -> Project {
    let mut p = Project { magnetic: false, ..Default::default() };
    let mut add = |c: Clip, at: [f32; 3], size: f32| {
        let id = p.id();
        let mut c = Clip { id, start: 0, len: LEN, ..c };
        [Param::X, Param::Y, Param::Z].into_iter().zip(at).for_each(|(p, v)| c.anim(p).v = v);
        c.anim(Param::Scale).v = size;
        c.stand(true);
        p.place_on_top(c);
        id
    };
    let sheet = |rgb: [f32; 3]| {
        let mut c = MATERIAL_PRESETS.iter().find(|m| m.kind == "mat_solid").expect("it is in the table").clip(Fps { num: 30, den: 1 }, 0);
        let slots = c.picture_slots()[0].parts();
        slots.into_iter().zip(rgb).for_each(|(s, v)| c.anim_mut(s).into_iter().for_each(|a| a.v = v));
        c
    };
    const ONE: [f32; 3] = [0.95, 0.55, 0.25];
    const TWO: [f32; 3] = [0.35, 0.62, 0.85];
    const THREE: [f32; 3] = [0.55, 0.78, 0.45];
    let mut ids = BTreeSet::new();
    let mut low = 0.25;
    match what.name {
        "Photos in space" => {
            for rgb in [ONE, TWO, THREE, ONE] {
                ids.insert(add(sheet(rgb), [0.0; 3], 1.0));
            }
        }
        "Title in a room" => {
            let title = Clip::title(&Project::default());
            ids.insert(add(title, [0.0; 3], 1.3));
            low = 0.11;
        }
        "Turning" => _ = ids.insert(add(sheet(ONE), [0.0; 3], 0.55)),
        _ => {
            ids.insert(add(sheet(TWO), [-0.24, 0.0, 0.7], 0.42));
            ids.insert(add(sheet(THREE), [0.3, -0.02, 1.4], 0.5));
            ids.insert(add(sheet(ONE), [0.06, 0.06, 0.0], 0.36));
        }
    }
    p.put_in_space(what, &ids, 0, low);
    // a light alone falls on nothing one would know it by
    if what.name == "Floor" || what.name.ends_with("ight") || what.name == "Lamp" || what.name == "Sun" {
        let by = |name: &str| SPACE_PRESETS.iter().find(|s| s.name == name).expect("it is in the table");
        if what.name != "Floor" {
            p.put_in_space(by("Floor"), &ids, 0, low);
        }
        p.put_in_space(by("Around"), &ids, 0, low);
    }
    p
}

/// the moment a card shows
fn still(what: &SpacePreset) -> i64 {
    // at half way most of them look at it straight on
    if what.name == "Title in a room" { LEN * 2 / 5 } else { LEN / 4 }
}

/// The picture of a preset. Under the mouse it moves, None while others are drawn.
fn picture(ed: &mut Editor, ui: &Ui, what: &'static SpacePreset, over: bool, left: &mut u32) -> Option<TextureHandle> {
    let id = ui.scope_id().with("pictures");
    let mut all: HashMap<&'static str, TextureHandle> = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let since = id.with(what.name);
    let mut make = |frame: i64| {
        let mut f = ed.renderer.project_picture(&film(what), frame, CARD);
        f.data.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        ColorImage::from_rgba_unmultiplied([f.w as usize, f.h as usize], &f.data)
    };
    if over {
        let now = ui.input(|i| i.time);
        let from: f64 = ui.data_mut(|d| *d.get_temp_mut_or(since, now));
        // it goes there and comes back
        let t = (((now - from) * 30.0) as i64 + LEN / 2) % (2 * LEN);
        ui.ctx().request_repaint();
        let image = make(if t < LEN { t } else { 2 * LEN - 1 - t });
        let mut tex = all.get("").cloned().unwrap_or_else(|| ui.ctx().load_texture("moving 3D", image.clone(), Default::default()));
        tex.set(image, Default::default());
        all.insert("", tex.clone());
        ui.data_mut(|d| d.insert_temp(id, all));
        return Some(tex);
    }
    ui.data_mut(|d| d.remove_temp::<f64>(since));
    if let Some(tex) = all.get(what.name) {
        return Some(tex.clone());
    }
    if *left == 0 {
        ui.ctx().request_repaint();
        return None;
    }
    *left -= 1;
    let tex = ui.ctx().load_texture("3D", make(still(what)), Default::default());
    all.insert(what.name, tex.clone());
    ui.data_mut(|d| d.insert_temp(id, all));
    Some(tex)
}

/// Not a test: every card large, at its start, as it is shown and at its end.
/// `cargo test space_cards -- --ignored`, `ONLY=floor` for some
#[test]
#[ignore]
fn space_cards() {
    use crate::render::{Gpu, Renderer};
    let mut r = Renderer::new(Gpu::headless().unwrap());
    let only = std::env::var("ONLY").unwrap_or_default();
    let d = crate::media::tests::dir("space_cards");
    for what in SPACE_PRESETS.iter().filter(|w| w.found(&only)) {
        let p = film(what);
        let mut all = vec![];
        for f in [2, still(what), LEN - 2] {
            all.extend(r.project_picture(&p, f, (640, 360)).data);
        }
        all.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        let raw = d.join("raw");
        std::fs::write(&raw, all).unwrap();
        let out = format!("shots/card-{}.png", what.name.to_lowercase().replace(' ', "-"));
        let args = ["-f", "rawvideo", "-pix_fmt", "rgba", "-s", "640x1080", "-i", raw.to_str().unwrap()];
        crate::media::tests::make(&args, std::path::Path::new(&out));
    }
    crate::media::tests::clear(&d);
}
