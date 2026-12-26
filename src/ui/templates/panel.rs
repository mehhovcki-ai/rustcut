//! The panel in which a template gets its pictures and words: every place with what is in it, and the texts as a list.
use super::{Rect, WORDS, cover, mark, places};
use crate::model::*;
use crate::ui::inspector::row;
use crate::ui::library::luts::is_lut;
use crate::ui::widgets::{big, drop_frame, elide, empty, ghost, icons, length, ring};
use crate::ui::{Ask, Editor, theme};
use eframe::egui::{self, Align2, Color32, ScrollArea, Sense, TextEdit, Ui, vec2};
use std::collections::BTreeSet;
use std::sync::Arc;

struct Held(Id);

enum Do {
    Ask(Id),
    Put(Id, Id),
    Swap(Id, Id),
    Empty(Id),
    Show(Id),
}

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let p = ed.p.clone();
    let (all, texts) = (p.openings(), p.blanks());
    if all.is_empty() && texts.is_empty() {
        let area = ui.available_rect_before_wrap().shrink2(vec2(0.0, 6.0));
        let r = ui.allocate_rect(area, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("New from a template")));
        drop_frame(ui, area, r.hovered());
        empty(ui, area, icons::LAYOUT, "Choose a template", "Your clips go into its slots, cuts and effects are there already");
        if r.clicked() {
            ed.show_templates();
        }
        return;
    }
    let open = all.iter().filter(|c| c.is_open()).count();
    let takes = |f: &std::path::Path| !is_lut(f) && !f.extension().is_some_and(|e| e == "rustcut") && !crate::template::is_template(f);
    let waits = open > 0 || ui.rect_contains_pointer(ui.max_rect());
    if waits && !ed.over_tracks && ed.dropped.iter().any(|f| takes(f)) {
        let files = ed.dropped.extract_if(.., |f| takes(f)).collect();
        ed.fill_places(files, None);
    }
    let mut run = None;
    if let [id] = ed.sel.iter().copied().collect::<Vec<_>>()[..]
        && let Some(c) = all.iter().find(|c| c.id == id && !c.is_open())
        && let Some(m) = p.media_of(c)
    {
        part(ed, ui, &p, c, m);
    }
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        if !all.is_empty() {
            if open == all.len() {
                start(ed, ui, &p, &all);
            } else {
                ui.horizontal(|ui| {
                    if open > 0 && ui.add(big("Add clips")).clicked() {
                        ed.ask(Ask::Fill(None));
                    }
                    ui.weak(match open {
                        0 => t!("All slots are filled").into(),
                        1 => t!("1 slot is still empty").into(),
                        n => tf!("{n} slots are still empty"),
                    });
                });
            }
            ui.add_space(6.0);
            let high = if p.w >= p.h { 9.0 / 16.0 } else { 1.2 };
            for (n, (c, rect)) in all.iter().zip(places(ui, all.len(), 92.0, |w| (w * high).round() + WORDS - 4.0)).enumerate() {
                run = place(ed, ui, &p, c, n + 1, rect).or(run.take());
            }
        }
        for c in p.songs() {
            row::group(ui, "Music", false);
            song(ed, ui, &p, c);
        }
        if !texts.is_empty() {
            row::group(ui, "Texts", false);
            for font in lost_fonts(ed, ui, &texts).iter() {
                let words = tf!("The font {font} is not on this computer, another one takes its place.");
                ui.add(egui::Label::new(egui::RichText::new(words).color(theme::KEY)).wrap());
            }
            for c in &texts {
                text(ed, ui, c);
            }
        }
    });
    match run {
        Some(Do::Ask(id)) => ed.ask(Ask::Fill(Some(id))),
        Some(Do::Put(id, m)) => ed.put_in_places(&[m], Some(id)),
        Some(Do::Swap(a, b)) => {
            if let Err(e) = ed.edit().swap_openings(a, b) {
                ed.complain(tf!("Not replaced: {e}"));
            }
        }
        Some(Do::Empty(id)) => {
            if let Some(stand) = p.clip(id).and_then(|c| c.opening).map(|o| o.stand) {
                _ = ed.edit().fill(id, stand);
            }
        }
        Some(Do::Show(id)) => {
            ed.sel = [id].into();
            if let Some(c) = p.clip(id) {
                ed.seek(c.start + (c.len / 3).min(p.fps.f64() as i64));
            }
        }
        None => {}
    }
}

