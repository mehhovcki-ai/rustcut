//! Templates: the window one is chosen in, and the one that makes a template of the open project. How the places of a template
//! are filled is in templates/panel.rs, what a template is in model/template.rs.
mod panel;

use crate::media::probe;
use crate::model::*;
use crate::render::Gpu;
use crate::template::{self, COLUMNS, ENDING, READY, Template, is_template, moves, moving_pictures};
use crate::ui::editor::Msg;
use crate::ui::export::size_name;
use crate::ui::files::{name_trouble, videos};
use crate::ui::settings::config_dir;
use crate::ui::thumbs::Strip;
use crate::ui::widgets::{big, elide, icon_at, icons, length, main, ring, window};
use crate::ui::workspace::Panel;
use crate::ui::{Editor, theme};
use eframe::egui::text::CCursorRange;
use eframe::egui::{
    self, Align, Color32, ColorImage, IconData, Layout, Painter, Rect, RichText, Sense, TextEdit, TextureHandle, Ui, pos2, vec2,
};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use panel::show as panel;

/// room for the two lines under a picture
const WORDS: f32 = 40.0;

#[derive(Default)]
pub struct State {
    pub open: bool,
    cards: Vec<Card>,
    looked: Option<Instant>,
    save: Option<Save>,
    moving: HashMap<From, Option<TextureHandle>>,
    since: Option<(From, f64)>,
}

/// where a template is
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum From {
    Ready(usize),
    File(PathBuf),
}

/// a template that somebody can choose
#[derive(Clone)]
struct Card {
    name: String,
    from: From,
    picture: Option<TextureHandle>,
    clips: usize,
    secs: f64,
    moves: usize,
}

impl From {
    /// Its file. One of ours is made when it is not there yet, that takes some seconds.
    fn file(&self, gpu: Gpu) -> Result<PathBuf, String> {
        match self {
            From::Ready(i) => READY[*i].file(gpu),
            From::File(path) => Ok(path.clone()),
        }
    }
}

/// the window that makes one
struct Save {
    name: String,
    of: Arc<Project>,
    p: Project,
    chosen: BTreeSet<Id>,
    along: Vec<(String, u64, bool)>,
    trouble: String,
    busy: bool,
    fresh: bool,
}

fn folder() -> PathBuf {
    config_dir().join("presets").join("templates")
}

/// a name in this folder that nobody has yet
fn free(dir: &Path, name: &str) -> PathBuf {
    let at = |i: usize| dir.join(if i == 1 { format!("{name}.{ENDING}") } else { format!("{name} {i}.{ENDING}") });
    (1..).map(at).find(|p| !p.exists()).unwrap()
}

/// Copies a template of somebody else into the folder, unless it is no good or in there already. Gives its place there.
fn keep(from: &Path, dir: &Path) -> Result<PathBuf, String> {
    let name = from.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    Template::look(from).map_err(|e| if e.starts_with(&name) { e } else { format!("{name}: {e}") })?;
    let bad = |e: std::io::Error| format!("{name}: {}", plain(&e));
    let there = dir.join(format!("{name}.{ENDING}"));
    if there == from {
        return Ok(there);
    }
    std::fs::create_dir_all(dir).map_err(bad)?;
    let to = free(dir, &name);
    let part = to.with_extension("part");
    let r = std::fs::copy(from, &part).and_then(|_| std::fs::rename(&part, &to)).map_err(bad);
    if r.is_err() {
        let _ = std::fs::remove_file(part);
    }
    r.map(|_| to)
}

/// what a card starts with: every video and photo that is no logo, and every text that is no caption
fn usual(p: &Project) -> BTreeSet<Id> {
    let used: BTreeSet<Id> = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.opening.is_some()).map(|c| c.id).collect();
    if !used.is_empty() {
        return used;
    }
    let logo = |c: &Clip| p.media_of(c).is_some_and(|m| m.alpha || m.loops);
    let pictures = pictures(p).into_iter().filter(|c| !logo(c)).map(|c| c.id);
    pictures.chain(texts(p).into_iter().map(|c| c.id)).chain(songs(p)).collect()
}

