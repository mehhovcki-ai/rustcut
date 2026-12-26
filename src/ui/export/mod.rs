mod choice;
mod queue;
mod replace;
mod system;

pub use choice::Choice;
pub use system::*;

use crate::export::{self, Format, Progress, encoder_name, estimate};
use crate::model::{Fps, Kind, Project};
use crate::render::Renderer;
use crate::ui::files::{Pick, clock, name_trouble, videos};
use crate::ui::widgets::{self, big, dropdown, fold, main, slider};
use crate::ui::{Editor, theme};
use choice::{BEST, GOOD, SMALL, Size, exact_fps, quality_words};
use eframe::egui::{self, Align, Color32, ColorImage, DragValue, Layout, RichText, TextEdit, Ui, vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Encoders that work, by format. None while they are being tried out.
type Found = Arc<Mutex<HashMap<Format, Option<Vec<&'static str>>>>>;

struct Run {
    prog: Arc<Progress>,
    sequence: bool,
    start: Instant,
    /// when the first pictures were done, the time left is reckoned from there
    first: Option<(Instant, i64)>,
}

struct Done {
    result: Result<PathBuf, String>,
    took: Duration,
    bytes: u64,
    pictures: Option<i64>,
    note: Option<String>,
}

#[derive(Default)]
pub struct State {
    was_open: bool,
    name: String,
    /// the project the name was made up for
    named: Option<PathBuf>,
    folder: String,
    found: Found,
    run: Option<Run>,
    done: Option<Done>,
    queue: queue::Queue,
    pick: Pick,
    /// whether there is a file with this name, looked up now and then
    exists: Option<(PathBuf, Instant, bool)>,
    /// waits for an answer about the file it would replace
    ask: Option<export::Settings>,
    preset: String,
    /// how many are in the settings file
    presets: usize,
    shot: Shot,
    /// The nonmodal window can outlive an edit, timeline change or newly opened project.
    source: std::sync::Weak<Project>,
    captions: Vec<usize>,
}

/// the picture in the window, drawn apart from the player's
#[derive(Default)]
struct Shot {
    of: Option<(Arc<Project>, i64, Vec<usize>)>,
    tex: Option<egui::TextureHandle>,
    renderer: Option<Renderer>,
    job: Option<Receiver<(Renderer, Option<ColorImage>)>>,
}

impl State {
    pub fn running(&self) -> bool {
        self.run.is_some()
    }
    pub fn stop(&self) {
        if let Some(r) = &self.run {
            r.prog.stop.store(true, Ordering::Relaxed);
        }
    }
    /// 0 to 1 while an export runs
    pub fn progress(&self) -> Option<f32> {
        let p = &self.run.as_ref()?.prog;
        let part = p.done.load(Ordering::Relaxed) as f32 / p.total.load(Ordering::Relaxed).max(1) as f32;
        Some(self.queue.progress(part.clamp(0.0, 1.0)))
    }
}

/// The export window, open while `ed.show_export` is set.
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let mut st = std::mem::take(&mut ed.export);
    follow(ed, &mut st, ctx);
    let mut open = ed.show_export;
    if open {
        refresh(ed, &mut st);
        let title = if st.queue.shown {
            "Export queue"
        } else if st.run.is_some() {
            "Exporting"
        } else {
            "Export"
        };
        widgets::window(ctx, title, "export", &mut open, 720.0, None, |ui| {
            if st.queue.shown {
                queue::show(ed, &mut st, ui);
            } else if st.run.is_some() {
                running(&st, ui);
            } else if st.done.is_some() {
                finished(ed, &mut st, ui);
            } else {
                choose(ed, &mut st, ui);
            }
        });
        replace::show(ed, &mut st, ctx);
        ed.show_export &= open;
        // presets at once, the rest when the window closes
        let presets = ed.settings.export_presets.len();
        if (st.presets != presets || !open)
            && let Err(e) = ed.settings.save()
        {
            ed.complain(e);
        }
        st.presets = presets;
    }
    if st.was_open && !ed.show_export {
        // the result was seen
        st.done = None;
    }
    st.was_open = ed.show_export;
    ed.export = st;
}

