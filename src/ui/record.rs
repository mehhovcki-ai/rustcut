//! The microphone: choose it, see that it hears you, record while the video plays, keep every take.
use crate::audio::{Mic, Open, Recording, Tape, UNFINISHED, left_behind, listen, measure_delay, mics};
use crate::capture::rescue;
use crate::media::probe;
use crate::model::*;
use crate::ui::editor::Msg;
use crate::ui::files::videos;
use crate::ui::widgets::{choice, clock, dropdown, fold, icon_button, icons, tip, toggle};
use crate::ui::{Action, Editor, theme};
use eframe::egui::{self, Align2, DragValue, Painter, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub mod screen;

/// how someone likes to record, kept for the next time
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// empty: the one the system prefers
    pub mic: String,
    /// seconds
    pub countdown: u8,
    /// hear the video meanwhile
    pub sound: bool,
    /// hear yourself
    pub monitor: bool,
    /// ms between playing and recording. None: what the sound system says
    pub delay: Option<f32>,
    /// the screen and not only the voice, then the rest counts too
    pub film: bool,
    /// which pictures, then what the system calls them. Empty: the main screen, the first camera
    pub desktop: bool,
    pub webcam: bool,
    pub screen: String,
    pub camera: String,
    /// only this part of the screen: left, top, right and bottom, from 0 to 1
    pub part: [f32; 4],
    pub voice: bool,
    /// what the computer plays
    pub computer: bool,
    pub fps: u32,
    /// the mouse is seen
    pub cursor: bool,
    /// this window goes out of the way
    pub away: bool,
    /// the time in a small window that is always in front
    pub badge: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Choice {
            mic: String::new(),
            countdown: 3,
            sound: true,
            monitor: false,
            delay: None,
            film: false,
            desktop: true,
            webcam: false,
            screen: String::new(),
            camera: String::new(),
            part: screen::ALL,
            voice: true,
            computer: true,
            fps: 60,
            cursor: true,
            away: true,
            badge: true,
        }
    }
}

#[derive(Default)]
pub struct State {
    /// None until somebody asked for them
    mics: Option<Vec<Mic>>,
    looking: bool,
    /// the microphone that is open, by its id
    open: Option<(String, Open)>,
    opening: bool,
    tape: Tape,
    trouble: Option<String>,
    /// when the panel was on screen last, without it the microphone closes
    seen: Option<Instant>,
    /// start as soon as the microphone is open
    want: bool,
    job: Option<Job>,
    /// the meter: level, the peak that stays a while, and when it clipped
    needle: (f32, f32, Instant2),
    silent: Option<Instant>,
    /// the track takes go to, by `Track::id`
    track: Option<Id>,
    /// only the marked range
    punch: bool,
    /// what the player gets while recording, and what it was made of
    heard: Option<(Arc<Project>, Arc<Project>)>,
    /// recordings a crash left in this folder
    left: Vec<PathBuf>,
    /// where and when they were looked for, and those nobody wants
    looked: Option<(PathBuf, Instant)>,
    unwanted: Vec<PathBuf>,
    measuring: bool,
    screen: screen::State,
}

/// an `Instant` with a default
#[derive(Default, Clone, Copy)]
struct Instant2(Option<Instant>);

struct Job {
    rec: Recording,
    /// where it goes on the timeline, `to` when it ends by itself
    from: i64,
    to: Option<i64>,
    /// end of the countdown, while nothing plays yet
    until: Option<Instant>,
}

impl State {
    /// another project is opened
    pub fn forget(&mut self) {
        (self.track, self.punch) = (None, false);
    }
    /// the panel is on screen
    pub fn shown(&self) -> bool {
        self.seen.is_some_and(|s| s.elapsed() < Duration::from_millis(500))
    }
}

impl Editor {
    /// recording or counting down
    pub fn recording(&self) -> bool {
        self.record.job.is_some()
    }

    /// the countdown is over and every word counts
    pub fn speaking(&self) -> bool {
        self.recording() && counting(self).is_none()
    }