fn in_order<'a>(p: &'a Project, which: impl Fn(&Track, &Clip) -> bool) -> Vec<&'a Clip> {
    let mut all: Vec<&Clip> = p.tracks.iter().flat_map(|t| t.clips.iter().filter(|c| !c.off && which(t, c)).collect::<Vec<_>>()).collect();
    all.sort_by_key(|c| c.start);
    all
}
fn pictures(p: &Project) -> Vec<&Clip> {
    in_order(p, |t, c| t.kind == TrackKind::Video && p.media_of(c).is_some_and(|m| m.video && !m.is_line()))
}
fn texts(p: &Project) -> Vec<&Clip> {
    in_order(p, |t, c| !t.captions && matches!(&c.kind, Kind::Text(s) if s.font != EMOJI))
}
/// music under most of the video
fn songs(p: &Project) -> Vec<Id> {
    let half = p.duration() / 2;
    in_order(p, |t, c| t.kind == TrackKind::Audio && c.len > half && p.media_of(c).is_some_and(|m| !m.is_line()))
        .iter()
        .map(|c| c.id)
        .collect()
}

/// the picture of a file at a moment, it fills all of `rect`
fn cover(paint: &Painter, rect: Rect, s: &Strip, secs: f64, tint: Color32) {
    let uv = s.uv(secs);
    let wide = rect.width() / rect.height() / s.aspect;
    let part = vec2(wide.min(1.0), (1.0 / wide).min(1.0));
    paint.image(s.tex.id(), rect, Rect::from_center_size(uv.center(), uv.size() * part), tint);
}

/// a short word on a dark ground in the corner of a picture
fn mark(paint: &Painter, at: egui::Pos2, align: egui::Align2, text: &str, color: Color32) {
    let galley = paint.layout_no_wrap(text.into(), theme::SMALL, color);
    let rect = align.anchor_size(at, galley.size() + vec2(8.0, 4.0));
    paint.rect_filled(rect, theme::ROUND, theme::BACK.gamma_multiply(0.8));
    paint.galley(rect.min + vec2(4.0, 2.0), galley, color);
}

/// places for `count` things of about this width, below each other as many rows as it takes
fn places(ui: &mut Ui, count: usize, least: f32, high: impl Fn(f32) -> f32) -> Vec<Rect> {
    const GAP: f32 = 8.0;
    let wide = ui.available_width() - 4.0;
    let columns = ((wide + GAP) / (least + GAP)).floor().max(1.0);
    let w = ((wide + GAP) / columns - GAP).floor();
    let size = vec2(w, high(w));
    let rows = count.div_ceil(columns as usize) as f32;
    let (area, _) = ui.allocate_exact_size(vec2(wide, (rows * (size.y + GAP) - GAP).max(0.0)), Sense::hover());
    let at = |i: usize| vec2((i % columns as usize) as f32 * (w + GAP), (i / columns as usize) as f32 * (size.y + GAP));
    (0..count).map(|i| Rect::from_min_size(area.min + at(i), size)).collect()
}

fn clips_named(n: usize) -> String {
    if n == 1 { t!("1 clip").into() } else { tf!("{n} clips") }
}

impl Editor {
    pub fn show_templates(&mut self) {
        self.templates.open = true;
        self.templates.looked = None;
    }

    /// Files somebody got. They are kept, and shown among the others.
    pub fn add_templates(&mut self, files: Vec<PathBuf>) {
        self.spawn(move || {
            let all: Vec<_> = files.iter().map(|f| keep(f, &folder())).collect();
            Msg::Do(Box::new(move |ed| {
                if all.iter().any(|r| r.is_ok()) {
                    ed.show_templates();
                }
                all.into_iter().filter_map(|r| r.err()).take(3).for_each(|e| ed.complain(e));
            }))
        });
    }

    /// Begin with a template, in the empty project that is open now. Its files go to the videos, like recordings of a project that
    /// has no name yet.
    pub fn start_with(&mut self, from: From) {
        let (into, gpu) = (videos().join("rustcut templates"), self.renderer.gpu.clone());
        self.spawn_here(move || {
            let look = |path: PathBuf| {
                let mut t = Template::look(&path)?;
                if let From::Ready(i) = &from {
                    t.name = t!(READY[*i].name).into();
                }
                t.unpack(&into)
            };
            let r = from.file(gpu).and_then(look);
            Msg::Do(Box::new(move |ed| match r {
                Ok(p) => {
                    ed.leave_start();
                    ed.replace_project(p, None);
                    ed.templates.open = false;
                    ed.show_panel = Some(Panel::Template);
                }
                Err(e) => ed.complain(e),
            }))
        });
    }

