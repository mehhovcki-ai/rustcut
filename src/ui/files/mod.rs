mod drafts;
mod saver;
mod start;
#[cfg(test)]
mod tests;
mod title;

pub use start::show as start_page;
pub use title::title;

use crate::model::{Id, Project, away};
use crate::ui::settings::config_dir;
use crate::ui::widgets::{big, main, modal, seen, window};
use crate::ui::{Ask, Editor, theme};
use drafts::{Lost, Work, backup, claim, lost};
use eframe::egui::{self, Align, Layout, RichText, TextEdit, vec2};
use saver::{CHANGED, Known, Saver};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// what waits for the answer to "save this first?"
#[derive(Clone, PartialEq, Debug)]
pub(in crate::ui) enum Then {
    New,
    Tutorial,
    /// the page with the last projects
    Start,
    Open(PathBuf),
    Quit,
}

/// the window that gives a project a name and a folder
struct Naming {
    then: Option<Then>,
    name: String,
    folder: String,
    trouble: String,
}

#[derive(Default)]
pub struct State {
    saver: Option<Saver>,
    /// the project as the saver last got it
    sent: Option<Arc<Project>>,
    sent_at: Option<Instant>,
    /// why the last write failed
    pub trouble: Option<String>,
    /// keeps other windows from opening the same project
    claimed: Option<[std::fs::File; 2]>,
    known: Known,
    /// the window that says somebody else has written into the file
    clash: bool,
    looked: bool,
    pub start: start::Start,
    lost: Vec<Lost>,
    naming: Option<Naming>,
    pick: Pick,
    /// files that were gone when the project was opened, with the place they were expected at
    missing: Vec<(Id, PathBuf)>,
    show_missing: bool,
    folder: String,
    leaving: bool,
    stopping: bool,
    /// the name while it is being typed in the top bar
    renaming: Option<String>,
}

impl State {
    /// a question about a project is open, or about what a crash has left
    pub fn asks(&self) -> bool {
        self.naming.is_some() || !self.lost.is_empty()
    }
}

/// A folder or file dialog in its own thread, so the window goes on. Nothing is reported after a cancel.
#[derive(Default)]
pub struct Pick(Option<Receiver<Option<PathBuf>>>);

impl Pick {
    pub fn start(&mut self, ctx: &egui::Context, dialog: impl FnOnce(rfd::FileDialog) -> Option<PathBuf> + Send + 'static) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(dialog(rfd::FileDialog::new()));
            ctx.request_repaint();
        });
        self.0 = Some(rx);
    }
    pub fn poll(&mut self) -> Option<PathBuf> {
        let got = self.0.as_ref()?.try_recv().ok()?;
        self.0 = None;
        got
    }
}

/// where new projects and exports go: Videos, or the home folder where there is none
pub fn videos() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map_or_else(std::env::temp_dir, PathBuf::from);
    let v = home.join(if cfg!(target_os = "macos") { "Movies" } else { "Videos" });
    if v.is_dir() { v } else { home }
}

/// What is wrong with a name for a file. Windows is the strictest, and files travel.
pub fn name_trouble(name: &str) -> Option<&'static str> {
    // names of devices since 1981, still with any ending
    let first = name.split('.').next().unwrap_or("").trim().to_uppercase();
    let port = |p: &str| first.strip_prefix(p).is_some_and(|n| n.len() == 1 && ('1'..='9').contains(&n.chars().next().unwrap()));
    if name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        Some("A name can not contain / \\ : * ? \" < > |")
    } else if name.chars().any(|c| c.is_control()) {
        Some("There is an invisible character in this name.")
    } else if ["CON", "PRN", "AUX", "NUL"].contains(&first.as_str()) || port("COM") || port("LPT") {
        Some("Windows does not allow this name, choose another one.")
    } else {
        None
    }
}

