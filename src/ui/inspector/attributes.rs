//! What a clip was given, for other clips: copied with the clip itself, pasted as a whole or only what is ticked.
mod stack;
#[cfg(test)]
mod stack_tests;
pub(super) use stack::EffectStack;

use super::{Sel, picture, sound, speed, text, visual};
use crate::model::*;
use crate::ui::widgets::{big, icon_at, icons, main};
use crate::ui::{Action, Editor, theme};
use eframe::egui::{self, Align, Align2, Color32, Key, Layout, Rect, RichText, Ui, pos2, vec2};
use std::sync::Arc;

/// what can be taken from one clip to others
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Speed,
    Place,
    Crop,
    Mask,
    Look,
    Blur,
    Effects,
    Animation,
    Text,
    Visualiser,
    Fades,
    Sound,
    SoundEffects,
}

const PLACE: [Param; 6] = [Param::X, Param::Y, Param::Scale, Param::Rotation, Param::AnchorX, Param::AnchorY];
const CROP: [Param; 4] = [Param::CropL, Param::CropT, Param::CropR, Param::CropB];

impl Part {
    // speed first, it moves the keyframes that are there
    const ALL: [(Part, &'static str); 13] = [
        (Part::Speed, "Speed, changes the length"),
        (Part::Place, "Position, size and turn"),
        (Part::Crop, "Crop"),
        (Part::Mask, "Masks"),
        (Part::Look, "Opacity and blending"),
        (Part::Blur, "Motion blur"),
        (Part::Effects, "Effects"),
        (Part::Animation, "Animation"),
        (Part::Text, "Text style"),
        (Part::Visualiser, "Visualiser style"),
        (Part::Fades, "Fades"),
        (Part::Sound, "Volume and pan"),
        (Part::SoundEffects, "Sound effects"),
    ];

    fn of(self, sel: &Sel) -> Option<Sel> {
        match self {
            Part::Speed => sel.only(|t, c, m| speed::fits(t, c, m) && !c.freeze),
            Part::Place | Part::Crop | Part::Mask | Part::Look | Part::Blur | Part::Animation | Part::Effects => sel.only(picture::fits),
            Part::Fades => sel.only(|t, c, m| picture::fits(t, c, m) || sound::fits(t, c, m)),
            Part::Sound | Part::SoundEffects => sel.only(sound::fits),
            Part::Text => sel.only(text::fits),
            Part::Visualiser => sel.only(visual::fits),
        }
    }

    /// Settings copied here also carry their drives. EffectStack handles effects and their masks together.
    fn has(self, a: &Address) -> bool {
        match (self, a) {
            (Part::Place, Address::Clip(p)) => PLACE.contains(p),
            (Part::Crop, Address::Clip(p)) => CROP.contains(p),
            (Part::Look, Address::Clip(p)) => *p == Param::Opacity,
            (Part::Text, Address::Clip(p)) => Param::TEXT.contains(p),
            (Part::Visualiser, Address::Clip(p)) => p.visual(),
            (Part::Sound, Address::Clip(p)) => Param::SOUND.contains(p),
            (Part::Mask, Address::Mask((of, _), ..)) => *of == 0,
            _ => false,
        }
    }

    fn put(self, p: &mut Project, from: &Clip, to: &Sel) {
        let Some(to) = self.of(to) else { return };
        // The whole-clip clipboard has already converted the source to the destination frame rate.
        let stack = (self == Part::Effects).then(|| EffectStack::copy(from, &to.p));
        for id in &to.ids {
            if self == Part::Speed {
                // the shape of a curve fits any clip, keyframes of the time only their own
                match &from.ramp {
                    Some(r) => {
                        let mut bend = r.shape(from.part(p.fps));
                        bend.iter_mut().for_each(|b| b.1 *= from.speed);
                        if let Some(part) = p.clip(*id).map(|c| c.part(p.fps)) {
                            p.set_ramp(*id, Some(Ramp::new(&bend, part, r.keep)));
                        }
                    }
                    None => {
                        if p.clip(*id).is_some_and(|c| c.bent()) {
                            p.set_ramp(*id, None);
                        }
                        p.set_speed(*id, from.speed);
                    }
                }
            }
            let Some(c) = p.clip_mut(*id) else { continue };
            let params = |c: &mut Clip, all: &[Param]| {
                c.params.retain(|p, _| !all.contains(p));
                c.params.extend(from.params.iter().filter(|(p, _)| all.contains(p)).map(|(p, a)| (*p, a.clone())));
            };
            match self {
                Part::Speed => (c.reverse, c.tape, c.between) = (from.reverse, from.tape, from.between),
                Part::Place => {
                    params(c, &PLACE);
                    c.orient = from.orient;
                    // what was cropped away stays away, so without the crop only the picture turns over
                    (c.flip_h, c.flip_v) = (from.flip_h, from.flip_v);
                }
                Part::Crop => params(c, &CROP),
                Part::Mask => (c.masks, c.matte) = (from.masks.clone(), from.matte),
                Part::Look => {
                    params(c, &[Param::Opacity]);
                    c.blend = from.blend;
                }
                Part::Blur => c.shutter = from.shutter,
                Part::Fades => (c.fade_in, c.fade_out) = (from.fade_in.min(c.len), from.fade_out.min(c.len)),
                Part::Sound => {
                    params(c, &Param::SOUND);
                    c.muted = from.muted;
                }
                Part::SoundEffects => c.sound_effects = from.sound_effects.clone(),
                Part::Animation => {
                    // letters only move in text
                    let text = matches!(c.kind, Kind::Text(_));
                    for w in When::ALL {
                        *c.moves_mut(w) = from.moves(w).iter().filter(|m| text || !m.kind.info().letters).copied().collect();
                    }
                    // what its keys do when it gets shorter
                    c.timing = from.timing.fit(c.len);
                }
                Part::Effects => {
                    stack.as_ref().unwrap().replace(c, &to.p);
                    continue;
                }
                Part::Visualiser => {
                    if let Kind::Visual(old) = &mut c.kind {
                        // Keep the destination sound, even when the style came from a different project.
                        let new = if let Kind::Visual(v) = &from.kind { v.clone() } else { Visual::default() };
                        *old = Visual { hear: old.hear, ..new };
                        c.params.retain(|p, _| !p.visual());
                        c.params.extend(from.params.iter().filter(|(p, _)| p.visual()).map(|(p, a)| (*p, a.clone())));
                    }
                }
                Part::Text => {
                    if let (Kind::Text(new), Kind::Text(old)) = (&from.kind, &mut c.kind) {
                        *old = TextStyle { text: std::mem::take(&mut old.text), ..new.clone() };
                        params(c, &Param::TEXT);
                    }
                }
            }
            c.drives.retain(|d| !self.has(&d.what));
            for mut d in from.drives.iter().filter(|d| self.has(&d.what)).cloned() {
                stack::redirect(&mut d.by, from.family(), c.family());
                c.drives.push(d);
            }
        }
    }

    /// the first copied clip that has this, a picture and its separated sound each give theirs
    fn source(self, copied: &Sel) -> Option<Clip> {
        self.of(copied)?.clips().next().cloned()
    }

    /// whether somebody changed it on the copied clip
    fn changed(self, copied: &Sel) -> bool {
        let Some(c) = self.source(copied) else { return false };
        let one = Sel { p: copied.p.clone(), ids: [c.id].into() };
        let mut p = (*copied.p).clone();
        self.put(&mut p, &plain(&c), &one);
        p.clip(c.id) != Some(&c)
    }
}

/// a clip of this kind that nobody touched
fn plain(like: &Clip) -> Clip {
    let kind = match &like.kind {
        Kind::Text(_) => Kind::Text(TextStyle::default()),
        Kind::Visual(_) => Kind::Visual(Visual::default()),
        kind => kind.clone(),
    };
    Clip::new(0, kind, 0, 1)
}

fn paste(p: &mut Project, parts: &[Part], copied: &Sel, to: &Sel) {
    for (part, _) in Part::ALL.iter().filter(|x| parts.contains(&x.0)) {
        if let Some(from) = part.source(copied) {
            part.put(p, &from, to);
        }
    }
}

/// Copy, paste and reset at the right end of `rect`, which gets shorter by that.
pub fn menu(ed: &mut Editor, ui: &mut Ui, rect: &mut Rect, sel: &Sel) {
    let mut button = |sign: &str, name: &str| {
        let area = Rect::from_center_size(pos2(rect.right() - 13.0, rect.center().y), vec2(26.0, theme::ROW));
        rect.max.x = area.left();
        icon_at(ui, area, ui.scope_id().with(name), sign, None, name).on_hover_text(name)
    };
    if button(icons::ERASER, "Reset everything, except words, cuts and transitions").clicked() {
        reset(ed.edit(), sel);
    }
    if button(icons::CLIPBOARD, "Paste settings of the copied clip, all or some").clicked() {
        ed.act(Action::PasteSettings);
    }
    if button(icons::COPY, "Copy the clip with all its settings").clicked() {
        ed.copy();
        ed.say("Copied. Select other clips and paste the settings");
    }
}

fn reset(p: &mut Project, sel: &Sel) {
    let new = Clip::new(0, Kind::Text(TextStyle::default()), 0, 1);
    Part::ALL.iter().for_each(|part| part.0.put(p, &new, sel));
}

/// The open window: what was copied, the clips that get it, and what is ticked.
pub struct Paste {
    copied: Sel,
    to: Sel,
    parts: Vec<(Part, &'static str, bool)>,
    on: Vec<Part>,
}

impl Paste {
    fn new(p: &Arc<Project>, copied: Sel, to: Sel) -> Paste {
        let fits = Part::ALL.iter().filter(|x| x.0.of(&copied).is_some() && x.0.of(&to).is_some());
        let parts: Vec<_> = fits.map(|x| (x.0, x.1, x.0.changed(&copied))).collect();
        // what was changed is what one wants. Another length has to be asked for
        let on = parts.iter().filter(|x| x.2 && x.0 != Part::Speed).map(|x| x.0).collect();
        Paste { copied, to: Sel { p: p.clone(), ids: to.ids }, parts, on }
    }
}

/// Open the window for what was copied last, on the selected clips.
pub fn ask(ed: &mut Editor) {
    let Some((from, ids)) = ed.clipboard.clone() else { return ed.say("Copy a clip first, then select those that should be like it") };
    let to = Sel::new(&ed.p, &ed.selected(), |_, _, _| true);
    if to.ids.is_empty() {
        return ed.say("Select the clips that should get the settings");
    }
    let mut from = from;
    if from.fps != ed.p.fps {
        Arc::make_mut(&mut from).set_fps(ed.p.fps);
    }
    // A copy from a locked track can still give its settings to an unlocked clip.
    if from.tracks.iter().any(|t| t.lock && t.clips.iter().any(|c| ids.contains(&c.id))) {
        Arc::make_mut(&mut from).tracks.iter_mut().for_each(|t| t.lock = false);
    }
    let new = Paste::new(&ed.p, Sel::new(&from, &ids, |_, _, _| true), to);
    if new.parts.is_empty() {
        return ed.say("These clips have no settings in common");
    }
    ed.pasting = Some(new);
}

/// A new project can reuse the same clip and track numbers for entirely different things.
pub(crate) fn detach_stack(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let id = EffectStack::key();
        if let Some(mut stack) = d.get_temp::<Arc<EffectStack>>(id) {
            Arc::make_mut(&mut stack).detach();
            d.insert_temp(id, stack);
        }
    });
}