    /// What the player plays: the project, while recording without its sound or without the takes that are replaced.
    pub fn heard(&mut self) -> Arc<Project> {
        let Some(job) = &self.record.job else { return self.p.clone() };
        if let Some((of, made)) = &self.record.heard
            && Arc::ptr_eq(of, &self.p)
        {
            return made.clone();
        }
        let mut p = (*self.p).clone();
        if !self.settings.record.sound {
            p.master.volume = 0.0;
        }
        let end = job.to.unwrap_or(i64::MAX);
        if let Some(t) = self.record.track.and_then(|id| p.tracks.iter().position(|t| t.id == id)) {
            for at in [job.from, end] {
                if let Some(i) = p.tracks[t].at(at) {
                    p.split(p.tracks[t].clips[i].id, at);
                }
            }
            p.tracks[t].clips.iter_mut().filter(|c| c.start >= job.from && c.start < end).for_each(|c| c.muted = true);
        }
        let made = Arc::new(p);
        self.record.heard = Some((self.p.clone(), made.clone()));
        made
    }

    /// the record key: starts, or ends what goes on
    pub fn record_act(&mut self) {
        if self.record.job.is_some() {
            return self.record_stop(false);
        }
        if self.filming() {
            return self.say("The screen is being recorded, stop that first");
        }
        self.settings.record.film = false;
        self.record.seen = Some(Instant::now());
        if self.record.open.is_none() {
            self.record.want = true;
            return self.open_mic();
        }
        self.record_start();
    }

    fn open_mic(&mut self) {
        if std::mem::replace(&mut self.record.opening, true) {
            return;
        }
        self.record.tape = Tape::default();
        self.record.trouble = None;
        self.record.silent = None;
        let (id, tape, player) = (self.settings.record.mic.clone(), self.record.tape.clone(), self.player.clone());
        tape.monitor(self.settings.record.monitor);
        self.spawn(move || {
            let r = listen(&id, &tape, &player);
            Msg::Do(Box::new(move |ed| {
                ed.record.opening = false;
                match r {
                    Ok(open) => {
                        ed.record.open = Some((id, open));
                        if std::mem::take(&mut ed.record.want) {
                            ed.record_start();
                        }
                    }
                    Err(e) => {
                        if std::mem::take(&mut ed.record.want) {
                            ed.complain(e.clone());
                        }
                        ed.record.trouble = Some(e);
                    }
                }
            }))
        });
    }

    /// next to the project, or with the videos as long as it has no file
    pub fn recordings(&self) -> PathBuf {
        match self.path.as_ref().and_then(|p| p.parent()) {
            Some(dir) => dir.join("Recordings"),
            None => videos().join("rustcut recordings"),
        }
    }

    fn record_start(&mut self) {
        let rec = match self.record.tape.record(&self.recordings(), "Voice") {
            Ok(r) => r,
            Err(e) => return self.complain(e),
        };
        let wait = self.settings.record.countdown as i64;
        let range = self.p.range.filter(|_| self.record.punch);
        self.play(0.0);
        self.record.heard = None;
        if let Some((from, to)) = range {
            // play into it, the countdown is what comes before
            self.record.job = Some(Job { rec, from, to: Some(to), until: None });
            self.seek((from - (wait as f64 * self.p.fps.f64()) as i64).max(0));
            self.play(1.0);
        } else {
            let until = Instant::now() + Duration::from_secs(wait as u64);
            self.record.job = Some(Job { rec, from: self.head(), to: None, until: Some(until) });
        }
        self.ctx.request_repaint();
    }

    /// before another timeline or project is on screen
    pub fn end_recording(&mut self) {
        if self.recording() {
            self.record_stop(false);
        }
    }

