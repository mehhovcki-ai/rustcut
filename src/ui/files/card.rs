use super::Pick;
use crate::media::card::{self, Report};
use crate::ui::widgets::{big, main, modal};
use crate::ui::{Editor, Msg, theme};
use eframe::egui::{self, Align, Layout, TextEdit, Ui};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Dialog {
    from: String,
    to: String,
    source: Pick,
    destination: Pick,
    job: Option<Arc<Job>>,
    trouble: String,
    report: Option<Report>,
}

#[derive(Default)]
struct Job {
    stop: AtomicBool,
    progress: Mutex<String>,
}

impl Editor {
    pub fn copy_card(&mut self) {
        self.files.card.get_or_insert_with(Dialog::default);
    }
}

impl Dialog {
    pub(super) fn running(&self) -> bool {
        self.job.is_some()
    }

    fn start(&mut self, ed: &Editor) {
        let (from, to) = (PathBuf::from(&self.from), PathBuf::from(&self.to));
        let job = Arc::new(Job::default());
        self.job = Some(job.clone());
        self.trouble.clear();
        let session = ed.import_session();
        ed.spawn(move || {
            let result = card::copy(&from, &to, &job.stop, |p| {
                let what = if p.checking { "Checking" } else { "Copying" };
                let percent = p.bytes as f64 / p.size as f64 * 100.0;
                *job.progress.lock().unwrap() = format!("{what} {} of {}  ·  {percent:.0}%\n{}", p.index, p.count, p.file.display());
            });
            Msg::Do(Box::new(move |ed| {
                let Some(dialog) = &mut ed.files.card else { return };
                if !dialog.job.as_ref().is_some_and(|j| Arc::ptr_eq(j, &job)) {
                    return;
                }
                dialog.job = None;
                match result {
                    Err(e) => dialog.trouble = e,
                    Ok(report) => {
                        let paths = report.verified.iter().map(|(path, _)| path.clone()).collect();
                        dialog.report = Some(report);
                        if session.strong_count() == 0 {
                            dialog.trouble = "Project changed. Copies are on disk and were not added to this project.".into();
                        } else {
                            ed.import(paths, None);
                        }
                    }
                }
            }))
        });
    }
}

fn folder(ui: &mut Ui, label: &'static str, path: &mut String, pick: &mut Pick) {
    if let Some(chosen) = pick.poll() {
        *path = chosen.to_string_lossy().into_owned();
    }
    ui.weak(label);
    ui.add(TextEdit::singleline(path).desired_width(295.0));
    if ui.button("Browse").clicked() {
        let at = path.clone();
        pick.start(ui.ctx(), move |d| if at.is_empty() { d } else { d.set_directory(at) }.set_title(label).pick_folder());
    }
    ui.end_row();
}