#[test]
fn names_that_no_file_can_have() {
    for bad in ["a/b", "what?", "con", "Nul.v2", "COM7", "lpt1 .x", "a\tb"] {
        assert!(name_trouble(bad).is_some(), "{bad}");
    }
    for good in ["My video", "Ферма №1", "console", "com10", "50% off, #1 (it's) [new] & more", "日本語"] {
        assert!(name_trouble(good).is_none(), "{good}");
    }
}

/// The file for a project called `name`, or what is wrong with the name.
fn named(folder: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim().trim_end_matches(".rustcut").trim_end_matches('.');
    if name.is_empty() {
        return Err(t!("Type a name first.").into());
    }
    if let Some(e) = name_trouble(name) {
        return Err(e.into());
    }
    Ok(folder.join(format!("{name}.rustcut")))
}

impl Editor {
    pub fn new_project(&mut self) {
        self.leave_for(Then::New);
    }

    /// away from this project, to the page with the last ones
    pub fn all_projects(&mut self) {
        self.leave_for(Then::Start);
    }

    pub fn open(&mut self, path: &Path) {
        self.leave_for(Then::Open(path.to_path_buf()));
    }

    /// Save now. Projects with a name do this by themselves too, here they also get a backup.
    pub fn save(&mut self) {
        match self.path.clone() {
            Some(path) if self.write_now() => {
                backup(&config_dir().join("backups"), &path);
                self.say("Saved");
            }
            Some(_) => {}
            None => self.ask_name(None, String::new()),
        }
    }

    pub fn save_to(&mut self, path: &Path) {
        if self.put_at(path) {
            self.say("Saved");
        }
    }

    /// Give the project a file, it saves itself there from now on. Tells whether that worked.
    fn put_at(&mut self, path: &Path) -> bool {
        let mut path = path.to_path_buf();
        if path.extension().is_none_or(|e| e != "rustcut") {
            // the dialog did not ask about this name
            path.as_mut_os_string().push(".rustcut");
            if path.exists() && self.path.as_ref() != Some(&path) {
                self.complain(tf!("{} is already there. Choose another name", path.display()));
                return false;
            }
        }
        if self.path.as_ref() != Some(&path) {
            let Some(lock) = claim(&config_dir().join("autosave"), &path) else {
                self.complain(tf!("{} is open in another rustcut window", path.display()));
                return false;
            };
            // nothing may land in the old file after this
            self.write_now();
            if let Err(e) = self.p.save(&path) {
                self.complain(e);
                return false;
            }
            self.files.claimed = Some(lock);
            self.files.known.set(Some(&path));
        } else if !self.write_now() {
            return false;
        }
        self.saved = self.p.clone();
        self.path = Some(path.clone());
        (self.files.trouble, self.files.clash) = (None, false);
        self.files.sent = Some(self.p.clone());
        if let Some(s) = &self.files.saver {
            s.forget();
        }
        backup(&config_dir().join("backups"), &path);
        self.remember(&path);
        true
    }

    /// Rename the project file, or give a new project its first name.
    pub fn rename(&mut self, name: &str) {
        let folder = self.path.as_ref().and_then(|p| p.parent()).map_or_else(videos, |d| d.to_path_buf());
        let to = match named(&folder, name) {
            Ok(p) => p,
            Err(e) => return self.complain(e),
        };
        let old = self.path.clone();
        if old.as_ref() == Some(&to) {
            return;
        }
        // on Windows a new capital letter is the same file
        let same = old.as_ref().is_some_and(|o| o.canonicalize().is_ok_and(|a| to.canonicalize().is_ok_and(|b| a == b)));
        if to.exists() && !same {
            return self.complain(tf!("There is already a project called {}", name.trim()));
        }
        let Some(old) = old else {
            if self.put_at(&to) {
                self.say(tf!("Saved in {}", folder.display()));
            }
            return;
        };
        if !self.write_now() {
            return self.complain(self.files.trouble.clone().unwrap_or_default());
        }
        let folder = config_dir().join("autosave");
        let lock = claim(&folder, &to).filter(|_| !same);
        if lock.is_none() && !same {
            return self.complain("A project with this name is open in another rustcut window");
        }
        if let Err(e) = std::fs::rename(&old, &to) {
            return self.complain(tf!("Could not rename the project: {e}"));
        }
        self.files.claimed = None;
        self.files.claimed = lock.or_else(|| claim(&folder, &to));
        self.files.known.set(Some(&to));
        self.settings.recent.retain(|p| *p != old);
        self.path = Some(to.clone());
        self.remember(&to);
    }

