//! The Source panel: the file that is open, its marks and what goes to the timeline from it.
use super::bar;
use crate::model::*;
use crate::ui::widgets::{self, choice, drop_frame, icon_button, icons, name_field, play_at, seen, tip};
use crate::ui::{Action, Editor, keys, theme};
use eframe::egui::{self, Align, Color32, CursorIcon, Layout, Popup, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use eframe::egui_wgpu;

const ROW: f32 = theme::BAR;
const GAP: f32 = 5.0;

pub fn show(ed: &mut Editor, state: &egui_wgpu::RenderState, ui: &mut Ui) {
    ed.viewer.shown = true;
    ed.source_focus |= std::mem::take(&mut ed.viewer.call);
    let all = ui.max_rect();
    let drop = ui.interact(all, ui.scope_id().with("drop"), Sense::hover());
    if let Some(id) = drop.dnd_release_payload::<Id>() {
        ed.source = Some(*id);
        ui.ctx().request_repaint();
    }
    match ed.viewer.p.clone() {
        Some(p) => file(ed, state, ui, all.shrink2(vec2(8.0, 6.0)), &p),
        None => empty(ed, ui, all),
    }
    let line = if drop.dnd_hover_payload::<Id>().is_some() {
        Stroke::new(2.0, theme::TEXT)
    } else if ed.source_focus {
        Stroke::new(1.0, theme::DIM)
    } else {
        return;
    };
    ui.painter().rect_stroke(all, 0.0, line, StrokeKind::Inside);
}

fn empty(ed: &mut Editor, ui: &mut Ui, all: Rect) {
    let r = ui.interact(all, ui.scope_id().with("import"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    drop_frame(ui, all.shrink(12.0), r.hovered());
    let hint = t!("Then mark the good part and put it on the timeline.");
    widgets::empty(ui, all, icons::FILM_STRIP, "Drag a file here, or click to import one", hint);
    if r.clicked() {
        ed.viewer.expect = Some(ed.p.media.len());
        ed.act(Action::Import);
    }
}

/// what is left out at a small size, so the menu can offer it
#[derive(Default)]
struct Hidden {
    marks: bool,
    overwrite: bool,
    take: bool,
}

fn file(ed: &mut Editor, state: &egui_wgpu::RenderState, ui: &mut Ui, r: Rect, p: &Project) {
    let m = ed.p.media(p.media[0].id).unwrap_or(&p.media[0]).clone();
    let (w, h) = (r.width(), r.height());
    let mut rest = r;
    let mut cut = |bottom: bool, size: f32| {
        let y = if bottom { rest.bottom() - size } else { rest.top() + size };
        let (a, b) = rest.split_top_bottom_at_y(y);
        let part = if bottom { b } else { a };
        rest = if bottom { a } else { b };
        if bottom {
            rest.max.y -= GAP
        } else {
            rest.min.y += GAP
        }
        part
    };
    let roomy = h >= 230.0;
    let add = cut(true, ROW);
    let transport = roomy.then(|| cut(true, ROW));
    let parts = (h >= 320.0 && !m.parts.is_empty()).then(|| cut(true, ROW));
    let scrub = cut(
        true,
        if h >= 320.0 {
            52.0
        } else if roomy {
            38.0
        } else {
            26.0
        },
    );
    let head = (h >= 260.0).then(|| cut(false, 22.0));

    // the bar first: it decides which frame the picture shows
    bar::show(ed, ui, scrub, p);
    picture(ed, state, ui, rest, p);
    if let Some(r) = head {
        row(ui, r, false, |ui| title(ed, ui, &m));
    }
    if let Some(r) = parts {
        row(ui, r, false, |ui| kept(ed, ui, &m));
    }
    let hidden = Hidden { marks: !roomy && w < 420.0, overwrite: w < if roomy { 262.0 } else { 300.0 }, take: !roomy || w < 450.0 };
    if let Some(r) = transport {
        controls(ed, ui, r, p);
    }
    row(ui, add, false, |ui| {
        if !roomy {
            play_button(ed, ui);
        }
        button(ed, ui, t!("Insert"), Action::SourceInsert);
        if !hidden.overwrite {
            button(ed, ui, t!("Overwrite"), Action::SourceOverwrite);
        }
        button(ed, ui, t!("Add at end"), Action::SourceEnd);
    });
    row(ui, add, true, |ui| {
        if hidden.take {
            let r = icon_button(ui, icons::DOTS_THREE, None, "More").on_hover_text(t!("More"));
            Popup::menu(&r).show(|ui| more(ed, ui, &m, &hidden));
            if !roomy && !hidden.marks {
                mark(ed, ui, "Out", "The good part ends here", Action::RangeOut, true);
                mark(ed, ui, "In", "The good part starts here", Action::RangeIn, true);
            }
        } else {
            keep(ed, ui);
            take(ed, ui, &m);
        }
    });
}

fn row(ui: &mut Ui, r: Rect, right: bool, add: impl FnOnce(&mut Ui)) {
    let layout = if right { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
    ui.scope_builder(egui::UiBuilder::new().max_rect(r).layout(layout), |ui| {
        ui.spacing_mut().interact_size.y = ROW;
        ui.shrink_clip_rect(r);
        add(ui)
    });
}

fn button(ed: &mut Editor, ui: &mut Ui, name: &str, a: Action) {
    if ui.button(t!(name)).on_hover_text(tip(ed, a)).clicked() {
        ed.act(a);
    }
}

fn icon(ed: &mut Editor, ui: &mut Ui, sign: &str, a: Action, hint: &str) {
    let r = icon_button(ui, sign, None, hint);
    let key = keys::pretty(keys::bound(&ed.settings.keys, a));
    if r.on_hover_text(format!("{} ({key})", t!(hint))).clicked() {
        ed.act(a);
    }
}

fn mark(ed: &mut Editor, ui: &mut Ui, name: &str, hint: &str, a: Action, on: bool) {
    let key = keys::pretty(keys::bound(&ed.settings.keys, a));
    if ui.add_enabled(on, egui::Button::new(crate::lang::text_in("source", name))).on_hover_text(format!("{} ({key})", t!(hint))).clicked()
    {
        ed.act(a);
    }
}

fn play_button(ed: &mut Editor, ui: &mut Ui) {
    let (id, rect) = ui.allocate_space(vec2(ROW, ROW));
    let r = play_at(ui, rect, id, if ed.viewer.rate == 0.0 { icons::PLAY } else { icons::PAUSE }, "Play or pause");
    if r.on_hover_text(tip(ed, Action::Play)).clicked() {
        ed.act(Action::Play);
    }
}

/// minutes : seconds : frames
fn clock(frame: i64, fps: Fps) -> String {
    let s = (fps.secs(frame) + 1e-6).floor();
    let rest = frame - (s * fps.f64() - 1e-6).ceil() as i64;
    format!("{}:{:02}:{:02}", s as i64 / 60, s as i64 % 60, rest)
}

fn title(ed: &mut Editor, ui: &mut Ui, m: &Media) {
    let info = match (m.video, m.still) {
        (true, false) => tf!("{} x {}, {} fps", m.w, m.h, crate::lang::point((m.fps * 100.0).round() / 100.0)),
        (true, true) => tf!("{} x {}, image", m.w, m.h),
        _ => t!("sound").into(),
    };
    let wide = ui.available_width() > 330.0;
    let room = ui.available_width() - if wide { 200.0 } else { 30.0 };
    ui.scope(|ui| {
        ui.set_max_width(room);
        let b = egui::Button::new(format!("{}     ", seen(&m.shown()))).truncate().fill(Color32::TRANSPARENT);
        let (r, _) = egui::containers::menu::MenuButton::from_button(b).ui(ui, |ui| files(ed, ui));
        icons::paint(ui.painter(), pos2(r.rect.right() - 12.0, r.rect.center().y), icons::CARET_DOWN, 12.0, theme::DIM, false);
        r.on_hover_text(tf!("{}\nClick for the other files", crate::model::away::shown(&m.path).display()));
    });
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if icon_button(ui, icons::CROSSHAIR_SIMPLE, None, "Find on the timeline").on_hover_text(tip(ed, Action::MatchBack)).clicked() {
            ed.act(Action::MatchBack);
        }
        if wide {
            ui.weak(info);
        }
    });
}

fn files(ed: &mut Editor, ui: &mut Ui) {
    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
        for m in &ed.p.clone().media {
            if ui.selectable_label(ed.source == Some(m.id), seen(&m.shown())).clicked() {
                ed.source = Some(m.id);
                ui.close();
            }
        }
    });
}

