mod choice;
mod queue;
mod replace;
mod system;

pub use choice::Choice;
pub use system::*;

use crate::audio::{By, stems};
use crate::export::{self, Format, PROFILES, Progress, encoder_name, estimate};
use crate::lock::Mutex;
use crate::model::{Fps, Project, credit_text};
use crate::render::Renderer;
use crate::ui::files::{Pick, clock, name_trouble, videos};
use crate::ui::widgets::{self, big, dropdown, fold, main, slider};
use crate::ui::{Editor, theme};
use choice::{BEST, GOOD, SMALL, Size, exact_fps, quality_words};
use eframe::egui::{self, Align, Color32, ColorImage, DragValue, Layout, RichText, TextEdit, Ui, vec2};
use queue::{Job, begin, follow};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// Encoders that work, by format. None while they are being tried out.
type Found = Arc<Mutex<HashMap<Format, Option<Vec<&'static str>>>>>;

struct Run {
    prog: Arc<Progress>,
    start: Instant,
    /// when the first pictures were done, the time left is reckoned from there
    first: Option<(Instant, i64)>,
}

/// how an export ended
struct Done {
    result: Result<PathBuf, String>,
    took: Duration,
    bytes: u64,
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
    /// Finished ones, the one that runs, then those that wait. Forgotten when the window closes after the last one.
    jobs: Vec<Job>,
    /// one more is being set up while others are on their way
    more: bool,
    /// they want to leave as soon as everything is written
    then_close: bool,
    pick: Pick,
    /// whether there is a file with this name, and a folder for it, looked up now and then
    exists: Option<(PathBuf, Instant, bool, bool)>,
    /// waits for an answer about the file it would replace
    ask: Option<export::Settings>,
    preset: String,
    /// how many are in the settings file
    presets: usize,
    shot: Shot,
    /// captions that become a track to switch on and off instead of a part of the picture
    apart: BTreeSet<String>,
    /// the project without them, for which project and which of them
    bare: Option<(Arc<Project>, BTreeSet<String>, Arc<Project>)>,
    /// only the timeline that is open and not the main one around it
    inner: bool,
    /// the project it was, how that looks from the main timeline, and where the playhead was there
    main: Option<(Arc<Project>, Arc<Project>, i64)>,
}

/// the picture in the window, drawn apart from the player's
#[derive(Default)]
struct Shot {
    of: Option<(Arc<Project>, i64)>,
    tex: Option<egui::TextureHandle>,
    renderer: Option<Renderer>,
    job: Option<Receiver<(Renderer, Option<ColorImage>)>>,
}

impl State {
    pub fn running(&self) -> bool {
        self.run.is_some()
    }
    /// 0 to 1 while an export runs
    pub fn progress(&self) -> Option<f32> {
        let p = &self.run.as_ref()?.prog;
        Some(p.done.load(Ordering::Relaxed) as f32 / p.total.load(Ordering::Relaxed).max(1) as f32)
    }
}

/// The export window, open while `ed.show_export` is set.
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let mut st = std::mem::take(&mut ed.export);
    follow(ed, &mut st, ctx);
    let mut open = ed.show_export;
    if open {
        if !st.was_open {
            opened(ed, &mut st);
        }
        let on = st.run.is_some() && !st.more;
        widgets::window(
            ctx,
            &if on { st.heading() } else { t!("Export").into() },
            "export",
            &mut open,
            720.0 + 80.0 * (crate::lang::now().room - 1.0),
            None,
            |ui| {
                if on {
                    if running(&st, ui) {
                        st.cancel();
                    }
                    queue::below(ed, &mut st, ui);
                } else if st.jobs.is_empty() || st.more {
                    choose(ed, &mut st, ui);
                } else if st.jobs.len() > 1 {
                    queue::finished(ed, &mut st, ui);
                } else {
                    finished(ed, &mut st, ui);
                }
            },
        );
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
    if st.was_open && !ed.show_export && st.run.is_none() {
        // the results were seen
        st.jobs.clear();
    }
    st.was_open = ed.show_export;
    ed.export = st;
}