    pub fn has_missing(&self) -> bool {
        !self.files.missing.is_empty()
    }
    pub fn find_missing(&mut self) {
        self.files.show_missing = true;
    }

    /// bring the project file up to date, false when that failed
    fn write_now(&mut self) -> bool {
        if self.path.is_none() || !self.unsaved() {
            return true;
        }
        self.hand_over();
        if let Some(s) = &self.files.saver {
            s.flush();
        }
        self.collect();
        !self.unsaved()
    }

    fn hand_over(&mut self) {
        self.files.sent = Some(self.p.clone());
        self.files.sent_at = Some(Instant::now());
        let most = Duration::from_secs(self.settings.autosave_secs);
        let work = self.unsaved().then(|| Work { path: self.path.clone(), project: self.p.clone() });
        if work.is_none() && self.files.saver.is_none() {
            return;
        }
        let ctx = self.ctx.clone();
        let known = self.files.known.clone();
        let saver = self.files.saver.get_or_insert_with(|| Saver::new(config_dir(), known, move || ctx.request_repaint()));
        match work {
            Some(w) => saver.keep(w, most),
            None => saver.forget(),
        }
    }

    /// what the saver has written since the last frame
    fn collect(&mut self) {
        let all: Vec<_> = self.files.saver.iter().flat_map(|s| s.written.try_iter()).collect();
        for (w, r) in all {
            if w.path != self.path {
                continue;
            }
            match r {
                Ok(()) => {
                    self.files.trouble = None;
                    if w.path.is_some() {
                        self.saved = w.project;
                        // undone while it was being written: look again
                        self.files.sent = None;
                    }
                }
                Err(e) => {
                    if self.files.trouble.is_none() {
                        self.files.clash = self.path.as_ref().is_some_and(|p| self.files.known.foreign(p));
                        if !self.files.clash {
                            self.complain(e.clone());
                        }
                    }
                    self.files.trouble = Some(e);
                }
            }
        }
    }

    /// where projects are opened and saved: next to this one or the last one, or in Videos
    pub fn projects(&self) -> PathBuf {
        let last = self.path.as_ref().or(self.settings.recent.first());
        last.and_then(|p| p.parent()).filter(|d| d.is_dir()).map_or_else(videos, |d| d.to_path_buf())
    }

    /// do `then`, after asking when work would be lost
    pub(in crate::ui) fn leave_for(&mut self, then: Then) {
        if self.speaking() {
            // its clip comes in a moment, and it belongs to this project
            self.end_recording();
            self.restart = false;
            return self.say("The recording has ended and goes on the timeline. Do that again to leave the project");
        }
        if self.filming() {
            self.film_act(true);
            self.restart = false;
            return self.say("The recording has ended and goes on the timeline. Do that again to leave the project");
        }
        if self.path.is_some() {
            if self.write_now() { self.go(then) } else { self.ask_name(Some(then), self.files.trouble.clone().unwrap_or_default()) }
        } else if self.unsaved() {
            self.ask_name(Some(then), String::new())
        } else {
            self.go(then)
        }
    }

