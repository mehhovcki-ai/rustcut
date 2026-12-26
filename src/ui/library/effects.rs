use crate::lang;
use crate::media::Frame;
use crate::model::*;
use crate::ui::editor::Msg;
use crate::ui::inspector::effects::{TAB, targets};
use crate::ui::library::ready;
use crate::ui::widgets::{CARD_NAME, Card, dropdown, empty, grid};
use crate::ui::{Editor, theme};
use eframe::egui::{Color32, ColorImage, Painter, Rect, TextEdit, TextureHandle, Ui, pos2, vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// what is dragged from here onto a clip, see `Clip::put_effects`
pub type Dragged = Vec<VisualEffect>;

/// A short piece of the user's own footage, and what the effects make of it.
#[derive(Default)]
pub struct Reel {
    /// the file, and the second in it
    pub from: Option<(PathBuf, i64)>,
    pub frames: Vec<Arc<Frame>>,
    /// by name, with the effects it was drawn with
    cards: HashMap<String, (Vec<VisualEffect>, TextureHandle)>,
    /// the one under the mouse, and since when
    pub moving: Option<(String, TextureHandle, f64)>,
}

/// pictures per second in there
pub const RATE: f64 = crate::render::CARD_RATE.num as f64;

impl Reel {
    pub fn put(&mut self, frames: Vec<Frame>) {
        self.frames = frames.into_iter().map(Arc::new).collect();
        self.cards.clear();
        self.moving = None;
    }
}

/// all effects, to put on a clip
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let id = ui.scope_id().with("find");
    let (mut word, mut group): (String, &'static str) = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        let list = (ui.available_width() * 0.42).min(124.0);
        let field = (ui.available_width() - list - 14.0).max(60.0);
        ui.add_sized([field, theme::ROW], TextEdit::singleline(&mut word).hint_text(t!("Search effects")));
        dropdown("groups", list, t!(if group.is_empty() { t!("All") } else { group })).show_ui(ui, |ui| {
            ui.selectable_value(&mut group, "", t!("All"));
            let mut last = "";
            for k in EffectKind::all().filter(|k| std::mem::replace(&mut last, k.group) != k.group) {
                ui.selectable_value(&mut group, k.group, t!(k.group));
            }
        });
    });
    ui.add_space(4.0);
    let all = found(&word, group);
    ui.data_mut(|d| d.insert_temp(id, (word, group)));
    if all.is_empty() {
        let area = ui.available_rect_before_wrap();
        empty(ui, area, "", "No effect with that name", "Try another word, or choose All");
        return;
    }

    film(ed);
    let (mut add, mut over, mut lay) = (None, None, None);
    // a few each time, so opening the tab does not stop the window
    let mut left = 3;
    grid(ui, all.len(), 104.0, |w| (w * 9.0 / 16.0).round() + CARD_NAME, &mut |ui, i, rect| {
        let kind = all[i];
        let card = Card::new(ui, rect, t!(kind.name));
        let what = vec![VisualEffect::new(1, kind)];
        // what is only a tool until somebody uses it shows what it can do
        let shown = example(kind).unwrap_or_else(|| what.clone());
        let mut tex = still(ed, ui, kind.key, &shown, &mut left);
        if card.over && tex.is_some() {
            over = Some(kind);
            tex = moving(ed, ui, kind.key, &shown);
        }
        let draw = |paint: &Painter, r: Rect| {
            if let Some(t) = &tex {
                paint.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        };
        draw(ui.painter(), card.pic);
        if card.plus(ui, ed.settings.one_click, "Add to the clip that is selected or at the playhead") {
            add = Some(kind);
        }
        card.r.context_menu(|ui| {
            if offer(ui) {
                lay = Some(kind);
            }
        });
        card.drag(ui, what, t!(kind.name), draw);
    });
    if over.is_none() {
        ed.reel.moving = None;
    }
    if let Some(kind) = lay {
        alone(ed, &[VisualEffect::new(1, kind)]);
    } else if let Some(kind) = add {
        put(ed, kind);
    } else if let Some(kind) = over.filter(|_| !ui.input(|i| i.pointer.any_down())) {
        // the player shows it on the clip itself
        let ids = targets(ed);
        if !ids.is_empty() {
            ed.try_on(&ids, |c| _ = c.add_effect(kind));
        }
    }
}