fn refresh(ed: &mut Editor, st: &mut State) {
    let source = Arc::downgrade(&ed.p);
    let changed_file = st.named != ed.path;
    if !st.was_open || changed_file || !st.source.ptr_eq(&source) {
        // A track number is meaningful only in the project snapshot it came from.
        if st.was_open && (!st.captions.is_empty() || st.ask.is_some()) {
            ed.say("Timeline changed. Review export settings and choose subtitle tracks again.");
        }
        st.captions.clear();
        st.ask = None;
        st.source = source;
    }
    if st.was_open && !changed_file {
        return;
    }
    st.pick = Pick::default();
    if changed_file {
        st.shot = Shot::default();
    }
    if st.name.is_empty() || st.named != ed.path {
        st.name = ed.path.as_ref().and_then(|p| p.file_stem()).map_or("My video".into(), |s| s.to_string_lossy().into_owned());
        st.named = ed.path.clone();
    }
    let c = &mut ed.settings.export;
    if !c.folder.is_dir() {
        c.folder = videos();
    }
    st.folder = c.folder.to_string_lossy().into_owned();
    st.exists = None;
    st.presets = ed.settings.export_presets.len();
}

/// notice the end of an export, also with the window closed
fn follow(ed: &mut Editor, st: &mut State, ctx: &egui::Context) {
    let Some(r) = &mut st.run else { return };
    ctx.request_repaint_after(Duration::from_millis(150));
    let done = r.prog.done.load(Ordering::Relaxed);
    if r.first.is_none() && done > 0 {
        r.first = Some((Instant::now(), done));
    }
    let Some(result) = r.prog.end.lock().unwrap().take() else { return };
    let took = r.start.elapsed();
    let note = r.prog.note.lock().unwrap().take();
    let stopped = r.prog.stop.load(Ordering::Relaxed);
    let pictures = r.sequence.then(|| r.prog.total.load(Ordering::Relaxed));
    st.run = None;
    st.exists = None;
    let bytes = result.as_ref().ok().and_then(|p| std::fs::metadata(p).ok()).map_or(0, |m| m.len());
    if st.queue.active() {
        queue::completed(ed, st, Done { result, took, bytes, pictures, note }, stopped);
        return;
    }
    match &result {
        Err(e) if e == export::CANCELLED => return ed.say("Export cancelled, nothing was left behind"),
        Err(_) if !ed.show_export => ed.complain("The export did not work. Open Export to see why"),
        Ok(p) if !ed.show_export => {
            ed.say(format!("Exported {}", p.file_name().unwrap_or_default().to_string_lossy()));
            note.iter().for_each(|n| ed.say(n));
        }
        _ => {}
    }
    st.done = Some(Done { result, took, bytes, pictures, note });
}

fn encoders(st: &State, ctx: &egui::Context, format: Format) -> Option<Vec<&'static str>> {
    let mut found = st.found.lock().unwrap();
    if let Some(e) = found.get(&format) {
        return e.clone();
    }
    found.insert(format, None);
    let (all, ctx) = (st.found.clone(), ctx.clone());
    std::thread::spawn(move || {
        let e = export::working(format);
        all.lock().unwrap().insert(format, Some(e));
        ctx.request_repaint();
    });
    None
}

fn target(st: &State, format: Format) -> PathBuf {
    let ext = format.ext();
    let name = st.name.trim();
    if format == Format::PngSequence {
        return PathBuf::from(st.folder.trim()).join(name);
    }
    let name = name.strip_suffix(&format!(".{ext}")).unwrap_or(name);
    PathBuf::from(st.folder.trim()).join(format!("{name}.{ext}"))
}

