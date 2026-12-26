use crate::audio::{Bank, Player};
use crate::media::{Lacks, Proxies, Thumbs, lacks, probe, thumbs};
use crate::model::*;
use crate::render::Renderer;
use crate::ui::captions;
use crate::ui::library::{looks, luts};
use crate::ui::preview::Overlay;
use crate::ui::settings::{Settings, UseProxies};
use crate::ui::source::Viewer;
use crate::ui::thumbs::Strip;
use crate::update::{self, Channel, Offer, Update};
use eframe::egui;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// a file dialog, and what happens with its answer
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    Import,
    Captions,
    Open,
    SaveAs,
    /// find a moved file again
    Relink(Id),
    Replace(Swap),
}

/// where another file is shown from now on, with the effects that are there
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Swap {
    Clip(Id),
    /// every clip that shows this file
    File(Id),
}

/// where imported files go on the timeline
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Drop {
    /// Which kind of track and the how manieth of them, for a file of another kind it is the first. None: any with room
    pub row: Option<(TrackKind, usize)>,
    pub frame: i64,
}

pub enum Msg {
    Imported(Vec<Result<Media, String>>, Option<Drop>),
    Replaced(Swap, Result<Media, String>),
    AllImported,
    /// a file that was lost is here
    Found(Id, Result<Media, String>),
    Thumbs(PathBuf, Option<Thumbs>),
    /// a piece of footage for the effects in the library, and where it is from
    Reel(Option<(PathBuf, i64)>, Vec<crate::media::Frame>),
    Picked(Ask, Vec<PathBuf>),
    /// clips and the gain that makes them equally loud
    Gains(Result<Vec<(Id, f32)>, String>),
    /// what a job in the background found, it knows itself what to do with it
    Do(Box<dyn FnOnce(&mut Editor) + Send>),
    /// something is done, or what went wrong
    Said(Result<String, String>),
    /// only good for the project that was open then, see `spawn_here`
    Here(usize, Box<Msg>),
}

/// a state of the project, and what was done between it and the next one towards now or away from it
struct Step {
    p: Arc<Project>,
    words: String,
    /// what was selected then, to find the words again in another language
    mine: BTreeSet<Id>,
}

/// Everything the window works with. Panels read it and change it, they keep no project data of their own.
pub struct Editor {
    pub ctx: egui::Context,
    /// the project on screen, change it through `edit()`
    pub p: Arc<Project>,
    /// shown in the player instead of `p` for one frame, see `try_on`
    pub trial: Option<Arc<Project>>,
    /// the player shows a trial right now
    pub tried: bool,
    /// The project before the change that is going on. A drag always starts over from this one.
    pub base: Arc<Project>,
    undo: VecDeque<Step>,
    /// steps from before that are not kept any more
    forgotten: bool,
    /// the text field that was active in the last frame
    field: Option<egui::Id>,
    redo: Vec<Step>,
    pub path: Option<PathBuf>,
    pub saved: Arc<Project>,

    pub sel: BTreeSet<Id>,
    /// a project as it was, and which of its clips were copied
    pub clipboard: Option<(Arc<Project>, BTreeSet<Id>)>,
    /// the window that pastes only some settings of it
    pub pasting: Option<crate::ui::inspector::attributes::Paste>,
    /// view, selection and clipboard of the keyframes panel
    pub keys: crate::ui::keyframes::View,
    /// 0 stands still, 1 plays, -2 goes backwards at double speed, always a whole number
    pub rate: f64,
    /// it plays, but the mouse holds the playhead: silence, and nothing moves until the button is let go
    pub(super) held: bool,
    pub looping: bool,
    /// a few seconds of a clip are played to try something: where the playhead was, and where it stops
    listen: Option<(i64, i64)>,
    /// the playhead while standing still, ask `head()`
    at: i64,

    pub player: Player,
    pub bank: Bank,
    pub renderer: Renderer,
    /// footage the effects in the library are shown on
    pub reel: crate::ui::library::effects::Reel,
    pub cut: crate::ui::library::transitions::Cut,
    /// pictures of the materials, in the library and on the timeline
    pub swatches: crate::ui::library::materials::Swatches,
    /// points of effects one can drag in the player, with their clip
    pub points: Vec<(Id, Slot)>,
    pub proxies: Proxies,
    /// where to look for people first
    people_from: i64,
    pub strips: HashMap<PathBuf, Option<Strip>>,
    pub(super) exact: std::cell::RefCell<crate::ui::thumbs::Exact>,
    pub settings: Settings,
    pub files: crate::ui::files::State,
    pub export: crate::ui::export::State,
    pub tutorial: crate::ui::tutorial::State,
    pub settings_view: crate::ui::settings::View,
    /// open while there is one
    pub search: Option<crate::ui::search::Search>,
    pub music: crate::ui::music::State,
    pub record: crate::ui::record::State,
    pub lines: crate::ui::lines::State,
    pub prompter: crate::ui::prompter::State,
    pub captions: crate::ui::captions::State,
    pub speech: crate::ui::speech::State,
    pub spectrum: crate::ui::spectrum::State,
    pub luts: crate::ui::library::luts::State,
    pub scopes: crate::ui::scopes::State,
    pub freesound: crate::ui::library::freesound::State,
    /// a command wants this panel on screen
    pub show_panel: Option<crate::ui::workspace::Panel>,
    /// loudness of the whole project, measured again after every change while somebody looks at it
    pub loud: crate::ui::mixer::loud::Loud,

    /// timeline view: pixels per frame, first frame on screen
    pub scale: f32,
    pub scroll: f64,
    pub zoom_fit: bool,
    pub snap: bool,
    pub ripple: bool,
    /// clicking a clip cuts it there
    pub blade: bool,
    /// frame under the mouse in the timeline, the player shows it while nothing plays
    pub skim: Option<i64>,
    /// a project and how it sounds, see `until_end`
    ended: Option<(Arc<Project>, Arc<Project>)>,
    /// a text clip was opened by double click, its text field should take the keyboard
    pub focus_text: bool,
    /// the name in the details wants the keyboard
    pub focus_name: bool,
    /// The edges of the selected clip crop it in the player, without holding Alt. Width by height when it has to keep a shape.
    pub cropping: bool,
    /// a command wants that, as soon as the details show the clip
    pub start_crop: bool,
    /// the mask whose outline can be pulled in the player
    pub masking: crate::ui::preview::mask::State,
    /// what the mouse draws in the player
    pub draw: crate::ui::preview::draw::State,
    pub layouts: crate::ui::layouts::State,
    /// things in videos that are followed
    pub tracing: crate::ui::tracing::State,
    /// the details should show this tab next
    pub open_tab: Option<&'static str>,
    /// a colour is being taken from the picture of this clip, and where it goes
    pub pipette: Option<(Id, Slot)>,
    /// somebody wants to see the keyframes panel
    pub show_keys: bool,
    pub crop_shape: Option<f32>,
    /// the next drag in the player plays the video and writes down where the clip goes
    pub capture: bool,
    /// the file the Source panel shows
    pub source: Option<Id>,
    /// the file clicked in the library, its clips are outlined on the timeline
    pub lit: Option<Id>,
    /// files from another program that were let go over the window, until somebody takes them
    pub dropped: Vec<PathBuf>,
    /// such files are over the timeline
    pub over_tracks: bool,

