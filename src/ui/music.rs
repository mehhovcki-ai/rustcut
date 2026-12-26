//! Commands that listen to the music: beats, lining recordings up by their sound, fitting a song to a length.
use crate::audio::{Bank, Lost, Match, Onsets, Pcm, find_beats, remix, sync_all, tapped};
use crate::model::*;
use crate::ui::editor::Msg;
use crate::ui::widgets::{clock, math, tip, window};
use crate::ui::{Action, Editor, keys, theme};
use eframe::egui::{self, DragValue, Painter, Rect, RichText, Ui, vec2};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct State {
    /// files that are being looked through
    busy: BTreeSet<Id>,
    taps: Option<Taps>,
    lined: Option<Lined>,
    lining: bool,
    fit: Option<Fit>,
    /// how many searches for a beat are going on, see listen.rs
    pub looking: usize,
    /// what listens was just switched on and has to come into view
    pub unfolded: bool,
    pub alike: Option<crate::ui::alike::Search>,
}

/// someone is tapping along
struct Taps {
    media: Id,
    sound: u8,
    /// seconds of the file
    at: Vec<f64>,
    last: Instant,
}

/// recordings that were put next to each other
struct Lined {
    before: Arc<Project>,
    after: Arc<Project>,
    base: Id,
    name: String,
    /// clip, name of its file, and what was found
    found: Vec<(Id, String, Result<Match, Lost>)>,
}

/// a song that is being fitted to a length
struct Fit {
    before: Arc<Project>,
    /// what this window made of it, None as long as it waits for the beats
    after: Option<Arc<Project>>,
    clip: Id,
    want: f64,
    exact: bool,
    /// changes with every wish, late answers to old ones are thrown away
    turn: u64,
    busy: bool,
    result: Option<Result<(f64, usize, f32), String>>,
}

/// below this no beat is taken
const SURE: f32 = 0.5;

/// the sound of a whole file, waits until it is decoded
fn whole(bank: &Bank, p: &Project, m: &Media, sound: u8) -> Option<Arc<Pcm>> {
    let c = Clip { sound, ..Clip::new(0, Kind::Media(m.id), 0, 1) };
    bank.sound(p, m, &c, true)
}

/// Look for the beats of these songs where nobody has done that yet. Waits for it.
pub fn hear_beats(bank: &Bank, p: &mut Project, clips: &BTreeSet<Id>) {
    let songs = p.tracks.iter().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| &t.clips).filter(|c| clips.contains(&c.id));
    let songs: Vec<(Media, u8)> = songs.filter_map(|c| Some((p.media_of(c)?.clone(), c.sound))).collect();
    for (m, sound) in songs.into_iter().filter(|m| m.0.beats.at.is_empty()) {
        let found = whole(bank, p, &m, sound).and_then(|s| find_beats(&Onsets::new(s.samples())));
        let found = found.filter(|f| f.1 >= SURE);
        if let (Some((beats, _)), Some(m)) = (found, p.media.iter_mut().find(|o| o.id == m.id)) {
            m.beats = beats;
        }
    }
}