    /// Everything is in the file already, now it gets its place on the timeline.
    fn record_stop(&mut self, whole: bool) {
        let end = self.head();
        let Some(job) = self.record.job.take() else { return };
        self.play(0.0);
        self.record.heard = None;
        if job.until.is_some() {
            // stopped while counting, there is nothing in it
            if let Ok(r) = job.rec.stop(None) {
                let _ = std::fs::remove_file(r.path);
            }
            return;
        }
        let r = match job.rec.stop(self.settings.record.delay.map(|d| d as f64 / 1000.0)) {
            Ok(r) => r,
            Err(e) => return self.complain(e),
        };
        if let Some(e) = &r.trouble {
            self.complain(tf!("{e} What was recorded until then is on the timeline."));
        }
        let (from, to) = (job.from, job.to.map_or(end, |t| t.min(end)));
        let punch = job.to.is_some();
        let (track, was) = (self.record.track, self.p.clone());
        let again = whole && self.looping;
        self.spawn(move || {
            let m = probe(&r.path);
            Msg::Do(Box::new(move |ed| {
                let m = match m {
                    Ok(m) => m,
                    Err(e) => return ed.complain(tf!("The recording is in {}, but it can not be read: {e}", r.path.display())),
                };
                // one may have gone on to another timeline
                ed.commit();
                ed.go_where_it_was(&was, |name| tf!("The recording is in {name}, which is open now"));
                let fps = ed.p.fps;
                // the second of the file that belongs to the first frame
                let src = r.start.map_or(0.0, |s| (fps.sample(from) - s) as f64 / SR as f64);
                let from = if src < 0.0 { from + (-src * fps.f64()).ceil() as i64 } else { from };
                let src = r.start.map_or(0.0, |s| ((fps.sample(from) - s) as f64 / SR as f64).max(0.0));
                let most = ((m.dur - src) * fps.f64()).floor() as i64;
                let len = if r.start.is_some() { (to - from).min(most) } else { most };
                if len < 1 {
                    return ed.say(tf!("That was too short. The file is {}", r.path.display()));
                }
                let p = ed.edit();
                let media = p.id();
                p.media.push(Media { id: media, ..m });
                let t = track.and_then(|id| p.tracks.iter().position(|t| t.id == id));
                let Some((clip, t)) = p.add_take(t, media, src, (from, len), punch) else { return };
                if let Some(c) = p.clip_mut(clip) {
                    c.side = r.side;
                }
                if p.tracks[t].clips.len() == 1 && p.tracks[t].name.starts_with("Audio ") {
                    p.tracks[t].name = "Voice".into();
                }
                let id = p.track_id(t);
                ed.record.track = Some(id);
                ed.sel = [clip].into();
                if again {
                    ed.record_start();
                }
            }))
        });
    }

    /// once per frame
    pub fn record_tick(&mut self) {
        let now = Instant::now();
        let head = self.head();
        if let Some(job) = &mut self.record.job {
            self.ctx.request_repaint();
            if let Some(until) = job.until {
                if job.rec.trouble().is_some() {
                    self.record_stop(false);
                } else if now >= until {
                    job.until = None;
                    self.play(1.0);
                }
                return;
            }
            // a little longer, the last word is still on its way
            let late = (self.p.fps.f64() * 0.3) as i64;
            let done = job.to.is_some_and(|t| head >= t + late);
            if done || job.rec.trouble().is_some() || self.rate == 0.0 {
                self.record_stop(done);
            }
            return;
        }
        // a microphone that nobody looks at is closed, its light goes off
        let seen = self.record.seen.is_some_and(|s| s.elapsed() < Duration::from_millis(1500));
        if self.record.open.is_some() && !seen && !self.record.measuring && !self.filming() {
            self.record.open = None;
        }
    }

    fn find_mics(&mut self) {
        if !std::mem::replace(&mut self.record.looking, true) {
            self.spawn(|| {
                let all = mics();
                Msg::Do(Box::new(|ed| (ed.record.mics, ed.record.looking) = (Some(all), false)))
            });
        }
    }

    fn measure(&mut self) {
        self.play(0.0);
        self.record.measuring = true;
        self.record.tape.monitor(false);
        let (tape, player) = (self.record.tape.clone(), self.player.clone());
        self.spawn(move || {
            let r = measure_delay(&tape, &player);
            Msg::Do(Box::new(move |ed| {
                ed.record.measuring = false;
                ed.record.tape.monitor(ed.settings.record.monitor);
                match r {
                    Ok(s) => {
                        ed.settings.record.delay = Some((s * 1000.0) as f32);
                        let _ = ed.settings.save();
                        ed.say(tf!("The delay is {:.0} ms, recordings are moved by that", s * 1000.0));
                    }
                    Err(e) => ed.complain(e),
                }
            }))
        });
    }
}