    fn ask_name(&mut self, then: Option<Then>, trouble: String) {
        let folder = self.projects();
        let name = self.path.as_ref().and_then(|p| p.file_stem()).map_or(t!("My project").into(), |s| s.to_string_lossy().into_owned());
        let mut names = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name} {n}") });
        let name = names.find(|n| !folder.join(format!("{n}.rustcut")).exists()).unwrap();
        self.files.naming = Some(Naming { then, name, folder: folder.to_string_lossy().into_owned(), trouble });
    }

    fn go(&mut self, then: Then) {
        let forget = |ed: &Editor| ed.files.saver.iter().for_each(|s| s.forget());
        match then {
            Then::New | Then::Start | Then::Tutorial => {
                let back = self.path.clone().or(self.tutorial.tour.as_ref().and_then(|t| t.back()));
                forget(self);
                self.replace_project(Project::default(), None);
                self.files.known.set(None);
                self.files.claimed = None;
                self.files.missing.clear();
                self.leave_start();
                match then {
                    Then::Start => self.start_page(),
                    Then::Tutorial => self.begin_tutorial(back),
                    _ => {}
                }
            }
            Then::Open(path) => {
                let same = self.path.as_ref() == Some(&path);
                let lock = claim(&config_dir().join("autosave"), &path);
                if lock.is_none() && !same {
                    return self.complain(tf!("{} is already open in another rustcut window", path.display()));
                }
                match Project::load(&path) {
                    Ok(p) => {
                        forget(self);
                        self.files.claimed = lock.or(self.files.claimed.take());
                        self.replace_project(p, Some(path.clone()));
                        self.files.known.set(Some(&path));
                        self.look_for_missing();
                        self.remember(&path);
                    }
                    Err(e) => {
                        if !path.exists() {
                            self.settings.recent.retain(|p| *p != path);
                        }
                        return self.complain(e);
                    }
                }
            }
            Then::Quit => {
                forget(self);
                self.files.saver.iter().for_each(|s| s.flush());
                self.files.leaving = true;
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        (self.files.trouble, self.files.clash) = (None, false);
        self.files.sent = Some(self.p.clone());
    }

    fn look_for_missing(&mut self) {
        let files = self.p.media.iter().filter(|m| !m.is_line());
        let gone = away::gone(files.clone().map(|m| m.path.clone()).collect(), away::PATIENCE);
        self.files.missing = files.filter(|m| gone.contains(&m.path)).map(|m| (m.id, m.path.clone())).collect();
        self.files.show_missing = !self.files.missing.is_empty();
    }

    /// Files on this computer are opened from now on, in every project.
    pub fn connect(&mut self, computer: &str) {
        away::allow(computer);
        if !self.settings.computers.iter().any(|c| c == computer) {
            self.settings.computers.push(computer.into());
            let _ = self.settings.save();
        }
        let free = |p: &Project| {
            p.media.iter().any(|m| away::held(&m.path)).then(|| {
                let mut p = p.clone();
                p.hold();
                p
            })
        };
        self.in_every_step(free);
        if let Some(p) = free(&self.saved) {
            self.saved = Arc::new(p);
        }
    }

    fn remember(&mut self, path: &Path) {
        self.settings.recent.retain(|p| p != path);
        self.settings.recent.insert(0, path.to_path_buf());
        self.settings.recent.truncate(10);
        let _ = self.settings.save();
    }

    /// continue with a draft
    fn restore(&mut self, l: Lost) {
        let path = l.work.path.clone().filter(|p| claim(&config_dir().join("autosave"), p).is_some());
        self.replace_project((*l.work.project).clone(), path.clone());
        self.files.known.set(None);
        self.files.claimed = path.as_ref().and_then(|p| claim(&config_dir().join("autosave"), p));
        self.saved = Arc::new(path.and_then(|p| Project::load(&p).ok()).unwrap_or_default());
        self.look_for_missing();
        // the old draft may only go once the new one is written
        self.hand_over();
        let last = self.files.saver.as_ref().and_then(|s| {
            s.flush();
            s.written.try_iter().last()
        });
        if last.is_none_or(|w| w.1.is_ok()) {
            l.slot.remove();
            if self.path.is_some() {
                self.saved = self.p.clone();
            }
        }
    }
}

/// Once per frame: saving, and every window about project files.
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    if !ed.files.looked {
        ed.files.looked = true;
        ed.files.lost = lost(&config_dir().join("autosave"));
    }
    ed.collect();
    if !ed.files.leaving && ed.files.sent.as_ref().is_none_or(|s| !Arc::ptr_eq(s, &ed.p)) {
        // a drag changes the project with every frame, the state once a second is enough then
        if Arc::ptr_eq(&ed.p, &ed.base) || ed.files.sent_at.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            ed.hand_over();
        } else {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
    if ctx.input(|i| i.viewport().close_requested()) && !ed.files.leaving {
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        ed.leave_or_ask();
    }
    match ed.export.closes() {
        Some(true) => ed.leave_for(Then::Quit),
        Some(false) => ed.show_export = true,
        None => {}
    }
    if ed.files.stopping {
        stop_export(ed, ctx);
    } else if ed.files.naming.is_some() {
        naming(ed, ctx);
    } else if ed.files.clash {
        clash(ed, ctx);
    } else if !ed.files.lost.is_empty() && !ed.files.start.open {
        drafts(ed, ctx);
    }
    if ed.files.show_missing {
        missing(ed, ctx);
    }
}

impl Editor {
    /// the program ends, another one may open this project now
    pub fn let_go(&mut self) {
        self.files.claimed = None;
    }

    fn leave_or_ask(&mut self) {
        if self.export.running() { self.files.stopping = true } else { self.leave_for(Then::Quit) }
    }
}

fn stop_export(ed: &mut Editor, ctx: &egui::Context) {
    if !ed.export.running() {
        ed.files.stopping = false;
        return ed.leave_for(Then::Quit);
    }
    let r = modal(ctx, "stop export", 400.0, |ui| {
        let more = ed.export.waiting();
        if more == 0 {
            ui.heading(t!("An export is still running"));
            ui.label(t!("Closing rustcut stops it, and the unfinished video is thrown away."));
        } else {
            ui.heading(tf!("{} exports are not done yet", more + 1));
            ui.label(t!("Closing rustcut stops the one that runs and forgets those that wait. What is finished stays."));
        }
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(main("Keep exporting")).clicked() {
                ed.files.stopping = false;
                ed.restart = false;
            }
            if ui.add(big("Close when done")).on_hover_text(t!("Go on, and close rustcut after the last one")).clicked() {
                ed.files.stopping = false;
                ed.export.close_after();
            }
            if ui.add(big("Stop and close")).clicked() {
                ed.export.stop();
            }
        });
    });
    if r.should_close() {
        ed.files.stopping = false;
    }
}