    /// the source panel was clicked last, so the playback keys and I, O act on it
    pub source_focus: bool,
    pub viewer: Viewer,
    pub mixer: crate::ui::mixer::State,

    pub fullscreen: bool,
    /// how many the picture in the player has right now
    pub sharp: u32,
    /// guides over the preview, never part of the picture
    pub overlay: Overlay,
    pub show_export: bool,
    pub show_settings: bool,
    /// messages at the bottom, with the time they came up
    pub toasts: Vec<(String, bool, Instant)>,
    /// there is no ffmpeg, a window says what to do
    pub lacks: Option<Lacks>,
    pub importing: usize,
    /// counts the projects this window had open
    pub(super) opened: usize,
    /// held by the thread of an open file dialog
    asking: Arc<()>,
    /// thumbnails being made
    strips_open: usize,
    pub update: Update,
    /// "Not now" was the answer for this version, the next start asks again
    pub declined: Option<String>,
    looked: Instant,
    /// time of the last key or click
    pub(super) busy: f64,
    /// they said yes, so they want to hear when it goes wrong
    pub updating: bool,
    /// they also want the restart as soon as it is ready
    pub restart_after: bool,
    /// start again after the program has ended
    pub restart: bool,
    /// results that came during a drag, which starts over from before it all the time
    later: Vec<Box<dyn FnOnce(&mut Editor) + Send>>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl Editor {
    pub fn new(ctx: egui::Context, mut renderer: Renderer) -> Editor {
        let bank = Bank::default();
        renderer.sound = bank.clone();
        let (tx, rx) = channel();
        let p = Arc::new(Project::default());
        Editor {
            ctx,
            trial: None,
            tried: false,
            base: p.clone(),
            saved: p.clone(),
            p,
            undo: VecDeque::new(),
            forgotten: false,
            field: None,
            redo: vec![],
            path: None,
            sel: BTreeSet::new(),
            clipboard: None,
            pasting: None,
            keys: Default::default(),
            rate: 0.0,
            held: false,
            looping: false,
            listen: None,
            at: 0,
            player: Player::new(bank.clone()),
            bank,
            renderer,
            reel: Default::default(),
            cut: Default::default(),
            swatches: Default::default(),
            points: vec![],
            proxies: Proxies::default(),
            people_from: 0,
            strips: HashMap::new(),
            exact: Default::default(),
            settings: Settings::load(),
            files: Default::default(),
            export: Default::default(),
            tutorial: Default::default(),
            settings_view: Default::default(),
            search: None,
            music: Default::default(),
            record: Default::default(),
            lines: Default::default(),
            prompter: Default::default(),
            captions: Default::default(),
            speech: Default::default(),
            spectrum: Default::default(),
            luts: Default::default(),
            scopes: Default::default(),
            freesound: Default::default(),
            show_panel: None,
            later: vec![],
            loud: Default::default(),
            scale: 4.0,
            scroll: 0.0,
            zoom_fit: false,
            snap: true,
            ripple: false,
            blade: false,
            skim: None,
            ended: None,
            focus_text: false,
            focus_name: false,
            cropping: false,
            start_crop: false,
            masking: Default::default(),
            draw: Default::default(),
            layouts: Default::default(),
            tracing: Default::default(),
            pipette: None,
            open_tab: None,
            show_keys: false,
            crop_shape: None,
            capture: false,
            source: None,
            lit: None,
            dropped: vec![],
            over_tracks: false,
            source_focus: false,
            viewer: Viewer::default(),
            mixer: Default::default(),
            fullscreen: false,
            sharp: 0,
            overlay: Overlay::default(),
            show_export: false,
            show_settings: false,
            toasts: vec![],
            lacks: None,
            importing: 0,
            opened: 0,
            asking: Arc::default(),
            strips_open: 0,
            update: Update::default(),
            declined: None,
            looked: Instant::now(),
            updating: false,
            restart_after: false,
            busy: 0.0,
            restart: false,
            tx,
            rx,
        }
    }

    // changing the project

    /// Any change goes through here. Undo needs nothing else: once the mouse is up and no text field is
    /// active, `settle()` turns all changes since the last time into one undo step.
    pub fn edit(&mut self) -> &mut Project {
        Arc::make_mut(&mut self.p)
    }

    /// A change nobody made by hand and nobody wants to undo, like what an effect learned from the sound.
    pub fn quietly(&mut self, change: impl Fn(&mut Project)) {
        let same = Arc::ptr_eq(&self.p, &self.base);
        change(Arc::make_mut(&mut self.p));
        if same { self.base = self.p.clone() } else { change(Arc::make_mut(&mut self.base)) }
    }
    /// A result that belongs to a step from before: `change` gives every state that needs it a new one.
    pub fn in_every_step(&mut self, change: impl Fn(&Project) -> Option<Project>) {
        let same = Arc::ptr_eq(&self.p, &self.base);
        let steps = self.undo.iter_mut().chain(&mut self.redo).map(|s| &mut s.p);
        for p in steps.chain([&mut self.base, &mut self.p]) {
            if let Some(new) = change(p) {
                *p = Arc::new(new);
            }
        }
        if same {
            self.base = self.p.clone();
        }
    }
    /// Show in the player what a change to these clips would look like, as long as this is called for every frame.
    /// Nothing is changed.
    pub fn try_on(&mut self, ids: &BTreeSet<Id>, change: impl FnMut(&mut Clip)) {
        let mut p = (*self.p).clone();
        p.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| ids.contains(&c.id)).for_each(change);
        self.trial = Some(Arc::new(p));
        if !self.tried {
            self.ctx.request_repaint();
        }
    }