/// the panel
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let s = &mut ed.record;
    s.seen = Some(Instant::now());
    if s.mics.is_none() {
        ed.find_mics();
    }
    let film = ed.settings.record.film;
    let deaf = film && !ed.settings.record.voice && !ed.filming();
    let wrong = ed.record.open.as_ref().is_some_and(|o| o.0 != ed.settings.record.mic) && ed.record.job.is_none();
    if wrong || deaf {
        ed.record.open = None;
    }
    if !deaf && ed.record.open.is_none() && ed.record.trouble.is_none() {
        ed.open_mic();
    }
    let dir = ed.recordings();
    let known = |l: &(PathBuf, Instant)| l.0 == dir && l.1.elapsed() < Duration::from_secs(3);
    if !ed.record.looked.as_ref().is_some_and(known) && !ed.recording() && !ed.filming() {
        ed.record.left = left_behind(&dir).into_iter().filter(|p| !ed.record.unwanted.contains(p)).collect();
        ed.record.looked = Some((dir.clone(), Instant::now()));
    }

    let old = ed.settings.record.clone();
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_max_width((ui.available_width() - 6.0).min(480.0));
        crashed(ed, ui);
        ui.add_enabled_ui(!ed.recording() && !ed.filming(), |ui| {
            let rect = ui.allocate_exact_size(vec2(ui.available_width(), theme::BAR), Sense::hover()).0;
            let all = [
                ("Voice", t!("The microphone, while the video plays"), !film),
                (t!("Screen and webcam"), t!("What you do on the computer, and you, with or without sound"), film),
            ];
            if let Some(i) = choice(ui, rect, &all) {
                ed.settings.record.film = i == 1;
            }
            ui.add_space(4.0);
        });
        if film {
            return screen::show(ed, ui, &dir);
        }
        ui.add_enabled_ui(!ed.recording(), |ui| microphone(ed, ui));
        meter(ed, ui);
        button(ed, ui);
        ui.add_enabled_ui(!ed.recording(), |ui| options(ed, ui, &dir));
    });
    if ed.settings.record != old {
        ed.record.heard = None;
        if ed.settings.record.monitor != old.monitor {
            ed.record.tape.monitor(ed.settings.record.monitor);
        }
        if !ui.input(|i| i.pointer.any_down()) {
            let _ = ed.settings.save();
        }
    }
}

/// what a crash left behind can still be used
fn crashed(ed: &mut Editor, ui: &mut Ui) {
    let Some(path) = ed.record.left.first().cloned() else { return };
    ui.label(RichText::new(t!("A recording was cut off by a crash. All of it is still there.")).color(theme::KEY));
    ui.horizontal(|ui| {
        if ui.button(t!("Put it at the playhead")).clicked() {
            // a screen and its sounds have the same number
            let number = |p: &PathBuf| {
                let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                name.split(UNFINISHED).next().and_then(|n| n.rsplit(' ').next().map(String::from))
            };
            let all: Vec<PathBuf> = ed.record.left.iter().filter(|p| number(p) == number(&path)).cloned().collect();
            ed.record.left.retain(|p| !all.contains(p));
            ed.record.unwanted.extend(all.iter().cloned());
            let at = ed.head();
            ed.spawn_here(move || {
                let t = rescue(&all);
                Msg::Do(Box::new(move |ed| match t {
                    Ok(t) => {
                        t.trouble.iter().for_each(|e| ed.complain(e.clone()));
                        ed.put_recording(t, at);
                    }
                    Err(e) => ed.complain(e),
                }))
            });
        }
        if ui.button(t!("Leave it")).on_hover_text(path.display().to_string()).clicked() {
            ed.record.left.remove(0);
            ed.record.unwanted.push(path);
        }
    });
    ui.add_space(6.0);
}

