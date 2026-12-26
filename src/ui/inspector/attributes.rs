use super::{Sel, picture, sound, speed, text};
use crate::model::*;
use crate::ui::widgets::{icon_at, icons};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Popup, Rect, Ui, pos2, vec2};
use std::sync::Arc;

/// what can be taken from one clip to others
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Speed,
    Picture,
    Sound,
    Text,
    Animation,
    Effects,
}

impl Part {
    // speed first, it moves the keyframes that are there
    const ALL: [(Part, &'static str); 6] = [
        (Part::Speed, "Paste speed"),
        (Part::Picture, "Paste position and look"),
        (Part::Sound, "Paste sound"),
        (Part::Text, "Paste text style"),
        (Part::Animation, "Paste animation"),
        (Part::Effects, "Paste effects"),
    ];

    fn of(self, sel: &Sel) -> Option<Sel> {
        match self {
            Part::Speed => sel.only(|t, c, m| speed::fits(t, c, m) && !c.freeze),
            Part::Picture | Part::Animation | Part::Effects => sel.only(picture::fits),
            Part::Sound => sel.only(sound::fits),
            Part::Text => sel.only(text::fits),
        }
    }

    fn put(self, p: &mut Project, from: &Clip, to: &Sel) {
        let Some(to) = self.of(to) else { return };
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
            let video = p.find(*id).is_some_and(|(t, _)| p.tracks[t].kind == TrackKind::Video);
            let Some(c) = p.clip_mut(*id) else { continue };
            let params = |c: &mut Clip, all: &[Param]| {
                c.params.retain(|p, _| !all.contains(p));
                c.params.extend(from.params.iter().filter(|(p, _)| all.contains(p)).map(|(p, a)| (*p, a.clone())));
            };
            match self {
                Part::Speed => (c.reverse, c.tape, c.between) = (from.reverse, from.tape, from.between),
                Part::Picture => {
                    params(c, &Param::PICTURE);
                    (c.flip_h, c.flip_v, c.blend, c.shutter) = (from.flip_h, from.flip_v, from.blend, from.shutter);
                    c.masks = from.masks.clone();
                }
                Part::Sound => {
                    params(c, &Param::SOUND);
                    c.muted = from.muted;
                }
                Part::Animation => {
                    // letters only move in text
                    let text = matches!(c.kind, Kind::Text(_));
                    let fits = |m: Option<Motion>| m.filter(|m| text || !m.kind.info().letters);
                    (c.anim_in, c.anim_out, c.anim_loop) = (fits(from.anim_in), fits(from.anim_out), fits(from.anim_loop));
                }
                Part::Effects => c.effects = from.effects.clone(),
                Part::Text => {
                    if let (Kind::Text(new), Kind::Text(old)) = (&from.kind, &mut c.kind) {
                        *old = TextStyle { text: std::mem::take(&mut old.text), ..new.clone() };
                        params(c, &Param::TEXT);
                    }
                }
            }
            // a clip has one pair of fades, for its picture and its sound
            if self == if video { Part::Picture } else { Part::Sound } {
                (c.fade_in, c.fade_out) = (from.fade_in.min(c.len), from.fade_out.min(c.len));
            }
        }
    }
}

/// the copied clip and what of it can be pasted
type Copied = (Arc<Clip>, Vec<Part>);

/// Copy, paste and reset at the right end of `rect`, which gets shorter by that.
pub fn menu(ed: &mut Editor, ui: &mut Ui, rect: &mut Rect, sel: &Sel) {
    let id = egui::Id::unique("copied attributes");
    let copied: Option<Copied> = ui.data(|d| d.get_temp(id));
    let mut button = |sign: &str, name: &str| {
        let area = Rect::from_center_size(pos2(rect.right() - 13.0, rect.center().y), vec2(26.0, theme::ROW));
        rect.max.x = area.left();
        icon_at(ui, area, ui.scope_id().with(name), sign, None, name).on_hover_text(name)
    };
    if button(icons::ERASER, "Reset everything, except words, cuts and transitions").clicked() {
        reset(ed.edit(), sel);
    }
    let paste = button(icons::CLIPBOARD, "Paste what was copied from another clip");
    if button(icons::COPY, "Copy all settings, for other clips").clicked() {
        let first = sel.only(|_, c, _| Some(&c.id) == sel.ids.first()).unwrap();
        let parts = Part::ALL.map(|p| p.0).into_iter().filter(|p| p.of(&first).is_some()).collect();
        let clip = Arc::new(first.clips().next().unwrap().clone());
        ui.data_mut(|d| d.insert_temp::<Copied>(id, (clip, parts)));
        ed.say("copied, now select other clips and paste");
    }
    Popup::menu(&paste).show(|ui| {
        ui.set_min_width(180.0);
        let can: Vec<Part> = copied.iter().flat_map(|c| &c.1).copied().filter(|p| p.of(sel).is_some()).collect();
        let put = |ed: &mut Editor, parts: &[Part]| {
            let from = copied.as_ref().unwrap().0.clone();
            parts.iter().for_each(|part| part.put(ed.edit(), &from, sel));
        };
        if copied.is_none() {
            ui.weak("Copy the settings of a clip first");
        }
        if ui.add_enabled(!can.is_empty(), egui::Button::new("Paste everything")).clicked() {
            put(ed, &can);
        }
        for (part, name) in Part::ALL {
            if ui.add_enabled(can.contains(&part), egui::Button::new(name)).clicked() {
                put(ed, &[part]);
            }
        }
    });
}

fn reset(p: &mut Project, sel: &Sel) {
    let new = Clip::new(0, Kind::Text(TextStyle::default()), 0, 1);
    Part::ALL.iter().for_each(|part| part.0.put(p, &new, sel));
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let sel = Sel::new(&Arc::new(p.clone()), &[2].into(), |_, _, _| true);
        Part::ALL.iter().for_each(|x| x.0.put(&mut p, &a, &sel));
        let b = p.clip(2).unwrap();
        assert_eq!((&b.kind, b.start, b.len, b.fade_out, b.flip_h), (&text("b", 50.0), 100, 60, 60, true));
        assert_eq!((&b.params, &b.effects, b.blend), (&a.params, &a.effects, a.blend));
        reset(&mut p, &sel);
        assert_eq!(p.clip(2).unwrap(), &Clip::new(2, text("b", 96.0), 100, 60));
        assert_eq!(p.clip(1).unwrap(), &a);
    }
}