fn fps_name(f: Fps) -> String {
    let s = format!("{:.3}", f.f64());
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn choose(ed: &mut Editor, st: &mut State, ui: &mut Ui) {
    let p = ed.p.clone();
    let head = ed.head();
    st.queue.review(ui);
    if let Some(path) = st.pick.poll() {
        if path.is_dir() {
            st.folder = path.to_string_lossy().into_owned();
        } else if let Some(d) = path.parent() {
            st.folder = d.to_string_lossy().into_owned();
            st.name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        }
    }
    let known = ed.settings.export.format.video().then(|| encoders(st, ui.ctx(), ed.settings.export.format)).flatten();

    ui.add_space(4.0);
    ui.horizontal_top(|ui| {
        let streams = if ed.settings.export.format.video() { st.captions.as_slice() } else { &[] };
        picture(ed, &mut st.shot, &p, head, streams, ui);
        ui.add_space(10.0);
        ui.vertical(|ui| {
            egui::Grid::new("export").num_columns(2).spacing(vec2(12.0, 10.0)).show(ui, |ui| simple(ed, st, &p, ui));
        });
    });
    ui.add_space(6.0);
    fold(ui, "More", "export", |ui| {
        // the button below has to stay on screen in a small window
        let room = (ui.ctx().content_rect().height() - 420.0).max(100.0);
        egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
            let grid = egui::Grid::new("export more").num_columns(2).spacing(vec2(12.0, 8.0));
            grid.show(ui, |ui| expert(ed, st, &p, known.as_deref(), ui));
        });
    });
    ui.separator();

    let c = ed.settings.export.clone();
    let path = target(st, c.format);
    let mut set = c.settings(&p, head, path.clone());
    if c.format.video() {
        set.captions = st.captions.clone();
        if c.format.professional() {
            set.encoder.clear();
            set.bitrate = None;
        }
    }
    let (from, to) = set.range.unwrap_or((0, p.duration()));
    let secs = p.fps.secs(to.min(p.duration().max(from + 1)) - from).max(0.0);
    let frames = (secs * set.fps.f64()).round() as i64;
    if st.exists.as_ref().is_none_or(|e| e.0 != path || e.1.elapsed() > Duration::from_secs(2)) {
        st.exists = Some((path.clone(), Instant::now(), path.exists()));
    }
    let exists = st.exists.as_ref().is_some_and(|e| e.2);
    let none = c.format.video() && known.as_ref().is_some_and(|k| k.is_empty());
    let sequence = c.format == Format::PngSequence;
    let trouble = if p.duration() == 0 {
        Some("The timeline is empty, there is nothing to export yet.")
    } else if sequence && (st.name.trim().is_empty() || st.name.trim().ends_with('.')) {
        Some("Give the sequence a new folder name that does not end with a dot.")
    } else if sequence && exists {
        Some("This name is taken. Give the sequence a new folder name.")
    } else if st.name.trim().is_empty() {
        Some("Give the video a name.")
    } else if let Some(e) = name_trouble(st.name.trim()) {
        Some(e)
    } else if c.format == Format::DnxHr && (set.w < 256 || set.h < 120) {
        Some("DNxHR needs at least 256 × 120 pixels.")
    } else if none {
        Some("This PC can not write this format. Choose another one under More.")
    } else if secs <= 0.0 {
        Some("The marked range is empty.")
    } else {
        None
    };
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        ui.vertical(|ui| {
            ui.set_width(454.0);
            let what = match c.format {
                Format::H264 => "MP4 video",
                Format::Hevc => "MP4 video, HEVC",
                Format::Av1 => "MP4 video, AV1",
                Format::ProRes => "MOV, ProRes 422",
                Format::ProResAlpha => "MOV, ProRes 4444 with alpha",
                Format::DnxHr => "MOV, DNxHR HQ",
                Format::Gif => "GIF",
                Format::Wav => "WAV sound",
                Format::Mp3 => "MP3 sound",
                Format::Flac => "FLAC sound",
                Format::Png => "Picture of this frame",
                Format::PngSequence => "PNG sequence",
            };
            let long = if c.format == Format::Png { String::new() } else { format!(", {} long", clock(secs)) };
            let part = if c.marked && set.range.is_some() { ", marked range only" } else { "" };
            let subs = match set.captions.len() {
                0 => String::new(),
                1 => ", 1 subtitle track".into(),
                n => format!(", {n} subtitle tracks"),
            };
            ui.label(format!("{what}{long}{part}{subs}, about {}", size_name(estimate(&set, frames))));
            let note = if let Some(t) = trouble {
                RichText::new(t).color(theme::BAD)
            } else if sequence {
                RichText::new(format!("{frames} pictures in a new folder, starting at frame-00000001.png. No sound.")).color(theme::DIM)
            } else if exists {
                RichText::new(format!(
                    "{} already exists. The queue keeps both files.",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ))
                .color(theme::KEY)
            } else if c.format == Format::Gif && secs > 30.0 {
                RichText::new("Long GIFs get huge and need a lot of memory. Better mark a short range.").color(theme::KEY)
            } else {
                RichText::new("The real size depends on what is in the video.").color(theme::DIM)
            };
            ui.label(note);
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let b = widgets::export("Export").min_size(vec2(120.0, 38.0));
            if ui.add_enabled(trouble.is_none(), b).clicked() {
                // look again, the file may be there since a moment ago
                if !sequence && set.path.exists() {
                    st.ask = Some(set);
                } else {
                    begin(ed, st, &p, set);
                }
            } else if ui
                .add_enabled(trouble.is_none(), big("Add to queue").min_size(vec2(116.0, 38.0)))
                .on_hover_text("Keep these settings and add another format or preset. The queue never replaces files.")
                .clicked()
            {
                ed.settings.export.folder = PathBuf::from(st.folder.trim());
                st.queue.add(&p, set);
            }
        });
    });
}