/// nothing is in it yet: the place to drop everything at once
fn start(ed: &mut Editor, ui: &mut Ui, p: &Project, all: &[&Clip]) {
    let (area, r) = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, 108.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Add clips")));
    drop_frame(ui, area, r.hovered() || ui.input(|i| !i.raw.hovered_files.is_empty()));
    let longest = length(p.fps.secs(all.iter().map(|c| c.len).max().unwrap_or(0)));
    let hint = match all.len() {
        1 => tf!("One video or photo, {longest} of it are shown"),
        n => tf!("{n} videos or photos, all at once. Up to {longest} of each are shown"),
    };
    empty(ui, area, icons::PLUS, "Drop your clips here or click", &hint);
    if ed.importing > 0 {
        ui.put(Rect::from_center_size(area.right_top() + vec2(-20.0, 20.0), vec2(20.0, 20.0)), egui::Spinner::new());
    }
    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        ed.ask(Ask::Fill(None));
    }
}

fn place(ed: &Editor, ui: &mut Ui, p: &Project, c: &Clip, n: usize, rect: Rect) -> Option<Do> {
    let m = p.media_of(c)?;
    let pic = rect.with_max_y(rect.bottom() - WORDS + 4.0);
    let r = ui.interact(rect, ui.scope_id().with(("place", c.id)), Sense::click_and_drag());
    let name = if c.is_open() { t!("Empty").to_string() } else { m.shown().into_owned() };
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{n}, {name}")));
    let draw = |paint: &egui::Painter, rect: Rect| {
        paint.rect_filled(rect, theme::ROUND, theme::BACK);
        if let Some(s) = ed.strip_of(m) {
            let secs = c.source_at(0.0, p.fps).max(0.0);
            cover(paint, rect, s, secs, if c.is_open() { theme::DIM } else { Color32::WHITE });
        }
    };
    let paint = ui.painter();
    draw(paint, pic);
    mark(paint, pic.left_top() + vec2(4.0, 4.0), Align2::LEFT_TOP, &n.to_string(), theme::TEXT);
    mark(paint, pic.right_bottom() - vec2(4.0, 4.0), Align2::RIGHT_BOTTOM, &length(p.fps.secs(c.len)), theme::TEXT);
    let ink = if c.is_open() { theme::DIM } else { theme::TEXT };
    elide(paint, pic.left_bottom() + vec2(0.0, 10.0), rect.width(), &name, theme::SMALL, ink);
    let short = match c.fits() {
        Fit::Whole => None,
        Fit::Slower(k) => Some((tf!("Short, at {:.0} %", k * 100.0), t!("It is shorter than its slot, so it plays slower"))),
        Fit::Again => Some((t!("Short, repeats").into(), t!("It is far shorter than its slot, so it begins again"))),
    };
    if let Some((word, _)) = &short {
        elide(paint, pic.left_bottom() + vec2(0.0, 25.0), rect.width(), word, theme::SMALL, theme::KEY);
    }

    r.dnd_set_drag_payload(Held(c.id));
    if r.dragged()
        && let Some(at) = ui.ctx().pointer_latest_pos()
    {
        ghost(ui.ctx(), at, &name, draw);
    }
    let over = r.dnd_hover_payload::<Id>().is_some() || r.dnd_hover_payload::<Held>().is_some_and(|h| h.0 != c.id);
    if ed.sel.contains(&c.id) || over || r.contains_pointer() {
        ring(paint, pic, over || ed.sel.contains(&c.id));
    }
    let mut run = None;
    if r.clicked() {
        run = Some(if c.is_open() { Do::Ask(c.id) } else { Do::Show(c.id) });
    }
    r.context_menu(|ui| {
        for (word, on, what) in [
            (t!("Another clip"), true, Do::Ask(c.id)),
            (t!("Take it out"), !c.is_open(), Do::Empty(c.id)),
            (t!("Show it on the timeline"), true, Do::Show(c.id)),
        ] {
            if ui.add_enabled(on, egui::Button::new(word)).clicked() {
                run = Some(what);
                ui.close();
            }
        }
    });
    // asking for the wrong type would throw the payload away
    if r.dnd_hover_payload::<Id>().is_some() {
        if let Some(m) = r.dnd_release_payload::<Id>() {
            run = Some(Do::Put(c.id, *m));
        }
    } else if r.dnd_hover_payload::<Held>().is_some()
        && let Some(from) = r.dnd_release_payload::<Held>().filter(|h| h.0 != c.id)
    {
        run = Some(Do::Swap(from.0, c.id));
    }
    if let Some((_, hint)) = short {
        r.on_hover_text(hint);
    }
    run
}