fn opened(ed: &mut Editor, st: &mut State) {
    if st.name.is_empty() || st.named != ed.path {
        st.name = ed.path.as_ref().and_then(|p| p.file_stem()).map_or(t!("My video").into(), |s| s.to_string_lossy().into_owned());
        st.named = ed.path.clone();
        st.apart.clear();
    }
    let c = &mut ed.settings.export;
    if !c.folder.is_dir() {
        c.folder = videos();
    }
    st.folder = c.folder.to_string_lossy().into_owned();
    st.exists = None;
    st.more = false;
    st.presets = ed.settings.export_presets.len();
    // whoever is inside of a compound clip still means the video, a timeline that lies nowhere is one of its own
    st.inner = ed.p.uses(ed.p.open) == 0;
    st.main = None;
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

fn target(st: &State, c: &Choice, p: &Project) -> PathBuf {
    c.target(p, Path::new(st.folder.trim()), st.name.trim())
}

fn fps_name(f: Fps) -> String {
    let s = tf!("{:.3}", f.f64());
    s.trim_end_matches('0').trim_end_matches(['.', ',']).to_string()
}

/// the kind of file in words
fn what(p: &Project, set: &export::Settings) -> String {
    if set.format == Format::Frames {
        return t!("PNG pictures in a new folder").into();
    }
    if let Some(q) = set.format.profile(&set.profile) {
        return tf!("MOV video, {} {}", if set.format == Format::ProRes { t!("ProRes") } else { t!("DNxHR") }, q.name);
    }
    if set.folder() {
        return tf!("{} {} files in a new folder", files(p, set), set.format.ext().to_uppercase());
    }
    let mkv = set.path.extension().is_some_and(|e| e == "mkv");
    match set.format {
        Format::H264 if mkv => t!("MKV video"),
        Format::Hevc if mkv => t!("MKV video, HEVC"),
        Format::Av1 if mkv => t!("MKV video, AV1"),
        Format::H264 => t!("MP4 video"),
        Format::Hevc => t!("MP4 video, HEVC"),
        Format::Av1 => t!("MP4 video, AV1"),
        Format::Gif => "GIF",
        Format::Wav => t!("WAV sound"),
        Format::Mp3 => t!("MP3 sound"),
        Format::Flac => t!("FLAC sound"),
        Format::Png => t!("Picture of this frame"),
        Format::Frames | Format::ProRes | Format::Dnxhr => "",
    }
    .into()
}

/// how many files it makes
fn files(p: &Project, set: &export::Settings) -> usize {
    let by = set.stems.filter(|_| set.folder() && set.format.sound_only());
    by.map_or(1, |by| stems(p.ended().as_ref().unwrap_or(p), by).len())
}

/// one export in a few words, to tell those in the list apart
fn summary(p: &Project, set: &export::Settings) -> String {
    let size = if set.format.sound_only() { String::new() } else { tf!(", {} x {}", set.w, set.h) };
    let (from, to) = p.part(set.range);
    let long = if set.format == Format::Png { String::new() } else { tf!(", {} long", clock(p.fps.secs(to - from))) };
    format!("{}{size}{long}", what(p, set))
}

fn choose(ed: &mut Editor, st: &mut State, ui: &mut Ui) {
    let (mut p, mut head) = (ed.p.clone(), ed.head());
    if let Some(main) = ed.way().first().filter(|m| !st.inner && **m != p.open) {
        let (now, around, at) = st.main.take().filter(|m| Arc::ptr_eq(&m.0, &p)).unwrap_or_else(|| {
            let (q, at) = ed.seen_from(*main);
            (p.clone(), Arc::new(q), at)
        });
        st.main = Some((now, around.clone(), at));
        (p, head) = (around, at);
    }
    if let Some(path) = st.pick.poll() {
        let folder = path.is_dir();
        if let Some(d) = if folder { Some(&*path) } else { path.parent() } {
            st.folder = d.to_string_lossy().into_owned();
        }
        if !folder {
            st.name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        }
    }
    queue::above(st, ui);
    let known = ed.settings.export.format.video().then(|| encoders(st, ui.ctx(), ed.settings.export.format)).flatten();

    ui.add_space(4.0);
    ui.horizontal_top(|ui| {
        // with large texts in a small window only the settings fit
        if ui.available_width() > 700.0 {
            // without the captions that are not in it
            let bare = st.bare.take().filter(|b| Arc::ptr_eq(&b.0, &p) && b.1 == st.apart).unwrap_or_else(|| {
                let mut q = (*p).clone();
                q.hide_captions(&st.apart.iter().cloned().collect::<Vec<_>>());
                (p.clone(), st.apart.clone(), Arc::new(q))
            });
            picture(ed, &mut st.shot, if st.apart.is_empty() { &p } else { &bare.2 }, head, ui);
            st.bare = Some(bare);
            ui.add_space(10.0);
        }
        ui.vertical(|ui| {
            egui::Grid::new("export").num_columns(2).spacing(vec2(12.0, 10.0)).show(ui, |ui| simple(ed, st, &p, ui));
        });
    });
    ui.add_space(6.0);
    fold(ui, "More", "export", |ui| {
        // the button below has to stay on screen in a small window
        let room = (ui.ctx().content_rect().height() - 390.0).max(120.0);
        egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
            let grid = egui::Grid::new("export more").num_columns(2).spacing(vec2(12.0, 8.0));
            grid.show(ui, |ui| expert(ed, st, &p, known.as_deref(), ui));
        });
    });
    ui.separator();

    let c = ed.settings.export.clone();
    let path = target(st, &c, &p);
    let mut set = c.settings(&p, head, path.clone());
    set.captions = p.caption_names().into_iter().map(|n| n.0).filter(|n| st.apart.contains(n)).collect();
    let (from, to) = p.part(set.range);
    let secs = p.fps.secs(if c.format == Format::Png { 1 } else { to - from }).max(0.0);
    let frames = (secs * set.fps.f64()).round() as i64;
    if st.exists.as_ref().is_none_or(|e| e.0 != path || e.1.elapsed() > Duration::from_secs(2)) {
        st.exists = Some((path.clone(), Instant::now(), path.exists(), path.parent().is_some_and(|d| d.is_dir())));
    }
    let (exists, folder) = st.exists.as_ref().map_or((false, true), |e| (e.2, e.3));
    let none = c.format.video() && known.as_ref().is_some_and(|k| k.is_empty());
    let trouble = if p.duration() == 0 {
        Some(t!("The timeline is empty, there is nothing to export yet."))
    } else if st.name.trim().is_empty() {
        Some(t!("Give the video a name."))
    } else if let Some(e) = name_trouble(st.name.trim()) {
        Some(e)
    } else if !folder {
        Some(t!("There is no folder with this name. Change shows the ones there are."))
    } else if c.format == Format::Dnxhr && (set.w < 256 || set.h < 120) {
        Some(t!("DNxHR has to be at least 256 x 120. ProRes takes smaller pictures."))
    } else if none {
        Some(t!("This computer can not write this format. Choose another one under More."))
    } else if secs <= 0.0 {
        Some(t!("The marked range is empty."))
    } else {
        None
    };
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width() - 180.0);
            let what = what(&p, &set);
            let long = if c.format == Format::Png { String::new() } else { tf!(", {} long", clock(secs)) };
            let part = if c.marked && set.range.is_some() { t!(", marked range only") } else { "" };
            let what = format!("{what}{long}{part}");
            ui.label(tf!("{what}, about {}", size_name(estimate(&set, frames) * files(&p, &set) as u64)));
            let note = if let Some(t) = trouble {
                RichText::new(t).color(theme::BAD)
            } else if let Some(free) = (st.waits_for(&path) || exists && set.folder()).then(|| st.free(&set)).flatten() {
                RichText::new(tf!("This name is taken, so this export becomes {}.", queue::name(&free))).color(theme::KEY)
            } else if exists {
                RichText::new(tf!(
                    "{} is already there. You will be asked what to do with it.",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ))
                .color(theme::KEY)
            } else if c.format == Format::Gif && secs > 30.0 {
                RichText::new(t!("Long GIFs get huge and need a lot of memory. Better mark a short range.")).color(theme::KEY)
            } else if set.folder() {
                RichText::new(tf!("The folder will be called {}.", queue::name(&path))).color(theme::DIM)
            } else {
                RichText::new(t!("The real size depends on what is in the video.")).color(theme::DIM)
            };
            ui.label(note);
            if trouble.is_none() && set.range.is_none() {
                open_slots(&p, ui);
                rest_of_the_sound(ed, &p, ui);
            }
            if !matches!(c.format, Format::Gif | Format::Frames | Format::Png) {
                credits(ed, &p, ui);
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let b = widgets::export("Export").min_size(vec2(160.0, 38.0));
            let r = ui.add_enabled(trouble.is_none(), b);
            crate::ui::tutorial::spot(ui, "export_now", r.rect);
            if r.clicked() {
                // look again, the file may be there since a moment ago
                if st.waits_for(&set.path) || set.folder() && set.path.exists() {
                    set.path = st.free(&set).unwrap_or(set.path);
                    begin(ed, st, &p, set);
                } else if set.path.exists() {
                    st.ask = Some(set);
                } else {
                    begin(ed, st, &p, set);
                }
            }
        });
    });
}