impl Editor {
    pub fn music_act(&mut self, a: Action) {
        let ids = self.selected();
        match a {
            Action::FindBeats => match self.songs() {
                songs if songs.is_empty() => self.say(NO_MUSIC),
                songs => self.find(songs, |_| {}),
            },
            Action::TapBeat => self.tap(),
            Action::BeatsDouble | Action::BeatsHalf | Action::BeatsShift | Action::BeatsClear => {
                let songs: BTreeSet<Id> = self.songs().iter().filter_map(|c| self.p.media_of(c)).map(|m| m.id).collect();
                for m in self.edit().media.iter_mut().filter(|m| songs.contains(&m.id)) {
                    match a {
                        Action::BeatsDouble => m.beats.double(),
                        Action::BeatsHalf => m.beats.halve(),
                        Action::BeatsShift => m.beats.shift(),
                        _ => m.beats = Beats::default(),
                    }
                }
            }
            Action::CutBeats | Action::CutBeats2 | Action::CutBeats4 | Action::PlaceBeats | Action::PlaceBeats2 | Action::PlaceBeats4 => {
                if self.p.beat_frames(&ids, 1).is_empty() {
                    // look for them first, then do it
                    let songs: Vec<Clip> =
                        self.songs().into_iter().filter(|c| self.p.media_of(c).is_some_and(|m| m.beats.at.is_empty())).collect();
                    match songs.is_empty() {
                        true => self.say(NO_MUSIC),
                        false => self.find(songs, move |ed| {
                            if !ed.p.beat_frames(&ed.selected(), 1).is_empty() {
                                ed.music_act(a);
                            }
                        }),
                    }
                    return;
                }
                let n = match a {
                    Action::CutBeats | Action::PlaceBeats => 1,
                    Action::CutBeats2 | Action::PlaceBeats2 => 2,
                    _ => 4,
                };
                let cut = matches!(a, Action::CutBeats | Action::CutBeats2 | Action::CutBeats4);
                let p = self.edit();
                let count = if cut { p.cut_at_beats(&ids, n) } else { p.place_on_beats(&ids, n) };
                match (cut, count) {
                    (_, 0) => self.say("No beat falls on these clips. Put the music under them first"),
                    (true, n) => self.say(tf!("Cut at {n} beats")),
                    (false, n) => self.say(tf!("{n} clips now end on a beat")),
                }
            }
            Action::FindAlike => self.find_alike(),
            Action::CutMarkers | Action::PlaceMarkers => self.use_marks(a == Action::CutMarkers, None),
            Action::SyncSound => self.line_up(),
            Action::FitMusic => self.fit(),
            _ => {}
        }
    }

    /// The clips a command about music means: the selected ones with sound, or what is heard at the playhead,
    /// sound tracks first.
    pub fn songs(&self) -> Vec<Clip> {
        let p = &self.p;
        let has = |c: &&Clip| p.media_of(c).is_some_and(|m| m.audio) && !c.freeze;
        let sel = self.selected();
        let mut own: Vec<Clip> =
            p.tracks.iter().flat_map(|t| &t.clips).filter(has).filter(|c| sel.contains(&c.id) && !c.muted).cloned().collect();
        // pictures that wait for their beats are selected, not the music
        let sound = |c: &Clip| p.media_of(c).is_some_and(|m| !m.video);
        if own.iter().any(sound) {
            own.retain(sound);
        }
        if own.is_empty() || !own.iter().any(sound) && self.p.tracks.iter().any(|t| t.kind == TrackKind::Audio && !t.clips.is_empty()) {
            let head = self.head();
            let tracks = p.tracks.iter().filter(|t| t.kind == TrackKind::Audio && p.hears(t));
            let near = tracks.flat_map(|t| &t.clips).filter(has).filter(|c| p.sounds(c));
            // the one at the playhead, or the closest
            let song = near.min_by_key(|c| (c.start - head).max(head - c.end() + 1).max(0));
            if let Some(song) = song {
                return vec![song.clone()];
            }
        }
        if own.is_empty() {
            // music that is part of a video
            let here = p.tracks.iter().filter_map(|t| Some(&t.clips[t.at(self.head())?]));
            own.extend(here.filter(has).find(|c| p.sounds(c)).cloned());
        }
        own
    }

    pub fn beats_busy(&self, media: Id) -> bool {
        self.music.busy.contains(&media)
    }

