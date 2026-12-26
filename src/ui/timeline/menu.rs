use super::View;
use super::drag::{level, remove_key};
use crate::model::*;
use crate::ui::widgets::{icons, item, ring};
use crate::ui::{Action, Ask, Editor, Swap, keys, theme};
use eframe::egui::{self, Sense, vec2};

/// right click on a clip, or on the empty timeline
pub(super) fn show(ed: &mut Editor, v: &mut View, ui: &mut egui::Ui) {
    crate::ui::widgets::long_menu(ui, |ui| lines(ed, v, ui));
}

fn lines(ed: &mut Editor, v: &mut View, ui: &mut egui::Ui) {
    ui.set_min_width(230.0);
    let pasteable = ed.clipboard.is_some();
    let found = v.menu.and_then(|id| ed.p.find(id));
    let Some((t, i)) = found else {
        // the gap under the mouse, and all of its track
        let here = v.menu_at.filter(|&(t, _)| ed.p.tracks.get(t).is_some_and(|t| !t.lock));
        let gaps = here.map_or(vec![], |(t, _)| ed.p.gaps(t));
        if let Some((t, at)) = here {
            let gap = gaps.iter().copied().find(|g| (g.0..g.1).contains(&at));
            if ui.add_enabled(gap.is_some(), egui::Button::new(t!("Close this gap"))).clicked()
                && let Some(gap) = gap
            {
                ed.edit().close_gap(t, gap);
            }
            let hole = gap.and_then(|g| ed.p.hole(t, g));
            if ui
                .add_enabled(hole.is_some(), egui::Button::new(Action::FillRoom.name()))
                .on_hover_text(t!("Takes the noise from a moment of the same recording in which nobody speaks"))
                .clicked()
            {
                ed.fill_room(hole.into_iter().collect());
            }
            if ui.add_enabled(!gaps.is_empty(), egui::Button::new(Action::CloseGaps.name())).clicked() {
                ed.edit().close_gaps(t);
            }
        }
        item(ed, ui, Action::CloseAllGaps, true);
        ui.separator();
        range(ed, ui);
        item(ed, ui, Action::Paste, pasteable);
        item(ed, ui, Action::AddText, true);
        item(ed, ui, Action::Marker, true);
        ui.menu_button(t!("Select"), |ui| select(ed, ui));
        ui.separator();
        switches(ed, v, ui);
        return;
    };
    let kind = ed.p.tracks[t].kind;
    let c = ed.p.tracks[t].clips[i].clone();
    let media = matches!(c.kind, Kind::Media(_));

    if let Some(t) = v.menu_key {
        if ui.button(t!("Delete keyframe")).clicked() {
            remove_key(ed, c.id, level(kind), t);
            v.menu_key = None;
        }
        ui.separator();
    }

    // what nearly everyone needs stands here, the rest is one step further by what it is about
    item(ed, ui, Action::Split, true);
    for a in [Action::Cut, Action::Copy] {
        item(ed, ui, a, true);
    }
    item(ed, ui, Action::Paste, pasteable);
    item(ed, ui, Action::PasteSettings, pasteable);
    for a in [Action::Duplicate, Action::Delete, Action::RippleDelete] {
        item(ed, ui, a, true);
    }
    ui.separator();
    item(ed, ui, Action::OnOff, true);
    crate::ui::layouts::menu(ed, ui);
    item(ed, ui, Action::Rename, true);
    ui.menu_button(t!("Colour on the timeline"), |ui| {
        if let Some(new) = colors(ui, Some(c.color)) {
            each(ed, |x| x.color = new);
            ui.close();
        }
    });
    item(ed, ui, Action::ClipMarker, true);
    ui.menu_button(t!("Select"), |ui| select(ed, ui));
    let line = ed.p.media_of(&c).filter(|m| m.is_line()).map(|m| m.id);
    ui.menu_button(t!("Group and compound clip"), |ui| {
        ui.set_min_width(330.0);
        item(ed, ui, Action::Group, ed.sel.len() > 1);
        item(ed, ui, Action::Ungroup, c.group.is_some());
        ui.separator();
        item(ed, ui, Action::MakeCompound, true);
        item(ed, ui, Action::OpenCompound, line.is_some());
        item(ed, ui, Action::TakeApart, line.is_some());
        item(ed, ui, Action::MakeIndependent, line.is_some_and(|m| ed.p.uses(m) > 1));
    });
    ui.separator();
    item(ed, ui, Action::Freeze, media && kind == TrackKind::Video);
    if ed.p.film_of(&c).is_some() {
        item(ed, ui, Action::CutOut, true);
    }
    if kind == TrackKind::Video && film_below(ed, &c) {
        item(ed, ui, Action::BehindPeople, true);
    }
    let moves = ed.p.media_of(&c).is_some_and(|m| !m.still) && !c.freeze;
    ui.menu_button(t!("Speed"), |ui| {
        ui.set_min_width(230.0);
        if ui.add_enabled(media, egui::Button::new(if c.reverse { t!("Play forwards") } else { t!("Reverse") })).clicked() {
            each(ed, Clip::turn_around);
        }
        item(ed, ui, Action::SpeedCurve, moves && c.ramp.is_none());
        item(ed, ui, Action::TimeKeys, moves && !c.remapped());
    });
    ui.menu_button(t!("Transition"), |ui| {
        // sound only knows one, a crossfade
        let sound = kind != TrackKind::Video;
        let now = c.trans.as_ref().map(|t| t.kind().look.key);
        for k in TransKind::all().take(if sound { 1 } else { usize::MAX }).map(|k| &k.look) {
            if ui.selectable_label(now == Some(k.key), if sound { t!("Crossfade") } else { k.name }).clicked() {
                let usual = ed.usual_turn();
                each(ed, |x| x.turn_into(k.key, usual));
            }
        }
    });
    ui.menu_button(t!("Sound"), |ui| sounds(ed, ui, &c, kind));
    ui.separator();
    if ui.add_enabled(ed.p.sounds(&c), egui::Button::new(t!("Captions from speech"))).clicked() {
        crate::ui::speech::open(ed, true);
        ui.close();
    }
    item(ed, ui, Action::MatchFrame, media);
    if ui
        .add_enabled(media, egui::Button::new(t!("Replace file")))
        .on_hover_text(tf!("Effects and keyframes stay. Or hold {} and drop a file on the clip", keys::ALT))
        .clicked()
    {
        ed.ask(Ask::Replace(Swap::Clip(c.id)));
    }
    if let Kind::Media(file) = c.kind
        && ed.p.users(file).len() > 1
        && ui.button(t!("Replace file everywhere")).on_hover_text(t!("In every clip that shows it")).clicked()
    {
        ed.ask(Ask::Replace(Swap::File(file)));
    }
    ui.separator();
    switches(ed, v, ui);
}