/// Somebody else has saved this project meanwhile: nothing is written until the person has chosen.
fn clash(ed: &mut Editor, ctx: &egui::Context) {
    let name = ed.path.as_ref().and_then(|p| p.file_stem()).unwrap_or_default().to_string_lossy().into_owned();
    let (mut both, mut over) = (false, false);
    let r = modal(ctx, "clash", 460.0, |ui| {
        ui.heading(t!(CHANGED));
        ui.add_space(4.0);
        ui.label(tf!("Another computer or program has saved {} since you opened it. Yours is not in that file yet.", seen(&name)));
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            both = ui.add(main("Keep both")).on_hover_text(t!("Saves yours under a new name")).clicked();
            over =
                ui.add(big("Replace it with mine")).on_hover_text(t!("The other one goes to the older versions of this project")).clicked();
        });
    });
    if both {
        ed.ask_name(None, String::new());
    } else if over {
        ed.files.known.set(None);
        (ed.files.sent, ed.files.trouble) = (None, None);
    }
    ed.files.clash = !(both || over || r.should_close());
}

fn naming(ed: &mut Editor, ctx: &egui::Context) {
    let mut n = ed.files.naming.take().unwrap();
    if let Some(p) = ed.files.pick.poll() {
        n.folder = p.to_string_lossy().into_owned();
    }
    let (mut save, mut discard, mut close) = (false, false, false);
    let r = modal(ctx, "name project", 420.0, |ui| {
        ui.heading(if n.then.is_some() { t!("Save this project first?") } else { t!("Save project") });
        if n.then.is_some() && n.trouble.is_empty() {
            ui.weak(t!("It has no name yet, so it would be lost."));
        }
        ui.add_space(6.0);
        egui::Grid::new("name").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
            ui.weak(t!("Name"));
            let id = ui.make_persistent_id("project name");
            if ui.memory(|m| m.focused().is_none()) {
                ui.memory_mut(|m| m.request_focus(id));
            }
            let edit = ui.add(TextEdit::singleline(&mut n.name).id(id).desired_width(330.0));
            save |= edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.end_row();
            ui.weak(t!("Folder"));
            ui.horizontal(|ui| {
                ui.add(TextEdit::singleline(&mut n.folder).desired_width(250.0));
                if ui.button(t!("Change")).clicked() {
                    let at = n.folder.clone();
                    ed.files.pick.start(&ed.ctx, move |d| d.set_directory(at).pick_folder());
                }
            });
            ui.end_row();
        });
        if !n.trouble.is_empty() {
            ui.label(RichText::new(&n.trouble).color(theme::BAD));
        }
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            save |= ui.add(main("Save")).clicked();
            if n.then.is_some() {
                discard = ui.add(big("Discard")).on_hover_text(t!("Throw this project away")).clicked();
            }
            close = ui.add(big("Cancel")).clicked();
        });
    });
    if save {
        let path = named(Path::new(n.folder.trim()), &n.name).and_then(|p| {
            if p.exists() && ed.path.as_ref() != Some(&p) {
                return Err(t!("There is already a project with this name in this folder.").into());
            }
            std::fs::create_dir_all(n.folder.trim()).map_err(|e| tf!("This folder can not be used: {e}"))?;
            Ok(p)
        });
        match path {
            Err(e) => n.trouble = e,
            Ok(p) => {
                if ed.put_at(&p) {
                    match n.then {
                        Some(t) => ed.go(t),
                        None => ed.say("Saved. From now on this project saves itself"),
                    }
                    return;
                }
                n.trouble = t!("Saving did not work, try another folder.").into();
            }
        }
    } else if discard {
        return ed.go(n.then.unwrap());
    } else if close || r.should_close() {
        ed.restart = false;
        return;
    }
    ed.files.naming = Some(n);
}