    /// look for the beats of these clips' files, then go on with `then`
    fn find(&mut self, songs: Vec<Clip>, then: impl FnOnce(&mut Editor) + Send + 'static) {
        let mut files: Vec<(Media, u8)> = vec![];
        for c in &songs {
            if let Some(m) = self.p.media_of(c).filter(|m| !files.iter().any(|f| f.0.id == m.id)) {
                files.push((m.clone(), c.sound));
            }
        }
        if files.is_empty() {
            return then(self);
        }
        self.music.busy.extend(files.iter().map(|f| f.0.id));
        let (bank, p) = (self.bank.clone(), self.p.clone());
        let tap = keys::bound(&self.settings.keys, Action::TapBeat).to_string();
        self.spawn(move || {
            let found: Vec<_> = files
                .into_iter()
                .map(|(m, sound)| {
                    let beats = whole(&bank, &p, &m, sound).and_then(|s| find_beats(&Onsets::new(s.samples())));
                    (m, beats)
                })
                .collect();
            Msg::Do(Box::new(move |ed| {
                // none of them is waited for once another project is open
                let found: Vec<_> = found.into_iter().filter(|f| ed.music.busy.remove(&f.0.id)).collect();
                if found.is_empty() {
                    return;
                }
                for (m, beats) in found {
                    match beats {
                        Some((b, sure)) if sure >= SURE => {
                            ed.say(tf!("{}: {:.0} beats per minute", m.name, b.bpm().unwrap_or(0.0)));
                            ed.set_beats(m.id, b);
                        }
                        _ => ed.say(tf!("{}: no steady beat found. Play it and press {tap} on every beat to set them by hand", m.name)),
                    }
                }
                then(ed);
            }))
        });
    }

    /// Another song in the place of the one in a template, and all cuts on its beats. The beats of both are looked for first.
    pub fn another_song(&mut self, clip: Id, media: Id) {
        let Some(c) = self.p.clip(clip).cloned() else { return };
        let new = Clip { sound: 0, ..Clip::new(0, Kind::Media(media), 0, 1) };
        let mut need = vec![c, new];
        need.retain(|c| self.p.media_of(c).is_some_and(|m| m.audio && m.beats.at.is_empty()));
        self.find(need, move |ed| match ed.edit().change_song(clip, media, 0) {
            Ok(true) => ed.say("The cuts are on the beats of the new song now"),
            Ok(false) => ed.say("The song is another one, the cuts are where they were"),
            Err(e) => ed.complain(tf!("Not replaced: {e}")),
        });
    }

    fn set_beats(&mut self, media: Id, mut b: Beats) {
        b.tidy();
        if let Some(m) = self.edit().media.iter_mut().find(|m| m.id == media) {
            m.beats = b;
        }
    }

    fn tap(&mut self) {
        let Some(at) = self.player.sample().filter(|_| self.rate == 1.0) else {
            self.say("Play the music, then press this key on every beat");
            return;
        };
        let Some(c) = self.songs().into_iter().next() else { return self.say(NO_MUSIC) };
        // what is heard now was handed out a little earlier
        let t = (at / SR as f64 - self.player.late()) * self.p.fps.f64() - c.start as f64;
        let secs = c.moment(t, self.p.fps);
        let Kind::Media(media) = c.kind else { return };
        let taps = self.music.taps.get_or_insert(Taps { media, sound: c.sound, at: vec![], last: Instant::now() });
        if taps.media != media || taps.last.elapsed() > Duration::from_secs(3) {
            *taps = Taps { media, sound: c.sound, at: vec![], last: Instant::now() };
        }
        taps.last = Instant::now();
        taps.at.push(secs);
        self.ctx.request_repaint_after(Duration::from_secs(2));
    }

