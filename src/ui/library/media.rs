use crate::lock::Mutex;
use crate::model::*;
use crate::ui::widgets::{self, big, chip, choice, drop_frame, dropdown, elide, ghost, grid, icons, main, modal, ring, seen};
use crate::ui::workspace::Panel;
use crate::ui::{Action, Ask, Editor, Swap, theme};
use eframe::egui::{self, Align2, Color32, Painter, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};
use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Default)]
enum Sort {
    #[default]
    Added,
    Name,
    Kind,
    Length,
}

/// how the bin looks at the files, nothing of this belongs to the project
#[derive(Clone, Default)]
struct View {
    list: bool,
    sort: Sort,
    filter: String,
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
    /// timelines only
    Open(Id),
    Name(Id),
    Copy(Id),
}

/// The imported files.
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    bin(ed, ui, false);
}

/// the files, or only those that are nothing but `sound`
pub fn bin(ed: &mut Editor, ui: &mut Ui, sound: bool) {
    let id = egui::Id::unique(("media bin", sound));
    let mut view: View = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    view.check(ed);
    let none = !ed.p.media.iter().any(|m| !sound || is_sound(m));
    if !none || sound {
        tools(ed, ui, &mut view, sound, none);
        ui.add_space(4.0);
    }
    let run = if none {
        empty(ed, ui, sound);
        None
    } else {
        items(ed, ui, &view, sound)
    };
    match run {
        Some(Do::Add(m)) => add(ed, m),
        Some(Do::Swap(m)) => ed.ask(Ask::Replace(Swap::File(m))),
        Some(Do::Find(m)) => ed.ask(Ask::Relink(m)),
        Some(Do::Source(m)) => ed.source_open(m, None),
        Some(Do::Details(m)) => view.details = Some(m),
        Some(Do::Remove(m)) if m == ed.p.open => ed.say("This timeline is open. Go to another one to remove it"),
        Some(Do::Remove(m)) if ed.p.uses(m) > 0 => view.remove = Some(m),
        Some(Do::Remove(m)) => {
            // a file is still on the disk, but a timeline is work that is nowhere else. Nothing is lost, so nobody is asked
            let line = ed.p.media(m).filter(|m| m.is_line()).map(|m| m.shown().to_string());
            let guides = ed.p.all_tracks().flat_map(|t| &t.clips).any(|c| c.trans.as_ref().is_some_and(|t| t.picture == Some(m)));
            ed.edit().remove_media(m);
            if let Some(name) = line {
                ed.say(tf!("{name} is removed. Undo brings it back"));
            } else if guides {
                ed.say("A transition has lost its picture. Undo brings it back");
            }
        }
        Some(Do::Open(m)) => ed.open_line(m),
        Some(Do::Name(m)) => ed.name_line(m),
        Some(Do::Copy(m)) => _ = ed.edit().copy_line(m),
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

fn is_sound(m: &Media) -> bool {
    !m.video && !m.is_line()
}

fn tools(ed: &mut Editor, ui: &mut Ui, view: &mut View, sound: bool, none: bool) {
    ui.horizontal(|ui| {
        if ui.button(t!("Import")).on_hover_text(t!("Add files to the project")).clicked() {
            ed.act(Action::Import);
        }
        if sound {
            let record = t!("Record your voice");
            let wide = ui.available_width() > 170.0;
            let r = if wide { ui.button(record) } else { widgets::icon_button(ui, icons::MICROPHONE, None, record) };
            if r.on_hover_text(t!("Record the microphone while the video plays")).clicked() {
                ed.show_panel = Some(Panel::Record);
            }
        }
        if none {
            return;
        }
        let end = ui.available_rect_before_wrap();
        let rect = Rect::from_min_size(pos2(end.right() - 64.0, end.top()), vec2(60.0, theme::ROW));
        ui.allocate_rect(rect, Sense::hover());
        if let Some(i) = choice(ui, rect, &[(icons::SQUARES_FOUR, "Grid", !view.list), (icons::LIST_BULLETS, "List", view.list)]) {
            view.list = i == 1;
        }
    });
    if none {
        return;
    }
    let line = vec2(ui.available_width() - 4.0, theme::ROW);
    ui.allocate_ui_with_layout(line, egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let name = |s: Sort| match s {
            Sort::Added => t!("Added"),
            Sort::Name => t!("Name"),
            Sort::Kind => t!("Type"),
            Sort::Length => t!("Length"),
        };
        dropdown("sort", 80.0, name(view.sort)).show_ui(ui, |ui| {
            for s in [Sort::Added, Sort::Name, Sort::Kind, Sort::Length] {
                ui.selectable_value(&mut view.sort, s, name(s));
            }
        });
        ui.add(TextEdit::singleline(&mut view.filter).hint_text(t!("Search files")).desired_width(f32::INFINITY));
    });
}

/// the whole empty area is the button
fn empty(ed: &mut Editor, ui: &mut Ui, sound: bool) {
    let area = ui.available_rect_before_wrap().shrink2(vec2(0.0, 6.0));
    let r = ui.allocate_rect(area, Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Import")));
    drop_frame(ui, area, r.hovered());
    if ed.importing > 0 {
        ui.put(Rect::from_center_size(area.center(), vec2(24.0, 24.0)), egui::Spinner::new());
    } else if sound {
        // no shop with songs that cost something later, and nobody should wonder where they are
        let hint = t!("rustcut has no music of its own. Bring a song you are allowed to use, or look under Freesound");
        widgets::empty(ui, area, icons::MUSIC_NOTES, "Drop music or sounds here or click", hint);
    } else {
        widgets::empty(ui, area, icons::PLUS, "Drop files here or click", "Video, sound and pictures");
    }
    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        ed.act(Action::Import);
    }
}

fn items(ed: &Editor, ui: &mut Ui, view: &View, sound: bool) -> Option<Do> {
    let word = view.filter.trim().to_lowercase();
    let mut files: Vec<&Media> = ed.p.media.iter().filter(|m| (!sound || is_sound(m)) && m.name.to_lowercase().contains(&word)).collect();
    match view.sort {
        Sort::Added => {}
        Sort::Name => files.sort_by_cached_key(|m| m.name.to_lowercase()),
        Sort::Kind => files.sort_by_cached_key(|m| (kind(m), m.name.to_lowercase())),
        Sort::Length => files.sort_by(|a, b| length(a).total_cmp(&length(b))),
    }
    if files.is_empty() {
        ui.label(RichText::new(t!("No file with that name")).weak());
    }
    let missing = view.missing.lock().unwrap();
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
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, m.shown()));
    crate::ui::tutorial::spot(ui, ("file", m.id), rect);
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
    let about = match () {
        _ if missing => t!("Missing"),
        _ if m.is_line() && m.id == ed.p.open => t!("Open now"),
        _ => t!(kind(m)),
    };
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
            right = paint.text(pos2(right, rect.center().y), Align2::RIGHT_CENTER, widgets::length(time), small.clone(), theme::DIM).left()
                - 8.0;
        }
        if rect.width() > 230.0 {
            right =
                paint.text(pos2(right.min(rect.right() - 44.0), rect.center().y), Align2::RIGHT_CENTER, about, small, color).left() - 8.0;
        }
        let left = pic.right() + 7.0;
        elide(&paint, pos2(left, rect.center().y), right - left, &m.shown(), theme::BODY, if missing { theme::BAD } else { theme::TEXT });
    } else {
        elide(&paint, pos2(pic.left(), pic.bottom() + 10.0), rect.width(), &m.shown(), theme::BODY, theme::TEXT);
        let y = pic.bottom() + 25.0;
        paint.text(pos2(pic.left(), y), Align2::LEFT_CENTER, about, small.clone(), color);
        if !m.still {
            paint.text(pos2(pic.right(), y), Align2::RIGHT_CENTER, widgets::length(time), small, theme::DIM);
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
    } else if over && chip(ui, &paint, button(22.0), id.with("add"), icons::PLUS).on_hover_text(t!("Add at the playhead")).clicked() {
        run = Some(Do::Add(m.id));
    }

    r.dnd_set_drag_payload(m.id);
    if r.dragged()
        && let Some(p) = ui.ctx().pointer_latest_pos()
    {
        ghost(ui.ctx(), p, &m.shown(), |paint, r| picture(ed, paint, r, m, None));
    }
    if r.clicked() && !r.double_clicked() {
        run = Some(Do::Light(m.id));
    }
    if r.double_clicked() {
        run = Some(match () {
            _ if m.is_line() => Do::Open(m.id),
            _ if missing => Do::Find(m.id),
            _ => Do::Add(m.id),
        });
    }
    r.context_menu(|ui| {
        let line = [(t!("Open"), Do::Open(m.id)), (t!("Rename"), Do::Name(m.id)), (t!("Duplicate"), Do::Copy(m.id))];
        let own = if m.is_line() { &line[..] } else { &[] };
        for (name, what) in own.iter().copied().chain([
            (t!("Add to timeline"), Do::Add(m.id)),
            (t!("Open in Source"), Do::Source(m.id)),
            (t!("Next use on the timeline"), Do::Next(m.id)),
            (t!("Replace everywhere"), Do::Swap(m.id)),
            (t!("Find file"), Do::Find(m.id)),
            (t!("Show details"), Do::Details(m.id)),
            (t!("Remove from project"), Do::Remove(m.id)),
        ]) {
            if m.is_line() && matches!(what, Do::Find(_)) {
                continue;
            }
            let can = match what {
                Do::Next(_) => next(&ed.p, m.id, 0).is_some(),
                Do::Swap(_) => ed.p.uses(m.id) > 0,
                Do::Add(_) | Do::Source(_) if m.is_line() => ed.p.refuses(m.id).is_none(),
                Do::Open(_) | Do::Remove(_) => m.id != ed.p.open,
                _ => true,
            };
            if ui.add_enabled(can, egui::Button::new(name)).clicked() {
                run = Some(what);
                ui.close();
            }
        }
    });
    run
}

