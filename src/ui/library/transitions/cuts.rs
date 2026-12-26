//! The cuts offered by the transition library, in track order so the main track wins ties.
use crate::model::*;
use crate::ui::widgets::dropdown;
use crate::ui::{Editor, theme};
use eframe::egui::{self, Ui};
use std::collections::BTreeSet;

/// A position in this frame's project. Applying a transition never moves a clip.
pub(super) struct At {
    pub track: usize,
    pub clip: usize,
    selected: bool,
}

pub(super) fn list(p: &Project, sel: &BTreeSet<Id>) -> Vec<At> {
    let mut all = vec![];
    for (track, t) in p.tracks.iter().enumerate().filter(|(_, t)| t.kind == TrackKind::Video && !t.lock) {
        let selected = !sel.is_empty() && t.clips.iter().any(|c| sel.contains(&c.id));
        for (clip, c) in t.clips.iter().enumerate() {
            if !c.off && t.touching(clip).is_some() {
                all.push(At { track, clip, selected });
            }
        }
    }
    all
}

pub(super) const NO_CUT: &str = "A transition needs two enabled clips that touch on an unlocked video track.";

pub(super) fn button(ed: &mut Editor, ui: &mut Ui, key: &str, all: &[At]) {
    const SELECT: &str = "Select a clip on each video track whose cuts you want to change.";
    ui.horizontal(|ui| {
        let only = &mut ed.cut.selected_tracks;
        let scope = if *only { "Selected tracks" } else { "All tracks" };
        dropdown("tracks", 124.0, scope)
            .show_ui(ui, |ui| {
                ui.selectable_value(only, false, "All tracks");
                ui.selectable_value(only, true, "Selected tracks").on_hover_text(SELECT);
            })
            .response
            .on_hover_text(SELECT);
        let only = *only;
        let n = targets(all, only).count();
        let name = TransKind::find(key).map_or("", |k| k.look.name);
        let cuts = if n == 1 { "1 cut".into() } else { format!("{n} cuts") };
        let w = (ui.available_width() - 4.0).max(0.0);
        let label = if w < 185.0 { format!("Apply to {cuts}") } else { format!("{name} on {cuts}") };
        let r = ui.add_enabled_ui(n > 0, |ui| ui.add_sized([w, theme::BAR], egui::Button::new(label).truncate())).inner;
        let r = r.on_disabled_hover_text(if only {
            "Select a clip on an unlocked video track with two enabled clips that touch."
        } else {
            NO_CUT
        });
        let hint = format!("Apply {name} to {cuts}. Click a card below to choose another transition.");
        if r.on_hover_text(hint).clicked() {
            put(ed, key, all);
        }
    });
}

fn targets(all: &[At], only_selected: bool) -> impl Iterator<Item = &At> {
    all.iter().filter(move |a| !only_selected || a.selected)
}

fn put(ed: &mut Editor, key: &str, all: &[At]) {
    for at in targets(all, ed.cut.selected_tracks) {
        put_one(ed, key, at);
    }
}

fn put_one(ed: &mut Editor, key: &str, at: &At) -> Id {
    let c = &ed.p.tracks[at.track].clips[at.clip];
    let id = c.id;
    // Neither the batch nor the + should reset direction, easing or a luma guide on a repeat click.
    if c.trans.as_ref().is_none_or(|t| t.look.kind != key) {
        let usual = ed.usual_turn();
        ed.edit().tracks[at.track].clips[at.clip].turn_into(key, usual);
    }
    id
}