    /// once per frame: after the last tap the beats are set
    pub fn music_tick(&mut self) {
        self.alike_tick();
        let over = |t: &Taps| t.last.elapsed() > Duration::from_millis(1900) || self.rate == 0.0;
        if !self.music.taps.as_ref().is_some_and(over) {
            return;
        }
        let Some(mut t) = self.music.taps.take() else { return };
        t.at.sort_by(f64::total_cmp);
        let Some(m) = self.p.media(t.media).cloned().filter(|_| t.at.len() >= 4) else {
            return self.say("At least four taps are needed, right on the beat");
        };
        let (bank, p) = (self.bank.clone(), self.p.clone());
        self.music.busy.insert(m.id);
        self.spawn(move || {
            let b = whole(&bank, &p, &m, t.sound).and_then(|s| tapped(&Onsets::new(s.samples()), &t.at, m.dur));
            Msg::Do(Box::new(move |ed| {
                if !ed.music.busy.remove(&m.id) {
                    return;
                }
                match b {
                    Some(b) => {
                        ed.say(tf!("{:.0} beats per minute", b.bpm().unwrap_or(0.0)));
                        ed.set_beats(m.id, b);
                    }
                    None => ed.say("The taps were too uneven, try again"),
                }
            }))
        });
    }

    // recordings of the same moment

    fn line_up(&mut self) {
        let p = self.p.clone();
        let mut clips: Vec<&Clip> = vec![];
        for id in self.selected() {
            let Some(c) = p.clip(id).filter(|c| !c.freeze && !c.reverse && !c.remapped()) else { continue };
            // a picture and its detached sound are one recording
            if p.media_of(c).is_some_and(|m| m.audio) && !clips.iter().any(|o| o.kind == c.kind) {
                clips.push(c);
            }
        }
        if clips.len() < 2 {
            return self.say("Select a video and the recordings that belong to it first");
        }
        if std::mem::replace(&mut self.music.lining, true) {
            return;
        }
        // the first picture stays where it is, the others come to it
        let place = |c: &&Clip| p.find(c.id).map(|(t, _)| (p.tracks[t].kind != TrackKind::Video, t, c.start));
        clips.sort_by_key(place);
        let of = |c: &Clip| (c.id, p.media_of(c).unwrap().clone(), c.sound);
        let all: Vec<_> = clips.iter().map(|c| of(c)).collect();
        let (bank, before) = (self.bank.clone(), p.clone());
        self.say("Comparing the sounds");
        self.spawn(move || {
            let sounds: Vec<_> = all.iter().map(|(_, m, sound)| whole(&bank, &before, m, *sound)).collect();
            let sounds: Vec<_> = sounds.iter().map(|s| s.as_ref().map_or(&[][..], |s| s.samples())).collect();
            let found = all[1..].iter().zip(&sync_all(&sounds, 0)[1..]).map(|(o, r)| (o.0, o.1.name.clone(), *r)).collect();
            let l = Lined { after: before.clone(), before, base: all[0].0, name: all[0].1.name.clone(), found };
            Msg::Do(Box::new(move |ed| {
                if !std::mem::take(&mut ed.music.lining) {
                    return;
                }
                // someone went on working, so start from what is there now
                ed.music.lined = Some(Lined { before: ed.p.clone(), after: ed.p.clone(), ..l });
                ed.put_together();
            }))
        });
    }

    /// apply what was found with the options of the window
    fn put_together(&mut self) {
        let Some(l) = &mut self.music.lined else { return };
        let sure = l.found.iter().filter_map(|(clip, _, m)| m.ok().map(|m| Aligned { clip: *clip, offset: m.offset, drift: m.drift }));
        let sure: Vec<Aligned> = sure.collect();
        if sure.is_empty() {
            return;
        }
        let mut p = (*l.before).clone();
        let s = &self.settings.tools;
        p.align(l.base, &sure, Together { mute: s.sync_mute, group: s.sync_group, clock: s.sync_clock });
        p.settle_lines();
        l.after = Arc::new(p);
        self.p = l.after.clone();
    }

    // a song with another length