/// How much longer the sound is than the pictures, when there is a difference that one would notice.
fn sound_left(p: &Project) -> Option<i64> {
    let (picture, sound) = p.ends();
    (picture > 0 && p.fps.secs(sound - picture) > 0.1).then_some(sound - picture)
}

/// Where the video ends when the music is longer. Nobody is asked when it is not, or when an end is marked.
fn ending(ed: &mut Editor, p: &Project, ui: &mut Ui) {
    let c = &ed.settings.export;
    let marked = c.format == Format::Png || c.marked && p.range.is_some();
    if marked || sound_left(p).is_none() || p.lies_inside() {
        return;
    }
    ui.weak(t!("Ends with"));
    let (rect, _) = ui.allocate_exact_size(vec2(WIDE, theme::ROW), egui::Sense::hover());
    let all = [
        (t!("The last picture"), t!("Music that is longer fades out in the last second"), !p.sound_end),
        (t!("The last sound"), t!("All of the music, the picture is black until it is over"), p.sound_end),
    ];
    if let Some(i) = widgets::choice(ui, rect, &all) {
        ed.edit().sound_end = i == 1;
    }
    ui.end_row();
}

/// one line about what happens to it
fn rest_of_the_sound(ed: &mut Editor, p: &Project, ui: &mut Ui) {
    let (format, Some(left)) = (ed.settings.export.format, sound_left(p)) else { return };
    let long = widgets::length(p.fps.secs(left));
    if p.duration() == p.ends().0 {
        if !matches!(format, Format::Gif | Format::Frames) {
            ui.weak(tf!("The sound is {long} longer than the video and fades out with the last picture."));
        }
        return;
    }
    let black = if format.sound_only() {
        t!("The sound goes on for {} after the last picture.")
    } else {
        t!("The last {} are black, until the sound is over.")
    };
    ui.label(RichText::new(black.replace("{}", &long)).color(theme::KEY));
    // A compound clip is as long as all that is in it. From inside of one the timeline around it is not the one that is open.
    if p.lies_inside()
        && p.open == ed.p.open
        && ui.button(t!("End the music with the video")).on_hover_text(t!("It fades out in the last second")).clicked()
    {
        ed.edit().end_sound(p.ends().0);
    }
}