fn microphone(ed: &mut Editor, ui: &mut Ui) {
    let all = ed.record.mics.clone().unwrap_or_default();
    let now = ed.settings.record.mic.clone();
    let name = match all.iter().find(|m| m.id == now) {
        Some(m) => m.name.clone(),
        None if now.is_empty() => all.first().map_or(t!("No microphone found").into(), |m| m.name.clone()),
        None => t!("Not plugged in").into(),
    };
    ui.horizontal(|ui| {
        dropdown("microphone", (ui.available_width() - 40.0).max(120.0), name).show_ui(ui, |ui| {
            for (i, m) in all.iter().enumerate() {
                if ui.selectable_label(m.id == now || now.is_empty() && i == 0, &m.name).clicked() {
                    ed.settings.record.mic = m.id.clone();
                    ed.record.trouble = None;
                }
            }
        });
        if icon_button(ui, icons::ARROW_CLOCKWISE, None, "Look again").on_hover_text(t!("Look for microphones again")).clicked() {
            ed.record.trouble = None;
            ed.record.open = None;
            ed.find_mics();
        }
    });
}

/// where a level stands on the meter, 0 to 1
fn place(v: f32) -> f32 {
    ((to_db(v) + 60.0) / 60.0).clamp(0.0, 1.0)
}

fn meter(ed: &mut Editor, ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
    let paint = ui.painter();
    paint.rect_filled(rect, theme::ROUND, theme::BACK);
    if let Some(e) = ed.record.trouble.clone() {
        ui.add(egui::Label::new(RichText::new(e).color(theme::KEY)).wrap());
        return;
    }
    if ed.record.open.is_none() {
        ui.weak(t!("Opening the microphone"));
        return;
    }
    let heard = ed.record.tape.read();
    let s = &mut ed.record;
    let dt = ui.input(|i| i.stable_dt).min(0.1);
    let peak = heard.peak[0].max(heard.peak[1]);
    // up at once, down by 20 dB per second
    s.needle.0 = place(peak).max(s.needle.0 - dt / 3.0);
    s.needle.1 = s.needle.0.max(s.needle.1 - dt / 12.0);
    if peak >= 0.99 {
        s.needle.2 = Instant2(Some(Instant::now()));
    }
    let clipped = s.needle.2.0.is_some_and(|t| t.elapsed() < Duration::from_secs(2));
    let x = |v: f32| rect.left() + rect.width() * v;
    // good, loud, too loud
    for (from, to, color) in [(0.0, 0.8, theme::GOOD), (0.8, 0.95, theme::KEY), (0.95, 1.0, theme::BAD)] {
        let part = Rect::from_x_y_ranges(x(from)..=x(s.needle.0.min(to)).max(x(from)), rect.y_range());
        if s.needle.0 > from {
            paint.rect_filled(part, 0.0, color);
        }
    }
    paint.vline(x(s.needle.1), rect.y_range(), Stroke::new(1.5, theme::TEXT));
    if heard.lost.is_some() && s.trouble.is_none() && s.job.is_none() {
        s.trouble = heard.lost;
        s.open = None;
    }
    if heard.dead {
        s.silent.get_or_insert_with(Instant::now);
    } else {
        s.silent = None;
    }
    let dead = s.silent.is_some_and(|t| t.elapsed() > Duration::from_secs(2));
    let (text, color) = match () {
        _ if dead && cfg!(windows) => {
            (t!("Only silence comes in. Is it muted? Windows settings, Privacy, Microphone may block it too."), theme::KEY)
        }
        _ if dead && cfg!(target_os = "macos") => {
            (t!("Only silence comes in. Is it muted? System Settings, Privacy & Security, Microphone may block it too."), theme::KEY)
        }
        _ if dead => (t!("Only silence comes in. Is there a switch on it that is off?"), theme::KEY),
        _ if clipped => (t!("Too loud, turn the microphone down"), theme::BAD),
        _ if s.needle.1 < 0.45 => (t!("Say something, the bar should go to about three quarters"), theme::DIM),
        _ => (t!("Good"), theme::DIM),
    };
    ui.label(RichText::new(text).color(color));
    // the needle moves, so this panel does
    ui.ctx().request_repaint_after(Duration::from_millis(33));
}