    fn fit(&mut self) {
        let Some(c) = self.songs().into_iter().find(|c| self.p.find(c.id).is_some_and(|(t, _)| self.p.tracks[t].kind == TrackKind::Audio))
        else {
            return self.say("Put the music on a sound track first");
        };
        if c.reverse {
            return self.say("Music that plays backwards can not be fitted");
        }
        if c.bent() {
            return self.say("Music with a speed curve can not be fitted, set its speed to Normal first");
        }
        // most often it should end with the picture
        let p = &self.p;
        let video = p.of_kind(TrackKind::Video).iter().filter_map(|&t| p.tracks[t].clips.last()).map(|c| c.end()).max().unwrap_or(0);
        let own = p.fps.secs(c.len);
        let want = if video > c.start { p.fps.secs(video - c.start) } else { own };
        self.sel = [c.id].into();
        self.music.fit =
            Some(Fit { before: self.p.clone(), after: None, clip: c.id, want, exact: true, turn: 0, busy: false, result: None });
        let known = self.p.media_of(&c).is_some_and(|m| !m.beats.at.is_empty());
        if known {
            self.refit();
        } else {
            self.find(vec![c], |ed| {
                if let Some(f) = &mut ed.music.fit {
                    f.before = ed.p.clone();
                }
                ed.refit();
            });
        }
    }

    fn refit(&mut self) {
        let Some(f) = &mut self.music.fit else { return };
        let Some((c, m)) = f.before.clip(f.clip).and_then(|c| Some((c.clone(), f.before.media_of(c)?.clone()))) else { return };
        if m.beats.at.is_empty() {
            f.result = Some(Err(t!("Without beats there is nothing to jump between.").into()));
            return;
        }
        f.turn += 1;
        f.busy = true;
        let (turn, want, exact, id, bank, before) = (f.turn, f.want, f.exact, f.clip, self.bank.clone(), f.before.clone());
        self.spawn(move || {
            let part = c.part(before.fps);
            let r = whole(&bank, &before, &m, c.sound).and_then(|s| remix(s.samples(), &m.beats, part, want * c.speed));
            let made = r.map(|r| {
                let mut p = (*before).clone();
                // more than this would be heard
                let near = (r.secs() / c.speed / want - 1.0).abs() < 0.02;
                p.refit(id, &r.pieces, (exact && near).then_some(want));
                p.settle_lines(); // as it is after the step, so the window knows it as its own
                (p, if exact && near { want } else { r.secs() / c.speed }, r.pieces.len() - 1, r.alike)
            });
            Msg::Do(Box::new(move |ed| {
                let Some(f) = ed.music.fit.as_mut().filter(|f| f.turn == turn && Arc::ptr_eq(&f.before, &before)) else { return };
                f.busy = false;
                // another project or timeline can be open by now, and nobody's work may be replaced
                if ![Some(&f.before), f.after.as_ref()].into_iter().flatten().any(|p| Arc::ptr_eq(p, &ed.p) || **p == *ed.p) {
                    ed.music.fit = None;
                    return ed.say("The project has changed meanwhile, try it again");
                }
                match made {
                    Some((p, secs, joints, alike)) => {
                        f.result = Some(Ok((secs, joints, alike)));
                        let p = Arc::new(p);
                        f.after = Some(p.clone());
                        ed.p = p;
                    }
                    None => f.result = Some(Err(t!("This piece is too short to be changed, it needs at least 18 beats.").into())),
                }
            }))
        });
    }
}

const NO_MUSIC: &str = "Select the music first, or move the playhead over it";

/// the windows that show what was found
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    lined(ed, ctx);
    fitted(ed, ctx);
}

/// over the picture: how many times someone has tapped so far, and how fast
pub fn overlay(ed: &Editor, paint: &Painter, area: Rect) {
    let Some(t) = &ed.music.taps else { return };
    let n = t.at.len();
    let span = (t.at[n - 1] - t.at[0]).abs();
    let text = if n > 3 && span > 0.0 {
        tf!("{:.0} beats per minute, stop tapping when it is right", 60.0 * (n - 1) as f64 / span)
    } else {
        tf!("{n} of at least 4 taps")
    };
    let text = paint.layout_no_wrap(text, theme::BODY, theme::TEXT);
    let back = Rect::from_center_size(area.center_top() + vec2(0.0, 24.0), text.size() + vec2(20.0, 10.0));
    paint.rect_filled(back, theme::ROUND, theme::BACK.gamma_multiply(0.7));
    paint.galley(back.min + vec2(10.0, 5.0), text, theme::TEXT);
}