    /// Look at these files and put them into the places of the template: into this one, or into those that are empty.
    pub fn fill_places(&mut self, paths: Vec<PathBuf>, at: Option<Id>) {
        self.importing += 1;
        let known = self.p.media.clone();
        self.spawn_here(move || {
            let look = |p: &PathBuf| known.iter().find(|m| m.path == *p).cloned().map_or_else(|| probe(p), Ok);
            let mut all = vec![];
            for some in crate::ui::editor::unfold(paths).chunks(4) {
                std::thread::scope(|s| {
                    let jobs: Vec<_> = some.iter().map(|p| s.spawn(|| look(p))).collect();
                    all.extend(jobs.into_iter().map(|j| j.join().unwrap_or(Err(t!("rustcut hit a bug with this file").into()))));
                });
            }
            Msg::Do(Box::new(move |ed| {
                ed.importing = ed.importing.saturating_sub(1);
                let mut files = vec![];
                for m in all {
                    match m {
                        Ok(m) => files.push(ed.adopt(m)),
                        Err(e) => ed.complain(e),
                    }
                }
                ed.put_in_places(&files, at);
            }))
        });
    }

    pub fn put_in_places(&mut self, files: &[Id], at: Option<Id>) {
        let song = self.p.songs().first().map(|c| c.id);
        let song = at.filter(|id| self.p.songs().iter().any(|c| c.id == *id)).or(song.filter(|_| at.is_none()));
        let sound = |ed: &Editor, id: &Id| ed.p.media(*id).is_some_and(|m| m.audio && (!m.video || at == song));
        if let (Some(song), Some(new)) = (song, files.iter().find(|m| sound(self, m)).copied()) {
            self.another_song(song, new);
            let rest: Vec<Id> = files.iter().filter(|m| **m != new && self.p.media(**m).is_some_and(|m| m.video)).copied().collect();
            if !rest.is_empty() {
                self.put_in_places(&rest, at.filter(|a| *a != song));
            }
            return;
        }
        let p = self.edit();
        let mut rest = files.to_vec();
        let mut done = 0;
        if let (Some(at), Some(m)) = (at, files.first()) {
            rest.remove(0);
            if let Err(e) = p.fill(at, *m) {
                return self.complain(tf!("Not replaced: {e}"));
            }
            done += 1;
        }
        let p = self.edit();
        done += p.fill_in(&rest);
        let (left, open) = (files.len() - done, self.p.openings().iter().filter(|c| c.is_open()).count());
        match (left, done) {
            (0, _) => {}
            (1, _) if open == 0 => self.say("All slots are taken. 1 file is left over, it is in Media"),
            (n, _) if open == 0 => self.say(tf!("All slots are taken. {n} files are left over, they are in Media")),
            _ => self.say("Only videos and photos go into the slots of a template"),
        }
    }

    pub fn save_template(&mut self) {
        if self.p.end() == 0 {
            return self.say("There is nothing in this project yet");
        }
        let name = self.path.as_ref().and_then(|p| p.file_stem()).map_or(t!("My template").into(), |s| s.to_string_lossy().into_owned());
        let p = main_of(&self.p);
        let chosen = usual(&p);
        self.templates.save =
            Some(Save { name, of: self.p.clone(), along: along(&p, &chosen), p, chosen, trouble: String::new(), busy: false, fresh: true });
    }
}

fn main_of(p: &Project) -> Project {
    let mut p = p.clone();
    p.open_line(p.main_line());
    p
}

/// the files that are in the template besides the places
fn along(p: &Project, chosen: &BTreeSet<Id>) -> Vec<(String, u64, bool)> {
    let (made, stands) = p.as_template(chosen);
    let files = made.media.iter().filter(|m| !m.is_line() && !stands.contains(&m.id));
    files.map(|m| (m.name.clone(), std::fs::metadata(&m.path).map_or(0, |f| f.len()), !m.video)).collect()
}

pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    cards(ed, ctx);
    save(ed, ctx);
}

fn texture(ctx: &egui::Context, i: IconData) -> TextureHandle {
    let image = ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba);
    ctx.load_texture("template", image, Default::default())
}

/// Ours, and what is in the folder. The pictures come in the background, one after the other.
fn look(ed: &mut Editor) {
    if ed.templates.looked.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
        return;
    }
    let first = ed.templates.looked.replace(Instant::now()).is_none();
    let files = std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|f| f.path());
    let mut files: Vec<PathBuf> = files.filter(|p| is_template(p)).collect();
    files.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    let known = std::mem::take(&mut ed.templates.cards);
    let old = |from: &From| known.iter().find(|c| c.from == *from).cloned();
    for (i, r) in READY.iter().enumerate() {
        let new = || {
            let p = r.project().0;
            let (clips, secs, moves) = (p.openings().len(), p.fps.secs(p.duration()), moves(&p));
            Card { name: r.name.into(), from: From::Ready(i), picture: None, clips, secs, moves }
        };
        ed.templates.cards.push(old(&From::Ready(i)).unwrap_or_else(new));
    }
    let fresh = |path: &PathBuf| old(&From::File(path.clone()));
    let new: Vec<PathBuf> = files.iter().filter(|p| fresh(p).is_none()).cloned().collect();
    ed.templates.cards.extend(files.iter().filter_map(fresh));
    if !new.is_empty() {
        let ctx = ed.ctx.clone();
        ed.spawn(move || {
            let card = |path: PathBuf| {
                let t = Template::look(&path).ok()?;
                let p = &t.project;
                let (clips, secs, moves) = (p.openings().len(), p.fps.secs(p.duration()), moves(p));
                let picture = t.picture.map(|i| texture(&ctx, i));
                Some(Card { name: t.name, from: From::File(path), picture, clips, secs, moves })
            };
            let all: Vec<Card> = new.into_iter().filter_map(card).collect();
            Msg::Do(Box::new(move |ed| {
                let cards = &mut ed.templates.cards;
                all.into_iter().for_each(|c| {
                    if !cards.iter().any(|o| o.from == c.from) {
                        cards.push(c)
                    }
                });
                cards.sort_by_key(|c| match &c.from {
                    From::Ready(i) => (*i, String::new()),
                    From::File(p) => (READY.len(), p.to_string_lossy().to_lowercase()),
                });
            }))
        });
    }
    if first {
        next_picture(ed);
    }
}

/// The picture of the next one of ours that has none. Making it takes a few seconds the first time, so they come one by one.
fn next_picture(ed: &mut Editor) {
    let Some(i) = ed.templates.cards.iter().position(|c| c.picture.is_none() && matches!(c.from, From::Ready(_))) else { return };
    let (from, gpu, ctx) = (ed.templates.cards[i].from.clone(), ed.renderer.gpu.clone(), ed.ctx.clone());
    ed.spawn(move || {
        let made = from.file(gpu).and_then(|path| Template::look(&path)).map(|t| t.picture.map(|i| texture(&ctx, i)));
        Msg::Do(Box::new(move |ed| match made {
            Ok(Some(picture)) => {
                ed.templates.cards.iter_mut().filter(|c| c.from == from).for_each(|c| c.picture = Some(picture.clone()));
                if ed.templates.open {
                    next_picture(ed);
                }
            }
            Ok(None) => {}
            Err(e) => ed.complain(e),
        }))
    });
}

