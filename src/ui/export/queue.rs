//! A queue item is the project and export settings as they were when it was added.
//! Jobs share the editor's renderer device and sound cache, one encoder at a time.
use super::{Done, State, launch, running};
use crate::export::{self, Settings};
use crate::model::Project;
use crate::ui::widgets::{big, main};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Button, RichText, Ui, vec2};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Item {
    project: Arc<Project>,
    set: Settings,
    /// Mix this track in isolation. Keep the same snapshot for all the stems until each one starts.
    stem: Option<usize>,
}

#[derive(Default)]
pub(super) struct Queue {
    pub shown: bool,
    waiting: VecDeque<Item>,
    active: Option<PathBuf>,
    finished: Vec<(PathBuf, Done)>,
    /// Ignore results from earlier batches when reporting progress.
    first: usize,
}

impl Queue {
    pub fn add(&mut self, project: &Arc<Project>, mut set: Settings) {
        // A queue can finish hours later, long after an overwrite question would have been answered.
        set.replace = false;
        self.waiting.push_back(Item { project: project.clone(), set, stem: None });
        self.shown = true;
    }

    pub fn review(&mut self, ui: &mut Ui) {
        if self.waiting.is_empty() && self.finished.is_empty() {
            return;
        }
        let count = format!("View queue · {} waiting, {} finished", self.waiting.len(), self.finished.len());
        if ui.button(count).clicked() {
            self.shown = true;
        }
    }

    pub fn progress(&self, part: f32) -> f32 {
        if self.active.is_none() {
            return part;
        }
        let done = self.finished.len() - self.first;
        (done as f32 + part) / (done + 1 + self.waiting.len()) as f32
    }

    pub fn active(&self) -> bool {
        self.active.is_some()
    }
}

/// One file per track with sound in the chosen range, with all gaps intact.
fn stem_tracks(p: &Project, range: Option<(i64, i64)>) -> Vec<usize> {
    let (a, b) = range.unwrap_or((0, p.duration()));
    if a >= b.min(p.duration()) {
        return Vec::new();
    }
    p.tracks
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            let any =
                p.hears(t) && t.clips.iter().any(|c| p.sounds(c) && c.start < b && c.end() + (c.tail() * p.fps.f64()).ceil() as i64 > a);
            any.then_some(i)
        })
        .collect()
}

fn add_stems(queue: &mut Queue, project: &Arc<Project>, set: Settings, tracks: &[usize]) {
    let prefix = set.path.file_stem().unwrap_or_default().to_string_lossy();
    for &i in tracks {
        // Track names come from projects. Use them only as part of a filename.
        let mut name = project.tracks[i].name.chars().take(40).collect::<String>();
        name = name.replace(|c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c), "_");
        let name = name.trim_matches([' ', '.']);
        let suffix = if name.is_empty() { String::new() } else { format!(" {name}") };
        let path = set.path.with_file_name(format!("{prefix} - {:02}{suffix}.wav", i + 1));
        let set = Settings { path, replace: false, ..set.clone() };
        queue.waiting.push_back(Item { project: project.clone(), set, stem: Some(i) });
    }
    queue.shown = !tracks.is_empty();
}

pub(super) fn stems(ui: &mut Ui, st: &mut State, p: &Arc<Project>, c: &mut super::Choice) {
    if !c.format.sound_only() && !c.format.video() {
        return;
    }
    let choice = super::Choice { format: export::Format::Wav, marked: c.marked, stereo: c.stereo, ..Default::default() };
    let set = choice.settings(p, 0, super::target(st, choice.format));
    let tracks = stem_tracks(p, set.range);
    if tracks.is_empty() {
        return;
    }
    ui.weak("Audio stems");
    let ready = !st.name.trim().is_empty() && super::name_trouble(st.name.trim()).is_none();
    let label = format!("Queue WAV stems · {}", tracks.len());
    let tip = "One 48 kHz WAV file per audible track, with the same timing and range. Each plays alone through the mix, with loudness matching off. Ducking and shared effects can differ from the full mix.";
    if ui.add_enabled(ready, Button::new(label)).on_hover_text(tip).on_disabled_hover_text("Choose a valid file name first").clicked() {
        c.folder = PathBuf::from(st.folder.trim());
        add_stems(&mut st.queue, p, set, &tracks);
    }
    ui.end_row();
}