fn lined(ed: &mut Editor, ctx: &egui::Context) {
    let Some(l) = &ed.music.lined else { return };
    // once something else is changed there is no way back to before
    let mine = Arc::ptr_eq(&ed.p, &l.after) || *ed.p == *l.after;
    let old = ed.settings.tools.clone();
    let mut open = true;
    let l = ed.music.lined.as_ref().unwrap();
    let s = &mut ed.settings.tools;
    window(ctx, "Lined up by sound", "lined up", &mut open, 380.0, None, |ui| {
        ui.weak(tf!("{} stays, the others were moved to it", l.name));
        ui.add_space(6.0);
        let any = l.found.iter().any(|f| f.2.is_ok());
        for (_, name, m) in &l.found {
            ui.label(RichText::new(name).font(theme::strong(theme::BODY.size)));
            match m {
                Ok(m) => {
                    let (by, sure) = (m.offset.abs(), m.sure * 100.0);
                    let mut words = if m.offset < 0.0 {
                        tf!("Began {by:.3} s earlier, {sure:.0}% sure")
                    } else {
                        tf!("Began {by:.3} s later, {sure:.0}% sure")
                    };
                    if m.drift != 0.0 {
                        words = format!("{words}. {}", tf!("Its clock is off by {:.0} ms per hour", m.drift.abs() * 3.6));
                    }
                    ui.weak(words);
                }
                Err(Lost::Nowhere) => {
                    ui.label(RichText::new(t!("Not moved, its sound could not be found in the other one for certain")).color(theme::KEY));
                }
                Err(Lost::Twice) => {
                    ui.label(RichText::new(t!("Not moved, its sound fits in several places")).color(theme::KEY));
                }
            }
            ui.add_space(4.0);
        }
        ui.add_enabled_ui(mine && any, |ui| {
            ui.checkbox(&mut s.sync_mute, t!("Only hear the separate recording, not the camera"));
            ui.checkbox(&mut s.sync_group, t!("Keep them together"));
            let drift = l.found.iter().any(|f| f.2.is_ok_and(|m| m.drift != 0.0));
            ui.add_enabled_ui(drift, |ui| {
                let hint = t!("Plays it faster or slower by less than anybody can hear, so it does not run away");
                ui.checkbox(&mut s.sync_clock, t!("Correct the clock")).on_hover_text(hint);
            });
        });
    });
    if ed.settings.tools != old {
        let _ = ed.settings.save();
        ed.put_together();
    }
    if !open {
        ed.music.lined = None;
    }
}

fn fitted(ed: &mut Editor, ctx: &egui::Context) {
    let Some(f) = &ed.music.fit else { return };
    // undo, or an edit somewhere else: what was made is theirs now
    if f.after.as_ref().is_some_and(|a| !Arc::ptr_eq(a, &ed.p) && **a != *ed.p) && !f.busy {
        ed.music.fit = None;
        return;
    }
    let (mut open, mut want, mut exact) = (true, f.want, f.exact);
    let own = f.before.clip(f.clip).map_or(0.0, |c| ed.p.fps.secs(c.len));
    let (busy, result) = (f.busy || f.result.is_none(), f.result.clone());
    window(ctx, "Fit the music", "fit music", &mut open, 340.0, None, |ui| {
        ui.weak(tf!("It is {} long. The beginning and the end stay, in between it jumps where it sounds alike.", clock(own)));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(t!("New length"));
            let field = DragValue::new(&mut want).range(5.0..=3600.0).speed(0.5).max_decimals(1).custom_parser(time);
            ui.add(field.custom_formatter(|v, _| format!("{}.{:.0}", clock(v), (v.fract() * 10.0).floor())).update_while_editing(false));
            for (name, secs) in [("0:15", 15.0), ("0:30", 30.0), ("1:00", 60.0)] {
                if ui.button(name).clicked() {
                    want = secs;
                }
            }
        });
        ui.checkbox(&mut exact, t!("Exactly this long"))
            .on_hover_text(t!("Jumps are whole beats. The rest is made up by up to 2% more or less speed"));
        ui.add_space(4.0);
        answer(ui, busy, &result);
        ui.add_space(4.0);
        ui.weak(t!("The cuts are normal cuts, you can move them."));
    });
    if ui_closed(ctx, open) {
        ed.music.fit = None;
        return;
    }
    let f = ed.music.fit.as_mut().unwrap();
    // while it is dragged the last wish is enough
    if (f.want, f.exact) != (want, exact) {
        (f.want, f.exact) = (want, exact);
        ed.refit();
    }
}