/// For the cards of the colour effects, which leave the picture alone until something is set.
pub fn example(kind: &EffectKind) -> Option<Vec<VisualEffect>> {
    const BEND: &[f32] = &[0.0, 0.0, 0.3, 0.16, 0.7, 0.86, 1.0, 1.0, 2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 2.0];
    static ALL: [(&str, &[(&str, &[f32])]); 5] = [
        ("colour", &[("contrast", &[0.4]), ("saturation", &[0.5])]),
        ("wheels", &[("lift_tint", &[0.3, -0.5]), ("gain_tint", &[-0.5, 0.35])]),
        ("curves", &[("all", BEND)]),
        ("balance", &[("temperature", &[0.6])]),
        ("selective", &[("width", &[180.0]), ("low", &[0.45]), ("hue", &[150.0])]),
    ];
    if kind.key == LUT {
        // colours change places a little, as in the films of old
        let mix = |[r, g, b]: [f32; 3]| [0.05 + 0.95 * r.powf(0.8), 0.9 * g + 0.05 * r, 0.18 + 0.6 * b].map(half);
        let data = Cube::plain(9).data.iter().map(|c| mix(c.map(unhalf))).collect();
        let table = Cube::new("example".into(), 9, [[0.0; 3], [1.0; 3]], data).ok()?;
        return Some(vec![VisualEffect { lut: Some(Arc::new(table).into()), ..VisualEffect::new(1, kind) }]);
    }
    let (_, values) = ALL.iter().find(|e| e.0 == kind.key)?;
    let line = |v: &f32| Anim { v: *v, ..Default::default() };
    let values = values.iter().map(|(key, v)| (key.to_string(), v.iter().map(line).collect())).collect();
    Some(vec![VisualEffect { values, ..VisualEffect::new(1, kind) }])
}

/// On the timeline as a clip of its own, for the menus of the cards and when there is no clip it could go on.
pub fn alone(ed: &mut Editor, what: &[VisualEffect]) {
    if ed.p.duration() == 0 {
        return ed.say("Add a video or a photo first, an effect needs something below it");
    }
    ed.add_layer(what, None);
    ed.say("It is a clip of its own and works on everything below it. Drag its ends to where it should begin and stop.");
}

/// in the menu of a card
pub fn offer(ui: &mut Ui) -> bool {
    let hint = t!("At the playhead, as a clip of its own that works on everything below. Or drag the card there");
    ui.button(t!("Put it on the timeline")).on_hover_text(hint).clicked()
}

pub fn put(ed: &mut Editor, kind: &'static EffectKind) {
    let ids = targets(ed);
    if ids.is_empty() {
        return alone(ed, &[VisualEffect::new(1, kind)]);
    }
    for id in &ids {
        if let Some(c) = ed.edit().clip_mut(*id) {
            c.add_effect(kind);
        }
    }
    ed.go_see(&ids);
    ed.sel = ids;
    ed.open_tab = Some(TAB);
}

fn found(words: &str, group: &str) -> Vec<&'static EffectKind> {
    let mut all: Vec<_> = EffectKind::all().filter(|k| (group.is_empty() || k.group == group) && k.found(words)).collect();
    // "pin" is also in "spin" and "pincushion", but who types it wants the corner pin
    let word = lang::low(words.trim());
    all.sort_by_cached_key(|k| !lang::both(k.name).contains(&word));
    all
}

/// Get a piece of the selected clip. Without one it is our own example, and not some clip of the project that nobody chose.
pub fn film(ed: &mut Editor) {
    let p = ed.p.clone();
    let video = |c: &&Clip| p.media_of(c).is_some_and(|m| m.video && !m.is_line());
    let of = |c: &Clip| {
        let m = p.media_of(c)?;
        let middle = c.moment(c.len as f64 / 2.0, p.fps);
        Some((m.clone(), if m.still { 0 } else { middle.min(m.dur - 2.0).max(0.0) as i64 }))
    };
    match ed.sel.iter().filter_map(|id| p.clip(*id)).find(video).and_then(of) {
        Some((m, at)) => {
            let from = Some((m.path.clone(), at));
            if ed.reel.from != from {
                ed.reel.from = from.clone();
                ed.spawn(move || Msg::Reel(from, crate::media::reel(&m, at as f64, RATE)));
            }
        }
        None if ed.reel.from.is_some() || ed.reel.frames.is_empty() => {
            ed.reel.from = None;
            ed.reel.put(stand_in(false));
        }
        None => {}
    }
}