pub(super) fn show(ed: &mut Editor, ctx: &egui::Context) {
    let Some(mut d) = ed.files.card.take() else { return };
    let mut close = false;
    let r = modal(ctx, "card import", 460.0, |ui| {
        ui.heading("Copy from camera card");
        ui.add_space(6.0);
        if let Some(job) = &d.job {
            let progress = job.progress.lock().unwrap();
            ui.label(if progress.is_empty() { "Looking for media…" } else { &progress });
            ui.weak("Keep the card connected. Stopping keeps all verified copies.");
            let stopping = job.stop.load(Ordering::Relaxed);
            if ui.add_enabled(!stopping, big(if stopping { "Stopping…" } else { "Stop" })).clicked() {
                job.stop.store(true, Ordering::Relaxed);
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if let Some(report) = &d.report {
            if !d.trouble.is_empty() {
                ui.weak(&d.trouble);
            } else if report.stopped {
                ui.label("Copy stopped. Only verified copies will be imported.");
            }
            ui.label(format!("{} verified with CRC32  ·  {} errors", report.verified.len(), report.errors.len()));
            egui::ScrollArea::vertical().max_height(190.0).show(ui, |ui| {
                for e in &report.errors {
                    ui.colored_label(theme::BAD, e);
                }
                for (path, crc) in &report.verified {
                    ui.label(format!("{crc:08x}   {}", path.display()));
                }
            });
            ui.separator();
            close = ui.add(main("Done")).clicked();
        } else {
            ui.label("Copy media and its folders, check each copy with CRC32, then add it to Media. Originals and existing files stay untouched.");
            ui.add_space(8.0);
            egui::Grid::new("card folders").num_columns(3).show(ui, |ui| {
                folder(ui, "Card folder", &mut d.from, &mut d.source);
                folder(ui, "Copy to", &mut d.to, &mut d.destination);
            });
            if !d.trouble.is_empty() {
                ui.colored_label(theme::BAD, &d.trouble);
            }
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ready = !d.from.trim().is_empty() && !d.to.trim().is_empty();
                if ui.add_enabled(ready, main("Copy and import")).clicked() {
                    d.start(ed);
                }
                close = ui.add(big("Cancel")).clicked();
            });
        }
    });
    if d.running() || !(close || r.should_close()) {
        ed.files.card = Some(d);
    }
}

#[test]
fn card_command_imports_only_the_verified_destination() {
    use crate::media::tests::{clear, dir, make};
    use crate::render::{Gpu, Renderer};
    use crate::ui::Action;
    use std::fs;
    use std::time::Instant;

    let root = dir("card-ui");
    let (from, to) = (root.join("card"), root.join("copies"));
    fs::create_dir(&from).unwrap();
    fs::create_dir(&to).unwrap();
    make(&["-f", "lavfi", "-i", "anullsrc=r=48000:d=0.25"], &from.join("sound.wav"));
    fs::write(from.join("conflict.wav"), "on the card").unwrap();
    fs::write(to.join("conflict.wav"), "already copied").unwrap();

    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.act(Action::CopyCard);
    let mut dialog = ed.files.card.take().unwrap();
    dialog.from = from.display().to_string();
    dialog.to = to.display().to_string();
    dialog.start(&ed);
    ed.files.card = Some(dialog);
    let start = Instant::now();
    while ed.files.card.as_ref().unwrap().running() || ed.importing > 0 {
        assert!(start.elapsed() < Duration::from_secs(60), "card import timed out");
        ed.tick();
        std::thread::sleep(Duration::from_millis(10));
    }
    let report = ed.files.card.as_ref().unwrap().report.as_ref().unwrap();
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.verified.len(), 1);
    assert_eq!(ed.p.media.len(), 1);
    assert_eq!(ed.p.media[0].path, to.canonicalize().unwrap().join("sound.wav"));
    assert_eq!(fs::read(from.join("sound.wav")).unwrap(), fs::read(&ed.p.media[0].path).unwrap());
    assert_eq!(fs::read(to.join("conflict.wav")).unwrap(), b"already copied");

    // Even if a draft replaces the project before the copy result is processed, keep the copies
    // and do not send them to the new project's library.
    let another = root.join("other");
    fs::create_dir(&another).unwrap();
    let mut dialog = Dialog { from: from.display().to_string(), to: another.display().to_string(), ..Default::default() };
    dialog.start(&ed);
    ed.files.card = Some(dialog);
    ed.replace_project(Default::default(), None);
    let start = Instant::now();
    while ed.files.card.as_ref().unwrap().running() {
        assert!(start.elapsed() < Duration::from_secs(60), "second copy timed out");
        ed.tick();
        std::thread::sleep(Duration::from_millis(10));
    }
    let dialog = ed.files.card.as_ref().unwrap();
    assert!(dialog.trouble.contains("Project changed"));
    assert!(another.join("sound.wav").is_file());
    assert!(ed.p.media.is_empty() && ed.importing == 0);
    clear(&root);
}