fn ago(age: Duration) -> String {
    match age.as_secs() {
        0..90 => t!("a moment ago").into(),
        s @ 90..5400 => tf!("{} minutes ago", (s + 30) / 60),
        s @ 5400..129_600 => tf!("{} hours ago", (s + 1800) / 3600),
        s => tf!("{} days ago", (s + 43200) / 86400),
    }
}

/// 0:07, 12:30, 1:02:03
pub fn clock(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn drafts(ed: &mut Editor, ctx: &egui::Context) {
    let (mut open, mut delete, mut later) = (None, None, false);
    let r = modal(ctx, "drafts", 460.0, |ui| {
        ui.heading(t!("Continue where you left off?"));
        ui.weak(t!("rustcut did not close properly last time. This was kept:"));
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for (i, l) in ed.files.lost.iter().enumerate() {
                ui.horizontal(|ui| {
                    let p = &l.work.project;
                    let name = l
                        .work
                        .path
                        .as_ref()
                        .and_then(|p| p.file_stem())
                        .map_or(t!("Project without a name").into(), |s| s.to_string_lossy());
                    ui.vertical(|ui| {
                        ui.label(name);
                        ui.weak(tf!("{} long, {}", clock(p.main_secs()), ago(l.age)));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(if i == 0 { main("Continue") } else { big("Continue") }).clicked() {
                            open = Some(i);
                        }
                        if ui.add(big("Delete")).clicked() {
                            delete = Some(i);
                        }
                    });
                });
                ui.add_space(4.0);
            }
        });
        ui.separator();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            later = ui.add(big("Decide later")).on_hover_text(t!("Ask again the next time rustcut starts")).clicked();
        });
    });
    later |= ctx.input(|i| i.key_pressed(egui::Key::Escape)) && r.is_top_modal;
    if let Some(i) = open {
        let l = ed.files.lost.remove(i);
        ed.files.lost.clear(); // the others are offered again next time
        ed.write_now();
        ed.restore(l);
    } else if let Some(i) = delete {
        ed.files.lost.remove(i).slot.remove();
    } else if later {
        ed.files.lost.clear();
    }
}