/// how it looks when these are added, with `mix` of them
fn picture(ed: &mut Editor, what: &[VisualEffect], frame: usize, time: f64, mix: f32) -> Option<ColorImage> {
    let at = frame.checked_rem(ed.reel.frames.len())?;
    let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 1);
    c.effects = what.to_vec();
    let mut now = c.effects_at(0.0);
    now.iter_mut().for_each(|e| e.mix *= mix);
    let mut film = ed.reel.frames.clone();
    if now.iter().any(|e| e.kind.finds_people()) {
        // nobody has looked for people in the footage, but where Ferris stands in front of his hills is known
        static FERRIS: std::sync::LazyLock<Vec<(Arc<Frame>, Arc<People>)>> = std::sync::LazyLock::new(|| {
            let back = landscape(false);
            let him = |f: Frame| {
                let there = |(a, b): (&[u8], &[u8])| [0, half((a != b) as u8 as f32)];
                let at = f.data.chunks_exact(4).zip(back.data.chunks_exact(4)).map(there).collect();
                let people = People { w: f.w, h: f.h, at };
                (Arc::new(f), Arc::new(people))
            };
            stand_in(false).into_iter().map(him).collect()
        });
        film = FERRIS.iter().map(|f| f.0.clone()).collect();
        let who = &FERRIS[at % film.len()].1;
        now.iter_mut().filter(|e| e.kind.finds_people()).for_each(|e| (e.people, e.turn) = (Some(who.clone()), [0.0; 4]));
    }
    let f = ed.renderer.effect_picture(&film, at % film.len(), &now, time as f32);
    Some(ColorImage::from_rgba_unmultiplied([f.w as usize, f.h as usize], &f.data))
}

/// The first picture of the footage with these effects. `name` is another one for every card.
pub fn still(ed: &mut Editor, ui: &Ui, name: &str, what: &[VisualEffect], left: &mut u32) -> Option<TextureHandle> {
    if ed.reel.cards.get(name).is_none_or(|c| c.0 != what) {
        if !ready(ed, ui, what.iter().filter_map(|e| e.kind())) {
            return None;
        }
        if *left == 0 {
            ui.ctx().request_repaint();
            return None;
        }
        *left -= 1;
        // the first picture has nothing before it that could echo
        let looks_back = what.iter().filter_map(|e| e.kind()).any(|k| k.looks_back());
        let image = picture(ed, what, if looks_back { 20 } else { 0 }, 0.0, 1.0)?;
        ed.reel.cards.insert(name.into(), (what.to_vec(), ui.ctx().load_texture("effect", image, Default::default())));
    }
    ed.reel.cards.get(name).map(|c| c.1.clone())
}

/// Under the mouse the footage plays: a moment without the effects, then they come in.
pub fn moving(ed: &mut Editor, ui: &Ui, name: &str, what: &[VisualEffect]) -> Option<TextureHandle> {
    let now = ui.input(|i| i.time);
    let since = ed.reel.moving.as_ref().filter(|m| m.0 == name).map_or(now, |m| m.2);
    let t = now - since;
    let round = t % 2.4;
    let mix = Ease::InOut.at(((round - 0.4) / 0.6) as f32);
    let image = picture(ed, what, (t * RATE) as usize, t, mix)?;
    ui.ctx().request_repaint();
    match &mut ed.reel.moving {
        Some((last, tex, _)) if last == name => tex.set(image, Default::default()),
        m => *m = Some((name.into(), ui.ctx().load_texture("moving effect", image, Default::default()), since)),
    }
    ed.reel.moving.as_ref().map(|m| m.1.clone())
}

