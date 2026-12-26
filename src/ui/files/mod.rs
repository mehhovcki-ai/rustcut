mod card;
mod drafts;
mod saver;
mod start;
#[cfg(test)]
mod tests;
mod title;

pub use start::show as start_page;
pub use title::title;

use crate::model::{Id, Project};
use crate::ui::settings::config_dir;
use crate::ui::widgets::{big, main, modal, window};
use crate::ui::{Ask, Editor, theme};
use drafts::{Lost, Work, backup, claim, lost};
use eframe::egui::{self, Align, Layout, RichText, TextEdit, vec2};
use saver::Saver;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// what waits for the answer to "save this first?"
#[derive(Clone, PartialEq, Debug)]
enum Then {
    New,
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
    pub collecting: bool,
    used_only: bool,
    copying: bool,
    saver: Option<Saver>,
    /// the project as the saver last got it
    sent: Option<Arc<Project>>,
    sent_at: Option<Instant>,
    /// why the last write failed
    pub trouble: Option<String>,
    /// keeps other windows from opening the same project
    claimed: Option<std::fs::File>,
    looked: bool,
    pub start: start::Start,
    lost: Vec<Lost>,
    naming: Option<Naming>,
    card: Option<card::Dialog>,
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

#[cfg(test)]
impl State {
    /// Each offscreen editor has its own draft directory. Never display a real recovery prompt
    /// or let a slow test leave drafts for a later instance. The worker owns its folder until exit.
    pub(super) fn isolate_drafts(&mut self, ctx: &egui::Context) {
        let temp = crate::export::WorkDir::new(&std::env::temp_dir()).unwrap();
        let ctx = ctx.clone();
        self.looked = true;
        self.saver = Some(Saver::new(temp.path().to_owned(), move || {
            let _keep_alive = &temp;
            ctx.request_repaint();
        }));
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
    let v = home.join("Videos");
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
        return Err("Type a name first.".into());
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
                self.complain(format!("{} is already there. Choose another name", path.display()));
                return false;
            }
        }
        if self.path.as_ref() != Some(&path) {
            let Some(lock) = claim(&config_dir().join("autosave"), &path) else {
                self.complain(format!("{} is open in another rustcut window", path.display()));
                return false;
            };
            // nothing may land in the old file after this
            self.write_now();
            if let Err(e) = self.p.save(&path) {
                self.complain(e);
                return false;
            }
            self.files.claimed = Some(lock);
        } else if !self.write_now() {
            return false;
        }
        self.saved = self.p.clone();
        self.path = Some(path.clone());
        self.files.trouble = None;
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
            return self.complain(format!("There is already a project called {}", name.trim()));
        }
        let Some(old) = old else {
            if self.put_at(&to) {
                self.say(format!("Saved in {}", folder.display()));
            }
            return;
        };
        self.write_now();
        let Some(lock) = claim(&config_dir().join("autosave"), &to) else {
            return self.complain("A project with this name is open in another rustcut window");
        };
        if let Err(e) = std::fs::rename(&old, &to) {
            return self.complain(format!("Could not rename the project: {e}"));
        }
        self.files.claimed = Some(lock);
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
        let saver = self.files.saver.get_or_insert_with(|| Saver::new(config_dir(), move || ctx.request_repaint()));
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
                        self.complain(e.clone());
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
    fn leave_for(&mut self, then: Then) {
        if self.files.card.as_ref().is_some_and(card::Dialog::running) {
            return self.complain("Wait for the camera card copy to finish or stop it first");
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
        let name = self.path.as_ref().and_then(|p| p.file_stem()).map_or("My project".into(), |s| s.to_string_lossy().into_owned());
        let mut names = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name} {n}") });
        let name = names.find(|n| !folder.join(format!("{n}.rustcut")).exists()).unwrap();
        self.files.naming = Some(Naming { then, name, folder: folder.to_string_lossy().into_owned(), trouble });
    }

    fn go(&mut self, then: Then) {
        let forget = |ed: &Editor| ed.files.saver.iter().for_each(|s| s.forget());
        match then {
            Then::New | Then::Start => {
                let page = then == Then::Start;
                forget(self);
                self.replace_project(Project::default(), None);
                self.files.claimed = None;
                self.files.missing.clear();
                self.leave_start();
                if page {
                    self.start_page();
                }
            }
            Then::Open(path) => {
                let same = self.path.as_ref() == Some(&path);
                let lock = claim(&config_dir().join("autosave"), &path);
                if lock.is_none() && !same {
                    return self.complain(format!("{} is already open in another rustcut window", path.display()));
                }
                match Project::load(&path) {
                    Ok(p) => {
                        forget(self);
                        self.files.claimed = lock.or(self.files.claimed.take());
                        self.replace_project(p, Some(path.clone()));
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
        self.files.trouble = None;
        self.files.sent = Some(self.p.clone());
    }

    fn look_for_missing(&mut self) {
        self.files.missing = self.p.media.iter().filter(|m| !m.is_line() && !m.path.exists()).map(|m| (m.id, m.path.clone())).collect();
        self.files.show_missing = !self.files.missing.is_empty();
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
    if ed.files.collecting {
        let r = modal(ctx, "collect", 390.0, |ui| {
            ui.heading("Collect project and media");
            ui.label(format!(
                "Make a new folder with this project and complete copies of its {} source files. Your originals stay in place.",
                ed.p.media.len()
            ));
            ui.checkbox(&mut ed.files.used_only, "Only files used on the timeline, including alternate takes");
            ui.weak("Check the media list before sharing a collection. Untrimmed files can include footage outside your edit.");
            ui.horizontal(|ui| {
                if ui.add_enabled(!ed.files.copying, big("Choose folder…")).clicked() {
                    let project = ed.p.clone();
                    let used_only = ed.files.used_only;
                    ed.files.copying = true;
                    ed.spawn(move || {
                        let result = rfd::FileDialog::new().pick_folder().map(|dir| project.collect(&dir, used_only));
                        crate::ui::Msg::Do(Box::new(move |ed| {
                            ed.files.copying = false;
                            match result {
                                Some(Ok(path)) => ed.say(format!("Collected in {}", path.display())),
                                Some(Err(e)) => ed.complain(e),
                                None => {}
                            }
                        }))
                    });
                    ui.close();
                }
                if ui.button("Cancel").clicked() {
                    ui.close();
                }
            });
        });
        if r.should_close() {
            ed.files.collecting = false;
        }
    }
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
    if ed.files.stopping {
        stop_export(ed, ctx);
    } else if ed.files.naming.is_some() {
        naming(ed, ctx);
    } else if !ed.files.lost.is_empty() && !ed.files.start.open {
        drafts(ed, ctx);
    } else {
        card::show(ed, ctx);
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
    let r = modal(ctx, "stop export", 340.0, |ui| {
        ui.heading("An export is still running");
        ui.label("Closing rustcut stops it, and the unfinished video is thrown away.");
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(main("Keep exporting")).clicked() {
                ed.files.stopping = false;
                ed.restart = false;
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

fn naming(ed: &mut Editor, ctx: &egui::Context) {
    let mut n = ed.files.naming.take().unwrap();
    if let Some(p) = ed.files.pick.poll() {
        n.folder = p.to_string_lossy().into_owned();
    }
    let (mut save, mut discard, mut close) = (false, false, false);
    let r = modal(ctx, "name project", 420.0, |ui| {
        ui.heading(if n.then.is_some() { "Save this project first?" } else { "Save project" });
        if n.then.is_some() && n.trouble.is_empty() {
            ui.weak("It has no name yet, so it would be lost.");
        }
        ui.add_space(6.0);
        egui::Grid::new("name").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
            ui.weak("Name");
            let id = ui.make_persistent_id("project name");
            if ui.memory(|m| m.focused().is_none()) {
                ui.memory_mut(|m| m.request_focus(id));
            }
            let edit = ui.add(TextEdit::singleline(&mut n.name).id(id).desired_width(330.0));
            save |= edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.end_row();
            ui.weak("Folder");
            ui.horizontal(|ui| {
                ui.add(TextEdit::singleline(&mut n.folder).desired_width(250.0));
                if ui.button("Change").clicked() {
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
                discard = ui.add(big("Discard")).on_hover_text("Throw this project away").clicked();
            }
            close = ui.add(big("Cancel")).clicked();
        });
    });
    if save {
        let path = named(Path::new(n.folder.trim()), &n.name).and_then(|p| {
            if p.exists() && ed.path.as_ref() != Some(&p) {
                return Err("There is already a project with this name in this folder.".into());
            }
            std::fs::create_dir_all(n.folder.trim()).map_err(|e| format!("This folder can not be used: {e}"))?;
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
                n.trouble = "Saving did not work, try another folder.".into();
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
        0..90 => "a moment ago".into(),
        s @ 90..5400 => format!("{} minutes ago", (s + 30) / 60),
        s @ 5400..129_600 => format!("{} hours ago", (s + 1800) / 3600),
        s => format!("{} days ago", (s + 43200) / 86400),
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
        ui.heading("Continue where you left off?");
        ui.weak("rustcut did not close properly last time. This was kept:");
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for (i, l) in ed.files.lost.iter().enumerate() {
                ui.horizontal(|ui| {
                    let p = &l.work.project;
                    let name =
                        l.work.path.as_ref().and_then(|p| p.file_stem()).map_or("Project without a name".into(), |s| s.to_string_lossy());
                    ui.vertical(|ui| {
                        ui.label(name);
                        ui.weak(format!("{} long, {}", clock(p.fps.secs(p.duration())), ago(l.age)));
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
            later = ui.add(big("Decide later")).on_hover_text("Ask again the next time rustcut starts").clicked();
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
    let mut find = None;
    window(ctx, "Some files are missing", "missing files", &mut open, 520.0, None, |ui| {
        ui.weak("They were moved, renamed or deleted. Their clips stay black until they are found.");
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for (id, old) in &ed.files.missing {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(400.0);
                        ui.label(old.file_name().unwrap_or_default().to_string_lossy());
                        let folder = old.parent().unwrap_or(old).display().to_string();
                        ui.add(egui::Label::new(RichText::new(folder).weak()).truncate());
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
            ui.label("Or look for all of them in");
            let edit = ui.add(TextEdit::singleline(&mut ed.files.folder).hint_text("a folder").desired_width(220.0));
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Browse").clicked() {
                ed.files.pick.start(&ed.ctx, |d| d.pick_folder());
            }
            if ui.button("Look").clicked() || enter {
                look_in(ed);
            }
        });
    });
    if let Some(id) = find {
        ed.ask(Ask::Relink(id));
    }
    ed.files.show_missing &= open;
}

fn look_in(ed: &mut Editor) {
    let dir = PathBuf::from(ed.files.folder.trim());
    let n = ed.edit().relink(&dir);
    match n {
        0 => ed.complain("None of them are in this folder"),
        1 => ed.say("Found one file"),
        n => ed.say(format!("Found {n} files")),
    }
}
