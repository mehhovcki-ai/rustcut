use crate::model::*;
use crate::ui::widgets::{self, big, chip, choice, clock, drop_frame, dropdown, elide, ghost, grid, icons, main, modal, ring};
use crate::ui::{Action, Ask, Editor, Swap, theme};
use eframe::egui::{self, Align2, Color32, Painter, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Default)]
enum Sort {
    #[default]
    Added,
    Name,
    Kind,
    Length,
    Rating,
}

/// how the bin looks at the files, nothing of this belongs to the project
#[derive(Clone, Default)]
struct View {
    list: bool,
    sort: Sort,
    filter: String,
    bin: Bin,
    duplicates: Option<Scan>,
    details: Option<Id>,
    remove: Option<Id>,
    missing: Arc<Mutex<HashSet<PathBuf>>>,
    /// when the files were last looked for, and which ones
    looked: Option<(Instant, Vec<PathBuf>)>,
}

impl View {
    /// Which files are gone. Looks on the disk in the background, a network drive can take seconds.
    fn check(&mut self, ed: &Editor) {
        let old = |(at, files): &(Instant, Vec<PathBuf>)| {
            at.elapsed() > Duration::from_secs(3) || !files.iter().eq(ed.p.media.iter().filter(|m| !m.is_line()).map(|m| &m.path))
        };
        if !self.looked.as_ref().is_none_or(old) {
            return;
        }
        let files: Vec<PathBuf> = ed.p.media.iter().filter(|m| !m.is_line()).map(|m| m.path.clone()).collect();
        self.looked = Some((Instant::now(), files.clone()));
        let (missing, ctx) = (self.missing.clone(), ed.ctx.clone());
        std::thread::spawn(move || {
            let gone: HashSet<PathBuf> = files.into_iter().filter(|p| !p.exists()).collect();
            let mut missing = missing.lock().unwrap();
            if *missing != gone {
                *missing = gone;
                ctx.request_repaint();
            }
        });
    }
}

#[derive(Clone, Copy)]
enum Do {
    Add(Id),
    Find(Id),
    Source(Id),
    Details(Id),
    Remove(Id),
    Light(Id),
    Next(Id),
    Swap(Id),
}

/// The imported files.
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let id = egui::Id::unique("media bin");
    let mut view: View = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    view.check(ed);
    let run = if ed.p.media.is_empty() {
        empty(ed, ui);
        None
    } else {
        tools(ed, ui, &mut view);
        ui.add_space(4.0);
        items(ed, ui, &view)
    };
    match run {
        Some(Do::Add(m)) => add(ed, m),
        Some(Do::Swap(m)) => ed.ask(Ask::Replace(Swap::File(m))),
        Some(Do::Find(m)) => ed.ask(Ask::Relink(m)),
        Some(Do::Source(m)) => ed.source_open(m, None),
        Some(Do::Details(m)) => view.details = Some(m),
        Some(Do::Remove(m)) if uses(&ed.p, m) > 0 => view.remove = Some(m),
        Some(Do::Remove(m)) => remove(ed.edit(), m),
        Some(Do::Light(m)) => ed.lit = Some(m).filter(|m| ed.lit != Some(*m)),
        Some(Do::Next(m)) => {
            ed.lit = Some(m);
            if let Some((start, id)) = next(&ed.p, m, ed.head()) {
                ed.sel = [id].into();
                ed.seek(start);
            }
        }
        None => {}
    }
    details(ed, &mut view);
    confirm(ed, &mut view);
    ui.data_mut(|d| d.insert_temp(id, view));
}