/// The music, and which part of it is heard. Another song takes the cuts along to its own beats.
fn song(ed: &mut Editor, ui: &mut Ui, p: &Project, c: &Clip) {
    let Some(m) = p.media_of(c) else { return };
    ui.push_id(c.id, |ui| {
        let r = ui.horizontal(|ui| {
            if ui.add(big("Another song")).on_hover_text(t!("The cuts move to its beats")).clicked() {
                ed.ask(Ask::Fill(Some(c.id)));
            }
            if ed.beats_busy(m.id) || ed.importing > 0 {
                ui.spinner();
            }
            let beat = m.beats.bpm().map_or(String::new(), |b| tf!("{:.0} beats per minute", b));
            let rest = ui.available_rect_before_wrap();
            elide(ui.painter(), rest.left_center(), rest.width() - 8.0, &m.shown(), theme::BODY, theme::TEXT);
            beat
        });
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, 44.0), Sense::hover());
        let (from, to) = c.part(p.fps);
        crate::ui::library::media::picture(ed, ui.painter(), rect, m, None);
        let x = |s: f64| rect.left() + (s / m.dur.max(0.01)) as f32 * rect.width();
        let bars = m.beats.bars();
        let slides = !bars.is_empty() && m.dur - (to - from) > 0.5;
        let grip = ui.interact(rect, ui.scope_id().with("bars"), Sense::click_and_drag());
        let held = grip.total_drag_delta().map_or(0.0, |d| (d.x / rect.width()) as f64 * m.dur);
        let there = |by: f64| (from + by).clamp(0.0, (m.dur - (to - from)).max(0.0));
        let now = if grip.dragged() { there(held) } else { from };
        shade(ui.painter(), rect, Rect::from_x_y_ranges(x(now)..=x(now + to - from).min(rect.right()), rect.y_range()));
        if slides {
            let grip = grip.on_hover_cursor(egui::CursorIcon::Grab);
            let to = match () {
                _ if grip.drag_stopped() => Some(there(held)),
                _ if grip.clicked() => {
                    grip.interact_pointer_pos().map(|at| there(((at.x - rect.left()) / rect.width()) as f64 * m.dur - (from + to) / 2.0))
                }
                _ => None,
            };
            if let Some(to) = to {
                let bar = (0..bars.len()).min_by(|a, b| {
                    let far = |i: &usize| (m.beats.at[bars[*i]] - to).abs();
                    far(a).total_cmp(&far(b))
                });
                let (id, media) = (c.id, m.id);
                if let Err(e) = ed.edit().change_song(id, media, bar.unwrap_or(0)) {
                    ed.complain(e);
                }
            }
        }
        let about = tf!("Heard from {} to {}, of {}", length(from), length(to), length(m.dur));
        ui.weak(if r.inner.is_empty() { about } else { format!("{about}, {}", r.inner) });
    });
}