    /// the small pictures of a file or a timeline
    pub fn strip_of(&self, m: &Media) -> Option<&Strip> {
        if m.is_line() { self.line_strip(m.id) } else { self.strips.get(&m.path)?.as_ref() }
    }

    /// The small pictures a clip is shown with, of its file or its material.
    pub fn strip(&self, c: &Clip) -> Option<&Strip> {
        match self.p.media_of(c) {
            Some(m) => self.strip_of(m),
            None => self.swatches.of(c),
        }
    }

    /// Start over from the project as it was before the drag, then apply the drag as a whole.
    pub fn redo_drag(&mut self, change: impl FnOnce(&mut Project)) {
        let mut p = (*self.base).clone();
        change(&mut p);
        if p.magnetic {
            p.pack_main();
        }
        p.follow_main(&self.base);
        self.p = Arc::new(p);
    }

    pub fn settle(&mut self) {
        // going from one text field to the next ends a step too
        let field = self.ctx.memory(|m| m.focused()).filter(|_| self.ctx.text_edit_focused());
        let busy = self.ctx.input(|i| i.pointer.any_down()) || (field.is_some() && field == self.field);
        self.field = field;
        if !busy {
            self.commit();
        }
    }

    /// everything that changed since the last time becomes one undo step
    pub(super) fn commit(&mut self) {
        if Arc::ptr_eq(&self.p, &self.base) {
            return;
        }
        // going to another timeline is no part of a step
        if self.p.open != self.base.open && self.base.media(self.p.open).is_some_and(|m| m.is_line()) {
            Arc::make_mut(&mut self.base).open_line(self.p.open);
        }
        // a command that found nothing to do may have used up a number
        let nothing = |ed: &Editor| (Project { next_id: ed.p.next_id, ..(*ed.base).clone() }) == *ed.p;
        if !nothing(self) {
            // the first clip shows from start to end, however long it is
            self.zoom_fit |= self.base.end() == 0;
            let base = self.base.clone();
            let p = self.edit();
            p.tracks.iter_mut().flat_map(|t| &mut t.clips).for_each(|c| {
                c.tidy_text();
                c.tidy_drives();
            });
            p.keep_a_main();
            p.pack_main();
            p.follow_main(&base);
            let head = self.head();
            self.renderer.orphans(&base, Arc::make_mut(&mut self.p), head);
            if self.settings.drop_empty_tracks {
                self.edit().drop_emptied(&base);
            }
            self.edit().settle_lines();
            // one that was not right before must not stop all work
            if let Err(why) = self.edit().as_saved()
                && (*self.base).clone().as_saved().is_ok()
            {
                self.p = self.base.clone();
                self.complain(why);
            }
            // a clip that found no room went home, and the track it was offered is gone again
            if !nothing(self) {
                let mine = self.selected();
                let words = step_words(&base, &self.p, &mine);
                self.undo.push_back(Step { p: base, words, mine });
                self.redo.clear();
            }
            while self.undo.len() > self.settings.undo_steps.max(1) {
                self.undo.pop_front();
                self.forgotten = true;
            }
        }
        self.base = self.p.clone();
        self.after_swap();
    }