/// The window with the ticks. It stands at the side, the player already shows what will come out.
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let Some(mut w) = ed.pasting.take() else { return };
    let (mut go, mut close) = (false, false);
    let was = w.on.clone();
    let id = egui::Id::unique("paste settings");
    let area = egui::Modal::default_area(id).anchor(Align2::RIGHT_TOP, vec2(-8.0, 88.0));
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(16.0);
    let r = egui::Modal::new(id).area(area).frame(frame).backdrop_color(Color32::TRANSPARENT).show(ctx, |ui| {
        ui.set_width(300.0);
        ui.heading("Paste settings");
        let name = w.copied.clips().next().map_or("", |c| w.copied.p.called(c));
        let to = if w.to.ids.len() == 1 { "1 clip".into() } else { format!("{} clips", w.to.ids.len()) };
        ui.add(egui::Label::new(RichText::new(format!("From {name} to {to}")).weak()).truncate());
        ui.add_space(8.0);
        for &(part, name, changed) in &w.parts {
            let mut on = w.on.contains(&part);
            ui.horizontal(|ui| {
                if ui.checkbox(&mut on, name).changed() {
                    if on { w.on.push(part) } else { w.on.retain(|x| *x != part) }
                }
                if !changed {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.weak("not changed"))
                        .response
                        .on_hover_text("The copied clip has nothing special there. With a tick these are reset too");
                }
            });
        }
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            go = ui.add_enabled(!w.on.is_empty(), main("Paste")).clicked();
            close = ui.add(big("Cancel")).clicked();
            let all = w.on.len() == w.parts.len();
            if ui.button(if all { "None" } else { "All" }).clicked() {
                w.on = if all { vec![] } else { w.parts.iter().map(|x| x.0).collect() };
            }
        });
    });
    go |= !w.on.is_empty() && ctx.input(|i| i.key_pressed(Key::Enter));
    if go {
        paste(ed.edit(), &w.on, &w.copied, &w.to);
        return;
    }
    if close || r.should_close() {
        return;
    }
    let mut p = (*w.to.p).clone();
    paste(&mut p, &w.on, &w.copied, &w.to);
    p.pack_main();
    ed.trial = Some(Arc::new(p));
    if !ed.tried || was != w.on {
        ctx.request_repaint();
    }
    ed.pasting = Some(w);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(p: &Project, ids: &[Id]) -> Sel {
        Sel::new(&Arc::new(p.clone()), &ids.iter().copied().collect(), |_, _, _| true)
    }

    #[test]
    fn visual_styles_include_keys_but_keep_the_chosen_sound() {
        let mut p = Project::default();
        let mut c = Clip::new(1, Kind::Visual(Visual { sides: true, ..Default::default() }), 0, 50);
        c.anim(Param::VisualHigh).key(20, 0.7);
        c.drives.push(Drive {
            what: Address::Clip(Param::VisualHigh),
            by: Source::Value(1, Address::Clip(Param::Opacity)),
            factor: 1.0,
            offset: 0.0,
            replace: false,
        });
        let hear = Hear::Track(42);
        let plain = Clip::new(2, Kind::Visual(Visual { hear, ..Default::default() }), 50, 50);
        p.tracks[0].clips = vec![c, plain.clone()];
        let (from, to) = (all(&p, &[1]), all(&p, &[2]));
        assert!(Part::Visualiser.changed(&from));
        paste(&mut p, &[Part::Visualiser], &from, &to);
        let c = p.clip(2).unwrap();
        let Kind::Visual(v) = &c.kind else { panic!() };
        assert_eq!(v.at(c, 20.0), Visual { sides: true, high: 0.7, hear, ..Default::default() });
        assert_eq!(c.drive(Param::VisualHigh.into()).unwrap().by, Source::Value(2, Address::Clip(Param::Opacity)));
        reset(&mut p, &to);
        assert_eq!(p.clip(2), Some(&plain));
    }

    #[test]
    fn paste_and_reset_leave_words_and_place_alone() {
        let text = |s: &str, size| Kind::Text(TextStyle { text: s.into(), size, ..Default::default() });
        let mut p = Project::default();
        let mut a = Clip::new(1, text("a", 50.0), 0, 100);
        a.anim(Param::Scale).key(5, 2.0);
        (a.fade_out, a.flip_h, a.blend) = (80, true, Blend::Screen);
        a.anim(Param::TextR).key(5, 0.5);
        a.add_effect(EffectKind::find("blur").unwrap());
        p.tracks[0].clips = vec![a.clone(), Clip::new(2, text("b", 90.0), 100, 60)];
        let sel = all(&p, &[2]);
        let every = Part::ALL.map(|x| x.0);
        let copied = all(&p, &[1]);
        paste(&mut p, &every, &copied, &sel);
        let b = p.clip(2).unwrap();
        assert_eq!((&b.kind, b.start, b.len, b.fade_out, b.flip_h), (&text("b", 50.0), 100, 60, 60, true));
        assert_eq!((&b.params, &b.effects, b.blend), (&a.params, &a.effects, a.blend));
        reset(&mut p, &sel);
        assert_eq!(p.clip(2).unwrap(), &Clip::new(2, text("b", 96.0), 100, 60));
        assert_eq!(p.clip(1).unwrap(), &a);
    }

    #[test]
    fn what_moves_a_value_goes_along_with_it() {
        let by = Source::Value(1, Address::Clip(Param::Y));
        let d = Drive { what: Address::Clip(Param::X), by, factor: 1.0, offset: 0.0, replace: false };
        let mut p = Project::default();
        let mut a = Clip::new(1, Kind::Text(TextStyle::default()), 0, 100);
        let e = a.add_effect(EffectKind::find("glow").unwrap());
        let glow = a.effect(e).unwrap().slots()[0];
        a.set_drive(Param::X.into(), Some(d.clone()));
        a.set_drive(glow, Some(Drive { by: Source::Beat { hear: Hear::Mix, every: 1, fall: 0.4 }, ..d }));
        p.tracks[0].clips = vec![a, Clip::new(2, Kind::Text(TextStyle::default()), 100, 60)];
        let (copied, sel) = (all(&p, &[1]), all(&p, &[2]));
        assert!(Part::Place.changed(&copied), "a value that only something else moves is a change too");
        paste(&mut p, &[Part::Effects], &copied, &sel);
        assert!(p.clip(2).unwrap().drive(glow).is_some() && p.clip(2).unwrap().drives.len() == 1);
        paste(&mut p, &[Part::Place], &copied, &sel);
        assert_eq!(p.clip(2).unwrap().drive(Param::X.into()).unwrap().by, Source::Value(2, Address::Clip(Param::Y)));
        reset(&mut p, &sel);
        assert_eq!(p.clip(2).unwrap().drives, []);
    }

    #[test]
    fn copying_effect_settings_keeps_one_self_linked_beat_drive() {
        let mut p = Project::default();
        let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 100);
        let e = c.add_effect(EffectKind::find("glow").unwrap());
        let glow = c.effect(e).unwrap().slots()[0];
        let beat = |id| Source::Beat { hear: Hear::Clip(id), every: 2, fall: 0.4 };
        c.drives.push(Drive { what: glow.address().unwrap(), by: beat(1), factor: 1.0, offset: 0.0, replace: true });
        p.tracks[0].clips = vec![c, Clip::new(2, Kind::Text(TextStyle::default()), 100, 50)];
        let (from, to) = (all(&p, &[1]), all(&p, &[2]));
        for _ in 0..2 {
            paste(&mut p, &[Part::Effects], &from, &to);
            let pasted = p.clip(2).unwrap();
            assert_eq!(pasted.drives.len(), 1);
            assert_eq!(pasted.drive(glow).unwrap().by, beat(2));
        }
    }

    #[test]
    fn only_what_is_ticked_is_pasted() {
        let mut p = Project::default();
        let media = |id, video| Media { id, dur: 60.0, video, audio: true, w: 64, h: 36, fps: 30.0, ..Default::default() };
        p.media = vec![media(100, true), media(101, false)];
        let mut a = Clip::new(1, Kind::Media(100), 0, 100);
        a.anim(Param::Scale).v = 2.0;
        a.anim(Param::CropL).v = 0.2;
        a.anim(Param::Opacity).key(5, 0.5);
        a.anim(Param::Volume).v = 0.3;
        (a.speed, a.fade_in) = (2.0, 10);
        a.add_effect(EffectKind::find("blur").unwrap());
        p.tracks[0].clips = vec![a.clone(), Clip::new(2, Kind::Media(100), 100, 60), Clip::new(3, Kind::Media(100), 160, 60)];
        p.tracks[1].clips = vec![Clip::new(4, Kind::Media(101), 0, 60)];
        let w = Paste::new(&Arc::new(p.clone()), all(&p, &[1]), all(&p, &[2, 3, 4]));
        // ticked at first is what was changed, but no other length. There is no text among them
        use Part::*;
        assert_eq!(w.on, [Place, Crop, Look, Effects, Fades, Sound]);
        assert_eq!(w.parts.iter().filter(|x| !x.2).map(|x| x.0).collect::<Vec<_>>(), [Mask, Blur, Animation, SoundEffects]);
        let mut q = p.clone();
        paste(&mut q, &[Crop, Look, Sound], &w.copied, &w.to);
        for id in [2, 3] {
            let mut want = p.clip(id).unwrap().clone();
            want.params = a.params.clone();
            want.params.remove(&Param::Scale);
            assert_eq!(q.clip(id).unwrap(), &want);
        }
        // a sound takes what a sound has
        assert_eq!(q.clip(4).unwrap().params.keys().collect::<Vec<_>>(), [&Param::Volume]);
        // twice as fast is half as long, the magnet closes the gap later
        paste(&mut q, &[Speed], &w.copied, &w.to);
        assert_eq!([2, 3, 4].map(|id| (q.clip(id).unwrap().speed, q.clip(id).unwrap().len)), [(2.0, 30); 3]);
        // with the animation comes what keys do when the clip gets shorter, inside of its own length
        let mut b = a.clone();
        (b.timing, b.anim_in) = (Timing::Ends { intro: 50, outro: 40 }, vec![Motion::new(MotionKind::IN[0], p.fps)]);
        p.tracks[0].clips[0] = b.clone();
        let mut q = p.clone();
        paste(&mut q, &[Animation], &all(&p, &[1]), &all(&p, &[2]));
        let c = q.clip(2).unwrap();
        assert!(c.anim_in == b.anim_in && c.timing == b.timing.fit(60) && c.params.is_empty(), "{:?}", c.timing);
        // from a picture and its separated sound each gives its part
        p.clip_mut(4).unwrap().anim(Param::Volume).v = 0.7;
        p.clip_mut(4).unwrap().start = 0;
        p.clip_mut(1).unwrap().params.clear();
        p.tracks[0].clips[0].kind = Kind::Text(TextStyle::default());
        let mut q = p.clone();
        paste(&mut q, &[Sound, Look], &all(&p, &[1, 4]), &all(&p, &[2]));
        assert_eq!(q.clip(2).unwrap().get(Param::Volume, 0.0), 0.7);
    }
}