fn controls(ed: &mut Editor, ui: &mut Ui, r: Rect, p: &Project) {
    let w = r.width();
    let steps = w >= 300.0;
    let middle = Rect::from_center_size(r.center(), vec2(if steps { 60.0 + ROW } else { ROW }, r.height()));
    let left = Rect::from_min_max(r.min, pos2(middle.left() - GAP, r.bottom()));
    let right = Rect::from_min_max(pos2(middle.right() + GAP, r.top()), r.max);
    let now = clock(ed.source_now(), p.fps);
    row(ui, left, false, |ui| {
        ui.label(now).on_hover_text(t!("Minutes, seconds, frames"));
        if w >= 380.0 {
            ui.weak(format!("/ {}", clock(p.duration(), p.fps)));
        }
    });
    row(ui, middle, false, |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if steps {
            icon(ed, ui, icons::CARET_LINE_LEFT, Action::StepBack, t!("One frame back"));
        }
        play_button(ed, ui);
        if steps {
            icon(ed, ui, icons::CARET_LINE_RIGHT, Action::StepForward, t!("One frame forward"));
        }
    });
    row(ui, right, true, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let marked = ed.viewer.marks() != (None, None);
        if w >= 340.0 {
            mark(ed, ui, "Clear", "Use the whole file again", Action::RangeClear, marked);
        }
        mark(ed, ui, "Out", "The good part ends here", Action::RangeOut, true);
        mark(ed, ui, "In", "The good part starts here", Action::RangeIn, true);
        if let Some(part) = ed.source_part().filter(|_| marked && w >= 520.0) {
            let len = ((part.to - part.from) * p.fps.f64()).round() as i64;
            ui.weak(clock(len, p.fps)).on_hover_text(t!("Length of the marked part"));
        }
    });
}