    pub fn undo(&mut self) {
        if let Some(Step { p, words, mine }) = self.undo.pop_back() {
            self.go_where_it_was(&p, |name| tf!("That change was in {name}, which is open now"));
            self.redo.push(Step { p: std::mem::replace(&mut self.p, p), words, mine });
            self.base = self.p.clone();
            self.after_swap();
        }
    }
    pub fn redo(&mut self) {
        if let Some(Step { p, words, mine }) = self.redo.pop() {
            self.go_where_it_was(&p, |name| tf!("That change was in {name}, which is open now"));
            self.undo.push_back(Step { p: std::mem::replace(&mut self.p, p), words, mine });
            self.base = self.p.clone();
            self.after_swap();
        }
    }
    /// in the language of the settings from now on
    pub fn speak(&mut self) {
        crate::lang::speak(&self.settings.language);
        // the list of steps was written in the old one
        let mut after = self.p.clone();
        for s in self.undo.iter_mut().rev() {
            s.words = step_words(&s.p, &after, &s.mine);
            after = s.p.clone();
        }
        let mut before = self.p.clone();
        for s in self.redo.iter_mut().rev() {
            s.words = step_words(&before, &s.p, &s.mine);
            before = s.p.clone();
        }
    }
    /// what each state came from, the oldest first, and which one is now
    pub fn steps(&self) -> (Vec<&str>, usize) {
        let first = if self.forgotten { t!("Older steps are not kept") } else { t!("As it was opened") };
        let words = self.undo.iter().chain(self.redo.iter().rev()).map(|s| &s.words[..]);
        (std::iter::once(first).chain(words).collect(), self.undo.len())
    }
    /// the project after `n` steps
    pub fn step(&self, n: usize) -> Option<Arc<Project>> {
        let done = self.undo.len();
        match n.cmp(&done) {
            std::cmp::Ordering::Less => self.undo.get(n).map(|s| s.p.clone()),
            std::cmp::Ordering::Equal => Some(self.p.clone()),
            _ => self.redo.iter().rev().nth(n - done - 1).map(|s| s.p.clone()),
        }
    }
    pub fn go_to_step(&mut self, n: usize) {
        while self.undo.len() > n && self.can_undo() {
            self.undo();
        }
        while self.undo.len() < n && self.can_redo() {
            self.redo();
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() || self.alike_can_undo()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    fn after_swap(&mut self) {
        let p = self.p.clone();
        self.sel.retain(|id| p.find(*id).is_some());
    }

    /// Everything of the window that is about the project it had open begins anew: jobs, numbers of clips and files, what is shown of
    /// them. There is no `..`, so a new field has to be put on one of the two sides.
    fn leave_project(&mut self) {
        #[rustfmt::skip]
        let Editor {
            // `replace_project` itself
            p: _, base: _, saved: _, undo: _, forgotten: _, redo: _, path: _, sel: _, clipboard: _, bank: _, strips: _, exact: _, renderer: _,
            opened: _, importing: _, rate: _, held: _, listen: _, at: _, scroll: _, zoom_fit: _,
            // the window
            ctx: _, field: _, looping: _, player: _, reel: _, cut: _, swatches: _, points: _, proxies: _, settings: _, settings_view: _,
            search: _, luts: _, scopes: _, freesound: _, show_panel: _, scale: _, snap: _, ripple: _, blade: _, ended: _, open_tab: _,
            show_keys: _, crop_shape: _, dropped: _, over_tracks: _, source_focus: _, fullscreen: _, sharp: _, overlay: _,
            show_export: _, show_settings: _, tutorial: _, toasts: _, lacks: _, asking: _, strips_open: _, update: _, declined: _, looked: _,
            busy: _, updating: _, restart_after: _, restart: _, later: _, tx: _, rx: _, people_from: _,
            // the project
            trial, tried, pasting, keys, files, export, music, record, lines, prompter, captions, speech, spectrum, loud, skim,
            focus_text, focus_name, cropping, start_crop, masking, draw, layouts, tracing, pipette, capture, source, lit, viewer, mixer,
        } = self;
        (*trial, *pasting, *skim, *pipette, *source, *lit, viewer.expect) = (None, None, None, None, None, None, None);
        [tried, focus_text, focus_name, cropping, start_crop, capture].into_iter().for_each(|on| *on = false);
        (*music, *lines, *captions, *loud, *tracing) = Default::default();
        (draw.tool, layouts.open) = (None, None);
        masking.close();
        mixer.forget();
        keys.forget();
        files.forget();
        export.forget();
        record.forget();
        prompter.forget();
        speech.forget();
        spectrum.forget();
    }

    /// load another project, with a clean history
    pub fn replace_project(&mut self, p: Project, path: Option<PathBuf>) {
        self.play(0.0);
        if let Some((from, ids)) = &mut self.clipboard {
            Arc::make_mut(from).cut_loose(ids);
        }
        // what belongs to projects before this one goes, or it would pile up all day. Those of the last one stay for going back.
        let files: BTreeSet<&Path> = p.media.iter().chain(&self.p.media).map(|m| m.path.as_path()).collect();
        self.strips.retain(|path, s| s.is_none() || files.contains(path.as_path()));
        self.bank.keep_only(&files);
        self.try_again(false);
        self.renderer.pool.forget();
        self.p = Arc::new(p);
        self.base = self.p.clone();
        self.saved = self.p.clone();
        self.undo.clear();
        self.forgotten = false;
        self.redo.clear();
        self.sel.clear();
        self.opened += 1;
        if std::mem::take(&mut self.importing) > 0 {
            self.say("The files that were still coming in belong to the other project, so they are left out");
        }
        self.exact.get_mut().forget_all();
        self.leave_project();
        self.path = path;
        self.seek(0);
        self.zoom_fit = true;
    }
    pub fn unsaved(&self) -> bool {
        *self.p != *self.saved && !self.only_example()
    }

    /// the selection with everything grouped to it
    pub fn selected(&self) -> BTreeSet<Id> {
        self.p.with_groups(&self.sel)
    }

    // playback

    /// The playhead. While playing it is where the sound is, at any speed, so the picture keeps to it.
    /// frames of a new transition
    pub fn usual_turn(&self) -> i64 {
        (self.settings.transition * self.p.fps.f64()).round().max(1.0) as i64
    }
    pub fn head(&self) -> i64 {
        if self.rate == 0.0 || self.held { self.at } else { self.player.frame().max(0) }
    }

    pub fn seek(&mut self, frame: i64) {
        self.at = frame.max(0);
        // a drag jumps with every frame, and each jump would play the same bit of sound again
        self.held = self.rate != 0.0 && self.ctx.input(|i| i.pointer.any_down());
        if self.held {
            self.player.pause();
        } else if self.rate != 0.0 {
            let p = self.heard();
            let p = self.until_end(p);
            self.player.play(p, self.at, self.rate as i64);
        }
        self.ctx.request_repaint();
    }

    /// The playhead is moved by hand, by mouse or in small steps, and one hears what is there. Only when it gets
    /// somewhere else, so it is silent as soon as it rests.
    pub fn scrub(&mut self, frame: i64) {
        self.listen = None;
        let from = self.head();
        self.seek(frame);
        if from != self.at && (self.rate == 0.0 || self.held) && self.viewer.rate == 0.0 && !self.freesound.plays() {
            self.hear(self.p.clone(), self.at, (self.at - from).signum());
        }
    }
    pub(super) fn hear(&self, p: Arc<Project>, frame: i64, way: i64) {
        if self.settings.scrub_sound && !self.recording() {
            self.player.scrub(p, frame, way);
        }
    }

    /// Play a few seconds of a clip from its next loud moment, then go back. Again: the same moment again, to compare.
    pub fn listen_to(&mut self, id: Id) {
        if self.rate != 0.0 && self.listen.is_none() {
            return; // it is heard already
        }
        let back = self.listen.map_or(self.head(), |l| l.0);
        let Some(c) = self.p.clip(id).cloned() else { return };
        let second = self.p.fps.f64();
        let from = if back >= c.start && back as f64 + 1.5 * second < c.end() as f64 { back } else { c.start };
        let pcm = self.p.media_of(&c).and_then(|m| self.bank.sound(&self.p, m, &c, false));
        let loud = pcm.and_then(|pcm| {
            let top = *pcm.peaks.iter().max()?;
            let at = |f: i64| pcm.peaks.get((c.moment((f - c.start) as f64, self.p.fps) * 100.0) as usize).copied().unwrap_or(0);
            (from..c.end()).find(|f| at(*f) > top / 4)
        });
        let from = loud.map_or(from, |f| (f - (second * 0.1) as i64).max(from));
        let end = c.end().min(from + (second * 4.0) as i64) + (c.tail().min(1.5) * second) as i64;
        self.play(0.0);
        self.at = from;
        self.play(1.0);
        self.listen = Some((back, end.min(self.p.length())));
    }

    /// Play the transition into a clip once. The playhead stays just before the cut, so play shows it again.
    pub fn show_turn(&mut self, id: Id) {
        let Some((t, i)) = self.p.find(id).filter(|_| self.rate == 0.0 || self.listen.is_some()) else { return };
        let (track, rest) = (&self.p.tracks[t], (self.p.fps.f64() * 0.3) as i64);
        let (cut, (before, after)) = (track.clips[i].start, track.around(i));
        let (from, to) = ((cut - before - rest).max(0), (cut + after + rest).min(self.p.duration()));
        self.play(0.0);
        self.at = from;
        self.play(1.0);
        self.listen = Some((from, to));
    }

    /// Something was put on these clips from afar: when the playhead is on none of them it goes there, or nobody would see it.
    pub fn go_see(&mut self, ids: &BTreeSet<Id>) {
        let head = self.head();
        let far = |c: &&Clip| (c.start - head).max(head - c.end() + 1).max(0);
        let Some(c) = ids.iter().filter_map(|id| self.p.clip(*id)).min_by_key(far) else { return };
        if self.rate == 0.0 && far(&c) > 0 {
            // not on its first picture, that is often black or in a transition
            let inside = (c.len / 3).min(self.p.fps.f64() as i64);
            let to = if head < c.start { c.start + inside } else { c.end() - 1 - inside };
            self.seek(to);
        }
    }

    /// Effects as a clip of their own, an adjustment layer over everything: from the playhead on, or where `span` says.
    pub fn add_layer(&mut self, effects: &[VisualEffect], span: Option<(i64, i64)>) {
        let (head, end) = (self.head(), self.p.duration());
        let mut c = Clip::layer(self.p.fps, effects);
        // after playing it the playhead is at the end of the video, a layer there would have nothing below it
        let start = if (1..=head).contains(&end) { (end - c.len).max(0) } else { head };
        (c.start, c.len) = span.map_or((start, c.len), |(a, b)| (a, b - a));
        let p = self.edit();
        let id = p.id();
        p.place_on_top(Clip { id, ..c });
        self.sel = [id].into();
        self.show_layer();
    }
    /// what comes after one was added or dropped, it is what is selected
    pub fn show_layer(&mut self) {
        self.go_see(&self.sel.clone());
        self.open_tab = Some(crate::ui::inspector::effects::TAB);
    }

    pub fn play(&mut self, rate: f64) {
        self.listen = None;
        self.stop_recording();
        self.source_halt(); // there is one player for both
        self.at = self.head();
        let (from, to) = self.span();
        if rate > 0.0 && self.at >= to {
            self.at = from;
        }
        self.rate = rate;
        if rate == 0.0 {
            self.player.pause();
        }
        self.seek(self.at);
    }

    /// play while the mouse is down, it holds a clip and not the playhead
    pub fn play_along(&mut self) {
        self.play(1.0);
        self.held = false;
        let p = self.heard();
        self.player.play(p, self.at, 1);
    }

    /// First and last frame of what plays, a recording goes on after the last clip. Whoever starts behind the end of the video
    /// wants to hear the music that is left there.
    fn span(&self) -> (i64, i64) {
        let end = self.p.duration();
        match self.recording() {
            true => (0, i64::MAX),
            false => self.p.range.filter(|_| self.looping).unwrap_or((0, if self.at > end { self.p.length() } else { end })),
        }
    }

    /// `p` for the ears: music that is longer than the video fades out at its end, as in the export.
    fn until_end(&mut self, p: Arc<Project>) -> Arc<Project> {
        if self.at > p.duration() || self.recording() {
            return p;
        }
        if let Some((_, made)) = self.ended.as_ref().filter(|e| Arc::ptr_eq(&e.0, &p)) {
            return made.clone();
        }
        let made = p.ended().map_or(p.clone(), Arc::new);
        self.ended = Some((p, made.clone()));
        made
    }

    /// stop at the end or go around, and give edits to the sound
    fn follow(&mut self) {
        // what the decoders should get ready for
        self.renderer.pool.step = if self.held { 0 } else { self.rate as i64 };
        self.renderer.round = None;
        if self.rate == 0.0 {
            return;
        }
        if self.held {
            if !self.ctx.input(|i| i.pointer.any_down()) {
                self.seek(self.at);
            }
            self.ctx.request_repaint();
            return;
        }
        // a microphone and faders are not recorded at the same time
        let p = if self.recording() { self.heard() } else { self.recorded() };
        let p = self.until_end(p);
        let (from, to) = self.span();
        let round = Some((from, to)).filter(|_| self.looping && !self.recording() && to > from);
        self.player.update(&p, round);
        self.renderer.round = round;
        let head = self.head();
        if let Some((back, _)) = self.listen.filter(|l| head >= l.1) {
            self.play(0.0);
            return self.seek(back);
        }
        let over = if self.rate > 0.0 { head >= to } else { head < from + round.is_none() as i64 };
        if over && round.is_some() {
            self.seek(if self.rate > 0.0 { from } else { to - 1 });
        } else if over {
            let stop = if self.rate > 0.0 { to } else { from };
            self.play(0.0);
            self.seek(stop);
        }
        self.ctx.request_repaint();
    }

    /// zoom the timeline around the playhead
    pub fn zoom(&mut self, by: f32) {
        let head = self.head() as f64;
        let old = self.scale;
        self.scale = (self.scale * by).clamp(0.002, 60.0);
        self.scroll = (head - (head - self.scroll) * (old / self.scale) as f64).max(0.0);
    }

    // updates

    /// at the start: say what is new, and look for the next one
    pub fn updated(&mut self) {
        let now = env!("CARGO_PKG_VERSION");
        if self.settings.last_version != now {
            if !self.settings.last_version.is_empty() {
                self.say(tf!("rustcut was updated to {now}"));
            }
            self.settings.last_version = now.into();
            let _ = self.settings.save();
        }
        // a build from the source is newer than any release
        if !cfg!(debug_assertions) || std::env::var_os("RUSTCUT_RELEASES").is_some() {
            self.look_for_update(false);
        }
    }
    pub fn accept_update(&mut self, offer: Offer) {
        self.updating = true;
        let ctx = self.ctx.clone();
        update::accept(&self.update, offer, move || ctx.request_repaint());
    }
    pub fn channel(&self) -> Channel {
        self.settings.channel.unwrap_or(Channel::mine())
    }
    pub fn look_for_update(&mut self, quiet: bool) {
        self.looked = Instant::now();
        let ctx = self.ctx.clone();
        update::look(&self.update, self.channel(), quiet, move || ctx.request_repaint());
    }
    /// look again every few minutes while the program is open
    fn poll(&mut self) {
        if !self.settings.poll_update || cfg!(debug_assertions) && std::env::var_os("RUSTCUT_RELEASES").is_none() {
            return;
        }
        let every = Duration::from_secs(self.settings.poll_minutes as u64 * 60);
        let left = every.saturating_sub(self.looked.elapsed());
        if left.is_zero() {
            self.look_for_update(true);
        }
        self.ctx.request_repaint_after(left.max(Duration::from_secs(1)));
    }
    /// nothing is going on that a question would interrupt
    pub fn idle(&self) -> bool {
        let quiet = self.ctx.input(|i| !i.pointer.any_down() && i.time - self.busy > 3.0);
        quiet
            && self.rate == 0.0
            && self.viewer.rate == 0.0
            && !self.fullscreen
            && !self.export.running()
            && !self.recording()
            && !self.ctx.text_edit_focused()
    }

    // files and background work

    /// Forget everything that did not work with files. `back`: some of them were away and are there again.
    pub(super) fn try_again(&mut self, back: bool) {
        self.strips.retain(|_, s| s.is_some());
        self.exact.get_mut().forget_failures();
        self.bank.forget_failures(back);
        self.mixer.listen_again();
        crate::media::forget_failures();
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.toasts.push((t!(&text.into()).into(), false, Instant::now()));
    }
    pub fn complain(&mut self, text: impl Into<String>) {
        self.toasts.push((t!(&text.into()).into(), true, Instant::now()));
    }

    pub fn look_for_ffmpeg(&mut self) {
        self.spawn(|| {
            let l = lacks();
            Msg::Do(Box::new(move |ed| {
                match (&ed.lacks, &l) {
                    (Some(_), Some(_)) => ed.complain("It still does not work"),
                    (Some(_), None) => {
                        ed.toasts.clear(); // or "It still does not work" stands beside it
                        ed.say("It works now, videos can be opened");
                        ed.try_again(false);
                    }
                    _ => {}
                }
                ed.lacks = l;
            }))
        });
    }

    /// run something in the background and hand its result to `receive`
    pub fn spawn(&self, job: impl FnOnce() -> Msg + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    /// which project this is, of all that were open in this window
    pub fn opened(&self) -> usize {
        self.opened
    }

    /// The same for a result with numbers of clips and files in it: in another project they are other ones.
    pub fn spawn_here(&self, job: impl FnOnce() -> Msg + Send + 'static) {
        let now = self.opened;
        self.spawn(move || Msg::Here(now, Box::new(job())));
    }

    /// Whoever takes a file from another computer by hand knows that computer.
    fn chosen(&mut self, paths: &[PathBuf]) {
        paths.iter().filter_map(|p| away::computer(p)).for_each(|c| self.connect(&c));
    }

    /// Files come in one after the other in this order, a few are looked at together. Folders give what is in them.
    pub fn import(&mut self, paths: Vec<PathBuf>, at: Option<Drop>) {
        self.chosen(&paths);
        let (projects, paths): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| p.extension().is_some_and(|e| e == "rustcut"));
        if let Some(p) = projects.first() {
            self.open(p);
        }
        let (files, paths): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| luts::is_lut(p));
        if !files.is_empty() {
            let on = luts::on(looks::clips(self));
            luts::add(self, files, on);
        }
        let (texts, paths): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| crate::export::captions::is_captions(p));
        let frame = at.map_or(0, |d| d.frame);
        if paths.is_empty() {
            if !texts.is_empty() {
                self.spawn_here(move || captions::read(texts, frame));
            }
            return;
        }
        self.importing += 1;
        let known = self.p.media.clone();
        let (tx, ctx, now) = (self.tx.clone(), self.ctx.clone(), self.opened);
        std::thread::spawn(move || {
            let send = |m| _ = tx.send(Msg::Here(now, Box::new(m)));
            let look = |p: &PathBuf| known.iter().find(|m| m.path == *p).cloned().map_or_else(|| probe(p), Ok);
            let mut all = vec![];
            let (files, paths): (Vec<_>, Vec<_>) = unfold(paths).into_iter().partition(|p| luts::is_lut(p));
            if !files.is_empty() {
                send(Msg::Do(Box::new(|ed| luts::add(ed, files, None))));
            }
            for some in paths.chunks(4) {
                let found: Vec<_> = std::thread::scope(|s| {
                    let jobs: Vec<_> = some.iter().map(|p| s.spawn(|| look(p))).collect();
                    jobs.into_iter().map(|j| j.join().unwrap_or(Err(t!("rustcut hit a bug with this file").into()))).collect()
                });
                // one window instead of a message for every file
                if found.iter().any(|f| f.is_err())
                    && let Some(l) = lacks()
                {
                    send(Msg::Do(Box::new(|ed| ed.lacks = Some(l))));
                    break;
                }
                all.extend(found);
                // the library fills up bit by bit, on the timeline they arrive together
                if at.is_none() {
                    send(Msg::Imported(std::mem::take(&mut all), None));
                    ctx.request_repaint();
                }
            }
            send(Msg::Imported(all, at));
            // after the video, which says how many frames a second has
            if !texts.is_empty() {
                send(captions::read(texts, frame));
            }
            send(Msg::AllImported);
            ctx.request_repaint();
        });
    }