fn button(ed: &mut Editor, ui: &mut Ui) {
    let text = match counting(ed) {
        Some(n) => Some(format!("{n}")),
        None => ed.recording().then(|| clock(spent(ed))),
    };
    let hint = if text.is_some() { t!("Stop, the recording goes on the timeline").into() } else { tip(ed, Action::Record) };
    if red_button(ui, text, hint) {
        ed.act(Action::Record);
    }
    ui.add_space(6.0);
}

/// the large button that records, or stops when it has a text
fn red_button(ui: &mut Ui, text: Option<String>, hint: String) -> bool {
    ui.add_space(4.0);
    let on = text.is_some();
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    let word = if on { t!("Stop") } else { t!("Record") };
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, word));
    let paint = ui.painter();
    let color = if on || r.hovered() { theme::HOVER } else { theme::RAISED };
    paint.rect_filled(rect, theme::ROUND, color);
    if r.has_focus() {
        paint.rect_stroke(rect, theme::ROUND, Stroke::new(1.0, theme::DIM), StrokeKind::Inside);
    }
    let text = text.unwrap_or(word.into());
    let sign = pos2(rect.center().x - 36.0, rect.center().y);
    if on {
        paint.rect_filled(Rect::from_center_size(sign, vec2(14.0, 14.0)), 1.0, theme::BAD);
    } else {
        paint.circle_filled(sign, 8.0, theme::BAD);
    }
    paint.text(sign + vec2(18.0, 0.0), Align2::LEFT_CENTER, text, theme::strong(theme::TITLE), theme::TEXT);
    r.on_hover_text(hint).clicked()
}

/// seconds recorded, without the countdown
fn spent(ed: &Editor) -> f64 {
    ed.record.job.as_ref().map_or(0.0, |j| ed.p.fps.secs((ed.head() - j.from).max(0)))
}

/// seconds until it begins
fn counting(ed: &Editor) -> Option<u64> {
    let job = ed.record.job.as_ref()?;
    match job.until {
        Some(until) => Some(until.saturating_duration_since(Instant::now()).as_secs() + 1),
        None if job.to.is_some() => {
            let left = ed.p.fps.secs(job.from - ed.head());
            (left > 0.0).then_some(left.ceil() as u64)
        }
        None => None,
    }
}

/// a row with a name, returns the place beside it
fn line(ui: &mut Ui, name: &str) -> Rect {
    let rect = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::hover()).0;
    ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, name, theme::BODY, theme::DIM);
    let area = rect.with_min_x(rect.left() + 84.0 * crate::lang::now().room);
    area.with_max_x(area.right().min(area.left() + 210.0))
}

fn countdown(ed: &mut Editor, ui: &mut Ui) {
    let c = ed.settings.record.countdown;
    let area = line(ui, t!("Countdown"));
    let all = [(t!("Off"), 0), (t!("3 s"), 3), (t!("5 s"), 5)];
    if let Some(i) = choice(ui, area, &all.map(|(name, n)| (name, "", n == c))) {
        ed.settings.record.countdown = all[i].1;
    }
    ui.add_space(2.0);
}