fn take(ed: &mut Editor, ui: &mut Ui, m: &Media) {
    let (mut picture, mut sound) = (ed.viewer.take != Take::Sound, ed.viewer.take != Take::Picture);
    let both = m.video && m.audio;
    let hit = ui.add_enabled_ui(both, |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(128.0, ui.spacing().interact_size.y), Sense::hover());
        choice(ui, rect, &[("Picture", "", picture && m.video), ("Sound", "", sound && m.audio)])
    });
    if let Some(i) = hit.inner {
        let (on, other) = if i == 0 { (&mut picture, &mut sound) } else { (&mut sound, &mut picture) };
        *on = !*on;
        *other |= !*on; // switching off the last one switches to the other
    }
    hit.response.on_hover_text(t!("What of the file goes on the timeline"));
    ed.viewer.take = match (picture, sound) {
        (true, false) => Take::Picture,
        (false, true) => Take::Sound,
        _ => Take::Both,
    };
}

fn keep(ed: &mut Editor, ui: &mut Ui) {
    let marked = ed.viewer.marks() != (None, None);
    let r = ui.add_enabled(marked, egui::Button::new(t!("Keep part")));
    let r = r.on_hover_text(t!("Remember the marked part under a name")).on_disabled_hover_text(t!("Mark a part with I and O first"));
    if r.clicked() {
        ed.source_keep();
    }
}

fn more(ed: &mut Editor, ui: &mut Ui, m: &Media, hidden: &Hidden) {
    let mut item = |ui: &mut Ui, name: &str, a: Action| {
        if ui.add(egui::Button::new(name).shortcut_text(keys::pretty(keys::bound(&ed.settings.keys, a)))).clicked() {
            ed.source_focus = true;
            ed.act(a);
            ui.close();
        }
    };
    if hidden.overwrite {
        item(ui, t!("Overwrite"), Action::SourceOverwrite);
    }
    if hidden.marks {
        item(ui, t!("Part starts here"), Action::RangeIn);
        item(ui, t!("Part ends here"), Action::RangeOut);
        item(ui, t!("Use the whole file"), Action::RangeClear);
    }
    item(ui, Action::MatchBack.name(), Action::MatchBack);
    ui.horizontal(|ui| take(ed, ui, m));
    keep(ed, ui);
    ui.menu_button(t!("Kept parts"), |ui| kept(ed, ui, m));
    ui.menu_button(t!("Other file"), |ui| files(ed, ui));
}