fn tools(ed: &mut Editor, ui: &mut Ui, view: &mut View) {
    ui.horizontal(|ui| {
        if ui.button("Import").on_hover_text("Add files to the project").clicked() {
            ed.act(Action::Import);
        }
        bins(ed, ui, view);
        let end = ui.available_rect_before_wrap();
        let rect = Rect::from_min_size(pos2(end.right() - 64.0, end.top()), vec2(60.0, theme::ROW));
        ui.allocate_rect(rect, Sense::hover());
        if let Some(i) = choice(ui, rect, &[(icons::SQUARES_FOUR, "Grid", !view.list), (icons::LIST_BULLETS, "List", view.list)]) {
            view.list = i == 1;
        }
    });
    let line = vec2(ui.available_width() - 4.0, theme::ROW);
    ui.allocate_ui_with_layout(line, egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let name = |s: Sort| match s {
            Sort::Added => "Added",
            Sort::Name => "Name",
            Sort::Kind => "Type",
            Sort::Length => "Length",
            Sort::Rating => "Rating",
        };
        dropdown("sort", 80.0, name(view.sort)).show_ui(ui, |ui| {
            for s in [Sort::Added, Sort::Name, Sort::Kind, Sort::Length, Sort::Rating] {
                ui.selectable_value(&mut view.sort, s, name(s));
            }
        });
        ui.add(TextEdit::singleline(&mut view.filter).hint_text("Name, tags, notes").desired_width(f32::INFINITY));
    });
}

/// the whole empty area is the button
fn empty(ed: &mut Editor, ui: &mut Ui) {
    let area = ui.available_rect_before_wrap().shrink2(vec2(0.0, 6.0));
    let r = ui.allocate_rect(area, Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Import"));
    drop_frame(ui, area, r.hovered());
    if ed.importing > 0 {
        ui.put(Rect::from_center_size(area.center(), vec2(24.0, 24.0)), egui::Spinner::new());
    } else {
        widgets::empty(ui, area, icons::PLUS, "Drop files here or click", "Video, sound and pictures");
    }
    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        ed.act(Action::Import);
    }
}

fn items(ed: &Editor, ui: &mut Ui, view: &View) -> Option<Do> {
    let word = view.filter.trim().to_lowercase();
    let missing = view.missing.lock().unwrap();
    let used = if view.bin == Bin::Unused { in_use(&ed.p) } else { HashSet::new() };
    let scan = view.duplicates.as_ref().map(|s| s.result.lock().unwrap());
    let mut files: Vec<&Media> =
        ed.p.media
            .iter()
            .filter(|m| {
                if m.is_line() || !matches_filter(m, &word) {
                    return false;
                }
                match &view.bin {
                    Bin::All => true,
                    Bin::Named(name) => m.catalogue.bin.trim() == name,
                    Bin::Unused => !used.contains(&m.id),
                    Bin::Missing => missing.contains(&m.path),
                    Bin::Best => m.catalogue.rating >= 4,
                    Bin::Duplicates => scan.as_deref().and_then(|s| s.as_ref()).is_some_and(|s| s.files.contains(&m.path)),
                }
            })
            .collect();
    match view.sort {
        Sort::Added => {}
        Sort::Name => files.sort_by_cached_key(|m| m.name.to_lowercase()),
        Sort::Kind => files.sort_by_cached_key(|m| (kind(m), m.name.to_lowercase())),
        Sort::Length => files.sort_by(|a, b| length(a).total_cmp(&length(b))),
        Sort::Rating => files.sort_by_key(|m| std::cmp::Reverse(m.catalogue.rating)),
    }
    if view.bin == Bin::Duplicates {
        let Some(done) = scan.as_deref().and_then(|s| s.as_ref()) else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak("Comparing files…");
            });
            return None;
        };
        if done.skipped > 0 {
            ui.weak(format!("{} files could not be compared", done.skipped));
        }
    }
    if files.is_empty() {
        ui.weak("No files match");
    }
    let mut run = None;
    let mut add = |ui: &mut Ui, i: usize, rect: Rect| {
        let m: &Media = files[i];
        run = item(ed, ui, m, missing.contains(&m.path), view.list, rect).or(run);
    };
    if view.list {
        ui.spacing_mut().item_spacing.y = 1.0;
        grid(ui, files.len(), f32::INFINITY, |_| theme::BAR, &mut add);
    } else {
        grid(ui, files.len(), 104.0, |w| (w * 9.0 / 16.0).round() + 34.0, &mut add);
    }
    run
}

