use crate::model::*;
use crate::ui::widgets::{clock, elide, ghost, grid, plus, raised};
use crate::ui::{Action, Ask, Editor, theme};
use eframe::egui::{self, Align2, Color32, FontId, Modal, Painter, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};
use std::collections::{BTreeSet, HashSet};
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
            at.elapsed() > Duration::from_secs(3) || !files.iter().eq(ed.p.media.iter().map(|m| &m.path))
        };
        if !self.looked.as_ref().is_none_or(old) {
            return;
        }
        let files: Vec<PathBuf> = ed.p.media.iter().map(|m| m.path.clone()).collect();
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
        Some(Do::Find(m)) => ed.ask(Ask::Relink(m)),
        Some(Do::Source(m)) => ed.source = Some(m),
        Some(Do::Details(m)) => view.details = Some(m),
        Some(Do::Remove(m)) if uses(&ed.p, m) > 0 => view.remove = Some(m),
        Some(Do::Remove(m)) => remove(ed.edit(), m),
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
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (list, name) in [(true, "List"), (false, "Grid")] {
                let on = view.list == list;
                let text = RichText::new(name).size(12.0).color(if on { theme::TEXT } else { theme::DIM });
                if ui.add(egui::Button::new(text).fill(if on { theme::LINE } else { theme::BACK })).clicked() {
                    view.list = list;
                }
            }
        });
    });
    let line = vec2(ui.available_width(), 22.0);
    ui.allocate_ui_with_layout(line, egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let name = |s: Sort| match s {
            Sort::Added => "Added",
            Sort::Name => "Name",
            Sort::Kind => "Kind",
            Sort::Length => "Length",
        };
        egui::ComboBox::from_id_salt("sort").width(72.0).selected_text(RichText::new(name(view.sort)).size(12.0)).show_ui(ui, |ui| {
            for s in [Sort::Added, Sort::Name, Sort::Kind, Sort::Length] {
                ui.selectable_value(&mut view.sort, s, name(s));
            }
        });
        ui.add(TextEdit::singleline(&mut view.filter).hint_text("Filter").desired_width(f32::INFINITY));
    });
}

/// the whole empty area is the button
fn empty(ed: &mut Editor, ui: &mut Ui) {
    let area = ui.available_rect_before_wrap().shrink2(vec2(0.0, 6.0));
    let r = ui.allocate_rect(area, Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Import"));
    let line = if r.hovered() { theme::DIM } else { theme::LINE };
    let frame = [area.left_top(), area.right_top(), area.right_bottom(), area.left_bottom(), area.left_top()];
    ui.painter().extend(egui::Shape::dashed_line(&frame, Stroke::new(1.0, line), 5.0, 4.0));
    let c = area.center() - vec2(0.0, 24.0);
    if ed.importing > 0 {
        ui.put(Rect::from_center_size(c, vec2(24.0, 24.0)), egui::Spinner::new());
    } else {
        plus(ui.painter(), c, 9.0, theme::TEXT);
    }
    ui.painter().text(c + vec2(0.0, 32.0), Align2::CENTER_CENTER, "Drop files here or click", FontId::proportional(14.0), theme::TEXT);
    ui.painter().text(c + vec2(0.0, 52.0), Align2::CENTER_CENTER, "Video, sound and pictures", FontId::proportional(12.0), theme::DIM);
    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        ed.act(Action::Import);
    }
}