    /// Look at a file and show it in place of the one that is there.
    pub fn replace_with(&self, what: Swap, path: PathBuf) {
        self.spawn_here(move || Msg::Replaced(what, probe(&path)));
    }

    /// Show another file in place of the one that is there.
    fn swap(&mut self, what: Swap, media: Id) {
        let short = match what {
            Swap::Clip(id) => self.edit().replace(&[id].into(), media, false).map(|s| s.len()),
            Swap::File(old) => self.edit().replace_everywhere(old, media),
        };
        match short {
            Ok(0) => {}
            Ok(1) => self.say("The new file is shorter, so the clip is too"),
            Ok(n) => self.say(tf!("The new file is shorter, so {n} clips are too")),
            Err(e) => self.complain(tf!("Not replaced: {e}")),
        }
    }

    /// the number of a file in the project, it is added when it is new
    pub(super) fn adopt(&mut self, mut m: Media) -> Id {
        if let Some(old) = self.p.media.iter().find(|x| !x.is_line() && x.path == m.path) {
            return old.id;
        }
        let p = self.edit();
        m.id = p.id();
        p.media.push(m);
        p.next_id - 1
    }

    /// once per frame: background results, playback, undo
    pub fn tick(&mut self) {
        if self
            .ctx
            .input(|i| i.pointer.any_pressed() || i.events.iter().any(|e| matches!(e, egui::Event::Key { .. } | egui::Event::Text(_))))
        {
            self.busy = self.ctx.input(|i| i.time);
        }
        self.poll();
        // A drag starts over from `base`, so what was typed into a field before it has to be in there.
        use egui::PointerButton::*;
        let first = |i: &egui::InputState| {
            i.pointer.any_pressed()
                && [Primary, Secondary, Middle, Extra1, Extra2].iter().filter(|b| i.pointer.button_down(**b)).count() == 1
        };
        if self.ctx.input(first) {
            self.commit();
        }
        if !self.ctx.input(|i| i.pointer.any_down()) {
            std::mem::take(&mut self.later).into_iter().for_each(|f| f(self));
        }
        while let Ok(m) = self.rx.try_recv() {
            self.receive(m);
        }
        for m in self.p.clone().media.iter().filter(|m| m.video && !m.is_line()) {
            // each of these is a program that wants the whole computer
            if self.strips_open < 4 && !self.strips.contains_key(&m.path) {
                self.strips_open += 1;
                self.strips.insert(m.path.clone(), None);
                let m = m.clone();
                self.spawn(move || Msg::Thumbs(m.path.clone(), thumbs(&m)));
            }
        }
        let media = if self.settings.proxies == UseProxies::Never { &[] } else { &self.p.media[..] };
        if self.proxies.keep(media, self.settings.cache_gb << 30) {
            self.ctx.request_repaint_after(std::time::Duration::from_millis(500)); // the line in the library grows
        }
        // while it plays the place where it began stays the one to look at first, it would only be jumped after
        if self.rate == 0.0 {
            self.people_from = self.head();
        }
        crate::media::people_wanted(&crate::render::people_in(&self.p, self.people_from, (0, i64::MAX)));
        self.proxies.slow_down(self.rate != 0.0 || self.viewer.rate != 0.0);
        self.renderer.pool.use_proxies(&self.proxies, self.settings.proxies == UseProxies::Always);
        self.toasts.retain(|t| t.2.elapsed().as_secs() < if t.1 { 10 } else { 4 });
        if crate::media::comparing() {
            self.ctx.request_repaint_after(std::time::Duration::from_millis(200)); // the graphics card may take over then
        }
        if let Some(n) = crate::media::hardware_news() {
            self.say(n);
        }
        self.watch_files();
        self.lines_tick();
        self.thumbs_tick();
        self.record_tick();
        self.prompter_tick();
        self.music_tick();
        self.follow();
        self.source_tick();
        self.freesound_tick();
    }