/// the parts kept of this file, a click marks one again
fn kept(ed: &mut Editor, ui: &mut Ui, m: &Media) {
    egui::ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
        let now = ed.viewer.marks();
        for (i, part) in m.parts.iter().enumerate() {
            let on = now == (Some(part.from), Some(part.to));
            let r = ui.add(egui::Button::new(crate::lang::given(&part.name)).selected(on));
            if r.clicked() {
                ed.viewer.mark(Some(part.from), Some(part.to), true);
                let fps = ed.viewer.p.as_ref().map_or(ed.p.fps, |p| p.fps);
                ed.source_seek((part.from * fps.f64()).round() as i64);
            }
            let stay = egui::PopupCloseBehavior::CloseOnClickOutside;
            egui::Popup::context_menu(&r).close_behavior(stay).show(|ui| {
                ui.spacing_mut().button_padding = vec2(8.0, 4.0);
                let mut name = part.name.clone();
                if name_field(&mut name, |n| ui.add(egui::TextEdit::singleline(n).desired_width(140.0))).changed()
                    && let Some(m) = ed.edit().media.iter_mut().find(|x| x.id == m.id)
                {
                    m.parts[i].name = name;
                }
                if ui.button(t!("Remove")).clicked()
                    && let Some(m) = ed.edit().media.iter_mut().find(|x| x.id == m.id)
                {
                    m.parts.remove(i);
                    ui.close();
                }
            });
            r.on_hover_text(t!("Click to mark this part again, right click to rename or remove it"));
        }
    });
}

/// The picture, or the marked part of a sound. Dragging it takes the marked part to the timeline.
fn picture(ed: &mut Editor, state: &egui_wgpu::RenderState, ui: &mut Ui, area: Rect, p: &Project) {
    if area.height() < 20.0 {
        return;
    }
    let paint = ui.painter_at(area);
    paint.rect_filled(area, 0.0, theme::BACK);
    let Some(part) = ed.source_part() else { return };
    let m = &p.media[0];
    let now = ed.source_now();
    if m.video {
        let (w, h) = (p.w as f32, p.h as f32);
        let k = (area.width() / w).min(area.height() / h);
        let rect = Rect::from_center_size(area.center(), vec2(w, h) * k);
        let with = (&ed.ctx.clone(), &ed.renderer.gpu.clone(), ed.settings.preview_height);
        if let Some(tex) = ed.viewer.draw(with, state, now) {
            paint.image(tex, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    } else if let Some(pcm) = ed.bank.get(&p, m, crate::audio::Heard::plain()) {
        bar::wave(&paint, area.shrink2(vec2(0.0, 8.0)), &pcm, part.from, part.to, theme::GOOD);
        let x = (p.fps.secs(now) - part.from) / (part.to - part.from).max(1e-6);
        if (0.0..=1.0).contains(&x) {
            paint.vline(area.left() + x as f32 * area.width(), area.y_range(), Stroke::new(2.0, theme::accent()));
        }
    }

    let r = ui.interact(area, ui.scope_id().with("picture"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Grab);
    if r.drag_started()
        && let Some(clip) = (*ed.p).clone().clip_of_part(part.media, part.from, part.to, ed.viewer.take, 0)
    {
        r.dnd_set_drag_payload::<(TrackKind, Clip)>(clip);
    }
    if let Some(at) = ui.ctx().pointer_latest_pos().filter(|_| r.dragged()) {
        let len = ((part.to - part.from) * p.fps.f64()).round() as i64;
        widgets::ghost(ui.ctx(), at, &clock(len, p.fps), |paint, r| {
            if let Some(strip) = ed.strip_of(m) {
                let pic = Rect::from_center_size(r.center(), vec2(r.height() * strip.aspect, r.height()));
                paint.image(strip.tex.id(), pic, strip.uv(part.from), Color32::WHITE);
            } else if let Some(pcm) = ed.bank.get(&p, m, crate::audio::Heard::plain()) {
                bar::wave(paint, r, &pcm, part.from, part.to, theme::GOOD);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_counts_frames() {
        let ntsc = Fps { num: 30000, den: 1001 };
        assert_eq!([0, 29, 30, 1800].map(|f| clock(f, ntsc)), ["0:00:00", "0:00:29", "0:01:00", "1:00:01"]);
        assert_eq!(clock(150, Fps { num: 60, den: 1 }), "0:02:30");
    }
}