/// The fonts these texts want and this computer does not have. Looking for them takes a while, so only once for each list.
fn lost_fonts(ed: &Editor, ui: &Ui, texts: &[&Clip]) -> Arc<Vec<String>> {
    let fonts = texts.iter().filter_map(|c| if let Kind::Text(s) = &c.kind { Some(s.font.clone()) } else { None });
    let wanted: BTreeSet<String> = fonts.filter(|f| !f.is_empty() && f != EMOJI).collect();
    if wanted.is_empty() {
        return Arc::default();
    }
    let id = egui::Id::unique(("lost fonts", &wanted));
    ui.data(|d| d.get_temp(id)).unwrap_or_else(|| {
        let have = ed.renderer.fonts();
        let lost = Arc::new(wanted.into_iter().filter(|f| !have.contains(f)).collect::<Vec<_>>());
        ui.data_mut(|d| d.insert_temp(id, lost.clone()));
        lost
    })
}

fn text(ed: &mut Editor, ui: &mut Ui, c: &Clip) {
    let mut words = c.words().unwrap_or("").to_string();
    let rows = words.lines().count().clamp(1, 4);
    let field = TextEdit::multiline(&mut words).id_salt(("blank", c.id)).desired_width(ui.available_width() - 12.0).desired_rows(rows);
    let r = ui.add(field);
    if r.gained_focus() {
        ed.sel = [c.id].into();
        ed.go_see(&ed.sel.clone());
    }
    if r.changed()
        && let Some(c) = ed.edit().clip_mut(c.id)
    {
        c.write(words);
    }
    ui.add_space(4.0);
}

const CROP: [Param; 4] = [Param::CropL, Param::CropT, Param::CropR, Param::CropB];

/// Which part of a clip is seen: of its picture, when that has another shape than its place, and of its time. Both are pulled.
fn part(ed: &mut Editor, ui: &mut Ui, p: &Project, c: &Clip, m: &Media) {
    let crop = CROP.map(|e| c.get(e, 0.0));
    let still = CROP.iter().all(|e| c.params.get(e).is_none_or(|a| a.keys.is_empty()));
    let cropped = still && (crop[0] + crop[2]).max(crop[1] + crop[3]) > 0.005;
    let slides = !m.still && !m.loops && !c.freeze && c.fits() != Fit::Again && m.dur - (c.part(p.fps).1 - c.part(p.fps).0) > 0.02;
    if !cropped && !slides {
        return;
    }
    let high = if cropped && m.h > m.w { 96.0 } else { 54.0 };
    egui::Panel::bottom("which-part").frame(egui::Frame::NONE).show_separator_line(false).show(ui, |ui| {
        ui.add_space(6.0);
        let (mut rest, _) = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, high), Sense::hover());
        if cropped {
            let ratio = m.w as f32 / m.h as f32;
            let wide = (high * ratio).min(rest.width() * if slides { 0.4 } else { 1.0 });
            let at = row::take(&mut rest, wide);
            window(ed, ui, c, m, Rect::from_center_size(at.center(), vec2(wide, wide / ratio)), crop);
        }
        if slides {
            slide(ed, ui, p, c, m, Rect::from_center_size(rest.center(), vec2(rest.width(), 54.0)));
        }
        let (from, to) = c.part(p.fps);
        if slides {
            ui.weak(tf!("Seen from {} to {}, of {}", length(from), length(to), length(m.dur)));
        } else {
            ui.weak(t!("Pull the frame to choose what is seen"));
        }
    });
}

