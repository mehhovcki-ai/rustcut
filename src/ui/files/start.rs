//! What one sees first: the last projects with a picture of each, and what was left after a crash. It lies over an
//! empty project, so whatever one does goes there: dropping a file, a key, a menu. With the first change it is gone.
use super::{Then, ago, clock};
use crate::media::{Frame, cache_dir};
use crate::model::{Kind, Project, replace_file};
use crate::render::{Gpu, Renderer};
use crate::ui::widgets::{big, chip, drop_frame, elide, empty, icons, main, ring};
use crate::ui::{Action, Editor, theme};
use eframe::egui::{self, Align, Color32, ColorImage, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// size of the pictures, a tall project gets one as high as this
const PIC: (u32, u32) = (384, 216);
/// room for the name under a picture
const WORDS: f32 = 44.0;

/// which card: a project file, or a draft by its place in the list
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum What {
    File(PathBuf),
    Draft(usize),
}

#[derive(Default)]
struct About {
    picture: Option<egui::TextureHandle>,
    /// length in seconds and time since it was saved, None when the file is not there or no project
    is: Option<(f64, Duration)>,
    looked: bool,
}

enum News {
    About(What, Option<(f64, Duration)>),
    Picture(What, Frame),
}

#[derive(Default)]
pub struct Start {
    pub open: bool,
    about: HashMap<What, About>,
    /// the thread that looks at the projects ends when nobody listens any more
    news: Option<Receiver<News>>,
}

impl Start {
    pub fn close(&mut self) {
        *self = Start::default();
    }
}

impl Editor {
    /// Show it, when there is something to show. Somebody new gets to work at once.
    pub fn start_page(&mut self) {
        if !self.files.looked {
            self.files.looked = true;
            self.files.lost = super::lost(&super::config_dir().join("autosave"));
        }
        if self.settings.recent.is_empty() && self.files.lost.is_empty() {
            return;
        }
        let (tx, rx) = channel();
        let drafts = self.files.lost.iter().map(|l| l.work.project.clone()).collect();
        let (recent, gpu, ctx) = (self.settings.recent.clone(), self.renderer.gpu.clone(), self.ctx.clone());
        std::thread::spawn(move || look(recent, drafts, gpu, &cache_dir().join("projects"), &tx, || ctx.request_repaint()));
        self.files.start = Start { open: true, news: Some(rx), ..Default::default() };
    }

    /// to the empty project behind it
    pub fn leave_start(&mut self) {
        self.files.start.close();
        self.files.lost.clear(); // offered again the next time
    }

    /// is it on screen, and does it stay there
    pub fn starting(&mut self) -> bool {
        if !self.files.start.open {
            return false;
        }
        let began =
            self.path.is_some() || self.importing > 0 || self.fullscreen || self.show_panel.is_some() || *self.p != Project::default();
        if began {
            self.leave_start();
        }
        !began
    }
}

/// Look at all projects, then make the pictures that are not there yet. Everything here can take long.
fn look(recent: Vec<PathBuf>, drafts: Vec<Arc<Project>>, gpu: Gpu, cache: &Path, tx: &Sender<News>, wake: impl Fn()) {
    let mut todo: Vec<(What, Arc<Project>, Option<PathBuf>)> =
        drafts.into_iter().enumerate().map(|(i, p)| (What::Draft(i), p, None)).collect();
    let mut known = vec![];
    for path in recent {
        let what = What::File(path.clone());
        let found = Project::load(&path).ok().zip(std::fs::metadata(&path).ok());
        let about = found.as_ref().map(|(p, m)| (p.main_secs(), m.modified().ok().and_then(|t| t.elapsed().ok()).unwrap_or_default()));
        if tx.send(News::About(what.clone(), about)).is_err() {
            return;
        }
        if let Some((p, m)) = found {
            let mut h = std::hash::DefaultHasher::new();
            (&path, m.modified().ok(), m.len()).hash(&mut h);
            let file = cache.join(format!("{:016x}", h.finish()));
            known.push(file.clone());
            match read(&file) {
                Some(f) => _ = tx.send(News::Picture(what, f)),
                None => todo.push((what, Arc::new(p), Some(file))),
            }
        }
        wake();
    }
    let _ = std::fs::create_dir_all(cache);
    for old in std::fs::read_dir(cache).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| !known.contains(p)) {
        let _ = std::fs::remove_file(old);
    }
    let mut r = None;
    for (what, p, file) in todo {
        let r = r.get_or_insert_with(|| Renderer::new(gpu.clone()));
        let Some(f) = picture(r, &p) else { continue };
        if let Some(file) = file {
            let head = [f.w.to_le_bytes(), f.h.to_le_bytes()].concat();
            let _ = replace_file(&file, &[&head, &f.data[..]].concat());
        }
        if tx.send(News::Picture(what, f)).is_err() {
            return;
        }
        r.pool.close_unused(Duration::ZERO);
        wake();
    }
}