/// The picture of its video that a card shows while the mouse is on it: where in the large picture it is.
fn moment(ed: &mut Editor, ui: &Ui, c: &Card) -> Option<(TextureHandle, Rect)> {
    let now = ui.input(|i| i.time);
    let since = match &ed.templates.since {
        Some((from, at)) if *from == c.from => *at,
        _ => {
            ed.templates.since = Some((c.from.clone(), now));
            now
        }
    };
    if !ed.templates.moving.contains_key(&c.from) {
        ed.templates.moving.insert(c.from.clone(), None);
        let (from, gpu, ctx) = (c.from.clone(), ed.renderer.gpu.clone(), ed.ctx.clone());
        ed.spawn(move || {
            let all = from.file(gpu).ok().and_then(|p| moving_pictures(&p)).map(|i| texture(&ctx, i));
            Msg::Do(Box::new(move |ed| _ = ed.templates.moving.insert(from, all)))
        });
    }
    ui.ctx().request_repaint_after(Duration::from_millis(60));
    let tex = ed.templates.moving.get(&c.from)?.clone()?;
    let i = ((now - since) / c.secs.max(0.1) * c.moves as f64) as usize % c.moves;
    let (columns, rows) = (COLUMNS.min(c.moves), c.moves.div_ceil(COLUMNS));
    let size = vec2(1.0 / columns as f32, 1.0 / rows as f32);
    Some((tex, Rect::from_min_size(pos2((i % COLUMNS) as f32 * size.x, (i / COLUMNS) as f32 * size.y), size)))
}

fn cards(ed: &mut Editor, ctx: &egui::Context) {
    if !ed.templates.open {
        return;
    }
    look(ed);
    let mut open = true;
    let (mut start, mut add) = (None, false);
    window(ctx, "Templates", "templates", &mut open, 760.0, None, |ui| {
        ui.horizontal(|ui| {
            ui.weak(t!("Choose one, drop your clips into it, done. Everything in it can be changed."));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                add = ui.add(big("Add from a file")).on_hover_text(t!("A template somebody gave you")).clicked();
            });
        });
        ui.add_space(8.0);
        let all = ed.templates.cards.clone();
        let (ours, own): (Vec<&Card>, Vec<&Card>) = all.iter().partition(|c| matches!(c.from, From::Ready(_)));
        let high = |w: f32| (w * 9.0 / 16.0).round() + WORDS;
        for (n, group) in [ours, own].into_iter().enumerate() {
            if n == 1 {
                ui.add_space(10.0);
                ui.label(RichText::new(t!("Yours")).font(theme::strong(theme::BODY.size)));
                if group.is_empty() {
                    ui.weak(t!("Any project becomes a template: File, Save as a template"));
                }
            }
            for (c, rect) in group.iter().zip(places(ui, group.len(), 170.0, high)) {
                if card(ed, ui, c, rect) {
                    start = Some(c.from.clone());
                }
            }
        }
    });
    ed.templates.open = open && !ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if add {
        ask_file(ed);
    }
    if let Some(from) = start {
        ed.use_template(from);
    }
}

fn ask_file(ed: &Editor) {
    ed.spawn(|| {
        let files = rfd::FileDialog::new().add_filter("rustcut", &[ENDING]).pick_files().unwrap_or_default();
        Msg::Do(Box::new(|ed| {
            if !files.is_empty() {
                ed.add_templates(files);
            }
        }))
    });
}

