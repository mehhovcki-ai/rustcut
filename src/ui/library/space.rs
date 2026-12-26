//! Things in space: ready scenes, a camera and its ways to move, lights, a floor.
use crate::model::*;
use crate::ui::inspector::place::bounds;
use crate::ui::library::ready;
use crate::ui::widgets::{CARD_NAME, Card, choice, empty, grid};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Color32, ColorImage, Painter, Rect, Sense, TextEdit, TextureHandle, Ui, pos2, vec2};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

const CARD: (u32, u32) = (320, 180);
/// how long the little films on the cards are
const LEN: i64 = 90;

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let id = ui.scope_id().with("find");
    let mut word: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let wide = ui.available_width() - 4.0;
    ui.add_sized([wide, theme::ROW], TextEdit::singleline(&mut word).hint_text(t!("Search camera, light, gold, neon")));
    ui.add_space(4.0);
    // whoever looks for a word finds it in both parts
    let part = id.with("part");
    let mut thick: bool = ui.data(|d| d.get_temp(part)).unwrap_or(false);
    if word.trim().is_empty() {
        let row = ui.allocate_exact_size(vec2(wide, theme::ROW), Sense::hover()).0;
        let parts = [
            (t!("Scenes"), t!("A room, cameras, lights, a floor"), !thick),
            (t!("Thick"), t!("Titles, logos and photos made of gold, glass, neon"), thick),
        ];
        if let Some(i) = choice(ui, row, &parts) {
            thick = i == 1;
            ui.data_mut(|d| d.insert_temp(part, thick));
        }
        ui.add_space(4.0);
    }
    let find = !word.trim().is_empty();
    let scenes = SPACE_PRESETS.iter().filter(|p| if find { p.found(&word) } else { !thick }).map(What::Scene);
    let solids = SOLID_PRESETS.iter().filter(|p| if find { p.found(&word) } else { thick }).map(What::Solid);
    let all: Vec<What> = scenes.chain(solids).collect();
    ui.data_mut(|d| d.insert_temp(id, word));
    if all.is_empty() {
        let area = ui.available_rect_before_wrap();
        return empty(ui, area, "", "Nothing with that name", "Try another word, such as camera or light");
    }
    match cards(ed, ui, &all, false) {
        Some(What::Scene(what)) => put(ed, what),
        Some(What::Solid(what)) => thicken(ed, what),
        None => {}
    }
}

/// Titles in 3D, for the tab where one looks for titles. Like the flat ones there each is a new one.
pub fn titles(ed: &mut Editor, ui: &mut Ui) {
    let room = SPACE_PRESETS.iter().filter(|p| p.name == "Title in a room").map(What::Scene);
    let all: Vec<What> = room.chain(SOLID_PRESETS.iter().map(What::Solid)).collect();
    let Some(what) = cards(ed, ui, &all, true) else { return };
    ed.sel.clear();
    let c = match what {
        What::Scene(_) => Clip::title(&ed.p),
        What::Solid(s) => s.title(&ed.p),
    };
    let head = ed.head();
    let id = ed.edit().title_at(c, head);
    if let What::Scene(s) = what {
        ed.sel = [id].into();
        put(ed, s);
    }
    (ed.sel, ed.focus_text) = ([id].into(), true);
}