fn ui_closed(ctx: &egui::Context, open: bool) -> bool {
    !open || ctx.input(|i| i.key_pressed(egui::Key::Escape))
}

fn answer(ui: &mut Ui, busy: bool, result: &Option<Result<(f64, usize, f32), String>>) {
    match result {
        _ if busy => drop(ui.weak(t!("Listening to it"))),
        Some(Ok((secs, joints, alike))) => {
            let (good, fair) = (*alike > 0.8, *alike > 0.55);
            let cuts = match joints {
                0 => t!("Nothing had to change").into(),
                1 if good => t!("One joint, nobody will notice it").into(),
                1 if fair => t!("One joint, listen to it once").into(),
                1 => t!("One joint, it can be heard, try another length").into(),
                n if good => tf!("{n} joints, nobody will notice them"),
                n if fair => tf!("{n} joints, listen to them once"),
                n => tf!("{n} joints, one of them can be heard, try another length"),
            };
            let (now, tenth) = (clock(*secs), (secs.fract() * 10.0).floor());
            ui.label(tf!("Now {}. {cuts}.", format!("{now}{}{tenth:.0}", crate::lang::now().point)));
        }
        Some(Err(e)) => drop(ui.label(RichText::new(e).color(theme::KEY))),
        None => {}
    }
}

/// "1:30" or a number of seconds
fn time(s: &str) -> Option<f64> {
    match s.split_once(':') {
        Some((m, s)) => Some(math(m)? * 60.0 + math(s)?),
        None => math(s),
    }
}

/// the beats of one file in the details panel
pub fn details(ed: &mut Editor, ui: &mut Ui, m: &Media) {
    let button = |ed: &mut Editor, ui: &mut Ui, a: Action, name: &str| {
        let t = tip(ed, a);
        if ui.button(name).on_hover_text(t).clicked() {
            ed.act(a);
        }
    };
    ui.horizontal_wrapped(|ui| {
        if ed.beats_busy(m.id) {
            ui.spinner();
            ui.weak(t!("Listening for the beat"));
        } else if let Some(bpm) = m.beats.bpm() {
            ui.label(RichText::new(tf!("{bpm:.1}")).font(theme::strong(theme::TITLE)));
            ui.weak(if m.beats.bar > 0 { tf!("beats per minute, {} in a bar", m.beats.bar) } else { t!("beats per minute").into() });
        } else {
            button(ed, ui, Action::FindBeats, t!("Find the beat"));
            ui.weak(t!("marks it on the clip, and cuts snap to it"));
        }
    });
    ui.horizontal_wrapped(|ui| {
        button(ed, ui, Action::FindAlike, t!("Find sounds like one"));
        ui.weak(t!("point at a kick, and all of them get a marker"));
    });
    if m.beats.at.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        button(ed, ui, Action::BeatsHalf, t!("Half as many"));
        button(ed, ui, Action::BeatsDouble, t!("Twice as many"));
        button(ed, ui, Action::BeatsShift, t!("Half a beat later"));
        button(ed, ui, Action::BeatsClear, t!("Remove"));
    });
    ui.horizontal_wrapped(|ui| {
        ui.weak(t!("Cut the video at"));
        button(ed, ui, Action::CutBeats, t!("every beat"));
        button(ed, ui, Action::CutBeats2, t!("every 2nd"));
        button(ed, ui, Action::CutBeats4, t!("every 4th"));
    });
}