fn read(file: &Path) -> Option<Frame> {
    let all = std::fs::read(file).ok()?;
    let n = |at: usize| Some(u32::from_le_bytes(all.get(at..at + 4)?.try_into().ok()?));
    let (w, h) = (n(0)?, n(4)?);
    (w <= PIC.0 && h <= PIC.1 && all.len() == 8 + (w * h * 4) as usize).then(|| Frame { w, h, rgba: true, data: all[8..].to_vec() })
}

/// A frame that tells something: many projects begin and end in black.
fn picture(r: &mut Renderer, p: &Project) -> Option<Frame> {
    let mut p = p.clone();
    p.open_line(p.main_line());
    // these would have to hear all of their sound first
    p.tracks.iter_mut().for_each(|t| t.clips.retain(|c| !matches!(c.kind, Kind::Visual(_))));
    let k = (PIC.0 as f32 / p.w as f32).min(PIC.1 as f32 / p.h as f32);
    let (w, h) = ((p.w as f32 * k) as u32 / 2 * 2, (p.h as f32 * k) as u32 / 2 * 2);
    let (w, h, len) = (w.max(2), h.max(2), p.duration());
    let mut last = None;
    for x in [0.12, 0.35, 0.65].into_iter().take(if len > 0 { 3 } else { 0 }) {
        r.draw(&p, (len as f64 * x) as i64, (w, h), true);
        let data = r.grab(false).read(&r.gpu).ok()?;
        let light = data.chunks(4).map(|c| c[0].max(c[1]).max(c[2]) as u64).sum::<u64>() / (w * h) as u64;
        last = Some(Frame { w, h, rgba: true, data });
        if light > 24 {
            break;
        }
    }
    last
}

/// The page, in the place of all panels.
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let news: Vec<News> = ed.files.start.news.iter().flat_map(|n| n.try_iter()).collect();
    for n in news {
        match n {
            News::About(what, is) => {
                let a = ed.files.start.about.entry(what).or_default();
                (a.is, a.looked) = (is, true);
            }
            News::Picture(what, f) => {
                let image = ColorImage::from_rgba_unmultiplied([f.w as usize, f.h as usize], &f.data);
                let tex = ui.ctx().load_texture("project", image, Default::default());
                ed.files.start.about.entry(what).or_default().picture = Some(tex);
            }
        }
    }
    let all = ui.available_rect_before_wrap();
    ui.painter().rect_filled(all, 0.0, theme::PANEL);
    let wide = (all.width() - 48.0).clamp(200.0, 1120.0);
    let page = Rect::from_center_size(all.center(), vec2(wide, all.height())).shrink2(vec2(0.0, 20.0));
    let mut ui = ui.new_child(UiBuilder::new().max_rect(page));
    egui::ScrollArea::vertical().auto_shrink(false).show(&mut ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        drafts(ed, ui);
        recent(ed, ui);
    });
}

/// places for `count` cards, as many in a row as fit
fn cards(ui: &mut Ui, count: usize) -> Vec<Rect> {
    const GAP: f32 = 16.0;
    let wide = ui.available_width() - 8.0;
    let columns = ((wide + GAP) / (220.0 + GAP)).floor().max(1.0);
    let w = ((wide + GAP) / columns - GAP).floor().min(300.0);
    let size = vec2(w, (w * 9.0 / 16.0).round() + WORDS);
    let rows = count.div_ceil(columns as usize) as f32;
    let (area, _) = ui.allocate_exact_size(vec2(wide, rows * (size.y + GAP)), Sense::hover());
    let place = |i: usize| vec2((i % columns as usize) as f32 * (w + GAP), (i / columns as usize) as f32 * (size.y + GAP));
    (0..count).map(|i| Rect::from_min_size(area.min + place(i), size)).collect()
}