    pub(super) fn receive(&mut self, m: Msg) {
        match m {
            Msg::Here(opened, m) if opened == self.opened => self.receive(*m),
            Msg::Here(..) => {}
            Msg::Gains(Ok(all)) => {
                // they can be in a timeline that is not open any more
                self.edit().in_all_lines(|p| all.iter().for_each(|(id, gain)| p.clip_mut(*id).into_iter().for_each(|c| c.set_gain(*gain))));
            }
            Msg::Gains(Err(e)) => self.complain(e),
            Msg::Do(f) if self.ctx.input(|i| i.pointer.any_down()) => self.later.push(f),
            Msg::Do(f) => f(self),
            Msg::Said(Ok(text)) => self.say(text),
            Msg::Said(Err(e)) => self.complain(e),
            Msg::AllImported => self.importing = self.importing.saturating_sub(1),
            Msg::Reel(from, frames) => {
                // the mouse may have gone on to another clip
                if self.reel.from == from {
                    self.reel.put(frames);
                }
            }
            Msg::Thumbs(path, t) => {
                self.strips_open -= 1;
                let round = self.p.media.iter().find(|m| m.path == path && m.loops && m.dur > 0.0).map(|m| m.dur);
                let mut strip = t.map(|t| Strip::new(&self.ctx, &t));
                strip.iter_mut().for_each(|s| s.round = round);
                self.strips.insert(path, strip);
            }
            Msg::Imported(all, at) => {
                // sounds line up below while pictures do on their track
                let mut next = at.map_or([0; 2], |d| [d.frame; 2]);
                let mut sel = BTreeSet::new();
                for m in all {
                    let m = match m {
                        Ok(m) => m,
                        Err(e) => {
                            self.complain(e);
                            continue;
                        }
                    };
                    if m.sounds.len() > 1 {
                        let n = m.sounds.len();
                        self.say(tf!("This file has {n} sound tracks, you hear the first. Right click the clip to separate them"));
                    }
                    let p = self.edit();
                    p.take_after(&m);
                    let at_kind = (!m.video) as usize;
                    let id = self.adopt(m);
                    let p = self.edit();
                    let Some(d) = at else { continue };
                    let frame = &mut next[at_kind];
                    let Some((kind, c)) = p.clip_from(id, *frame) else { continue };
                    let new = c.id;
                    match d.row {
                        Some((k, row)) => _ = p.drop_in(kind, c, if k == kind { row } else { 0 }, *frame, Landing::Fit),
                        None => p.place(kind, c),
                    }
                    *frame = p.clip(new).map_or(*frame, |c| c.end());
                    sel.insert(new);
                }
                if !sel.is_empty() {
                    self.sel = sel;
                }
            }
            Msg::Replaced(what, Ok(m)) => {
                let id = self.adopt(m);
                self.swap(what, id);
            }
            Msg::Found(id, Ok(new)) => {
                let folder = new.path.parent().unwrap_or(Path::new("")).to_path_buf();
                let p = self.edit();
                if let Some(m) = p.media.iter_mut().find(|m| m.id == id) {
                    *m = std::mem::take(m).found_as(new);
                }
                let n = p.relink(&folder);
                if n > 0 {
                    self.say(tf!("Found {n} more in the same folder"));
                }
            }
            Msg::Replaced(_, Err(e)) | Msg::Found(_, Err(e)) => self.complain(e),
            Msg::Picked(ask, paths) => {
                let Some(path) = paths.first().cloned() else { return };
                self.chosen(&paths);
                match ask {
                    Ask::Import | Ask::Captions => self.import(paths, None),
                    Ask::Open => self.open(&path),
                    Ask::SaveAs => self.save_to(&path),
                    // it can be another version, so look at it again
                    Ask::Relink(id) => self.spawn_here(move || Msg::Found(id, probe(&path))),
                    Ask::Replace(what) => self.replace_with(what, path),
                }
            }
        }
    }