fn item(ed: &Editor, ui: &mut Ui, m: &Media, missing: bool, list: bool, rect: Rect) -> Option<Do> {
    let id = egui::Id::unique(("media", m.id));
    let r = ui.interact(rect, id, Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &m.name));
    let over = r.contains_pointer();
    let paint = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if over && list {
        paint.rect_filled(rect, theme::ROUND, theme::RAISED);
    }
    let pic = if list {
        Rect::from_min_size(rect.min + vec2(2.0, 2.0), vec2(43.0, 24.0))
    } else {
        Rect::from_min_size(rect.min, vec2(rect.width(), rect.height() - 34.0))
    };
    // moving across the picture runs through the file
    let at = ui.input(|i| i.pointer.hover_pos()).filter(|p| over && pic.contains(*p) && !m.still);
    let at = at.map(|p| (p.x - pic.left()) / pic.width());
    picture(ed, &paint, pic, m, at);
    if let Some(x) = ed.proxies.progress(&m.path) {
        let y = pic.bottom() - 1.0;
        paint.hline(pic.left()..=pic.left() + x * pic.width(), y, Stroke::new(2.0, theme::DIM));
    }
    if ed.lit == Some(m.id) || over && !list {
        ring(&paint, pic, ed.lit == Some(m.id));
    }

    let mut run = None;
    let time = at.map_or(m.dur, |x| x as f64 * m.dur);
    let about = if missing { "Missing" } else { kind(m) };
    let color = if missing { theme::BAD } else { theme::DIM };
    let small = theme::SMALL;
    // the button on the right, then the length, the name gets what is left
    let button = |w: f32| {
        let corner =
            if list { pos2(rect.right() - w - 2.0, rect.center().y - 11.0) } else { pos2(pic.right() - w - 4.0, pic.bottom() - 26.0) };
        Rect::from_min_size(corner, vec2(w, 22.0))
    };
    if list {
        let find = button(54.0);
        let mut right = rect.right() - 4.0;
        if missing {
            right = find.left() - 6.0;
        } else if over {
            right = button(22.0).left() - 6.0;
        } else if !m.still {
            right = paint.text(pos2(right, rect.center().y), Align2::RIGHT_CENTER, clock(time), small.clone(), theme::DIM).left() - 8.0;
        }
        if rect.width() > 230.0 {
            right =
                paint.text(pos2(right.min(rect.right() - 44.0), rect.center().y), Align2::RIGHT_CENTER, about, small, color).left() - 8.0;
        }
        let left = pic.right() + 7.0;
        elide(&paint, pos2(left, rect.center().y), right - left, &m.name, theme::BODY, if missing { theme::BAD } else { theme::TEXT });
    } else {
        elide(&paint, pos2(pic.left(), pic.bottom() + 10.0), rect.width(), &m.name, theme::BODY, theme::TEXT);
        let y = pic.bottom() + 25.0;
        paint.text(pos2(pic.left(), y), Align2::LEFT_CENTER, about, small.clone(), color);
        if !m.still {
            paint.text(pos2(pic.right(), y), Align2::RIGHT_CENTER, clock(time), small, theme::DIM);
        }
    }

    if missing {
        if !list {
            paint.rect_stroke(pic, theme::ROUND, Stroke::new(1.0, theme::BAD), StrokeKind::Inside);
        }
        let find = if list { button(54.0) } else { Rect::from_center_size(pic.center(), vec2(60.0, 22.0)) };
        if chip(ui, &paint, find, id.with("find"), "Find file").clicked() {
            run = Some(Do::Find(m.id));
        }
    } else if over && chip(ui, &paint, button(22.0), id.with("add"), icons::PLUS).on_hover_text("Add at the playhead").clicked() {
        run = Some(Do::Add(m.id));
    }

    r.dnd_set_drag_payload(m.id);
    if r.dragged()
        && let Some(p) = ui.ctx().pointer_latest_pos()
    {
        ghost(ui.ctx(), p, &m.name, |paint, r| picture(ed, paint, r, m, None));
    }
    if r.clicked() && !r.double_clicked() {
        run = Some(Do::Light(m.id));
    }
    if r.double_clicked() {
        run = Some(if missing { Do::Find(m.id) } else { Do::Add(m.id) });
    }
    r.context_menu(|ui| {
        for (name, what) in [
            ("Add to timeline", Do::Add(m.id)),
            ("Open in Source", Do::Source(m.id)),
            ("Next use on the timeline", Do::Next(m.id)),
            ("Replace everywhere", Do::Swap(m.id)),
            ("Find file", Do::Find(m.id)),
            ("Details, bin and tags", Do::Details(m.id)),
            ("Remove from project", Do::Remove(m.id)),
        ] {
            let can = !matches!(what, Do::Next(_) | Do::Swap(_)) || uses(&ed.p, m.id) > 0;
            if ui.add_enabled(can, egui::Button::new(name)).clicked() {
                run = Some(what);
                ui.close();
            }
        }
    });
    run
}