/// what a file looks like, `at` is the place under the mouse from 0 to 1
pub fn picture(ed: &Editor, paint: &Painter, rect: Rect, m: &Media, at: Option<f32>) {
    paint.rect_filled(rect, theme::ROUND, theme::BACK);
    if m.video {
        if let Some(s) = ed.strip_of(m) {
            let k = (rect.width() / s.aspect).min(rect.height());
            // without mouse a moment from inside the file, the first frame is often black
            let secs = at.unwrap_or(0.1) as f64 * m.dur;
            let (tex, uv) = ed.picture_of(m, secs, m.dur / rect.width() as f64, rect.width()).unwrap_or((s.tex.id(), s.uv(secs)));
            paint.image(tex, Rect::from_center_size(rect.center(), vec2(k * s.aspect, k)), uv, Color32::WHITE);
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
    if let Some(why) = p.refuses(media) {
        return ed.say(why);
    }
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

fn confirm(ed: &mut Editor, view: &mut View) {
    let Some(m) = view.remove.and_then(|id| ed.p.media(id)).cloned() else {
        view.remove = None;
        return;
    };
    let n = ed.p.uses(m.id);
    let clips = if n == 1 { t!("1 clip").to_string() } else { tf!("{n} clips") };
    let r = modal(&ed.ctx.clone(), "remove media", 300.0, |ui| {
        ui.heading(tf!("Remove {}?", seen(&m.shown())));
        ui.weak(match (n, ed.p.open == 0) {
            (1, true) => t!("1 clip on the timeline will be removed with it.").into(),
            (1, false) => t!("1 clip of this project will be removed with it.").into(),
            (n, true) => tf!("{n} clips on the timeline will be removed with it."),
            (n, false) => tf!("{n} clips of this project will be removed with it."),
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let words = if m.is_line() { tf!("Remove timeline and {clips}") } else { tf!("Remove file and {clips}") };
            if ui.add(main(&words)).clicked() {
                ed.edit().remove_media(m.id);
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

fn details(ed: &Editor, view: &mut View) {
    let Some(m) = view.details.and_then(|id| ed.p.media(id)) else {
        view.details = None;
        return;
    };
    let yes = |b: bool| if b { t!("Yes") } else { t!("No") }.to_string();
    let mut lines = vec![(t!("Type"), t!(kind(m)).to_string())];
    if !m.still {
        lines.push((t!("Length"), widgets::length(m.dur)));
    }
    if m.video {
        if !m.is_line() {
            lines.push((t!("Codec"), m.vcodec.clone()));
        }
        lines.push((t!("Size"), tf!("{} x {}", m.w, m.h)));
        if !m.still {
            lines.push((t!("Frame rate"), tf!("{} fps", crate::lang::point((m.fps * 1000.0).round() / 1000.0))));
        }
        if !m.is_line() {
            lines.push(("HDR", yes(m.hdr)));
            lines.push((t!("Transparent"), yes(m.alpha)));
        }
        lines.push((t!("Sound"), yes(m.audio)));
    }
    if let Some(c) = &m.credit {
        lines.push((t!("From"), tf!("{} on Freesound, {}", seen(&c.by), c.licence_name())));
        lines.push((t!("Its page"), c.link()));
    }
    let n = ed.p.uses(m.id);
    lines.push((t!("Used"), if n == 1 { t!("once").into() } else { tf!("{n} times") }));
    if !m.is_line() {
        lines.push((t!("File"), crate::model::away::shown(&m.path).display().to_string()));
    }
    let r = modal(&ed.ctx, "media details", 360.0, |ui| {
        ui.add(egui::Label::new(RichText::new(seen(&m.shown())).heading()).truncate());
        ui.add_space(4.0);
        egui::Grid::new("details").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
            for (name, value) in lines {
                ui.weak(name);
                ui.add(egui::Label::new(value).wrap().selectable(true));
                ui.end_row();
            }
        });
        ui.add_space(8.0);
        if ui.add(big("Close")).clicked() {
            ui.close();
        }
    });
    if r.should_close() {
        view.details = None;
    }
}

pub fn kind(m: &Media) -> &'static str {
    match (m.video, m.still) {
        _ if m.is_line() => "Timeline",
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
        assert_eq!(p.uses(1), 2);
        p.remove_media(1);
        assert_eq!((p.uses(1), p.uses(2), p.media.len()), (0, 1, 1));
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