fn items(ed: &Editor, ui: &mut Ui, view: &View) -> Option<Do> {
    let word = view.filter.trim().to_lowercase();
    let mut files: Vec<&Media> = ed.p.media.iter().filter(|m| m.name.to_lowercase().contains(&word)).collect();
    match view.sort {
        Sort::Added => {}
        Sort::Name => files.sort_by_cached_key(|m| m.name.to_lowercase()),
        Sort::Kind => files.sort_by_cached_key(|m| (kind(m), m.name.to_lowercase())),
        Sort::Length => files.sort_by(|a, b| length(a).total_cmp(&length(b))),
    }
    if files.is_empty() {
        ui.label(RichText::new("No file with that name").color(theme::DIM));
    }
    let missing = view.missing.lock().unwrap();
    let mut run = None;
    let mut add = |ui: &mut Ui, i: usize, rect: Rect| {
        let m: &Media = files[i];
        run = item(ed, ui, m, missing.contains(&m.path), view.list, rect).or(run);
    };
    if view.list {
        ui.spacing_mut().item_spacing.y = 1.0;
        grid(ui, files.len(), f32::INFINITY, |_| 28.0, &mut add);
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
        paint.rect_filled(rect, 3.0, theme::RAISED);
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
    if over && !list {
        paint.rect_stroke(pic, 3.0, Stroke::new(1.0, theme::DIM), StrokeKind::Inside);
    }

    let mut run = None;
    let time = at.map_or(m.dur, |x| x as f64 * m.dur);
    let about = if missing { "Missing" } else { kind(m) };
    let color = if missing { theme::BAD } else { theme::DIM };
    let small = FontId::proportional(11.0);
    // the button on the right, then the length, the name gets what is left
    let button = |w: f32| {
        let corner =
            if list { pos2(rect.right() - w - 2.0, rect.center().y - 10.0) } else { pos2(pic.right() - w - 4.0, pic.bottom() - 24.0) };
        Rect::from_min_size(corner, vec2(w, 20.0))
    };
    if list {
        let find = button(54.0);
        let mut right = rect.right() - 4.0;
        if missing {
            right = find.left() - 6.0;
        } else if over {
            right = button(20.0).left() - 6.0;
        } else if !m.still {
            right = paint.text(pos2(right, rect.center().y), Align2::RIGHT_CENTER, clock(time), small.clone(), theme::DIM).left() - 8.0;
        }
        if rect.width() > 230.0 {
            right =
                paint.text(pos2(right.min(rect.right() - 44.0), rect.center().y), Align2::RIGHT_CENTER, about, small, color).left() - 8.0;
        }
        let left = pic.right() + 7.0;
        elide(&paint, pos2(left, rect.center().y), right - left, &m.name, 12.0, if missing { theme::BAD } else { theme::TEXT });
    } else {
        elide(&paint, pos2(pic.left() + 1.0, pic.bottom() + 10.0), rect.width(), &m.name, 12.0, theme::TEXT);
        let y = pic.bottom() + 24.0;
        paint.text(pos2(pic.left() + 1.0, y), Align2::LEFT_CENTER, about, small.clone(), color);
        if !m.still {
            paint.text(pos2(pic.right() - 1.0, y), Align2::RIGHT_CENTER, clock(time), small, theme::DIM);
        }
    }

    if missing {
        if !list {
            paint.rect_stroke(pic, 3.0, Stroke::new(1.0, theme::BAD), StrokeKind::Inside);
        }
        let find = if list { button(54.0) } else { Rect::from_center_size(pic.center(), vec2(60.0, 20.0)) };
        if raised(ui, &paint, find, id.with("find"), "Find file").clicked() {
            run = Some(Do::Find(m.id));
        }
    } else if over && raised(ui, &paint, button(20.0), id.with("add"), "+").on_hover_text("Add at the playhead").clicked() {
        run = Some(Do::Add(m.id));
    }

    r.dnd_set_drag_payload(m.id);
    if r.dragged()
        && let Some(p) = ui.ctx().pointer_latest_pos()
    {
        ghost(ui.ctx(), p, &m.name, |paint, r| picture(ed, paint, r, m, None));
    }
    if r.double_clicked() {
        run = Some(if missing { Do::Find(m.id) } else { Do::Add(m.id) });
    }
    r.context_menu(|ui| {
        for (name, what) in [
            ("Add to timeline", Do::Add(m.id)),
            ("Open in Source", Do::Source(m.id)),
            ("Find file", Do::Find(m.id)),
            ("Show details", Do::Details(m.id)),
            ("Remove from project", Do::Remove(m.id)),
        ] {
            if ui.button(name).clicked() {
                run = Some(what);
                ui.close();
            }
        }
    });
    run
}

/// what a file looks like, `at` is the place under the mouse from 0 to 1
fn picture(ed: &Editor, paint: &Painter, rect: Rect, m: &Media, at: Option<f32>) {
    paint.rect_filled(rect, 3.0, theme::BACK);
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
    paint.rect_filled(rect, 3.0, theme::AUDIO_CLIP);
    let n = (rect.width() / 3.0) as usize;
    let pcm = ed.bank.peek(m, 0, 1.0);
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

fn add(ed: &mut Editor, media: Id) {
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

fn uses(p: &Project, media: Id) -> usize {
    p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.kind == Kind::Media(media)).count()
}

/// also from locked tracks, a clip without its file would make the project unreadable
fn remove(p: &mut Project, media: Id) {
    p.tracks.iter_mut().for_each(|t| t.clips.retain(|c| c.kind != Kind::Media(media)));
    p.media.retain(|m| m.id != media);
}

fn confirm(ed: &mut Editor, view: &mut View) {
    let Some(m) = view.remove.and_then(|id| ed.p.media(id)).cloned() else {
        view.remove = None;
        return;
    };
    let n = uses(&ed.p, m.id);
    let clips = if n == 1 { "1 clip".to_string() } else { format!("{n} clips") };
    let r = Modal::new(egui::Id::unique("remove media")).show(&ed.ctx.clone(), |ui| {
        ui.set_width(300.0);
        ui.label(RichText::new(format!("Remove {}?", m.name)).size(15.0));
        ui.label(RichText::new(format!("{clips} on the timeline will be removed with it.")).color(theme::DIM));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(format!("Remove file and {clips}")).clicked() {
                remove(ed.edit(), m.id);
                ui.close();
            }
            if ui.button("Cancel").clicked() {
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
    let yes = |b: bool| if b { "Yes" } else { "No" }.to_string();
    let mut lines = vec![("Kind", kind(m).to_string())];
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
    lines.push(("Used", format!("{} times", uses(&ed.p, m.id))));
    lines.push(("File", m.path.display().to_string()));
    let r = Modal::new(egui::Id::unique("media details")).show(&ed.ctx, |ui| {
        ui.set_width(360.0);
        ui.add(egui::Label::new(RichText::new(&m.name).size(15.0)).truncate());
        ui.add_space(4.0);
        egui::Grid::new("details").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
            for (name, value) in lines {
                ui.label(RichText::new(name).color(theme::DIM));
                ui.add(egui::Label::new(value).wrap().selectable(true));
                ui.end_row();
            }
        });
        ui.add_space(8.0);
        if ui.button("Close").clicked() {
            ui.close();
        }
    });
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