/// what a file looks like, `at` is the place under the mouse from 0 to 1
fn picture(ed: &Editor, paint: &Painter, rect: Rect, m: &Media, at: Option<f32>) {
    paint.rect_filled(rect, theme::ROUND, theme::BACK);
    if m.video {
        if let Some(Some(s)) = ed.strips.get(&m.path) {
            let k = (rect.width() / s.aspect).min(rect.height());
            // without mouse a moment from inside the file, the first frame is often black
            let secs = at.unwrap_or(0.1) as f64 * m.dur;
            paint.image(s.tex.id(), Rect::from_center_size(rect.center(), vec2(k * s.aspect, k)), s.uv(secs), Color32::WHITE);
        }
    } else {
        wave(ed, paint, rect, m);
    }
    if let Some(x) = at {
        paint.vline(rect.left() + x * rect.width(), rect.y_range(), Stroke::new(1.0, theme::TEXT));
    }
}

fn wave(ed: &Editor, paint: &Painter, rect: Rect, m: &Media) {
    paint.rect_filled(rect, theme::ROUND, theme::body(theme::AUDIO_CLIP));
    let n = (rect.width() / 3.0) as usize;
    let pcm = ed.bank.peek(m, crate::audio::Heard::plain());
    for i in 0..n {
        let loud = match &pcm {
            Some(pcm) => {
                let (a, b) = (i * pcm.peaks.len() / n, (i + 1) * pcm.peaks.len() / n);
                // a few samples of each part are enough at this size
                pcm.peaks[a..b].iter().step_by(((b - a) / 32).max(1)).max().map_or(0.0, |v| *v as f32 / 255.0)
            }
            // a flat line says sound without making up a waveform
            None => 0.0,
        };
        let h = (loud * rect.height() * 0.8).max(1.5);
        let c = pos2(rect.left() + (i as f32 + 0.5) * rect.width() / n as f32, rect.center().y);
        paint.rect_filled(Rect::from_center_size(c, vec2(1.5, h)), 0.0, theme::TEXT.gamma_multiply(0.7));
    }
}

pub fn add(ed: &mut Editor, media: Id) {
    let (head, sel) = (ed.head(), ed.sel.clone());
    let p = ed.edit();
    let Some((kind, mut c)) = p.clip_from(media, head) else { return };
    let (id, main) = (c.id, p.of_kind(TrackKind::Video).first().copied());
    match main.filter(|&t| kind == TrackKind::Video && p.magnetic && !p.tracks[t].lock) {
        // the clips of the main track make room, one more on top would hide them
        Some(t) => {
            c.start = gap(&p.tracks[t], head, &sel);
            let start = c.start;
            ed.edit().insert(t, c);
            ed.seek(start);
        }
        None => p.place(kind, c),
    }
    ed.sel = [id].into();
}

/// The cut of the main track closest to the playhead. Right after the selected clip when the
/// playhead is on it, so files added one after the other end up in that order.
fn gap(main: &Track, head: i64, sel: &BTreeSet<Id>) -> i64 {
    if let Some(c) = main.at(head).map(|i| &main.clips[i]).filter(|c| sel.contains(&c.id)) {
        return c.end();
    }
    main.clips.iter().flat_map(|c| [c.start, c.end()]).min_by_key(|t| (t - head).abs()).unwrap_or(0)
}

/// start and id of the next clip with this file, after the last one comes the first
fn next(p: &Project, media: Id, head: i64) -> Option<(i64, Id)> {
    let all = || p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.kind == Kind::Media(media)).map(|c| (c.start, c.id));
    all().filter(|c| c.0 > head).min().or_else(|| all().min())
}