fn begin(ed: &mut Editor, st: &mut State, p: &Arc<Project>, set: export::Settings) {
    ed.settings.export.folder = PathBuf::from(st.folder.trim());
    if let Err(e) = ed.settings.save() {
        ed.complain(e);
    }
    launch(ed, st, p, set);
}

fn launch(ed: &Editor, st: &mut State, p: &Arc<Project>, set: export::Settings) {
    let prog = Arc::new(Progress::default());
    st.run = Some(Run { prog: prog.clone(), start: Instant::now(), first: None, sequence: set.format == Format::PngSequence });
    let (p, gpu, bank) = (p.clone(), ed.renderer.gpu.clone(), ed.bank.clone());
    std::thread::spawn(move || export::run(&p, &set, gpu, &bank, &prog));
}

/// from the names to the edge of the window
const WIDE: f32 = 329.0;

fn simple(ed: &mut Editor, st: &mut State, p: &Project, ui: &mut Ui) {
    ui.weak(if ed.settings.export.format == Format::PngSequence { "New folder" } else { "Name" });
    ui.add(TextEdit::singleline(&mut st.name).desired_width(WIDE));
    ui.end_row();

    ui.weak("Folder");
    ui.allocate_ui_with_layout(vec2(WIDE, theme::ROW), Layout::right_to_left(Align::Center), |ui| {
        if ui.button("Change").clicked() {
            let format = ed.settings.export.format;
            let at = target(st, format);
            st.pick.start(ui.ctx(), move |d| {
                let d = d.set_directory(at.parent().unwrap_or(&at));
                if format == Format::PngSequence {
                    return d.pick_folder();
                }
                let d = d.add_filter(format.ext(), &[format.ext()]);
                d.set_file_name(at.file_name().unwrap_or_default().to_string_lossy()).save_file()
            });
        }
        ui.add(TextEdit::singleline(&mut st.folder).desired_width(f32::INFINITY));
    });
    ui.end_row();

    let c = &mut ed.settings.export;
    if c.format.sound_only() {
        return;
    }
    let shape = (p.w, p.h);
    ui.weak("Resolution");
    let name = |s: Size| {
        let (w, h) = Choice { size: s, ..Default::default() }.size_of(shape);
        match s {
            Size::Project => format!("Same as project, {w} x {h}"),
            Size::Short(2160) => format!("4K, {w} x {h}"),
            Size::Short(s) => format!("{s}p, {w} x {h}"),
            Size::Exact(..) => format!("Own size, {w} x {h}"),
        }
    };
    dropdown("size", WIDE, name(c.size)).show_ui(ui, |ui| {
        for s in [Size::Project, Size::Short(720), Size::Short(1080), Size::Short(1440), Size::Short(2160)] {
            ui.selectable_value(&mut c.size, s, name(s));
        }
    });
    ui.end_row();
    if c.format == Format::Png {
        return;
    }

    ui.weak("Frame rate");
    let name = |f: Option<Fps>| match f {
        None => format!("Same as project, {}", fps_name(p.fps)),
        Some(f) => format!("{} pictures per second", fps_name(f)),
    };
    dropdown("fps", WIDE, name(c.fps)).show_ui(ui, |ui| {
        ui.selectable_value(&mut c.fps, None, name(None));
        for f in [24.0, 25.0, 30.0, 50.0, 60.0].map(exact_fps) {
            ui.selectable_value(&mut c.fps, Some(f), name(Some(f)));
        }
    });
    ui.end_row();
    if !c.format.video() {
        return;
    }
    if c.format.professional() {
        ui.weak("Profile");
        ui.label(match c.format {
            Format::ProRes => "ProRes 422 · 24-bit PCM sound",
            Format::ProResAlpha => "ProRes 4444 · Transparent · 24-bit PCM sound",
            _ => "DNxHR HQ · 24-bit PCM sound",
        })
        .on_hover_text("For editing in another app. Uses the 8-bit SDR picture on the canvas.");
        ui.end_row();
        return;
    }

    ui.weak("Quality");
    let all = [
        (SMALL, "Smaller file", "For sending in a chat"),
        (GOOD, "Recommended", "Looks very good everywhere"),
        (BEST, "Best", "Hard to tell from the original, large file"),
    ];
    let (rect, _) = ui.allocate_exact_size(vec2(WIDE, theme::ROW), egui::Sense::hover());
    if let Some(i) = widgets::choice(ui, rect, &all.map(|(q, name, hint)| (name, hint, !c.by_rate && c.quality == q))) {
        (c.quality, c.by_rate) = (all[i].0, false);
    }
    ui.end_row();
}