/// all of the picture, with a frame around what is seen of it
fn window(ed: &mut Editor, ui: &mut Ui, c: &Clip, m: &Media, rect: Rect, [l, t, r, b]: [f32; 4]) {
    let grip = ui.interact(rect, ui.scope_id().with("lean"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Grab);
    if grip.drag_started() {
        ui.data_mut(|d| d.insert_temp(grip.id, [l, t]));
    }
    if grip.dragged()
        && let Some(was) = ui.data(|d| d.get_temp::<[f32; 2]>(grip.id))
    {
        let by = grip.total_drag_delta().unwrap_or_default() / rect.size();
        let lean = [(was[0], by.x, l + r), (was[1], by.y, t + b)].map(|(at, by, all)| if all > 0.001 { (at + by) / all } else { 0.5 });
        let id = c.id;
        ed.redo_drag(|p| p.lean(id, lean));
    }
    let paint = ui.painter();
    if let Some(s) = ed.strip_of(m) {
        cover(paint, rect, s, c.source_at(0.0, ed.p.fps).max(0.0), Color32::WHITE);
    }
    let seen = Rect::from_min_max(rect.lerp_inside(vec2(l, t)), rect.lerp_inside(vec2(1.0 - r, 1.0 - b)));
    shade(paint, rect, seen);
}

/// everything but `seen` is darker, with a line around that
fn shade(paint: &egui::Painter, rect: Rect, seen: Rect) {
    let dark = theme::BACK.gamma_multiply(0.7);
    for r in [
        rect.with_max_x(seen.left()),
        rect.with_min_x(seen.right()),
        Rect::from_x_y_ranges(seen.x_range(), rect.top()..=seen.top()),
        Rect::from_x_y_ranges(seen.x_range(), seen.bottom()..=rect.bottom()),
    ] {
        paint.rect_filled(r, 0.0, dark);
    }
    for line in [theme::edge(2.0), egui::Stroke::new(2.0, theme::accent())] {
        paint.rect_stroke(seen, theme::ROUND, line, egui::StrokeKind::Inside);
    }
}

/// The whole file, and the part of it that fits into the place. It slides, its length stays.
fn slide(ed: &mut Editor, ui: &mut Ui, p: &Project, c: &Clip, m: &Media, rect: Rect) {
    let r = ui.interact(rect, ui.scope_id().with("slide"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Grab);
    let (from, to) = c.part(p.fps);
    let frames = |secs: f64| (secs / if c.bent() { 1.0 } else { c.speed } * p.fps.f64()).round() as i64;
    let secs = |x: f32| (x / rect.width()) as f64 * m.dur;
    let id = c.id;
    if r.drag_started() || r.clicked() {
        ed.play(0.0);
        if !(c.start..c.end()).contains(&ed.head()) {
            ed.seek(c.start);
        }
    }
    if r.dragged() {
        let by = frames(secs(r.total_drag_delta().unwrap_or_default().x));
        ed.redo_drag(|p| p.slip(id, by));
    } else if r.clicked()
        && let Some(at) = r.interact_pointer_pos()
    {
        ed.edit().slip(id, frames(secs(at.x - rect.left()) - (from + to) / 2.0));
    }
    let paint = ui.painter().with_clip_rect(rect);
    paint.rect_filled(rect, theme::ROUND, theme::BACK);
    if let Some(s) = ed.strip_of(m) {
        let n = (rect.width() / (rect.height() * s.aspect)).ceil().max(1.0);
        let w = rect.width() / n;
        for i in 0..n as usize {
            let cell = Rect::from_min_size(rect.min + vec2(i as f32 * w, 0.0), vec2(w, rect.height()));
            cover(&paint, cell, s, secs((i as f32 + 0.5) * w), Color32::WHITE);
        }
    }
    let x = |s: f64| rect.left() + (s / m.dur) as f32 * rect.width();
    let (a, b) = (x(from), x(to).max(x(from) + 4.0));
    shade(&paint, rect, Rect::from_x_y_ranges(a..=b, rect.y_range()));
}