fn options(ed: &mut Editor, ui: &mut Ui, dir: &std::path::Path) {
    countdown(ed, ui);
    let rect = ui.allocate_exact_size(vec2(ui.available_width(), theme::BAR), Sense::hover()).0;
    let half = rect.width() / 2.0 - 2.0;
    let s = &mut ed.settings.record;
    let hint = t!("Play the sound of the video while recording");
    if toggle(ui, rect.with_max_x(rect.left() + half), icons::SPEAKER_HIGH, "Video", s.sound).on_hover_text(hint).clicked() {
        s.sound = !s.sound;
    }
    let hint = t!("Hear yourself while you speak");
    if toggle(ui, rect.with_min_x(rect.right() - half), icons::HEADPHONES, "Yourself", s.monitor).on_hover_text(hint).clicked() {
        s.monitor = !s.monitor;
    }
    if s.monitor {
        ui.add(
            egui::Label::new(
                RichText::new(t!("Only with headphones. Speakers would go back into the microphone and howl.")).color(theme::KEY),
            )
            .wrap(),
        );
    } else if s.sound {
        ui.weak(t!("With headphones the video does not get into the recording."));
    }

    if ui.button(t!("Teleprompter")).on_hover_text(t!("Large letters that run while you speak")).clicked() {
        ed.act(Action::ShowPrompter);
    }
    let range = ed.p.range;
    let mut punch = ed.record.punch && range.is_some();
    ui.add_enabled_ui(range.is_some(), |ui| {
        let hint =
            t!("Plays the seconds before it, records from its start to its end and stops. With Loop on it starts again, for the next take");
        ui.checkbox(&mut punch, t!("Only the marked range"))
            .on_hover_text(hint)
            .on_disabled_hover_text(t!("Mark a range on the timeline first, with I and O"));
    });
    if range.is_some() {
        ed.record.punch = punch;
    }

    let tracks: Vec<(usize, String)> =
        ed.p.of_kind(TrackKind::Audio)
            .into_iter()
            .filter(|&t| !ed.p.tracks[t].lock)
            .map(|t| (t, crate::lang::given(&ed.p.tracks[t].name).into()))
            .collect();
    let now = ed.record.track.and_then(|id| tracks.iter().find(|t| ed.p.tracks[t.0].id == id));
    let mut pick = None;
    let area = line(ui, t!("Goes on"));
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        dropdown("record track", area.width(), now.map_or(t!("A new track"), |t| &t.1)).show_ui(ui, |ui| {
            if ui.selectable_label(now.is_none(), t!("A new track")).clicked() {
                pick = Some(None);
            }
            for (t, name) in &tracks {
                if ui.selectable_label(now.is_some_and(|n| n.0 == *t), name).clicked() {
                    pick = Some(Some(*t));
                }
            }
        });
    });
    match pick {
        Some(None) => ed.record.track = None,
        Some(Some(t)) => ed.record.track = Some(ed.edit().track_id(t)),
        None => {}
    }

    fold(ui, "More", "record", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.weak(t!("Delay"));
            let mut ms = ed.settings.record.delay.unwrap_or(0.0);
            let auto = ed.settings.record.delay.is_none();
            let field = DragValue::new(&mut ms).range(0.0..=1000.0).speed(0.5).max_decimals(0).suffix(t!(" ms"));
            let field = if auto { field.custom_formatter(|_, _| t!("automatic").into()) } else { field };
            if ui.add(field).on_hover_text(t!("How much later than the video your voice arrives in the recording")).changed() {
                ed.settings.record.delay = Some(ms);
            }
            ui.add_enabled_ui(ed.record.open.is_some() && !ed.record.measuring, |ui| {
                let hint =
                    t!("Whistles through the speakers and listens when that arrives. Needs speakers, or headphones held to the microphone");
                if ui.button(if ed.record.measuring { t!("Listening") } else { t!("Measure") }).on_hover_text(hint).clicked() {
                    ed.measure();
                }
            });
            if !auto && ui.button(t!("Automatic")).on_hover_text(t!("Trust what the system says about its delay")).clicked() {
                ed.settings.record.delay = None;
            }
        });
        ui.add(egui::Label::new(RichText::new(tf!("Files go to {}", dir.display())).weak()).wrap());
    });
}

/// over the picture: the countdown, and that it is recording
pub fn overlay(ed: &Editor, paint: &Painter, area: Rect) {
    if !ed.recording() {
        return;
    }
    if let Some(n) = counting(ed) {
        let text = paint.layout_no_wrap(n.to_string(), theme::strong(theme::BIG * 4.0), theme::TEXT);
        let back = Rect::from_center_size(area.center(), vec2(text.size().x.max(text.size().y), text.size().y) + vec2(24.0, 8.0));
        paint.rect_filled(back, theme::ROUND, theme::BACK.gamma_multiply(0.7));
        paint.galley(area.center() - text.size() / 2.0, text, theme::TEXT);
        return;
    }
    let text = paint.layout_no_wrap(clock(spent(ed)), theme::BODY, theme::TEXT);
    let back = Rect::from_min_size(area.min + vec2(8.0, 8.0), text.size() + vec2(30.0, 8.0));
    paint.rect_filled(back, theme::ROUND, theme::BACK.gamma_multiply(0.7));
    paint.circle_filled(pos2(back.left() + 12.0, back.center().y), 5.0, theme::BAD);
    paint.galley(pos2(back.left() + 24.0, back.top() + 4.0), text, theme::TEXT);
}