/// one line when a template still has slots without a picture of one's own
fn open_slots(p: &Project, ui: &mut Ui) {
    let text = match p.openings().iter().filter(|c| c.is_open()).count() {
        0 => return,
        1 => t!("1 slot of the template is still empty, its number would be in the video.").into(),
        n => tf!("{n} slots of the template are still empty, their numbers would be in the video."),
    };
    ui.label(RichText::new(text).color(theme::KEY));
}

/// one line when somebody has to be named for a sound, or did not allow to earn money with it
fn credits(ed: &mut Editor, p: &Project, ui: &mut Ui) {
    let all = p.credits(p.open);
    if all.is_empty() {
        return;
    }
    let free = all.iter().filter(|c| !c.licence.sells()).count();
    let mut text = if all.len() == 1 { t!("1 sound needs credit").into() } else { tf!("{n} sounds need credit", n = all.len()) };
    if free == 1 {
        text += t!(", 1 may not be where money is earned");
    } else if free > 1 {
        text += &tf!(", {} may not be where money is earned", free);
    }
    text.push('.');
    let copy = credit_text(&all);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(text).color(if free > 0 { theme::KEY } else { theme::DIM }));
        if ui.button(t!("Copy credits")).clicked() {
            ui.ctx().copy_text(copy);
            ed.say("Copied, paste it into the description of your video");
        }
    });
}

/// from the names to the edge of the window
const WIDE: f32 = 329.0;