#[test]
fn lengths_can_be_typed_as_time() {
    assert_eq!(["1:30", "45", "0:07.5", "60+5"].map(time), [90.0, 45.0, 7.5, 65.0].map(Some));
}

/// Its window stays open while one goes on working, and the answer comes late.
#[test]
fn a_song_is_only_fitted_where_it_was_asked_for() {
    use crate::render::{Gpu, Renderer};
    let d = crate::media::tests::dir("fitaway");
    let f = d.join("song.wav");
    // a drum on every beat, another one on every bar. One even tone is alike everywhere but for rounding, and then every
    // processor chooses something else
    let drums = "aevalsrc='0.6*sin(2*PI*80*t)*exp(-8*mod(t,0.5))+0.3*sin(2*PI*(300+20*floor(t/2))*t)*exp(-12*mod(t,2))':d=40:s=48000";
    crate::media::tests::make(&["-f", "lavfi", "-i", drums], &f);
    let mut p = Project::default();
    p.media.push(Media { id: 50, ..crate::media::probe(&f).unwrap() });
    p.media[0].beats = Beats { at: (0..80).map(|i| i as f64 / 2.0).collect(), bar: 4, first: 0 };
    p.tracks[1].clips.push(Clip::new(60, Kind::Media(50), 0, 1200));
    p.next_id = 100;
    p.check().unwrap();
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    let answer = |ed: &mut Editor| {
        let begin = Instant::now();
        while ed.music.fit.as_ref().is_some_and(|f| f.busy) && begin.elapsed().as_secs() < 120 {
            std::thread::sleep(Duration::from_millis(5));
            ed.tick();
            ed.settle();
        }
        ed.settle();
    };
    let ask = |ed: &mut Editor| {
        ed.replace_project(p.clone(), None);
        ed.music_act(Action::FitMusic);
        let f = ed.music.fit.as_mut().unwrap();
        (f.want, f.exact) = (20.0, false);
        ed.refit();
    };
    ask(&mut ed);
    answer(&mut ed);
    let f = ed.music.fit.as_ref();
    let said = f.map(|f| (f.busy, f.result.as_ref().map(|r| r.as_ref().map(|r| r.1).map_err(|e| e.clone()))));
    assert!(ed.p.tracks[1].clips.len() > 1, "it works where nothing happened meanwhile: {said:?}");
    // the window stays also when there are several timelines, or one could not try another length
    ask(&mut ed);
    ed.music.fit = None;
    ed.edit().new_line();
    ed.settle();
    ed.music_act(Action::FitMusic);
    ed.music.fit.as_mut().unwrap().want = 20.0;
    ed.refit();
    answer(&mut ed);
    assert!(ed.music.fit.as_ref().unwrap().after.as_ref().unwrap() == &ed.p);
    // another project is opened, another timeline, or the clip is moved
    ask(&mut ed);
    ed.replace_project(Project { w: 640, ..Default::default() }, None);
    answer(&mut ed);
    assert_eq!((ed.p.w, ed.p.tracks[1].clips.len()), (640, 0));
    ask(&mut ed);
    ed.act(Action::NewTimeline);
    ed.settle();
    answer(&mut ed);
    assert_eq!(ed.p.end(), 0);
    ask(&mut ed);
    ed.edit().w = 640;
    ed.settle();
    answer(&mut ed);
    assert_eq!(ed.p.w, 640);
    drop(ed);
    crate::media::tests::clear(&d);
}
