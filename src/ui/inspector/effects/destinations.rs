//! Apply a grade to current clips, or create one adjustment above the mix.
use super::{Editor, EffectStack, TAB, picture};
use crate::model::*;
use eframe::egui::{Button, Ui};
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
enum To {
    Group,
    Track,
}

fn colour(e: &VisualEffect) -> bool {
    e.kind().is_some_and(|kind| kind.group == "Colour")
}

fn enabled(e: &VisualEffect) -> bool {
    !e.off && colour(e) && (e.kind != LUT || e.cube.is_some())
}

/// Copy only to clips without existing colour steps. Repeating the command,
/// even on a group that overlaps the source track, can't double the grade.
fn recipients(p: &Project, first: &Clip, to: To) -> BTreeSet<Id> {
    let Some((source, _)) = p.find(first.id) else { return BTreeSet::new() };
    let mut ids = BTreeSet::new();
    let count = first.effects.iter().filter(|e| enabled(e)).count();
    if p.tracks[source].lock
        || matches!(first.kind, Kind::Controller | Kind::Adjust)
        || !picture::fits(&p.tracks[source], first, p.media_of(first))
        || count == 0
    {
        return ids;
    }
    for (i, track) in p.tracks.iter().enumerate() {
        if track.lock || track.kind != TrackKind::Video || matches!(to, To::Track) && i != source {
            continue;
        }
        for c in &track.clips {
            if matches!(to, To::Group) && (first.group.is_none() || first.group != c.group) {
                continue;
            }
            if c.id != first.id
                && !matches!(c.kind, Kind::Controller | Kind::Adjust)
                && picture::fits(track, c, p.media_of(c))
                && !c.effects.iter().any(colour)
                && c.room_for_effects(count)
            {
                ids.insert(c.id);
            }
        }
    }
    ids
}

fn copy(ed: &mut Editor, first: &Clip, ids: &BTreeSet<Id>) {
    if ids.is_empty() {
        return;
    }
    let mut source = first.clone();
    source.effects.retain(enabled);
    // Taking only the colour part of a look must not tag the recipient with
    // the whole look. Applying a later look should leave these copies alone.
    for step in &mut source.effects {
        step.look.clear();
    }
    let before = ed.p.clone();
    let grade = EffectStack::copy(&source, &before);
    for clip in ed.edit().tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| ids.contains(&c.id)) {
        grade.append(clip, &before);
    }
    let noun = if ids.len() == 1 { "clip" } else { "clips" };
    ed.say(format!("Copied independent colour steps to {} other {noun}", ids.len()));
}

fn timeline(ed: &mut Editor) {
    let length = ed.p.duration();
    if length <= 0 {
        return;
    }
    let p = ed.edit();
    let id = p.id();
    let mut layer = Clip::new(id, Kind::Adjust, 0, length);
    layer.name = "Timeline grade".into();
    layer.add_effect(EffectKind::find("colour").unwrap());
    // Start neutral on a fresh visible track. In particular don't copy the
    // selected clip's grade onto itself through an adjustment above it.
    let top = p.add_track(TrackKind::Video);
    p.tracks[top].clips.push(layer);
    ed.sel = [id].into();
    ed.open_tab = Some(TAB);
}