fn missing(ed: &mut Editor, ctx: &egui::Context) {
    // found, removed, or pointed somewhere else by undo
    let p = ed.p.clone();
    ed.files.missing.retain(|(id, old)| p.media(*id).is_some_and(|m| m.path == *old));
    if ed.files.missing.is_empty() {
        ed.files.show_missing = false;
        return;
    }
    if let Some(d) = ed.files.pick.poll() {
        ed.files.folder = d.to_string_lossy().into_owned();
        look_in(ed);
    }
    let mut open = true;
    let (mut find, mut go) = (None, None);
    let mut far: BTreeMap<String, usize> = BTreeMap::new();
    let held = ed.files.missing.iter().filter(|m| away::held(&m.1));
    held.filter_map(|m| away::computer(&m.1)).for_each(|c| *far.entry(c).or_default() += 1);
    let only_far = far.values().sum::<usize>() == ed.files.missing.len();
    let title = if only_far { t!("Some files are on another computer") } else { t!("Some files are missing") };
    window(ctx, title, "missing files", &mut open, 520.0, None, |ui| {
        if !only_far {
            ui.weak(t!("They were moved, renamed or deleted. Their clips stay black until they are found."));
        }
        for (computer, n) in &far {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(400.0);
                    let name = seen(computer);
                    ui.label(if *n == 1 { tf!("One file is on the computer {name}") } else { tf!("{n} files are on the computer {name}") });
                    ui.weak(t!("Do you know it? rustcut only connects to it when you say so, and remembers that."));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(main("Connect")).clicked() {
                        go = Some(computer.clone());
                    }
                });
            });
        }
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for (id, old) in &ed.files.missing {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(400.0);
                        ui.label(old.file_name().unwrap_or_default().to_string_lossy());
                        let old = away::shown(old);
                        let folder = old.parent().unwrap_or(&old).display().to_string();
                        ui.add(egui::Label::new(RichText::new(seen(&folder)).weak()).truncate());
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(big("Find file")).clicked() {
                            find = Some(*id);
                        }
                    });
                });
                ui.add_space(4.0);
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(t!("Or look for all of them in"));
            let edit = ui.add(TextEdit::singleline(&mut ed.files.folder).hint_text(t!("a folder")).desired_width(220.0));
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button(t!("Browse")).clicked() {
                ed.files.pick.start(&ed.ctx, |d| d.pick_folder());
            }
            if ui.button(crate::lang::text_in("for files", "Look")).clicked() || enter {
                look_in(ed);
            }
        });
    });
    if let Some(id) = find {
        ed.ask(Ask::Relink(id));
    }
    ed.files.show_missing &= open;
    if let Some(computer) = go {
        ed.connect(&computer);
        ed.look_for_missing();
    }
}

fn look_in(ed: &mut Editor) {
    let dir = PathBuf::from(ed.files.folder.trim());
    let n = ed.edit().relink(&dir);
    match n {
        0 => ed.complain("None of them are in this folder"),
        1 => ed.say("Found one file"),
        n => ed.say(tf!("Found {n} files")),
    }
}