/// The card's + prefers a selected clip with a cut, then the closest cut, independent of the batch scope.
pub(super) fn nearest(ed: &mut Editor, key: &str, all: &[At]) -> Option<Id> {
    let head = ed.head();
    let at = all.iter().min_by_key(|a| {
        let c = &ed.p.tracks[a.track].clips[a.clip];
        (!ed.sel.contains(&c.id), c.start.abs_diff(head))
    })?;
    Some(put_one(ed, key, at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Gpu, Renderer};

    fn clips(rows: &[(Id, i64, i64)]) -> Vec<Clip> {
        rows.iter().map(|&(id, start, len)| Clip::new(id, Kind::Text(TextStyle::default()), start, len)).collect()
    }

    #[test]
    fn only_clips_that_touch_have_a_cut() {
        let mut p = Project::default();
        p.tracks[0].clips = clips(&[(1, 0, 10), (2, 10, 10), (3, 21, 10), (4, 31, 10), (5, 40, 10)]);
        let ids = |p: &Project| list(p, &BTreeSet::new()).iter().map(|a| p.tracks[a.track].clips[a.clip].id).collect::<Vec<_>>();
        assert_eq!(ids(&p), [2, 4]); // one frame of gap, one of overlap
        p.tracks[0].clips[1].off = true;
        p.tracks[0].clips[2].off = true;
        assert!(ids(&p).is_empty());
        p.tracks[0].clips[1].off = false;
        p.tracks[0].lock = true;
        assert!(ids(&p).is_empty());
    }

    #[test]
    fn selected_tracks_are_one_edit_and_the_plus_still_finds_one_cut() {
        let mut p = Project { magnetic: false, next_id: 15, ..Default::default() };
        p.tracks[0].clips = clips(&[(1, 0, 10), (2, 10, 2), (3, 12, 10), (4, 23, 10)]);
        p.media.push(Media { id: 14, dur: 1.0, audio: true, ..Default::default() });
        p.tracks[1].clips = vec![Clip::new(5, Kind::Media(14), 0, 10), Clip::new(6, Kind::Media(14), 10, 10)];
        let extra = p.add_track(TrackKind::Video);
        p.tracks[extra].clips = clips(&[(7, 0, 10), (8, 10, 10), (9, 20, 10)]);
        p.clip_mut(8).unwrap().trans = Some(Trans::dissolve(4));
        let mut custom = Trans::new("to_push", 7);
        custom.ease = Some(Ease::In);
        custom.look.values.insert("way".into(), vec![Anim { v: 2.0, ..Default::default() }]);
        p.clip_mut(9).unwrap().trans = Some(custom);
        let locked = p.add_track(TrackKind::Video);
        p.tracks[locked].clips = clips(&[(10, 0, 10), (11, 10, 10)]);
        p.tracks[locked].lock = true;
        let other = p.add_track(TrackKind::Video);
        p.tracks[other].clips = clips(&[(12, 0, 15), (13, 15, 10)]);
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        ed.settings.transition = 0.3;
        ed.replace_project(p.clone(), None);
        ed.cut.selected_tracks = true;
        for sel in [BTreeSet::new(), [5, 10].into()] {
            assert_eq!(targets(&list(&p, &sel), true).count(), 0);
        }

        ed.sel = [1, 5, 7, 10].into();
        let all = list(&ed.p, &ed.sel);
        assert_eq!(targets(&all, true).count(), 4);
        assert_eq!(targets(&all, false).count(), 5);
        put(&mut ed, "to_push", &all);
        ed.settle();
        let mut expected = p.clone();
        for id in [2, 3] {
            expected.clip_mut(id).unwrap().trans = Some(Trans::new("to_push", 9));
        }
        expected.clip_mut(8).unwrap().trans = Some(Trans { sits: Sits::After, ..Trans::new("to_push", 4) });
        assert_eq!(*ed.p, expected);
        let t = &ed.p.tracks[0];
        assert_eq!((t.around(1), t.around(2)), ((4, 2), (0, 5)));
        for f in 6..17 {
            let s = t.showing(f).unwrap();
            assert_eq!((s.clip, s.turn.unwrap().1), if f < 12 { (1, f - 6) } else { (2, f - 12) });
        }
        assert!(t.showing(22).is_none());
        ed.seek(20);
        assert_eq!(nearest(&mut ed, "to_push", &all), Some(9));
        ed.settle();
        assert_eq!(*ed.p, expected);
        put(&mut ed, "to_push", &all);
        ed.settle();
        ed.undo();
        assert_eq!(*ed.p, p);
        assert!(!ed.can_undo());
        ed.redo();
        assert_eq!(*ed.p, expected);

        ed.seek(15);
        assert_eq!(nearest(&mut ed, "to_zoom", &all), Some(13));
        ed.settle();
        expected.clip_mut(13).unwrap().trans = Some(Trans::new("to_zoom", 9));
        assert_eq!(*ed.p, expected);

        ed.cut.selected_tracks = false;
        put(&mut ed, "to_push", &all);
        ed.settle();
        expected.clip_mut(13).unwrap().trans = Some(Trans::new("to_push", 9));
        assert_eq!(*ed.p, expected);

        // The playhead is exactly on 13, but the selected clips have eligible cuts at 10 and 12.
        // Of those, the one at 12 wins. A selected clip on a locked track cannot be a target.
        ed.sel = [2, 3, 11].into();
        let selected = list(&ed.p, &ed.sel);
        assert_eq!(nearest(&mut ed, "to_zoom", &selected), Some(3));
        ed.settle();
        expected.clip_mut(3).unwrap().trans = Some(Trans::new("to_zoom", 9));
        assert_eq!(*ed.p, expected);
    }
}