pub(super) fn show(ed: &mut Editor, ui: &mut Ui, first: &Clip) {
    ui.separator();
    if ui
        .add_enabled(ed.p.duration() > 0, Button::new("New timeline grade"))
        .on_hover_text("Start a neutral Colour adjustment above the current timeline. Trim the layer if the duration changes.")
        .clicked()
    {
        timeline(ed);
        ui.close();
        return;
    }
    if matches!(first.kind, Kind::Controller | Kind::Adjust) || !first.effects.iter().any(enabled) {
        return;
    }
    ui.menu_button("Copy grade to", |ui| {
        ui.set_max_width(235.);
        ui.weak(format!("Copy enabled Colour steps from {} to ungraded clips. Copies are independent.", ed.p.called(first)));
        for (to, label) in [(To::Group, "Rest of group"), (To::Track, "Rest of track")] {
            let ids = recipients(&ed.p, first, to);
            let name = format!("{label} ({})", ids.len());
            if ui
                .add_enabled(!ids.is_empty(), Button::new(name))
                .on_disabled_hover_text(format!(
                    "No other unlocked, ungraded picture clips with room for this grade ({MAX_EFFECTS} effects per clip)."
                ))
                .clicked()
            {
                copy(ed, first, &ids);
                ui.close();
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Gpu, Renderer};
    use eframe::egui::Context;

    fn editor(p: Project) -> Editor {
        let mut ed = Editor::new(Context::default(), Renderer::new(Gpu::headless().unwrap()));
        ed.replace_project(p, None);
        ed.sel = [1].into();
        ed
    }

    fn black(id: Id, start: i64) -> Clip {
        let preset = MATERIAL_PRESETS.iter().find(|p| p.name == "Black").unwrap();
        Clip::new(id, Kind::Material(preset.make()), start, 30)
    }

    #[test]
    fn grading_copies_skip_non_video_locked_existing_and_repeated_targets_and_undo_once() {
        let mut p = Project { magnetic: false, next_id: 100, ..Default::default() };
        p.media.push(Media { id: 80, audio: true, ..Default::default() });
        let mut c = black(1, 0);
        c.add_effect(EffectKind::find("blur").unwrap());
        c.add_effect(EffectKind::find("balance").unwrap());
        c.effects[1].off = true;
        let id = c.add_effect(EffectKind::find("colour").unwrap());
        let slot = c.effect(id).unwrap().slot("whites", 0).unwrap();
        c.anim_mut(slot).unwrap().keys = vec![Key { t: 0, v: 0., ease: Ease::Linear }, Key { t: 20, v: -0.5, ease: Ease::Linear }];
        c.effects[2].look = "example".into();
        c.add_mask(id, Form::Half, [2., 1.]).unwrap();
        p.tracks[0].clips = vec![
            c,
            black(2, 30),
            black(3, 60),
            black(4, 90),
            Clip::new(5, Kind::Adjust, 120, 30),
            Clip::new(6, Kind::Controller, 150, 30),
            Clip::new(7, Kind::Media(80), 180, 30),
        ];
        p.clip_mut(2).unwrap().add_effect(EffectKind::find("blur").unwrap());
        p.clip_mut(4).unwrap().add_effect(EffectKind::find("wheels").unwrap());
        p.tracks[1].clips.push(Clip::new(8, Kind::Media(80), 0, 30));
        let other = p.add_track(TrackKind::Video);
        p.tracks[other].clips.push(black(9, 0));
        let locked = p.add_track(TrackKind::Video);
        p.tracks[locked].lock = true;
        p.tracks[locked].clips.push(black(10, 0));
        for id in [1, 2, 4, 5, 6, 7, 8, 9, 10] {
            p.clip_mut(id).unwrap().group = Some(90);
        }
        let mut ed = editor(p.clone());
        let source = p.clip(1).unwrap();
        for (to, wanted) in [(To::Group, [2, 9]), (To::Track, [2, 3])] {
            let ids = recipients(&ed.p, source, to);
            assert_eq!(ids, wanted.into());
            copy(&mut ed, source, &ids);
            ed.settle();
            assert!(recipients(&ed.p, source, to).is_empty());
            for id in wanted {
                let c = ed.p.clip(id).unwrap();
                assert_eq!(c.effects.len(), usize::from(id == 2) + 1);
                let last = c.effects.last().unwrap();
                assert_eq!(last.kind, "colour");
                assert!(last.look.is_empty());
                assert_eq!(last.masks, source.effects[2].masks);
                let slot = last.slot("whites", 0).unwrap();
                assert_eq!(c.get(slot, 10.), -0.25);
            }
            for c in p.tracks.iter().flat_map(|t| &t.clips).filter(|c| !wanted.contains(&c.id)) {
                assert_eq!(ed.p.clip(c.id), Some(c));
            }
            ed.undo();
            assert_eq!(*ed.p, p);
            assert!(!ed.can_undo());
        }
    }

    #[test]
    fn copying_a_grade_only_offers_clips_that_fit_all_enabled_steps() {
        let mut p = Project { magnetic: false, next_id: 100, ..Default::default() };
        let mut first = black(1, 0);
        first.group = Some(10);
        for key in ["colour", "wheels", "balance"] {
            first.add_effect(EffectKind::find(key).unwrap());
        }
        first.effects[2].off = true;
        p.tracks[0].clips.push(first);
        for (id, spare) in [(2, 2), (3, 1), (4, 0)] {
            let mut c = black(id, id as i64 * 30);
            c.group = Some(10);
            for _ in 0..MAX_EFFECTS - spare {
                c.add_effect(EffectKind::find("blur").unwrap());
            }
            p.tracks[0].clips.push(c);
        }
        for to in [To::Group, To::Track] {
            assert_eq!(recipients(&p, p.clip(1).unwrap(), to), [2].into());
        }
    }

    #[test]
    fn grading_timeline_layer_is_neutral_spans_all_frames_and_can_be_undone() {
        let mut p = Project { w: 128, h: 64, next_id: 3, ..Default::default() };
        p.tracks[0].clips = vec![black(1, 0), black(2, 30)];
        let c = p.clip_mut(1).unwrap();
        let id = c.add_effect(EffectKind::find("colour").unwrap());
        let slot = c.effect(id).unwrap().slot("negative", 0).unwrap();
        c.anim_mut(slot).unwrap().v = 1.;
        let mut ed = editor(p.clone());
        timeline(&mut ed);
        ed.settle();
        let layer = *ed.sel.first().unwrap();
        let top = ed.p.clip(layer).unwrap();
        assert_eq!((top.start, top.end()), (0, 60));
        assert_eq!(top.kind, Kind::Adjust);
        let sample = |ed: &mut Editor, t| {
            assert!(ed.renderer.draw(&ed.p, t, (128, 64), true));
            ed.renderer.grab(false).read(&ed.renderer.gpu).unwrap()[0]
        };
        // A second copy of the inversion would have turned frame zero black.
        assert_eq!([sample(&mut ed, 0), sample(&mut ed, 59)], [255, 0]);
        ed.undo();
        assert_eq!(*ed.p, p);
        assert!(!ed.can_undo());
        ed.redo();
        let c = ed.edit().clip_mut(layer).unwrap();
        let slot = c.effects[0].slot("negative", 0).unwrap();
        c.anim_mut(slot).unwrap().v = 1.;
        assert_eq!([sample(&mut ed, 0), sample(&mut ed, 59)], [0, 255]);
    }
}