fn uses(p: &Project, media: Id) -> usize {
    p.uses(media)
}

/// Keep references on closed timelines valid, too.
fn remove(p: &mut Project, media: Id) {
    p.remove_media(media);
}

fn confirm(ed: &mut Editor, view: &mut View) {
    let Some(m) = view.remove.and_then(|id| ed.p.media(id)).cloned() else {
        view.remove = None;
        return;
    };
    let removed = ed.p.all_tracks().flat_map(|t| &t.clips).filter(|c| c.media() == Some(m.id)).count();
    let kept = uses(&ed.p, m.id) - removed;
    let clips = |n| if n == 1 { "1 clip".to_string() } else { format!("{n} clips") };
    let r = modal(&ed.ctx.clone(), "remove media", 300.0, |ui| {
        ui.heading(format!("Remove {}?", m.name));
        if removed > 0 {
            ui.weak(format!("This removes {} from the project's timelines.", clips(removed)));
        }
        if kept > 0 {
            ui.weak(format!("This clears alternate takes or transition pictures that use this file on {}.", clips(kept)));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add(main("Remove from project")).clicked() {
                remove(ed.edit(), m.id);
                ui.close();
            }
            if ui.add(big("Cancel")).clicked() {
                ui.close();
            }
        });
    });
    if r.should_close() {
        view.remove = None;
    }
}

fn details(ed: &mut Editor, view: &mut View) {
    let Some(m) = view.details.and_then(|id| ed.p.media(id)) else {
        view.details = None;
        return;
    };
    let yes = |b: bool| if b { "Yes" } else { "No" }.to_string();
    let mut lines = vec![("Type", kind(m).to_string())];
    if !m.still {
        lines.push(("Length", clock(m.dur)));
    }
    if m.video {
        lines.push(("Codec", m.vcodec.clone()));
        lines.push(("Size", format!("{} x {}", m.w, m.h)));
        if !m.still {
            lines.push(("Frame rate", format!("{} fps", (m.fps * 1000.0).round() / 1000.0)));
        }
        lines.push(("HDR", yes(m.hdr)));
        lines.push(("Transparent", yes(m.alpha)));
        lines.push(("Sound", yes(m.audio)));
    }
    let n = uses(&ed.p, m.id);
    lines.push(("Used", if n == 1 { "once".into() } else { format!("{n} times") }));
    lines.push(("File", m.path.display().to_string()));
    let mut info = m.catalogue.clone();
    let r = modal(&ed.ctx, "media details", 360.0, |ui| {
        ui.add(egui::Label::new(RichText::new(&m.name).heading()).truncate());
        ui.add_space(4.0);
        egui::Grid::new("catalogue").num_columns(2).show(ui, |ui| {
            ui.label("Bin");
            ui.add(TextEdit::singleline(&mut info.bin).hint_text("Choose a name").char_limit(100));
            ui.end_row();
            ui.label("Tags");
            ui.add(TextEdit::singleline(&mut info.tags).hint_text("Night, wide, take 2").char_limit(500));
            ui.end_row();
            ui.label("Rating");
            ui.add(egui::Slider::new(&mut info.rating, 0..=5).suffix(" / 5"));
            ui.end_row();
            ui.label("Notes");
            ui.add(TextEdit::multiline(&mut info.notes).desired_rows(2).char_limit(4096));
            ui.end_row();
        });
        ui.separator();
        egui::ScrollArea::vertical().max_height(190.0).show(ui, |ui| {
            egui::Grid::new("details").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                for (name, value) in lines {
                    ui.weak(name);
                    ui.add(egui::Label::new(value).wrap().selectable(true));
                    ui.end_row();
                }
            });
        });
        ui.add_space(8.0);
        if ui.add(big("Close")).clicked() {
            ui.close();
        }
    });
    if info != m.catalogue {
        let id = m.id;
        if let Some(m) = ed.edit().media.iter_mut().find(|m| m.id == id) {
            m.catalogue = info;
        }
    }
    if r.should_close() {
        view.details = None;
    }
}

fn kind(m: &Media) -> &'static str {
    match (m.video, m.still) {
        (true, true) => "Picture",
        (true, false) => "Video",
        _ => "Sound",
    }
}