/// The one to add. `new`: it always is a new title, and is added like all other new things.
fn cards(ed: &mut Editor, ui: &mut Ui, all: &[What], new: bool) -> Option<What> {
    let mut add = None;
    let mut left = 1;
    grid(ui, all.len(), 104.0, |w| (w * 9.0 / 16.0).round() + CARD_NAME, &mut |ui, i, rect| {
        let what = all[i];
        let card = Card::new(ui, rect, t!(what.name()));
        let tex = picture(ed, ui, what, card.over, &mut left);
        let draw = |paint: &Painter, r: Rect| {
            if let Some(t) = &tex {
                paint.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        };
        draw(ui.painter(), card.pic);
        if card.plus(ui, ed.settings.one_click, if new { t!("Add at the playhead") } else { what.hint() }) {
            add = Some(what);
        }
        if let What::Solid(s) = what {
            card.drag(ui, (TrackKind::Video, s.title(&ed.p)), t!(s.name), draw);
        }
    });
    add
}

/// the picture of a scene
pub fn scene_picture(ed: &mut Editor, ui: &Ui, what: &'static SpacePreset, left: &mut u32) -> Option<TextureHandle> {
    picture(ed, ui, What::Scene(what), false, left)
}

/// the picture of a look for something thick
pub fn solid_picture(ed: &mut Editor, ui: &Ui, what: &'static SolidPreset, left: &mut u32) -> Option<TextureHandle> {
    picture(ed, ui, What::Solid(what), false, left)
}

/// what is on a card
#[derive(Clone, Copy)]
enum What {
    Scene(&'static SpacePreset),
    Solid(&'static SolidPreset),
}

impl What {
    fn name(self) -> &'static str {
        match self {
            What::Scene(s) => s.name,
            What::Solid(s) => s.name,
        }
    }
    fn hint(self) -> &'static str {
        match self {
            What::Scene(s) => s.hint,
            What::Solid(_) => "For the selected text, shape, emoji or logo, or a new title",
        }
    }
    fn film(self) -> Project {
        match self {
            What::Scene(s) => film(s),
            What::Solid(s) => {
                let mut p = Project { magnetic: false, ..Default::default() };
                // black on black shows nothing, nor does glass with nothing behind it
                // stays English, these are looked up
                let behind = match s.name {
                    "Black gloss" | "Chocolate" | "Block" => "Studio",
                    "Glass" | "Ice" | "Paper" => "Ocean",
                    _ => "Night",
                };
                let ground = MATERIAL_PRESETS.iter().find(|m| m.name == behind).expect("it is in the table");
                let ground = Clip { id: p.id(), len: LEN, ..ground.clip(p.fps, 0) };
                p.place_on_top(ground);
                let mut c = s.title(&p);
                if let Kind::Text(t) = &mut c.kind {
                    (t.text, t.size) = (t!("Abc").into(), 560.0);
                }
                let id = p.id();
                let len = c.len;
                (c.id, c.len) = (id, LEN);
                c.fit_keys(len);
                p.place_on_top(c);
                p
            }
        }
    }
    fn still(self) -> i64 {
        match self {
            What::Scene(s) => still(s),
            What::Solid(_) => LEN / 5,
        }
    }
}

/// Make the selected clips thick, or a new title. A video that fills the canvas is not meant, as with a title in a room.
pub fn thicken(ed: &mut Editor, what: &'static SolidPreset) {
    let chosen = ed.selected();
    let ids: BTreeSet<Id> = ed.p.for_space(&chosen, ed.head()).into_iter().filter(|id| chosen.contains(id) && ed.p.shaped(*id)).collect();
    if !ids.is_empty() {
        let p = ed.edit();
        ids.iter().for_each(|id| p.clip_mut(*id).into_iter().for_each(|c| what.put(c)));
        return;
    }
    let (head, c) = (ed.head(), what.title(&ed.p));
    let id = ed.edit().title_at(c, head);
    (ed.sel, ed.focus_text) = ([id].into(), true);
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
        ids = [ed.edit().title_at(c, head)].into();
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
    let new = ed.p.clip(id);
    ed.open_tab = new.filter(|c| c.camera().is_some()).map(|_| "Camera");
    ed.open_tab = new.filter(|c| c.light().is_some()).map(|_| "Light").or(ed.open_tab);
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
        // stays English, these are looked up
        let of = ["Floor", "Around"].map(|name| SPACE_PRESETS.iter().find(|s| s.name == name).expect("it is in the table"));
        if what.name != "Floor" {
            p.put_in_space(of[0], &ids, 0, low);
        }
        p.put_in_space(of[1], &ids, 0, low);
    }
    p
}

/// the moment a card shows
fn still(what: &SpacePreset) -> i64 {
    // at half way most of them look at it straight on
    if what.name == "Title in a room" { LEN * 2 / 5 } else { LEN / 4 }
}

/// The picture of a preset. Under the mouse it moves, None while others are drawn.
fn picture(ed: &mut Editor, ui: &Ui, what: What, over: bool, left: &mut u32) -> Option<TextureHandle> {
    let id = egui::Id::unique("3D pictures");
    let mut all: HashMap<&'static str, TextureHandle> = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let since = id.with(what.name());
    let make = |ed: &mut Editor, frame: i64| {
        let mut f = ed.renderer.project_picture(&what.film(), frame, CARD);
        f.data.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        ColorImage::from_rgba_unmultiplied([f.w as usize, f.h as usize], &f.data)
    };
    // its still picture comes first, with everything both need
    if over && all.contains_key(what.name()) {
        let now = ui.input(|i| i.time);
        let from: f64 = ui.data_mut(|d| *d.get_temp_mut_or(since, now));
        // it goes there and comes back
        let t = (((now - from) * 30.0) as i64 + LEN / 2) % (2 * LEN);
        ui.ctx().request_repaint();
        let image = make(ed, if t < LEN { t } else { 2 * LEN - 1 - t });
        let mut tex = all.get("").cloned().unwrap_or_else(|| ui.ctx().load_texture("moving 3D", image.clone(), Default::default()));
        tex.set(image, Default::default());
        all.insert("", tex.clone());
        ui.data_mut(|d| d.insert_temp(id, all));
        return Some(tex);
    }
    ui.data_mut(|d| d.remove_temp::<f64>(since));
    if let Some(tex) = all.get(what.name()) {
        return Some(tex.clone());
    }
    if *left == 0 {
        ui.ctx().request_repaint();
        return None;
    }
    // it takes a second or more, and the window goes on
    if !ed.renderer.warm_space(everything_in_space) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
        return None;
    }
    let film = what.film();
    let grounds = film.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| c.material()?.kind()).collect::<Vec<_>>();
    if !ready(ed, ui, grounds.into_iter()) {
        return None;
    }
    *left -= 1;
    let tex = ui.ctx().load_texture("3D", make(ed, what.still()), Default::default());
    all.insert(what.name(), tex.clone());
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
    let scenes = SPACE_PRESETS.iter().filter(|w| w.found(&only)).map(What::Scene);
    for what in scenes.chain(SOLID_PRESETS.iter().filter(|w| w.found(&only)).map(What::Solid)) {
        let p = what.film();
        let mut all = vec![];
        for f in [2, what.still(), LEN - 2] {
            all.extend(r.project_picture(&p, f, (640, 360)).data);
        }
        all.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        let raw = d.join("raw");
        std::fs::write(&raw, all).unwrap();
        let out = format!("shots/card-{}.png", what.name().to_lowercase().replace(' ', "-"));
        let args = ["-f", "rawvideo", "-pix_fmt", "rgba", "-s", "640x1080", "-i", raw.to_str().unwrap()];
        crate::media::tests::make(&args, std::path::Path::new(&out));
    }
    crate::media::tests::clear(&d);
}