fn expert(ed: &mut Editor, st: &mut State, p: &Project, known: Option<&[&'static str]>, ui: &mut Ui) {
    let most = ed.renderer.gpu.device.limits().max_texture_dimension_2d;
    let presets = &mut ed.settings.export_presets;
    let c = &mut ed.settings.export;
    ui.weak("My presets");
    ui.horizontal(|ui| {
        let same = |a: &Choice, b: &Choice| Choice { folder: PathBuf::new(), marked: false, ..a.clone() } == *b;
        let now = presets.iter().find(|x| same(c, x.1)).map(|x| x.0.clone());
        dropdown("preset", 180.0, now.as_deref().unwrap_or("None")).show_ui(ui, |ui| {
            if presets.is_empty() {
                ui.weak("Type a name and save one");
            }
            for (name, x) in presets.iter() {
                if ui.selectable_label(now.as_ref() == Some(name), name).clicked() {
                    *c = Choice { folder: c.folder.clone(), marked: c.marked, ..x.clone() };
                }
            }
        });
        if let Some(name) = now
            && ui.button("Delete").clicked()
        {
            presets.remove(&name);
        }
        ui.add(TextEdit::singleline(&mut st.preset).hint_text("name for a new preset").desired_width(160.0));
        let name = st.preset.trim().to_string();
        if ui.add_enabled(!name.is_empty(), egui::Button::new("Save these settings")).clicked() {
            presets.insert(name, Choice { folder: PathBuf::new(), marked: false, ..c.clone() });
            st.preset.clear();
        }
    });
    ui.end_row();

    ui.weak("Format");
    let name = Format::ALL.iter().find(|f| f.0 == c.format).unwrap().1;
    dropdown("format", 320.0, name).show_ui(ui, |ui| {
        for (f, name, _) in Format::ALL {
            if ui.selectable_value(&mut c.format, f, name).changed() {
                c.encoder.clear();
            }
        }
    });
    ui.end_row();

    if c.format != Format::Png {
        ui.weak("Part");
        ui.horizontal(|ui| {
            ui.radio_value(&mut c.marked, false, format!("Everything, {}", clock(p.fps.secs(p.duration()))));
            let range = p.range;
            let text = range.map_or("Marked range".into(), |(a, b)| {
                format!("Marked range, {} to {}", clock(p.fps.secs(a)), clock(p.fps.secs(b.min(p.duration()))))
            });
            let r = ui.add_enabled(range.is_some(), egui::RadioButton::new(c.marked && range.is_some(), text));
            if r.on_disabled_hover_text("Mark a start and an end in the timeline first").clicked() {
                c.marked = true;
            }
        });
        ui.end_row();
    }

    if !c.format.sound_only() {
        ui.weak("Exact size");
        ui.horizontal(|ui| {
            let (mut w, mut h) = c.size_of((p.w, p.h));
            let a = ui.add(DragValue::new(&mut w).range(16..=most).speed(2)).changed();
            ui.label("x");
            let b = ui.add(DragValue::new(&mut h).range(16..=most).speed(2)).changed();
            if a || b {
                c.size = Size::Exact(w, h);
            }
            if matches!(c.size, Size::Exact(..)) && w * p.h != h * p.w {
                ui.weak("another shape than the project");
            }
        });
        ui.end_row();
    }
    if c.format.video() || matches!(c.format, Format::Gif | Format::PngSequence) {
        ui.weak("Exact frame rate");
        let mut x = c.fps.unwrap_or(p.fps).f64();
        if ui.add(DragValue::new(&mut x).range(1.0..=480.0).speed(0.1).max_decimals(3)).changed() {
            c.fps = Some(exact_fps(x));
        }
        ui.end_row();
    }
    if c.format.video() && !c.format.professional() {
        ui.weak("Set size by");
        ui.horizontal(|ui| {
            ui.radio_value(&mut c.by_rate, false, "Quality");
            ui.radio_value(&mut c.by_rate, true, "Bitrate").on_hover_text("A fixed amount of data per second, when a site asks for it");
        });
        ui.end_row();
        if c.by_rate {
            ui.weak("Bitrate");
            ui.horizontal(|ui| {
                let mut m = c.kbit as f64 / 1000.0;
                if ui.add(DragValue::new(&mut m).range(0.1..=800.0).speed(0.1).suffix(" Mbit/s")).changed() {
                    c.kbit = (m * 1000.0).round() as u32;
                }
                ui.weak("YouTube suggests 8 for 1080p and 45 for 4K");
            });
        } else {
            ui.weak("Exact quality");
            ui.horizontal(|ui| {
                slider(ui, egui::Slider::new(&mut c.quality, 0..=100));
                ui.weak(quality_words(c.quality));
            });
        }
        ui.end_row();
        ui.weak("Encoder");
        let first = known.and_then(|k| k.first());
        // one from another format or another PC does not count
        if known.is_some_and(|k| !k.contains(&c.encoder.as_str())) {
            c.encoder.clear();
        }
        let full = |e: &str| format!("{} ({e})", encoder_name(e));
        let auto = first.map_or("Automatic".into(), |e| format!("Automatic: {}", full(e)));
        let text = if c.encoder.is_empty() { auto.clone() } else { full(&c.encoder) };
        ui.horizontal(|ui| {
            dropdown("encoder", 320.0, text).show_ui(ui, |ui| {
                ui.selectable_value(&mut c.encoder, String::new(), auto);
                for e in known.unwrap_or_default() {
                    ui.selectable_value(&mut c.encoder, e.to_string(), full(e));
                }
            });
            if known.is_none() {
                ui.spinner();
                ui.weak("finding out what this PC can do");
            }
        });
        ui.end_row();
    }
    let text = |t: &crate::model::Track| t.clips.iter().any(|clip| !clip.off && matches!(clip.kind, Kind::Text(_)));
    if c.format.video() && p.tracks.iter().any(text) {
        ui.weak("Subtitles");
        ui.vertical(|ui| {
            ui.label("Players can turn these tracks on and off");
            for (i,t) in p.tracks.iter().enumerate().filter(|(_,t)| text(t)) {
                let mut on = st.captions.contains(&i);
                let name = format!("{} · {}{}",i+1,t.name, if t.hide { " (hidden)" } else { "" });
                if ui.checkbox(&mut on,name).on_hover_text("Move this track’s text into a separate plain subtitle stream. Leave it unchecked to keep visible text in the picture.").changed() {
                    if on {
                        st.captions.push(i);
                    } else {
                        st.captions.retain(|&t| t != i);
                    }
                }
            }
        });
        ui.end_row();
    }
    let marks = p.marks().len();
    if c.format.video() && marks > 0 {
        ui.weak("Chapters");
        ui.checkbox(&mut c.chapters, format!("Make chapters of the {marks} markers"))
            .on_hover_text("Players show them as places to jump to");
        ui.end_row();
    }
    if p.speakers.wide() && (c.format.video() || c.format.sound_only()) && c.format != Format::Mp3 {
        ui.weak("Speakers");
        let wide = p.speakers.names().len();
        ui.horizontal(|ui| {
            ui.radio_value(&mut c.stereo, false, format!("All {wide} of the project"));
            ui.radio_value(&mut c.stereo, true, "Two").on_hover_text("Everything folded down to left and right, plays everywhere");
        });
        ui.end_row();
    }
    if (c.format.video() && !c.format.professional()) || c.format == Format::Mp3 {
        ui.weak("Sound quality");
        dropdown("sound", 140.0, format!("{} kbit/s", c.sound_kbit)).show_ui(ui, |ui| {
            for k in [96, 128, 192, 256, 320] {
                ui.selectable_value(&mut c.sound_kbit, k, format!("{k} kbit/s"));
            }
        });
        ui.end_row();
    }
    queue::stems(ui, st, &ed.p, c);
}

/// the frame at the playhead, as large as fits into 300 x 220
fn picture(ed: &Editor, shot: &mut Shot, p: &Arc<Project>, head: i64, streams: &[usize], ui: &mut Ui) {
    if let Some((r, img)) = shot.job.as_ref().and_then(|j| j.try_recv().ok()) {
        (shot.renderer, shot.job) = (Some(r), None);
        shot.tex = img.map(|i| ui.ctx().load_texture("export picture", i, Default::default()));
    }
    // many videos start black
    let head = if head == 0 { (p.fps.f64() as i64).min(p.duration() / 3) } else { head };
    let head = head.min(p.duration() - 1).max(0);
    let new = shot.of.as_ref().is_none_or(|(q, h, tracks)| !Arc::ptr_eq(q, p) || *h != head || tracks != streams);
    let k = (300.0 / p.w as f32).min(220.0 / p.h as f32);
    let size = vec2(p.w as f32, p.h as f32) * k;
    if new && shot.job.is_none() && ed.rate == 0.0 {
        let px = ((size.x as u32).max(2) * 2, (size.y as u32).max(2) * 2);
        let (tx, rx) = channel();
        let (old, gpu, p, ctx) = (shot.renderer.take(), ed.renderer.gpu.clone(), p.clone(), ui.ctx().clone());
        let bank = ed.bank.clone();
        shot.of = Some((p.clone(), head, streams.to_owned()));
        let streams = streams.to_owned();
        std::thread::spawn(move || {
            let mut p = p;
            if !streams.is_empty() {
                export::captions::separate(Arc::make_mut(&mut p), &streams);
            }
            let mut r = old.unwrap_or_else(|| Renderer::new(gpu.clone()));
            r.sound = bank;
            r.draw(&p, head, px, true);
            let data = r.grab(false).read(&gpu).ok();
            r.pool.close_unused(Duration::ZERO);
            let img = data.map(|d| ColorImage::from_rgba_unmultiplied([px.0 as usize, px.1 as usize], &d));
            let _ = tx.send((r, img));
            ctx.request_repaint();
        });
        shot.job = Some(rx);
    }
    let (rect, _) = ui.allocate_exact_size(vec2(300.0, 220.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, theme::ROUND, theme::BACK);
    if let Some(t) = &shot.tex {
        let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        ui.painter().image(t.id(), egui::Rect::from_center_size(rect.center(), size), uv, Color32::WHITE);
    }
}

fn running(st: &State, ui: &mut Ui) {
    let Some(r) = &st.run else { return };
    let load = |a: &std::sync::atomic::AtomicI64| a.load(Ordering::Relaxed);
    let (done, total) = (load(&r.prog.done), load(&r.prog.total));
    let stage = *r.prog.stage.lock().unwrap();
    let part = (done as f32 / total.max(1) as f32).clamp(0.0, 1.0);
    ui.add_space(10.0);
    ui.label(RichText::new(format!("{:.0}%", (part * 100.0).floor())).font(theme::strong(theme::BIG)));
    ui.add(egui::ProgressBar::new(part).desired_width(720.0).desired_height(8.0).corner_radius(theme::ROUND).fill(theme::accent()));
    ui.add_space(4.0);
    let text = if r.prog.stop.load(Ordering::Relaxed) {
        "Stopping".to_string()
    } else if !stage.is_empty() {
        stage.to_string()
    } else if let Some((since, first)) = r.first.filter(|f| done > f.1 && f.0.elapsed().as_secs_f64() > 1.0) {
        let speed = (done - first) as f64 / since.elapsed().as_secs_f64();
        format!("{} left, {speed:.0} pictures per second", clock((total - done) as f64 / speed))
    } else {
        "Starting".to_string()
    };
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        ui.vertical(|ui| {
            ui.set_width(560.0);
            ui.label(text);
            let enc = r.prog.encoder.lock().unwrap().clone();
            let by = if enc.is_empty() { String::new() } else { format!("Encoder: {}. ", encoder_name(&enc)) };
            ui.weak(format!("{by}You can close this window and go on editing."));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let stop = if st.queue.active() { "Stop queue" } else { "Cancel" };
            if ui
                .add(big(stop).min_size(vec2(120.0, theme::BAR)))
                .on_hover_text("Cancel the current export and leave waiting jobs for later")
                .clicked()
            {
                st.stop();
            }
        });
    });
}