/// true when it was chosen
fn card(ed: &mut Editor, ui: &mut Ui, c: &Card, rect: Rect) -> bool {
    let name = if matches!(c.from, From::Ready(_)) { t!(&c.name) } else { &c.name };
    let pic = rect.with_max_y(rect.bottom() - WORDS);
    let r = ui.interact(rect, ui.scope_id().with(&c.from), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let paint = ui.painter();
    paint.rect_filled(pic, theme::ROUND, theme::BACK);
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let now = if r.contains_pointer() { moment(ed, ui, c) } else { None };
    match now.or(c.picture.clone().map(|t| (t, whole))) {
        Some((t, uv)) => {
            let size = t.resolution_vec2() * uv.size();
            let size = size * (pic.size() / size).min_elem();
            paint.image(t.id(), Rect::from_center_size(pic.center(), size), uv, Color32::WHITE);
        }
        None => {
            icons::paint(paint, pic.center(), icons::LAYOUT, 24.0, theme::ON, false);
        }
    }
    elide(paint, pic.left_bottom() + vec2(0.0, 12.0), rect.width() - 28.0, name, theme::strong(theme::BODY.size), theme::TEXT);
    let about = format!("{}, {}", clips_named(c.clips), length(c.secs));
    elide(paint, pic.left_bottom() + vec2(0.0, 28.0), rect.width(), &about, theme::SMALL, theme::DIM);
    let over = r.contains_pointer();
    if over || r.has_focus() {
        ring(paint, pic, r.has_focus());
    }
    let From::File(path) = &c.from else { return r.clicked() };
    let dots = Rect::from_min_size(rect.right_bottom() - vec2(24.0, WORDS - 2.0), vec2(24.0, 20.0));
    r.context_menu(|ui| choices(ed, ui, c, path));
    let what = tf!("Share or delete {}", c.name);
    let dots = icon_at(ui, dots, r.id.with("dots"), icons::DOTS_THREE, None, &what).on_hover_text(what);
    egui::Popup::menu(&dots).show(|ui| choices(ed, ui, c, path));
    r.clicked()
}

fn choices(ed: &mut Editor, ui: &mut Ui, c: &Card, path: &Path) {
    if ui.button(t!("Save as a file to share")).clicked() {
        let (from, name) = (path.to_path_buf(), format!("{}.{ENDING}", c.name));
        ed.spawn(move || {
            let to = rfd::FileDialog::new().add_filter("rustcut", &[ENDING]).set_file_name(name).save_file();
            Msg::Do(Box::new(move |ed| match to.map(|to| std::fs::copy(from, to)) {
                Some(Ok(_)) => ed.say("Saved"),
                Some(Err(e)) => ed.complain(tf!("could not save: {}", plain(&e))),
                None => {}
            }))
        });
        ui.close();
    }
    ui.menu_button(t!("Delete"), |ui| {
        if ui.button(tf!("Delete {} for good", c.name)).clicked() {
            let gone = std::fs::remove_file(path);
            ed.templates.cards.retain(|x| x.from != c.from);
            gone.err().into_iter().for_each(|e| ed.complain(plain(&e)));
            ui.close();
        }
    });
}

fn save(ed: &mut Editor, ctx: &egui::Context) {
    let Some(mut s) = ed.templates.save.take() else { return };
    if !Arc::ptr_eq(&s.of, &ed.p) {
        (s.of, s.p) = (ed.p.clone(), main_of(&ed.p));
        s.chosen.retain(|id| s.p.clip(*id).is_some());
        s.along = along(&s.p, &s.chosen);
    }
    let (mut open, mut go) = (true, false);
    window(ctx, "Save as a template", "save-template", &mut open, 560.0, None, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.horizontal(|ui| {
            ui.label(t!("Name"));
            let out = TextEdit::singleline(&mut s.name).desired_width(300.0).show(ui);
            // ready to type over it, or the letters would be shortcuts
            if std::mem::take(&mut s.fresh) {
                out.response.request_focus();
                let mut state = out.state;
                state.cursor.set_char_range(Some(CCursorRange::select_all(&out.galley)));
                state.store(ui.ctx(), out.response.id);
            }
            go |= out.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
        ui.weak(t!("Its card shows the picture that is in the player now, and all of the video in small while the mouse is on it."));
        let before = s.chosen.clone();
        ui.add_space(6.0);
        ui.label(RichText::new(t!("Which clips do others replace with their own?")).font(theme::strong(theme::BODY.size)));
        clips(ed, ui, &s.p, &mut s.chosen);
        let texts = texts(&s.p);
        if !texts.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new(t!("Which texts are theirs to change?")).font(theme::strong(theme::BODY.size)));
            for c in texts {
                let mut on = s.chosen.contains(&c.id);
                let line = c.words().unwrap_or("").lines().next().unwrap_or("").chars().take(60).collect::<String>();
                if ui.checkbox(&mut on, crate::ui::widgets::seen(&line)).changed() {
                    if on {
                        s.chosen.insert(c.id)
                    } else {
                        s.chosen.remove(&c.id)
                    };
                }
            }
        }
        if s.chosen != before {
            s.along = along(&s.p, &s.chosen);
        }
        ui.add_space(6.0);
        goes_along(ui, &s);
        if !s.trouble.is_empty() {
            ui.label(RichText::new(&s.trouble).color(theme::BAD));
        }
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                go |= ui.add_enabled(!s.busy, main("Save")).clicked();
                if s.busy {
                    ui.spinner();
                }
            });
        });
    });
    if go && !s.busy {
        let name = s.name.trim().trim_end_matches('.').to_string();
        let places = s.p.tracks.iter().flat_map(|t| &t.clips).filter(|c| s.chosen.contains(&c.id)).count();
        s.trouble = match name_trouble(&name) {
            _ if name.is_empty() => t!("Type a name first.").into(),
            Some(e) => t!(e).into(),
            None if places == 0 => t!("Tick at least one clip or text, or there is nothing to change in it.").into(),
            None => String::new(),
        };
        if s.trouble.is_empty() {
            s.busy = true;
            make(ed, &s, name);
        }
    }
    ed.templates.save = open.then_some(s);
}