fn next(ed: &Editor, st: &mut State) {
    if let Some(Item { mut project, set, stem }) = st.queue.waiting.pop_front() {
        if let Some(track) = stem {
            let p = Arc::make_mut(&mut project);
            for (i, t) in p.tracks.iter_mut().enumerate() {
                if i != track {
                    t.mute = true;
                }
            }
            // Normalising each file independently would erase their relative levels.
            p.master.match_loudness = false;
        }
        st.queue.active = Some(set.path.clone());
        launch(ed, st, &project, set);
    }
}

fn start(ed: &Editor, st: &mut State) {
    if st.running() {
        return;
    }
    st.queue.first = st.queue.finished.len();
    next(ed, st);
}

/// Called by the normal export poller, also when the window is closed.
pub(super) fn completed(ed: &mut Editor, st: &mut State, done: Done, stopped: bool) {
    let queue = &mut st.queue;
    let Some(path) = queue.active.take() else { return };
    let cancelled = stopped || matches!(&done.result, Err(e) if e == export::CANCELLED);
    queue.finished.push((path, done));
    if cancelled {
        ed.say(format!("Stopped the queue. {} still waiting", queue.waiting.len()));
    } else if queue.waiting.is_empty() {
        let batch = &queue.finished[queue.first..];
        let failed = batch.iter().filter(|(_, job)| job.result.is_err()).count();
        if failed == 0 {
            ed.say(format!("Export queue finished · {} saved", batch.len()));
        } else {
            ed.complain(format!("Queue finished · {failed} of {} failed. Open Export for details", batch.len()));
        }
    } else {
        next(ed, st);
    }
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn label(ui: &mut Ui, text: impl Into<egui::RichText>, width: f32, path: &Path) {
    ui.add_sized(vec2(width, theme::ROW), egui::Label::new(text.into()).truncate().halign(egui::Align::Min))
        .on_hover_text(path.display().to_string());
}

pub(super) fn show(ed: &mut Editor, st: &mut State, ui: &mut Ui) {
    if let Some(path) = &st.queue.active {
        let n = st.queue.finished.len() - st.queue.first + 1;
        label(ui, format!("{n} of {} · {}", n + st.queue.waiting.len(), name(path)), 700.0, path);
        running(st, ui);
    } else {
        ui.weak("Every job keeps its edit and settings. Existing files get a number. A PNG sequence needs a new folder name.");
    }
    ui.separator();
    let queue = &mut st.queue;
    let room = (ui.ctx().content_rect().height() - 320.0).clamp(120.0, 420.0);
    egui::ScrollArea::vertical().max_height(room).auto_shrink([false, true]).show(ui, |ui| {
        let mut change = None;
        for (i, Item { set, .. }) in queue.waiting.iter().enumerate() {
            ui.horizontal(|ui| {
                label(ui, name(&set.path), 270.0, &set.path);
                let kind = export::Format::ALL.iter().find(|f| f.0 == set.format).unwrap().1.split(',').next().unwrap();
                let mut summary = if set.format.sound_only() { kind.to_owned() } else { format!("{kind} · {} × {}", set.w, set.h) };
                if set.format.video() || matches!(set.format, export::Format::Gif | export::Format::PngSequence) {
                    summary.push_str(&format!(" · {} fps", super::fps_name(set.fps)));
                }
                let detail = if set.range.is_some() && set.format != export::Format::Png { " · range" } else { "" };
                label(ui, summary + detail, 216.0, &set.path);
                if ui.add_enabled(i > 0, Button::new("Up")).clicked() {
                    change = Some((i, Some(i - 1)));
                }
                if ui.add_enabled(i + 1 < queue.waiting.len(), Button::new("Down")).clicked() {
                    change = Some((i, Some(i + 1)));
                }
                if ui.button("Remove").clicked() {
                    change = Some((i, None));
                }
            });
        }
        if let Some((i, to)) = change {
            match to {
                Some(to) => queue.waiting.swap(i, to),
                None => {
                    queue.waiting.remove(i);
                }
            }
        }
        if !queue.finished.is_empty() {
            ui.separator();
            for (target, job) in queue.finished.iter().rev() {
                ui.horizontal(|ui| match &job.result {
                    Ok(path) => {
                        label(ui, RichText::new(format!("Saved · {}", name(path))).color(theme::GOOD), 360.0, path);
                        ui.weak(format!("{} · {:.1} s", job.size(), job.took.as_secs_f32()));
                        if ui.button("Show in folder").clicked() {
                            super::show_in_folder(path);
                        }
                    }
                    Err(e) => {
                        let status = if e == export::CANCELLED { "Stopped" } else { "Failed" };
                        label(ui, RichText::new(format!("{status} · {}", name(target))).color(theme::BAD), 250.0, target);
                        ui.add(egui::Label::new(e).truncate()).on_hover_text(e);
                    }
                });
                if let Some(note) = &job.note {
                    ui.weak(note);
                }
            }
        }
    });
    if queue.active.is_none() {
        ui.separator();
        let mut go = false;
        ui.horizontal(|ui| {
            if ui.add(big(if queue.waiting.is_empty() { "Back" } else { "Add another" })).clicked() {
                queue.shown = false;
            }
            if !queue.finished.is_empty() && ui.button("Clear results").on_hover_text("Keep all exported files").clicked() {
                queue.finished.clear();
                queue.first = 0;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let count = queue.waiting.len();
                let title = format!("Start queue · {count}");
                go = ui.add_enabled(count > 0, main(&title).min_size(vec2(160.0, 34.0))).clicked();
            });
        });
        if go {
            start(ed, st);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::Format;
    use crate::media::{
        self,
        tests::{clear, dir},
    };
    use crate::model::{Clip, Kind, TextStyle};
    use crate::render::{Gpu, Renderer};
    use crate::ui::export::{Choice, follow};
    use std::time::{Duration, Instant};

    fn editor() -> Editor {
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        let mut p = Project { w: 160, h: 90, ..Default::default() };
        let id = p.id();
        p.insert(0, Clip::new(id, Kind::Text(TextStyle::default()), 0, 6));
        ed.replace_project(p, None);
        ed
    }

    fn wait(ed: &mut Editor, st: &mut State) {
        let start = Instant::now();
        let ctx = ed.ctx.clone();
        let mut last = 0.0;
        while st.running() {
            assert!(start.elapsed() < Duration::from_secs(90));
            let part = st.progress().unwrap();
            assert!(part >= last && part <= 1.0, "{last} to {part}");
            last = part;
            follow(ed, st, &ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!st.queue.active());
    }

    #[test]
    fn queue_keeps_subtitles_while_live_export_forgets_stale_tracks_and_prompts() {
        use super::super::refresh;
        use crate::model::TrackKind;

        let mut ed = editor();
        let other_track = ed.edit().add_track(TrackKind::Video);
        let other_line = ed.edit().new_line();
        ed.path = Some("First.rustcut".into());
        let mut st = State::default();
        refresh(&mut ed, &mut st);
        st.was_open = true;
        assert_eq!(st.name, "First");
        let mut set = Choice::default().settings(&ed.p, 0, "First.mp4".into());
        set.captions.push(0);
        st.queue.add(&ed.p, set.clone());
        let select = |st: &mut State| {
            st.captions = set.captions.clone();
            st.ask = Some(set.clone());
        };
        select(&mut st);
        refresh(&mut ed, &mut st);
        assert!(st.ask.is_some() && st.captions == [0]);
        ed.edit().tracks.swap(0, other_track);
        refresh(&mut ed, &mut st);
        assert!(st.ask.is_none() && st.captions.is_empty());

        select(&mut st);
        assert!(ed.edit().open_line(other_line));
        refresh(&mut ed, &mut st);
        assert!(st.ask.is_none() && st.captions.is_empty());
        select(&mut st);
        ed.replace_project(Project::default(), Some("Second.rustcut".into()));
        refresh(&mut ed, &mut st);
        assert!(st.ask.is_none() && st.captions.is_empty());
        assert_eq!(st.name, "Second");
        let queued = &st.queue.waiting[0];
        assert_eq!(queued.set.captions, [0]);
        assert_eq!(queued.project.tracks[0].clips.len(), 1);
        assert_eq!(queued.set.path, PathBuf::from("First.mp4"));
    }

    #[test]
    fn queue_renders_each_preset_and_keeps_old_files_even_after_a_failure() {
        let d = dir("queue-presets");
        let out = d.join("movie.mp4");
        std::fs::write(&out, b"keep me").unwrap();
        let mut ed = editor();
        let mut st = State::default();
        for format in [Format::Wav, Format::H264, Format::Png, Format::H264] {
            let choice = Choice { format, encoder: "libx264".into(), ..Default::default() };
            let mut set = choice.settings(&ed.p, 1, out.with_extension(format.ext()));
            set.replace = true;
            st.queue.add(&ed.p, set);
        }
        // Future edits must not change any work that is already queued.
        ed.edit().tracks[0].clips.clear();
        let ctx = ed.ctx.clone();
        crate::ui::theme::apply(&ctx);
        let draw = |ed: &mut Editor, st: &mut State| {
            ctx.run_ui(Default::default(), |ui| {
                ui.set_width(720.0);
                show(ed, st, ui);
            })
            .drop_without_applying_deltas();
        };
        draw(&mut ed, &mut st);
        start(&ed, &mut st);
        draw(&mut ed, &mut st);
        wait(&mut ed, &mut st);
        draw(&mut ed, &mut st);
        assert!(st.queue.waiting.is_empty());
        assert_eq!(st.queue.finished.len(), 4);
        assert!(st.queue.finished[0].1.result.as_ref().unwrap_err().contains("no sound"));
        let saved = st.queue.finished.iter().skip(1).map(|(_, d)| d.result.as_ref().unwrap().clone()).collect::<Vec<_>>();
        assert_eq!(saved, [d.join("movie 2.mp4"), d.join("movie.png"), d.join("movie 3.mp4")]);
        assert_eq!(std::fs::read(&out).unwrap(), b"keep me");
        for path in saved {
            let m = media::probe(&path).unwrap();
            assert_eq!((m.w, m.h), (160, 90));
        }
        clear(&d);
    }

    #[test]
    fn queue_sequence_reports_frames_and_preserves_a_taken_folder() {
        let d = dir("queued-sequence");
        let mut ed = editor();
        let mut st = State { name: "Frames".into(), folder: d.to_string_lossy().to_string(), ..Default::default() };
        let choice = Choice { format: Format::PngSequence, ..Default::default() };
        let path = super::super::target(&st, choice.format);
        assert_eq!(path, d.join("Frames"));
        for _ in 0..2 {
            st.queue.add(&ed.p, choice.settings(&ed.p, 0, path.clone()));
        }
        start(&ed, &mut st);
        wait(&mut ed, &mut st);
        assert_eq!(st.queue.finished.len(), 2);
        let done = &st.queue.finished[0].1;
        assert_eq!(done.result, Ok(path.clone()));
        assert_eq!(done.size(), "6 pictures");
        assert!(st.queue.finished[1].1.result.is_err());
        assert_eq!(std::fs::read_dir(&path).unwrap().count(), 6);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        clear(&d);
    }

    #[test]
    fn stopping_a_queue_keeps_waiting_jobs_for_later() {
        let d = dir("queue-stop");
        let mut ed = editor();
        let mut st = State::default();
        let choice = Choice { format: Format::Png, ..Default::default() };
        for path in ["first.png", "waiting.png"] {
            st.queue.add(&ed.p, choice.settings(&ed.p, 0, d.join(path)));
        }
        start(&ed, &mut st);
        st.stop();
        wait(&mut ed, &mut st);
        assert_eq!(st.queue.waiting.len(), 1);
        assert!(!d.join("waiting.png").exists());
        start(&ed, &mut st);
        wait(&mut ed, &mut st);
        assert!(d.join("waiting.png").exists());
        assert_eq!(st.queue.finished.len(), 2);
        clear(&d);
    }
    #[test]
    fn clicks_add_a_frame_and_start_the_export_queue() {
        let d = dir("queue-clicks");
        let mut ed = editor();
        let ctx = ed.ctx.clone();
        crate::ui::theme::apply(&ctx);
        ed.settings.export.format = Format::Png;
        let mut st = State { name: "still".into(), folder: d.to_string_lossy().to_string(), ..Default::default() };
        let mut draw = |events, find: &str| {
            let mut pos = None;
            let input = egui::RawInput { events, ..Default::default() };
            let output = ctx.run_ui(input, |ui| {
                ui.set_width(720.0);
                if st.queue.shown {
                    show(&mut ed, &mut st, ui);
                } else {
                    crate::ui::export::choose(&mut ed, &mut st, ui);
                }
            });
            for shape in &output.shapes {
                if let egui::Shape::Text(text) = &shape.shape
                    && text.galley.text() == find
                {
                    pos = Some(text.visual_bounding_rect().center());
                }
            }
            output.drop_without_applying_deltas();
            pos
        };
        for label in ["Add to queue", "Start queue · 1"] {
            draw(vec![], "");
            let pos = draw(vec![], label).unwrap_or_else(|| panic!("{label} was not shown"));
            for pressed in [true, false] {
                draw(
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() },
                    ],
                    "",
                );
            }
        }
        assert!(st.running());
        wait(&mut ed, &mut st);
        assert!(d.join("still.png").exists());
        clear(&d);
    }

    #[test]
    fn queue_stems_include_gaps_and_use_one_snapshot() {
        use crate::model::TrackKind;
        use std::process::Stdio;

        let d = dir("stem-queue");
        let mut ed = editor();
        let mut p = Project { w: 320, h: 180, range: Some((6, 24)), ..Default::default() };
        p.master.match_loudness = true;
        let muted = p.add_track(TrackKind::Audio);
        for (i, start, hz) in [(0, 6, 300), (1, 12, 900), (muted, 0, 1500)] {
            let sound = d.join(format!("{i}.wav"));
            media::tests::make(&["-f", "lavfi", "-i", &format!("sine={hz}:r=48000:d=1")], &sound);
            crate::export::tests::put(&mut p, i, &sound, start, if i == muted { 30 } else { 12 }, 0);
        }
        p.tracks[0].name = "Voices".into();
        p.tracks[1].name = "../path\\invalid:*?<>|".into();
        p.tracks[muted].mute = true;
        assert_eq!(stem_tracks(&p, None), [0, 1]);
        assert_eq!(stem_tracks(&p, Some((8, 11))), [0]);
        assert!(stem_tracks(&p, Some((30, 40))).is_empty());
        p.tracks[1].solo = true;
        assert_eq!(stem_tracks(&p, None), [1]);
        p.tracks[1].solo = false;

        ed.replace_project(p.clone(), None);
        let protect = d.join("Mix - 01 Voices.wav");
        std::fs::write(&protect, b"keep it").unwrap();
        let mut st = State { name: "Mix".into(), folder: d.to_string_lossy().to_string(), ..Default::default() };
        let mut c = Choice { marked: true, fps: Some(super::super::exact_fps(24.0)), ..Default::default() };
        let ctx = ed.ctx.clone();
        crate::ui::theme::apply(&ctx);
        let mut draw = |events| {
            let output = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                egui::Grid::new("test stems").show(ui, |ui| stems(ui, &mut st, &ed.p, &mut c));
            });
            let pos = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "Queue WAV stems · 2" => Some(t.visual_bounding_rect().center()),
                _ => None,
            });
            output.drop_without_applying_deltas();
            pos
        };
        draw(vec![]);
        let pos = draw(vec![]).unwrap();
        for pressed in [true, false] {
            draw(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() },
            ]);
        }
        assert!(st.queue.shown);
        assert_eq!(st.queue.waiting.len(), 2);
        for job in &st.queue.waiting {
            assert!(Arc::ptr_eq(&ed.p, &job.project));
            assert_eq!(job.set.path.parent(), Some(d.as_path()));
            assert!(super::super::name_trouble(&name(&job.set.path)).is_none());
            assert_eq!(job.set.format, Format::Wav);
            assert_eq!(job.set.range, p.range);
            assert_eq!(job.set.fps, p.fps);
            assert!(!job.set.replace);
        }
        start(&ed, &mut st);
        wait(&mut ed, &mut st);
        assert_eq!(*ed.p, p);
        assert_eq!(std::fs::read(&protect).unwrap(), b"keep it");
        assert_eq!(st.queue.finished.len(), 2);
        for (i, (_, done)) in st.queue.finished.iter().enumerate() {
            let out = done.result.as_ref().unwrap();
            let mut decode = media::ffmpeg();
            media::open(&mut decode, out);
            let bytes = decode.args(["-ac", "1", "-f", "s16le", "-"]).stdout(Stdio::piped()).output().unwrap().stdout;
            let pcm: Vec<_> = bytes.chunks_exact(2).map(|p| i16::from_le_bytes([p[0], p[1]])).collect();
            assert_eq!(pcm.len(), 28800);
            let crossings = pcm[12000..16800].windows(2).filter(|s| s[0] <= 0 && s[1] > 0).count();
            assert!(crossings.abs_diff([30, 90][i]) <= 1, "stem {i} has {crossings} upward crossings");
            let silence = if i == 0 { &pcm[20000..] } else { &pcm[..8000] };
            assert!(silence.iter().all(|&s| s.unsigned_abs() < 5));
        }
        clear(&d);
    }
}