/// is there a video below this clip that somebody may be in?
fn film_below(ed: &Editor, c: &Clip) -> bool {
    let below = ed.p.tracks.iter().take_while(|t| t.clips.iter().all(|x| x.id != c.id)).filter(|t| t.kind == TrackKind::Video);
    below.flat_map(|t| &t.clips).any(|x| x.start < c.end() && x.end() > c.start && ed.p.film_of(x).is_some())
}

fn select(ed: &mut Editor, ui: &mut egui::Ui) {
    ui.set_min_width(290.0);
    use Action::*;
    for a in [SelectAll, SelectAfter, SelectBefore, SelectAfterHere, SelectBeforeHere] {
        item(ed, ui, a, true);
    }
}

/// what can be done with a marked range, nothing when there is none
fn range(ed: &mut Editor, ui: &mut egui::Ui) {
    if ed.p.range.is_some() {
        for a in [Action::Lift, Action::Extract, Action::FillRoom, Action::RangeClear] {
            item(ed, ui, a, true);
        }
        ui.separator();
    }
}

fn sounds(ed: &mut Editor, ui: &mut egui::Ui, c: &Clip, kind: TrackKind) {
    ui.set_min_width(230.0);
    let media = matches!(c.kind, Kind::Media(_));
    let sound = ed.p.media_of(c).is_some_and(|m| m.audio) && !c.freeze;
    if ui.add_enabled(media, egui::Button::new(if c.muted { t!("Unmute") } else { t!("Mute") })).clicked() {
        each(ed, |x| x.muted = !c.muted);
    }
    item(ed, ui, Action::DetachAudio, media && kind == TrackKind::Video && !c.muted);
    let m = ed.p.media_of(c).filter(|m| m.audio && !c.muted && !c.freeze && c.side == Channel::Both);
    let (sounds, wide) = m.map_or((0, false), |m| (m.sounds.len(), m.sounds.get(c.sound as usize).is_none_or(|s| s.channels > 1)));
    item(ed, ui, Action::SeparateSounds, sounds > 1);
    item(ed, ui, Action::SeparateSides, wide && sounds > 0);
    ui.separator();
    ui.menu_button(t!("Beats"), |ui| {
        ui.set_min_width(230.0);
        use Action::*;
        let known = ed.p.media_of(c).is_some_and(|m| !m.beats.at.is_empty());
        item(ed, ui, FindBeats, sound);
        item(ed, ui, TapBeat, sound);
        for a in [BeatsHalf, BeatsDouble, BeatsShift, BeatsClear] {
            item(ed, ui, a, known);
        }
        ui.separator();
        for a in [CutBeats, CutBeats2, CutBeats4] {
            item(ed, ui, a, true);
        }
        for a in [PlaceBeats, PlaceBeats2, PlaceBeats4] {
            item(ed, ui, a, kind == TrackKind::Video);
        }
    });
    item(ed, ui, Action::FindAlike, sound);
    ui.menu_button(t!("Markers"), |ui| crate::ui::alike::menu(ed, ui));
    item(ed, ui, Action::FillRoom, sound);
    item(ed, ui, Action::SyncSound, sound && ed.sel.len() > 1);
    item(ed, ui, Action::FitMusic, sound && kind == TrackKind::Audio);
    item(ed, ui, Action::ShowTones, sound);
}