fn simple(ed: &mut Editor, st: &mut State, p: &Project, ui: &mut Ui) {
    ui.weak(t!("Name"));
    ui.add(TextEdit::singleline(&mut st.name).desired_width(WIDE));
    ui.end_row();

    let way = ed.way();
    if let [main, .., here] = way[..] {
        ui.weak(t!("Timeline"));
        ui.horizontal(|ui| {
            for (id, inner) in [(main, false), (here, true)] {
                let name = ed.p.media(id).map_or("".into(), |m| m.shown());
                ui.selectable_value(&mut st.inner, inner, name);
            }
        });
        ui.end_row();
    }

    ui.weak(t!("Folder"));
    ui.allocate_ui_with_layout(vec2(WIDE, theme::ROW), Layout::right_to_left(Align::Center), |ui| {
        if ui.button(t!("Change")).clicked() {
            let ext = ed.settings.export.ext();
            let at = target(st, &ed.settings.export, p);
            st.pick.start(ui.ctx(), move |d| {
                let d = d.set_directory(at.parent().unwrap_or(&at));
                if at.extension().is_none_or(|e| e != ext) {
                    return d.pick_folder();
                }
                let d = d.add_filter(ext, &[ext]);
                d.set_file_name(at.file_name().unwrap_or_default().to_string_lossy()).save_file()
            });
        }
        ui.add(TextEdit::singleline(&mut st.folder).desired_width(f32::INFINITY));
    });
    ui.end_row();

    ending(ed, p, ui);
    let c = &mut ed.settings.export;
    if c.format.sound_only() {
        if c.format != Format::Mp3 {
            parts(c, p, ui);
        }
        return;
    }
    let shape = (p.w, p.h);
    ui.weak(t!("Resolution"));
    let name = |s: Size| {
        let (w, h) = Choice { size: s, ..Default::default() }.size_of(shape);
        match s {
            Size::Project => tf!("Same as project, {w} x {h}"),
            Size::Short(2160) => tf!("4K, {w} x {h}"),
            Size::Short(s) => tf!("{s}p, {w} x {h}"),
            Size::Exact(..) => tf!("Own size, {w} x {h}"),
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

    ui.weak(t!("Frame rate"));
    let name = |f: Option<Fps>| match f {
        None => tf!("Same as project, {}", fps_name(p.fps)),
        Some(f) => tf!("{} pictures per second", fps_name(f)),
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

    ui.weak(t!("Quality"));
    if let Some(now) = c.format.profile(&c.profile) {
        let all: Vec<_> = PROFILES.iter().filter(|q| q.format == c.format).collect();
        let (rect, _) = ui.allocate_exact_size(vec2(WIDE, theme::ROW), egui::Sense::hover());
        if let Some(i) = widgets::choice(ui, rect, &all.iter().map(|q| (q.name, q.hint, q.key == now.key)).collect::<Vec<_>>()) {
            c.profile = all[i].key.into();
        }
        ui.end_row();
        ui.label("");
        ui.add(egui::Label::new(RichText::new(format!("{}.", t!(now.hint))).weak()).wrap());
        ui.end_row();
        captions(st, p, ui);
        return;
    }
    let all = [
        (SMALL, t!("Smaller file"), t!("For sending in a chat")),
        (GOOD, t!("Recommended"), t!("Looks very good everywhere")),
        (BEST, t!("Best"), t!("Hard to tell from the original, large file")),
    ];
    let (rect, _) = ui.allocate_exact_size(vec2(WIDE, theme::ROW), egui::Sense::hover());
    if let Some(i) = widgets::choice(ui, rect, &all.map(|(q, name, hint)| (name, hint, !c.by_rate && c.quality == q))) {
        (c.quality, c.by_rate) = (all[i].0, false);
    }
    ui.end_row();
    captions(st, p, ui);
}

/// The sound in one file or in several.
fn parts(c: &mut Choice, p: &Project, ui: &mut Ui) {
    let some = |by| stems(p, by).len() > 1;
    let (tracks, groups) = (some(By::Track), some(By::Group) && !p.buses.is_empty());
    if !tracks && !groups {
        return;
    }
    let all = [
        (None, true, t!("One mix"), t!("The sound as you hear it")),
        (Some(By::Track), tracks, t!("Each track"), t!("A file for every track that is heard, also through its group")),
        (Some(By::Group), groups, t!("Each group"), t!("A file for every group and shared effect, and for tracks that are in no group")),
    ];
    let all: Vec<_> = all.into_iter().filter(|a| a.1).collect();
    ui.weak(t!("Files"));
    let (rect, _) = ui.allocate_exact_size(vec2(WIDE, theme::ROW), egui::Sense::hover());
    let now = c.stems.filter(|by| if *by == By::Track { tracks } else { groups });
    if let Some(i) = widgets::choice(ui, rect, &all.iter().map(|a| (a.2, a.3, now == a.0)).collect::<Vec<_>>()) {
        c.stems = all[i].0;
    }
    ui.end_row();
    if now.is_some() {
        ui.label("");
        let text = t!("All start together. Effects, faders, ducking and the volume of the master are in them, its limiter is not.");
        ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
        ui.end_row();
    }
}

/// A row for every list of captions, most videos have one or none.
fn captions(st: &mut State, p: &Project, ui: &mut Ui) {
    for (n, (name, _, hidden)) in p.caption_names().into_iter().enumerate() {
        ui.weak(if n == 0 { t!("Captions") } else { "" });
        let on = st.apart.contains(&name);
        let burnt = if hidden {
            (t!("Not in it"), t!("Their track is hidden"))
        } else {
            (t!("In the picture"), t!("Always seen, on every phone and site"))
        };
        let track =
            (t!("To switch on and off"), t!("A track of their own in the file. Players like VLC show it, many sites and phones do not"));
        let now = if on { track.0 } else { burnt.0 }.to_lowercase();
        let text = format!("{}: {now}", widgets::seen(&crate::lang::given(&name)));
        dropdown(("captions", n), WIDE, text).show_ui(ui, |ui| {
            for (is, (word, hint)) in [(false, burnt), (true, track)] {
                if ui.selectable_label(on == is, word).on_hover_text(hint).clicked() {
                    if is {
                        st.apart.insert(name.clone())
                    } else {
                        st.apart.remove(&name)
                    };
                }
            }
        });
        ui.end_row();
    }
}

fn expert(ed: &mut Editor, st: &mut State, p: &Project, known: Option<&[&'static str]>, ui: &mut Ui) {
    let most = ed.renderer.gpu.device.limits().max_texture_dimension_2d;
    let presets = &mut ed.settings.export_presets;
    let c = &mut ed.settings.export;
    ui.weak(t!("My presets"));
    ui.horizontal(|ui| {
        let same = |a: &Choice, b: &Choice| Choice { folder: PathBuf::new(), marked: false, ..a.clone() } == *b;
        let now = presets.iter().find(|x| same(c, x.1)).map(|x| x.0.clone());
        dropdown("preset", 180.0, now.as_deref().unwrap_or(t!("None"))).show_ui(ui, |ui| {
            if presets.is_empty() {
                ui.weak(t!("Type a name and save one"));
            }
            for (name, x) in presets.iter() {
                if ui.selectable_label(now.as_ref() == Some(name), name).clicked() {
                    *c = Choice { folder: c.folder.clone(), marked: c.marked, ..x.clone() };
                }
            }
        });
        if let Some(name) = now
            && ui.button(t!("Delete")).clicked()
        {
            presets.remove(&name);
        }
        ui.add(TextEdit::singleline(&mut st.preset).hint_text(t!("name for a new preset")).desired_width(160.0));
        let name = st.preset.trim().to_string();
        if ui.add_enabled(!name.is_empty(), egui::Button::new(t!("Save these settings"))).clicked() {
            presets.insert(name, Choice { folder: PathBuf::new(), marked: false, ..c.clone() });
            st.preset.clear();
        }
    });
    ui.end_row();

    ui.weak(t!("Format"));
    let name = Format::ALL.iter().find(|f| f.0 == c.format).unwrap().1;
    let name = t!(name);
    dropdown("format", 320.0, name).show_ui(ui, |ui| {
        for (f, name, _) in Format::ALL {
            ui.selectable_value(&mut c.format, f, t!(name));
        }
    });
    ui.end_row();

    // the ones people look at, with a quality and an encoder to choose
    let coded = c.format.video() && !c.format.editing();
    if coded {
        ui.weak(t!("File"));
        ui.horizontal(|ui| {
            ui.radio_value(&mut c.mkv, false, "MP4").on_hover_text(t!("Plays everywhere"));
            ui.radio_value(&mut c.mkv, true, "MKV").on_hover_text(t!("For players on a computer. A file that was cut off still plays"));
        });
        ui.end_row();
    }

    if c.format != Format::Png {
        ui.weak(t!("Part"));
        ui.horizontal(|ui| {
            ui.radio_value(&mut c.marked, false, tf!("Everything, {}", clock(p.fps.secs(p.duration()))));
            let range = p.range;
            let text = range.map_or(t!("Marked range").into(), |(a, b)| {
                tf!("Marked range, {} to {}", clock(p.fps.secs(a)), clock(p.fps.secs(b.min(p.length()))))
            });
            let r = ui.add_enabled(range.is_some(), egui::RadioButton::new(c.marked && range.is_some(), text));
            if r.on_disabled_hover_text(t!("Mark a start and an end in the timeline first")).clicked() {
                c.marked = true;
            }
        });
        ui.end_row();
    }

    if !c.format.sound_only() {
        ui.weak(t!("Exact size"));
        ui.horizontal(|ui| {
            let (mut w, mut h) = c.size_of((p.w, p.h));
            let a = ui.add(DragValue::new(&mut w).range(16..=most).speed(2)).changed();
            ui.label(t!("x"));
            let b = ui.add(DragValue::new(&mut h).range(16..=most).speed(2)).changed();
            if a || b {
                c.size = Size::Exact(w, h);
            }
            if matches!(c.size, Size::Exact(..)) && w * p.h != h * p.w {
                ui.weak(t!("another shape than the project"));
            }
        });
        ui.end_row();
    }
    if c.format.video() || matches!(c.format, Format::Gif | Format::Frames) {
        ui.weak(t!("Exact frame rate"));
        let mut x = c.fps.unwrap_or(p.fps).f64();
        if ui.add(DragValue::new(&mut x).range(1.0..=480.0).speed(0.1).max_decimals(3)).changed() {
            c.fps = Some(exact_fps(x));
        }
        ui.end_row();
    }
    if coded {
        ui.weak(t!("Set size by"));
        ui.horizontal(|ui| {
            ui.radio_value(&mut c.by_rate, false, t!("Quality"));
            ui.radio_value(&mut c.by_rate, true, t!("Bitrate"))
                .on_hover_text(t!("A fixed amount of data per second, when a site asks for it"));
        });
        ui.end_row();
        if c.by_rate {
            ui.weak(t!("Bitrate"));
            ui.horizontal(|ui| {
                let mut m = c.kbit as f64 / 1000.0;
                if ui.add(DragValue::new(&mut m).range(0.1..=800.0).speed(0.1).suffix(t!(" Mbit/s"))).changed() {
                    c.kbit = (m * 1000.0).round() as u32;
                }
                ui.weak(t!("YouTube suggests 8 for 1080p and 45 for 4K"));
            });
        } else {
            ui.weak(t!("Exact quality"));
            ui.horizontal(|ui| {
                slider(ui, egui::Slider::new(&mut c.quality, 0..=100));
                ui.weak(t!(quality_words(c.quality)));
            });
        }
        ui.end_row();
        ui.weak(t!("Encoder"));
        let first = known.and_then(|k| k.first());
        // one from another format or another PC does not count
        if known.is_some_and(|k| !k.contains(&c.encoder.as_str())) {
            c.encoder.clear();
        }
        let full = |e: &str| format!("{} ({e})", t!(encoder_name(e)));
        let auto = first.map_or(t!("Automatic").into(), |e| tf!("Automatic: {}", full(e)));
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
                ui.weak(t!("Finding out what this computer can do"));
            }
        });
        ui.end_row();
    }
    let marks = p.marks().iter().filter(|m| !m.2.found).count() + p.marks_inside().len();
    if c.format.video() && marks > 0 {
        ui.weak(t!("Chapters"));
        ui.checkbox(&mut c.chapters, tf!("Make chapters of the {marks} markers"))
            .on_hover_text(t!("Players show them as places to jump to"));
        ui.end_row();
    }
    if p.speakers.wide() && (c.format.video() || c.format.sound_only()) && c.format != Format::Mp3 {
        ui.weak(t!("Speakers"));
        let wide = p.speakers.names().len();
        ui.horizontal(|ui| {
            ui.radio_value(&mut c.stereo, false, tf!("All {wide} of the project"));
            ui.radio_value(&mut c.stereo, true, t!("Two")).on_hover_text(t!("Everything folded down to left and right, plays everywhere"));
        });
        ui.end_row();
    }
    if coded || c.format == Format::Mp3 {
        ui.weak(t!("Sound quality"));
        dropdown("sound", 140.0, tf!("{} kbit/s", c.sound_kbit)).show_ui(ui, |ui| {
            for k in [96, 128, 192, 256, 320] {
                ui.selectable_value(&mut c.sound_kbit, k, tf!("{k} kbit/s"));
            }
        });
        ui.end_row();
    }
}

/// the frame at the playhead, as large as fits into 300 x 220
fn picture(ed: &Editor, shot: &mut Shot, p: &Arc<Project>, head: i64, ui: &mut Ui) {
    if let Some((r, img)) = shot.job.as_ref().and_then(|j| j.try_recv().ok()) {
        (shot.renderer, shot.job) = (Some(r), None);
        shot.tex = img.map(|i| ui.ctx().load_texture("export picture", i, Default::default()));
    }
    // many videos start black
    let head = if head == 0 { (p.fps.f64() as i64).min(p.duration() / 3) } else { head };
    let head = head.min(p.duration() - 1).max(0);
    let new = shot.of.as_ref().is_none_or(|(q, h)| !Arc::ptr_eq(q, p) || *h != head);
    let k = (300.0 / p.w as f32).min(220.0 / p.h as f32);
    let size = vec2(p.w as f32, p.h as f32) * k;
    if new && shot.job.is_none() && ed.rate == 0.0 {
        let px = ((size.x as u32).max(2) * 2, (size.y as u32).max(2) * 2);
        let (tx, rx) = channel();
        let (old, gpu, p, ctx) = (shot.renderer.take(), ed.renderer.gpu.clone(), p.clone(), ui.ctx().clone());
        let bank = ed.bank.clone();
        shot.of = Some((p.clone(), head));
        std::thread::spawn(move || {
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

/// says whether they want to cancel it
fn running(st: &State, ui: &mut Ui) -> bool {
    let Some(r) = &st.run else { return false };
    let mut cancel = false;
    let load = |a: &std::sync::atomic::AtomicI64| a.load(Ordering::Relaxed);
    let (done, total) = (load(&r.prog.done), load(&r.prog.total));
    let stage = *r.prog.stage.lock().unwrap();
    let part = st.progress().unwrap_or(0.0);
    ui.add_space(10.0);
    ui.label(RichText::new(format!("{:.0}%", (part * 100.0).floor())).font(theme::strong(theme::BIG)));
    ui.add(egui::ProgressBar::new(part).desired_height(8.0).corner_radius(theme::ROUND).fill(theme::accent()));
    ui.add_space(4.0);
    let text = if r.prog.stop.load(Ordering::Relaxed) {
        t!("Stopping").to_string()
    } else if !stage.is_empty() {
        t!(stage).to_string()
    } else if let Some((since, first)) = r.first.filter(|f| done > f.1 && f.0.elapsed().as_secs_f64() > 1.0) {
        let speed = (done - first) as f64 / since.elapsed().as_secs_f64();
        tf!("{} left, {speed:.0} pictures per second", clock((total - done) as f64 / speed))
    } else {
        t!("Starting").to_string()
    };
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width() - 160.0);
            ui.label(text);
            let enc = r.prog.encoder.lock().unwrap().clone();
            let by = if enc.is_empty() { String::new() } else { tf!("Encoder: {}. ", t!(encoder_name(&enc))) };
            ui.weak(tf!("{by}You can close this window and go on editing."));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(big("Cancel").min_size(vec2(120.0, theme::BAR))).clicked() {
                cancel = true;
            }
        });
    });
    cancel
}