/// What cards show when no clip is selected: Ferris hops before a sun over hills, or at night. A second that goes round, so
/// blurs, echoes and transitions have something that moves.
pub fn stand_in(night: bool) -> Vec<Frame> {
    let (back, crab) = (landscape(night), crate::ui::mark::ferris());
    let (w, h, size) = (back.w as i32, back.h as i32, 118);
    let n = RATE as i32;
    let frame = |i: i32| {
        let mut f = Frame { data: back.data.clone(), ..back };
        let hop = (i as f32 / n as f32 * std::f32::consts::PI * 2.0).sin().abs();
        let (left, top) = (w * if night { 5 } else { 3 } / 10 - size / 2, h - size + 2 - (hop * 16.0) as i32);
        let step = crab.width as i32 / size;
        for (y, x) in (0..size).flat_map(|y| (0..size).map(move |x| (y, x))) {
            let (px, py) = (left + x, top + y);
            if !(0..w).contains(&px) || !(0..h).contains(&py) {
                continue;
            }
            // the mean of the pixels that become this one
            let mut sum = [0u32; 4];
            for (v, u) in (0..step).flat_map(|v| (0..step).map(move |u| (v, u))) {
                let (cx, cy) = (x * crab.width as i32 / size + u, y * crab.height as i32 / size + v);
                let at = ((cy.min(crab.height as i32 - 1) * crab.width as i32 + cx.min(crab.width as i32 - 1)) * 4) as usize;
                let c = &crab.rgba[at..at + 4];
                (0..3).for_each(|k| sum[k] += c[k] as u32 * c[3] as u32);
                sum[3] += c[3] as u32;
            }
            let (alpha, at) = (sum[3] / (step * step) as u32, ((py * w + px) * 4) as usize);
            for k in 0..3 {
                let light = if night { 0.55 } else { 1.0 };
                let c = (sum[k] / sum[3].max(1)) as f32 * light;
                f.data[at + k] = ((f.data[at + k] as f32 * (255 - alpha) as f32 + c * alpha as f32) / 255.0) as u8;
            }
        }
        f
    };
    (0..n).map(frame).collect()
}

/// a sun over hills, or the moon
fn landscape(night: bool) -> Frame {
    let (w, h) = (320u32, 180u32);
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let x = if night { w - 1 - x } else { x };
            let p = vec2(x as f32 / h as f32, y as f32 / h as f32);
            let hill = |far: f32, high: f32| p.y > high + 0.07 * (p.x * far).sin() + 0.03 * (p.x * far * 2.7).cos();
            let sun = (p - vec2(1.15, 0.4)).length();
            let c: [u8; 3] = match () {
                _ if hill(5.0, 0.8) => [24, 44, 52],
                _ if hill(3.0, 0.62) => [52, 88, 96],
                _ if sun < 0.13 => [255, 244, 214],
                _ => [0, 1, 2].map(|i| (([62.0, 116.0, 168.0][i] * (1.0 - p.y)) + [250.0, 172.0, 120.0][i] * p.y) as u8),
            };
            // the same place later: darker, bluer, and turned around so the hills do not line up
            let c = if night { [c[0] / 3, c[1] / 2, (c[2] as f32 * 0.7) as u8] } else { c };
            data.extend([c[0], c[1], c[2], 255]);
        }
    }
    Frame { w, h, rgba: true, data }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_are_found_by_what_people_call_them() {
        let names = |w: &str, g: &str| found(w, g).iter().map(|k| k.key).collect::<Vec<_>>();
        assert_eq!(names("STROKE", ""), ["outline"]);
        assert_eq!(names("blur dir", ""), ["motion_blur"]);
        assert!(names("", "Blur").contains(&"blur") && !names("", "Blur").contains(&"glow"));
        assert!(names("blur", "Distort").is_empty());
        assert_eq!(names("pin", "")[0], "corner_pin");
        assert!(names("", "").into_iter().eq(EffectKind::all().map(|k| k.key)));
    }

    #[test]
    fn cards_show_the_example_until_a_clip_is_selected() {
        use crate::render::{Gpu, Renderer};
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        let mut p = Project::default();
        p.media.push(Media { id: 9, path: "a.mp4".into(), dur: 4.0, w: 64, h: 36, fps: 30.0, video: true, ..Default::default() });
        p.tracks[0].clips.push(Clip::new(1, Kind::Media(9), 0, 60));
        ed.replace_project(p, None);
        film(&mut ed);
        assert_eq!((&ed.reel.from, ed.reel.frames.len()), (&None, RATE as usize));
        // he moves, or an echo would show nothing
        assert!(ed.reel.frames[0].data != ed.reel.frames[3].data);
        ed.sel = [1].into();
        film(&mut ed);
        assert_eq!(ed.reel.from, Some(("a.mp4".into(), 1)));
        ed.sel.clear();
        film(&mut ed);
        assert_eq!((&ed.reel.from, ed.reel.frames.len()), (&None, RATE as usize));
    }
}