    /// open a file dialog without stopping the window
    pub fn ask(&mut self, ask: Ask) {
        let name =
            self.path.as_ref().and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned())).unwrap_or("untitled.rustcut".into());
        let folder = self.projects();
        // one dialog at a time, a second one would hide behind the window
        if Arc::strong_count(&self.asking) > 1 {
            return;
        }
        let open = self.asking.clone();
        self.spawn(move || {
            let _open = open;
            let d = rfd::FileDialog::new();
            let project = |d: rfd::FileDialog| d.add_filter("rustcut project", &["rustcut"]).set_directory(folder);
            let one = |p: Option<PathBuf>| p.into_iter().collect();
            Msg::Picked(
                ask,
                match ask {
                    Ask::Import => d.pick_files().unwrap_or_default(),
                    Ask::Captions => d.add_filter(t!("Captions"), &crate::export::captions::ENDINGS).pick_files().unwrap_or_default(),
                    Ask::Open => one(project(d).pick_file()),
                    Ask::SaveAs => one(project(d).set_file_name(name).save_file()),
                    Ask::Relink(_) | Ask::Replace(_) => one(d.pick_file()),
                },
            )
        });
    }
}

/// the files in these folders and the folders in them, by name, everything else as it is
fn unfold(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    const KNOWN: &str = " mp4 m4v mov mkv webm avi gif ts mts m2ts flv wmv asf 3gp 3g2 mpg mpeg vob mxf ogv dv \
        mp3 m4a aac flac ogg oga opus wma aif aiff wav mka ac3 caf wv \
        jpg jpeg png apng webp bmp tif tiff tga avif heic heif hif cube ";
    let known = |p: &Path| p.extension().is_some_and(|e| KNOWN.contains(&format!(" {} ", e.to_string_lossy().to_lowercase())));
    fn walk(dir: &Path, deep: usize, out: &mut Vec<PathBuf>, known: &dyn Fn(&Path) -> bool) {
        let mut all: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        all.sort();
        for p in all {
            // a link that leads back to where it is would never end
            if p.is_dir() && deep < 8 && !p.is_symlink() {
                walk(&p, deep + 1, out, known);
            } else if p.is_file() && known(&p) && out.len() < 5000 {
                out.push(p);
            }
        }
    }
    let mut out = vec![];
    for p in paths {
        if p.is_dir() { walk(&p, 0, &mut out, &known) } else { out.push(p) }
    }
    out
}