fn make(ed: &Editor, s: &Save, name: String) {
    let (mut p, chosen, gpu, bank) = (s.p.clone(), s.chosen.clone(), ed.renderer.gpu.clone(), ed.bank.clone());
    let frame = if ed.p.open == p.open { ed.head() } else { 0 }.clamp(0, (p.duration() - 1).max(0));
    ed.spawn(move || {
        let dir = folder();
        let to = free(&dir, &name);
        crate::ui::music::hear_beats(&bank, &mut p, &chosen);
        let made = std::fs::create_dir_all(&dir).map_err(|e| tf!("could not write to {}: {}", dir.display(), plain(&e)));
        let r = made.and_then(|_| template::save(&p, &chosen, frame, &to, gpu));
        Msg::Do(Box::new(move |ed| match r {
            Ok(()) => {
                ed.templates.save = None;
                ed.show_templates();
                ed.say(tf!("{name} is one of your templates now. Its three dots save it as a file to send to somebody"));
            }
            Err(e) => match &mut ed.templates.save {
                Some(s) => (s.trouble, s.busy) = (e, false),
                None => ed.complain(e),
            },
        }))
    });
}

/// every picture of the video, those that others replace have their number
fn clips(ed: &Editor, ui: &mut Ui, p: &Project, chosen: &mut BTreeSet<Id>) {
    let all = pictures(p);
    if all.is_empty() {
        ui.weak(t!("There are no videos or photos in it. Those in compound clips stay as they are."));
    }
    let mut n = 0;
    for (c, rect) in all.iter().zip(places(ui, all.len(), 100.0, |w| (w * 9.0 / 16.0).round())) {
        let on = chosen.contains(&c.id);
        n += on as usize;
        let r = ui.interact(rect, ui.scope_id().with(("place", c.id)), Sense::click());
        let name = p.called(c).to_string();
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, &name));
        let paint = ui.painter();
        paint.rect_filled(rect, theme::ROUND, theme::BACK);
        if let Some(s) = p.media_of(c).and_then(|m| ed.strip_of(m)) {
            cover(paint, rect, s, c.source_at(0.0, p.fps).max(0.0), if on { Color32::WHITE } else { theme::DIM });
        }
        if on {
            mark(paint, rect.left_top() + vec2(4.0, 4.0), egui::Align2::LEFT_TOP, &n.to_string(), theme::TEXT);
        }
        if r.contains_pointer() || on {
            ring(paint, rect, on);
        }
        if r.on_hover_text(name).clicked() && !chosen.remove(&c.id) {
            chosen.insert(c.id);
        }
    }
}

fn goes_along(ui: &mut Ui, s: &Save) {
    ui.label(t!("Your own clips with a number do not go along. A picture with that number takes their place."));
    if s.along.is_empty() {
        return;
    }
    let all: u64 = s.along.iter().map(|f| f.1).sum();
    let names: Vec<&str> = s.along.iter().take(6).map(|f| &f.0[..]).collect();
    let more = if s.along.len() > 6 { tf!(" and {} more", s.along.len() - 6) } else { String::new() };
    ui.add(egui::Label::new(tf!("These files go along, {}: {}", size_name(all), names.join(", ") + &more)).wrap());
    if s.along.iter().any(|f| f.2) {
        let warn = t!("There is music or sound among them. Pass it on only if it is yours, or if its licence allows that.");
        ui.add(egui::Label::new(RichText::new(warn).color(theme::KEY)).wrap());
    }
}