fn heading(ui: &mut Ui, text: &str, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(theme::BAR);
        ui.heading(text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(8.0);
            right(ui)
        });
    });
    ui.add_space(10.0);
}

fn image(paint: &egui::Painter, rect: Rect, about: Option<&About>) {
    paint.rect_filled(rect, theme::ROUND, theme::BACK);
    match about.and_then(|a| a.picture.as_ref()) {
        Some(t) => {
            let k = (rect.width() / t.resolution_vec2().x).min(rect.height() / t.resolution_vec2().y);
            let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            paint.image(t.id(), Rect::from_center_size(rect.center(), t.resolution_vec2() * k), all, Color32::WHITE);
        }
        None => icons::paint(paint, rect.center(), icons::FILM_STRIP, 24.0, theme::ON, false),
    }
}

fn words(ui: &Ui, rect: Rect, name: &str, about: &str, color: Color32) {
    let at = pos2(rect.left(), rect.bottom() - WORDS);
    elide(ui.painter(), at + vec2(0.0, 14.0), rect.width(), name, theme::strong(theme::BODY.size), theme::TEXT);
    elide(ui.painter(), at + vec2(0.0, 31.0), rect.width(), about, theme::SMALL, color);
}

fn recent(ed: &mut Editor, ui: &mut Ui) {
    let (mut open, mut remove) = (None, None);
    heading(ui, t!("Projects"), |ui| {
        if ui.add(big("Open")).on_hover_text(t!("Open a project from a folder")).clicked() {
            ed.act(Action::Open);
        }
    });
    let files = ed.settings.recent.clone();
    for (i, rect) in cards(ui, files.len() + 1).into_iter().enumerate() {
        let pic = rect.with_max_y(rect.bottom() - WORDS);
        let Some(path) = i.checked_sub(1).map(|i| &files[i]) else {
            // the first card is the empty project that waits behind this page
            let r = ui.interact(rect, ui.scope_id().with("new"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("New project")));
            drop_frame(ui, pic, r.hovered() || r.has_focus());
            empty(ui, pic, icons::PLUS, "New project", "Or drop files anywhere");
            if r.clicked() {
                ed.leave_start();
            }
            continue;
        };
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let r = ui.interact(rect, ui.scope_id().with(path), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        let about = ed.files.start.about.get(&What::File(path.clone()));
        image(ui.painter(), pic, about);
        let gone = about.is_some_and(|a| a.looked && a.is.is_none());
        let (line, color) = match about.and_then(|a| a.is) {
            Some((secs, age)) => (format!("{}, {}", clock(secs), ago(age)), theme::DIM),
            None if gone => (t!("Not there any more, or not readable").into(), theme::BAD),
            None => (String::new(), theme::DIM),
        };
        words(ui, rect, &name, &line, color);
        let over = r.contains_pointer();
        if over || r.has_focus() {
            ring(ui.painter(), pic, r.has_focus());
        }
        let cross = Rect::from_min_size(pic.right_top() + vec2(-26.0, 4.0), vec2(22.0, 22.0));
        if over
            && chip(ui, ui.painter(), cross, r.id.with("remove"), icons::X)
                .on_hover_text(t!("Take it off this list, the file stays"))
                .clicked()
        {
            remove = Some(path.clone());
        } else if r.clicked() {
            open = Some(path.clone());
        }
        r.context_menu(|ui| {
            if ui.button(t!("Open")).clicked() {
                open = Some(path.clone());
            }
            if ui.button(t!("Take off this list")).clicked() {
                remove = Some(path.clone());
            }
        });
        if !over || !ui.rect_contains_pointer(cross) {
            r.on_hover_text(path.display().to_string());
        }
    }
    if let Some(p) = remove {
        ed.settings.recent.retain(|x| *x != p);
        if let Err(e) = ed.settings.save() {
            ed.complain(e);
        }
    } else if let Some(p) = open {
        ed.go(Then::Open(p));
    }
}

fn drafts(ed: &mut Editor, ui: &mut Ui) {
    if ed.files.lost.is_empty() {
        return;
    }
    heading(ui, t!("Continue where you left off?"), |_| {});
    let (mut open, mut delete) = (None, None);
    for (i, rect) in cards(ui, ed.files.lost.len()).into_iter().enumerate() {
        let l = &ed.files.lost[i];
        let pic = rect.with_max_y(rect.bottom() - WORDS);
        // the pictures are numbered as they were at the start
        image(ui.painter(), pic, ed.files.start.about.get(&What::Draft(l.number)));
        let name = l.work.path.as_ref().and_then(|p| p.file_stem()).map_or(t!("Project without a name").into(), |s| s.to_string_lossy());
        match &l.trouble {
            None => {
                let about = tf!("{}, {}. Not saved when rustcut closed", clock(l.work.project.main_secs()), ago(l.age));
                words(ui, rect, &name, &about, theme::DIM)
            }
            Some(e) => words(ui, rect, &name, &tf!("Can not be opened: {e}"), theme::BAD),
        }
        let low = Rect::from_min_max(pos2(pic.left() + 6.0, pic.bottom() - theme::BAR - 6.0), pic.max - vec2(6.0, 6.0));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(low).id_salt(i).layout(Layout::left_to_right(Align::Center)));
        if l.trouble.is_none() && ui.add(main("Continue")).clicked() {
            open = Some(i);
        }
        if ui.add(big("Delete")).on_hover_text(t!("Throw this draft away")).clicked() {
            delete = Some(i);
        }
    }
    ui.add_space(12.0);
    if let Some(i) = delete {
        ed.files.lost.remove(i).slot.remove();
    } else if let Some(i) = open {
        let l = ed.files.lost.remove(i);
        ed.leave_start();
        ed.restore(l);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::tests::{clear, dir, make};
    use crate::model::Clip;

    #[test]
    fn projects_get_a_picture_and_keep_it() {
        let d = dir("startpage");
        // black for a second, then red
        let film = d.join("a.mp4");
        let src = "color=black:s=64x36:r=30:d=4,format=rgb24,geq=r='255*gt(N,29)':g=0:b=0";
        make(&["-f", "lavfi", "-i", src, "-pix_fmt", "yuv420p"], &film);
        let mut p = Project { w: 1080, h: 1920, ..Default::default() };
        p.media.push(crate::model::Media { id: 100, ..crate::media::probe(&film).unwrap() });
        let mut c = Clip::new(1, Kind::Media(100), 0, 120);
        c.anim(crate::model::Param::Scale).v = 4.0; // fills the tall picture
        p.tracks[0].clips.push(c);
        // it was saved with another timeline open, which is empty
        let other = p.new_line();
        p.open_line(other);
        let (good, bad) = (d.join("ü 日本.rustcut"), d.join("gone.rustcut"));
        p.save(&good).unwrap();
        let cache = d.join("pictures");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("old"), "x").unwrap();
        let gpu = Gpu::headless().unwrap();
        let run = |drafts: Vec<Arc<Project>>| {
            let (tx, rx) = channel();
            look(vec![good.clone(), bad.clone()], drafts, gpu.clone(), &cache, &tx, || ());
            drop(tx);
            rx.into_iter().collect::<Vec<_>>()
        };
        for round in 0..2 {
            let news = run(vec![]);
            let about = |path: &PathBuf| {
                news.iter().find_map(|n| {
                    if let News::About(What::File(p), a) = n
                        && p == path
                    {
                        Some(*a)
                    } else {
                        None
                    }
                })
            };
            assert!(about(&good).unwrap().is_some_and(|a| (a.0 - 4.0).abs() < 0.01) && about(&bad) == Some(None));
            let pics: Vec<&Frame> = news.iter().filter_map(|n| if let News::Picture(_, f) = n { Some(f) } else { None }).collect();
            assert_eq!((pics.len(), pics[0].w, pics[0].h), (1, 120, 216), "round {round}");
            let middle = &pics[0].data[(108 * 120 + 60) * 4..][..3];
            assert!(middle[0] > 200 && middle[1] < 40, "{middle:?}");
            // what no project uses any more is gone, the one that is there is read the next time
            assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
        }
        // Windows waits until the last ffmpeg has let go of it
        let gone = (0..500).any(|_| std::fs::remove_file(&film).is_ok() || std::thread::sleep(Duration::from_millis(10)) != ());
        assert!(gone);
        assert!(run(vec![]).iter().any(|n| matches!(n, News::Picture(..))), "it came from the cache");
        // drafts, one of them empty
        let news = run(vec![Arc::new(Project::default()), Arc::new(p.clone())]);
        assert!(!news.iter().any(|n| matches!(n, News::Picture(What::Draft(0), _))));
        clear(&d);
    }
}