/// Colours for a clip, the first takes it away. `now` is the one that is chosen, None when several clips differ.
pub fn colors(ui: &mut egui::Ui, now: Option<Option<[u8; 3]>>) -> Option<Option<[u8; 3]>> {
    let mut hit = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for c in [None].into_iter().chain(theme::MARKERS.map(Some)) {
            let (r, dot) = ui.allocate_exact_size(vec2(theme::ROW, theme::ROW), Sense::CLICK);
            match c {
                Some(c) => _ = ui.painter().rect_filled(r.shrink(4.0), theme::ROUND, theme::rgb(c)),
                None => icons::paint(ui.painter(), r.center(), icons::PROHIBIT, icons::SIZE, theme::DIM, false),
            }
            if now == Some(c) || dot.hovered() {
                ring(ui.painter(), r, now == Some(c));
            }
            if dot.on_hover_text(if c.is_some() { t!("This colour") } else { t!("No colour of its own") }).clicked() {
                hit = Some(c);
            }
        }
    });
    hit
}

fn switches(ed: &mut Editor, v: &mut View, ui: &mut egui::Ui) {
    ui.checkbox(&mut v.skim, t!("Preview under the mouse"));
    // trims push the rest of the track along, also outside of the main track
    let mut on = ed.ripple;
    if ui.checkbox(&mut on, Action::Ripple.name()).clicked() {
        ed.act(Action::Ripple);
    }
}

fn each(ed: &mut Editor, change: impl Fn(&mut Clip)) {
    let sel = ed.selected();
    let tracks = ed.edit().tracks.iter_mut().filter(|t| !t.lock);
    tracks.flat_map(|t| &mut t.clips).filter(|c| sel.contains(&c.id)).for_each(change);
}