#[test]
fn folders_give_the_files_in_them() {
    let d = crate::media::tests::dir("folder");
    std::fs::create_dir_all(d.join("b/ü 日本")).unwrap();
    for f in ["2.MP4", "1.jpg", "notes.txt", "Thumbs.db", "b/3.wav", "b/ü 日本/4.mkv"] {
        std::fs::write(d.join(f), "x").unwrap();
    }
    let lone = d.join("notes.txt"); // chosen by hand it is looked at
    let got = unfold(vec![lone.clone(), d.clone()]);
    let want: Vec<_> = ["1.jpg", "2.MP4", "b/3.wav", "b/ü 日本/4.mkv"].iter().map(|f| d.join(f)).collect();
    assert_eq!(got, [vec![lone], want].concat());
    crate::media::tests::clear(&d);
}

#[test]
fn a_file_that_is_found_keeps_what_was_done_to_it() {
    use crate::render::{Gpu, Renderer};
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    let at = [[-0.1, -0.1], [0.1, -0.1], [0.1, 0.1], [-0.1, 0.1]];
    let trail = Trail { fps: Fps { num: 30, den: 1 }, first: 0, spots: vec![Sight { at, sure: 1.0 }; 90] };
    let face = Trace { id: 5, name: "Face".into(), flat: false, smooth: 0.0, hand: Default::default(), trail: trail.into() };
    let old = Media {
        id: 1,
        path: "gone.mp4".into(),
        video: true,
        w: 1920,
        h: 1080,
        fps: 30.0,
        dur: 9.0,
        globe: true,
        parts: vec![Part { name: "good".into(), from: 1.0, to: 2.0 }],
        traces: vec![face],
        beats: Beats { at: vec![1.0, 2.0], bar: 4, first: 0 },
        ..Default::default()
    };
    ed.replace_project(Project { media: vec![old.clone()], next_id: 10, ..Default::default() }, None);
    let mut c = Clip::new(9, Kind::Media(1), 0, 60);
    c.add_effect(EffectKind::find("hide").unwrap());
    let stick = Stick { to: 5, place: true, size: true, turn: true, rest: at };
    c.effects[0].stick = Some(stick);
    ed.edit().tracks[0].clips.push(c);
    ed.settle();

    let new = Media {
        path: "there.mp4".into(),
        dur: 8.0,
        globe: false,
        id: 0,
        parts: vec![],
        traces: vec![],
        beats: Beats::default(),
        ..old.clone()
    };
    ed.receive(Msg::Found(1, Ok(new.clone())));
    ed.settle();
    assert_eq!(ed.p.media[0], Media { path: new.path, dur: 8.0, ..old });
    assert_eq!(ed.p.tracks[0].clips[0].effects[0].stick, Some(stick), "the blur stays on the face");
}

/// A big folder is still being looked at, or a file that takes the place of another one, and somebody opens the next project.
#[test]
fn what_comes_late_stays_out_of_the_next_project() {
    use crate::render::{Gpu, Renderer};
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    let file = |id| Media { id, path: format!("{id}.wav").into(), name: format!("{id}.wav"), audio: true, dur: 2.0, ..Default::default() };
    // files a project knows are not looked at again, so they do not have to exist
    ed.replace_project(Project { media: vec![file(1)], next_id: 2, ..Default::default() }, None);
    ed.import(vec!["1.wav".into()], Some(Drop { row: None, frame: 0 }));
    let mut late = vec![ed.rx.recv().unwrap(), ed.rx.recv().unwrap()];
    ed.replace_with(Swap::File(2), "no such file".into());
    late.push(ed.rx.recv().unwrap());

    let next = Project { media: vec![file(2)], next_id: 3, ..Default::default() };
    ed.replace_project(next.clone(), None);
    ed.toasts.clear();
    ed.import(vec!["2.wav".into()], Some(Drop { row: None, frame: 0 }));
    late.into_iter().for_each(|m| ed.receive(m));
    assert_eq!((&*ed.p, ed.importing, ed.toasts.len()), (&next, 1, 0));
    // its own still arrive
    for _ in 0..2 {
        let m = ed.rx.recv().unwrap();
        ed.receive(m);
    }
    assert_eq!((ed.p.media.len(), ed.p.end(), ed.importing), (1, 60, 0));
}