impl Done {
    fn size(&self) -> String {
        self.pictures.map_or_else(|| size_name(self.bytes), |n| format!("{n} pictures"))
    }
}

fn finished(ed: &mut Editor, st: &mut State, ui: &mut Ui) {
    let Some(d) = &st.done else { return };
    let mut back = false;
    ui.add_space(8.0);
    match &d.result {
        Ok(path) => {
            let title = if d.pictures.is_some() { "Your PNG sequence is ready" } else { "Your video is ready" };
            ui.label(RichText::new(title).font(theme::strong(theme::BIG)));
            ui.label(path.display().to_string());
            ui.weak(format!("{}, finished in {}", d.size(), clock(d.took.as_secs_f64())));
            if let Some(n) = &d.note {
                ui.label(n);
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui.add(main("Show in folder").min_size(vec2(160.0, theme::BAR))).clicked() {
                    show_in_folder(path);
                }
                if ui.add(big(if d.pictures.is_some() { "Open folder" } else { "Open file" })).clicked() {
                    open_with_system(path);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    back = ui.add(big("Export again")).clicked();
                });
            });
        }
        Err(e) => {
            let (plain, details) = e.split_once("\n\n").unwrap_or((e, ""));
            ui.label(RichText::new("The export did not work").font(theme::strong(theme::BIG)));
            ui.label(RichText::new(plain).color(theme::BAD));
            if d.pictures.is_none() {
                ui.weak("Nothing was left behind, and an older file with this name is untouched.");
            }
            if !details.is_empty() {
                fold(ui, "Details for a bug report", "bug", |ui| {
                    egui::ScrollArea::both().max_height(160.0).show(ui, |ui| ui.label(details));
                });
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                back = ui.add(main("Back").min_size(vec2(140.0, theme::BAR))).clicked();
                if ui.add(big("Copy the message").min_size(vec2(140.0, theme::BAR))).clicked() {
                    ui.ctx().copy_text(e.clone());
                    ed.toasts.push(("Copied".into(), false, Instant::now()));
                }
            });
        }
    }
    if back {
        st.done = None;
        st.exists = None;
    }
}