fn finished(ed: &mut Editor, st: &mut State, ui: &mut Ui) {
    let Some(d) = st.jobs.first().and_then(|j| j.done.as_ref()) else { return };
    let mut back = false;
    ui.add_space(8.0);
    match &d.result {
        Ok(path) => {
            let folder = path.is_dir();
            let what = if folder { t!("Your files are ready") } else { t!("Your export is ready") };
            ui.label(RichText::new(what).font(theme::strong(theme::BIG)));
            ui.label(path.display().to_string());
            ui.weak(tf!("{}, finished in {}", size_name(d.bytes), clock(d.took.as_secs_f64())));
            if let Some(n) = &d.note {
                ui.label(n);
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let (first, second) = if folder { (t!("Open folder"), None) } else { (t!("Show in folder"), Some(t!("Open file"))) };
                if ui.add(main(first).min_size(vec2(160.0, theme::BAR))).clicked() {
                    if folder { open_with_system(path) } else { show_in_folder(path) }
                }
                if second.is_some_and(|s| ui.add(big(s)).clicked()) {
                    open_with_system(path);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    back = ui.add(big("Export again")).clicked();
                });
            });
        }
        Err(e) => {
            let (plain, details) = e.split_once("\n\n").unwrap_or((e, ""));
            ui.label(RichText::new(t!("The export did not work")).font(theme::strong(theme::BIG)));
            ui.label(RichText::new(plain).color(theme::BAD));
            ui.weak(t!("Nothing was left behind, and an older file with this name is untouched."));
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
                    ed.toasts.push((t!("Copied").into(), false, Instant::now()));
                }
            });
        }
    }
    if back {
        st.jobs.clear();
        st.exists = None;
    }
}

/// egui stops the program when a widget is infinitely wide, and every export showed one.
#[test]
fn a_running_export_can_be_looked_at() {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let prog = Arc::new(Progress::default());
    prog.done.store(30, Ordering::Relaxed);
    prog.total.store(120, Ordering::Relaxed);
    let st = State { run: Some(Run { prog, start: Instant::now(), first: None }), ..Default::default() };
    let mut open = true;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        widgets::window(ui.ctx(), "Export", "export", &mut open, 700.0, None, |ui| {
            running(&st, ui);
            assert!(ui.min_rect().width().is_finite() && ui.min_rect().width() < 720.0, "{:?}", ui.min_rect());
        });
    });
    out.textures_delta.clear();
}