fn length(m: &Media) -> f64 {
    if m.still { 0.0 } else { m.dur }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_a_file_takes_its_clips_along() {
        let mut p = Project::default();
        for id in [1, 2] {
            p.media.push(Media { id, dur: 2.0, video: true, w: 16, h: 16, ..Default::default() });
        }
        p.next_id = 3;
        for m in [1, 2, 1] {
            let (kind, c) = p.clip_from(m, 0).unwrap();
            p.place(kind, c);
        }
        // from one use to the next and around again
        let starts: Vec<i64> = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.kind == Kind::Media(1)).map(|c| c.start).collect();
        let (a, b) = (starts[0].min(starts[1]), starts[0].max(starts[1]));
        let at = |head| next(&p, 1, head).unwrap().0;
        assert_eq!((at(b), at(a), next(&p, 9, 0)), (a, if a == b { a } else { b }, None));
        p.tracks[0].lock = true;
        assert_eq!(uses(&p, 1), 2);
        remove(&mut p, 1);
        assert_eq!((uses(&p, 1), uses(&p, 2), p.media.len()), (0, 1, 1));
    }

    #[test]
    fn added_files_line_up_on_the_main_track() {
        let mut p = Project::default();
        let mut sel = BTreeSet::new();
        for (id, start, len) in [(1, 0, 100), (2, 100, 50)] {
            p.tracks[0].clips.push(Clip::new(id, Kind::Media(1), start, len));
        }
        assert_eq!([10, 60, 120, 900].map(|head| gap(&p.tracks[0], head, &sel)), [0, 100, 100, 150]);
        sel.insert(1);
        assert_eq!(gap(&p.tracks[0], 0, &sel), 100);
        p.tracks[0].clips.clear();
        assert_eq!(gap(&p.tracks[0], 70, &sel), 0);
    }
}

#[derive(Clone, Default, PartialEq)]
enum Bin {
    #[default]
    All,
    Named(String),
    Unused,
    Missing,
    Best,
    Duplicates,
}

impl Bin {
    fn title(&self) -> &str {
        match self {
            Bin::All => "All files",
            Bin::Unused => "Unused",
            Bin::Missing => "Missing",
            Bin::Best => "4–5 stars",
            Bin::Duplicates => "Duplicates",
            Bin::Named(name) => name,
        }
    }
}

fn in_use(p: &Project) -> HashSet<Id> {
    let mut ids = HashSet::new();
    for c in p.all_tracks().flat_map(|t| &t.clips) {
        if let Kind::Media(m) = c.kind {
            ids.insert(m);
        }
        ids.extend(c.takes.iter().map(|t| t.media));
        ids.extend(c.trans.iter().filter_map(|tr| tr.picture));
    }
    ids
}

fn matches_filter(m: &Media, word: &str) -> bool {
    if word.is_empty() {
        return true;
    }
    let cat = &m.catalogue;
    let fields = format!("{} {} {} {} {}", m.name, cat.bin, cat.tags, cat.notes, kind(m)).to_lowercase();
    word.split_whitespace().all(|w| fields.contains(w))
}

#[derive(Clone)]
struct Scan {
    sources: Vec<PathBuf>,
    result: Arc<Mutex<Option<Duplicates>>>,
}

#[derive(Default)]
struct Duplicates {
    files: HashSet<PathBuf>,
    skipped: usize,
}