/// the takes of a clip in the details panel, the chosen one is heard
pub fn takes(ed: &mut Editor, ui: &mut Ui, c: &Clip) {
    let now = c.take();
    for (n, t) in c.takes.iter().enumerate().rev() {
        let Some(m) = ed.p.media(t.media).cloned() else { continue };
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width().min(420.0), theme::BAR), Sense::click());
        let on = now == Some(n);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, tf!("Take {}", n + 1)));
        let color = crate::ui::widgets::under(ui.painter(), rect, &r, on, theme::RAISED);
        let bin = Rect::from_min_size(pos2(rect.right() - 28.0, rect.top()), vec2(28.0, rect.height()));
        let name = rect.left_center() + vec2(8.0, 0.0);
        ui.painter().text(name, Align2::LEFT_CENTER, tf!("Take {}", n + 1), theme::BODY, color);
        let wave = Rect::from_min_max(rect.min + vec2(66.0, 3.0), pos2(bin.left() - 4.0, rect.bottom() - 3.0));
        let mut own = c.clone();
        own.kind = Kind::Media(t.media);
        own.move_source(now.map_or(0.0, |n| t.at - c.takes[n].at).max(-c.src_in));
        if let Some(pcm) = ed.bank.sound(&ed.p, &m, &own, false) {
            crate::ui::timeline::wave(ui.painter(), &own, &pcm, wave, wave.x_range(), wave.width() / own.len as f32, ed.p.fps);
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        if c.takes.len() > 1 {
            let hint = t!("Forget this take. The file stays in the folder");
            if crate::ui::widgets::icon_at(ui, bin, r.id.with("bin"), icons::TRASH, None, "Forget this take").on_hover_text(hint).clicked()
            {
                ed.edit().drop_take(c.id, n);
            }
        }
        if r.on_hover_text(&m.name).clicked() {
            ed.edit().choose_take(c.id, n);
        }
    }
}

#[test]
fn a_recording_stays_in_its_timeline() {
    use crate::render::{Gpu, Renderer};
    let d = crate::media::tests::dir("recordline");
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.replace_project(Project::default(), Some(d.join("p.rustcut")));
    ed.settings.record = Choice { mic: "test".into(), countdown: 0, ..Default::default() };
    let wait = |ed: &mut Editor, done: &dyn Fn(&Editor) -> bool| {
        let begin = Instant::now();
        while !done(ed) {
            assert!(begin.elapsed().as_secs() < 30);
            std::thread::sleep(Duration::from_millis(5));
            ed.tick();
            ed.settle();
        }
    };
    let voices = |ed: &Editor| ed.p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.len >= 20).count();
    ed.act(Action::NewTimeline);
    let (main, second) = (ed.p.main_line(), ed.p.open);
    ed.act(Action::Record);
    wait(&mut ed, &|ed| ed.recording() && ed.head() >= 30);
    ed.open_line(main);
    assert!(!ed.recording());
    wait(&mut ed, &|ed| ed.p.media.len() == 3);
    assert_eq!((ed.p.open, voices(&ed)), (second, 1));
    // another project has to wait until it is there
    ed.act(Action::Record);
    wait(&mut ed, &|ed| ed.recording() && ed.head() >= 60);
    ed.new_project();
    wait(&mut ed, &|ed| ed.p.media.len() == 4);
    assert_eq!((ed.p.open, ed.path.is_some()), (second, true));
    drop(ed);
    crate::media::tests::clear(&d);
}