fn bins(ed: &Editor, ui: &mut Ui, view: &mut View) {
    let names: BTreeSet<_> = ed.p.media.iter().map(|m| m.catalogue.bin.trim()).filter(|s| !s.is_empty()).collect();
    if let Bin::Named(name) = &view.bin
        && !names.contains(name.as_str())
    {
        view.bin = Bin::All;
    }
    let mut refresh = false;
    dropdown("bin", (ui.available_width() - 78.0).clamp(72.0, 140.0), view.bin.title().to_string()).show_ui(ui, |ui| {
        for bin in [Bin::All, Bin::Unused, Bin::Missing, Bin::Best, Bin::Duplicates] {
            if ui.selectable_label(view.bin == bin, bin.title()).clicked() {
                refresh = bin == Bin::Duplicates;
                view.bin = bin;
            }
        }
        ui.separator();
        for name in names {
            ui.selectable_value(&mut view.bin, Bin::Named(name.into()), name);
        }
        ui.weak("Right click a file to edit its bin and tags");
    });
    if view.bin != Bin::Duplicates {
        return;
    }
    let files = || ed.p.media.iter().filter(|m| !m.is_line()).map(|m| &m.path);
    if let Some(scan) = &view.duplicates
        && scan.sources.iter().eq(files())
        && (!refresh || scan.result.lock().unwrap().is_none())
    {
        return;
    }
    let sources: Vec<_> = files().cloned().collect();
    let result = Arc::new(Mutex::new(None));
    view.duplicates = Some(Scan { sources: sources.clone(), result: result.clone() });
    let ctx = ed.ctx.clone();
    std::thread::spawn(move || {
        let found = duplicates(&sources, || Arc::strong_count(&result) == 1);
        *result.lock().unwrap() = Some(found);
        ctx.request_repaint();
    });
}

/// Compare equal-size files in bounded chunks, never reporting a match based just on a name or sample.
fn duplicates(files: &[PathBuf], cancelled: impl Fn() -> bool) -> Duplicates {
    use std::fs::File;
    use std::io::Read;
    let mut left = vec![0u8; 128 * 1024];
    let mut right = left.clone();
    let mut same = |a: &PathBuf, b: &PathBuf, mut bytes: u64| -> std::io::Result<bool> {
        let (mut a, mut b) = (File::open(a)?, File::open(b)?);
        while bytes > 0 {
            if cancelled() {
                return Ok(false);
            }
            let n = bytes.min(left.len() as u64) as usize;
            a.read_exact(&mut left[..n])?;
            b.read_exact(&mut right[..n])?;
            if left[..n] != right[..n] {
                return Ok(false);
            }
            bytes -= n as u64;
        }
        Ok(a.read(&mut left[..1])? == 0 && b.read(&mut right[..1])? == 0)
    };
    let mut result = Duplicates::default();
    let mut by_size: HashMap<u64, Vec<&PathBuf>> = HashMap::new();
    for path in files {
        if cancelled() {
            break;
        }
        let Some(len) = path.metadata().ok().filter(|m| m.is_file()).map(|m| m.len()) else {
            result.skipped += 1;
            continue;
        };
        let group = by_size.entry(len).or_default();
        let mut matched = false;
        let mut error = false;
        for other in group.iter() {
            if cancelled() {
                return result;
            }
            match same(path, other, len) {
                Ok(true) => {
                    result.files.extend([path.clone(), (*other).clone()]);
                    matched = true;
                    break;
                }
                Ok(false) => {}
                Err(_) => error = true,
            }
        }
        if !matched {
            if error {
                result.skipped += 1;
            }
            group.push(path);
        }
    }
    result
}

#[test]
fn bin_filters_keep_alternate_takes_and_read_full_files() {
    let mut p = Project::default();
    let mut c = Clip::new(4, Kind::Media(1), 0, 5);
    c.takes = vec![Recorded { media: 2, at: 0.0 }];
    p.tracks[0].clips.push(c);
    assert_eq!(in_use(&p), [1, 2].into());
    remove(&mut p, 2);
    assert_eq!(in_use(&p), [1].into());
    let mut m = Media { name: "One".into(), ..Default::default() };
    m.catalogue.tags = "Night".into();
    m.catalogue.notes = "Zażółć".into();
    assert!(matches_filter(&m, "one night zażółć"));
    let dir = crate::media::tests::dir("bin-duplicates");
    let paths = ["first", "copy", "other", "missing"].map(|s| dir.join(s));
    let mut bytes = vec![0; 140000];
    for file in &paths[..2] {
        std::fs::write(file, &bytes).unwrap();
    }
    bytes[139999] = 9;
    std::fs::write(&paths[2], &bytes).unwrap();
    let found = duplicates(&paths, || false);
    assert_eq!(found.files, paths[..2].iter().cloned().collect());
    assert_eq!(found.skipped, 1);
    assert!(duplicates(&paths, || true).files.is_empty());
    crate::media::tests::clear(&dir);
}
