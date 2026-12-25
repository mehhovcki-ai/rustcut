use super::{bar, viewer::SourcePart};
use crate::model::*;
use crate::ui::{Action, Editor, keys, theme};
use eframe::egui::{self, Align, Align2, Color32, CursorIcon, FontId, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use eframe::egui_wgpu;

const ROW: f32 = 28.0;
const GAP: f32 = 5.0;

/// icons as filled shapes in a unit square
type Icon = &'static [&'static [[f32; 2]]];
const PLAY: Icon = &[&[[0.34, 0.26], [0.76, 0.5], [0.34, 0.74]]];
const PAUSE: Icon = &[&[[0.32, 0.28], [0.44, 0.28], [0.44, 0.72], [0.32, 0.72]], &[[0.56, 0.28], [0.68, 0.28], [0.68, 0.72], [0.56, 0.72]]];
const BACK: Icon = &[&[[0.62, 0.3], [0.62, 0.7], [0.36, 0.5]], &[[0.28, 0.3], [0.34, 0.3], [0.34, 0.7], [0.28, 0.7]]];
const FORWARD: Icon = &[&[[0.38, 0.3], [0.64, 0.5], [0.38, 0.7]], &[[0.66, 0.3], [0.72, 0.3], [0.72, 0.7], [0.66, 0.7]]];

pub fn show(ed: &mut Editor, state: &egui_wgpu::RenderState, ui: &mut Ui) {
    ed.viewer.shown = true;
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
    let text = "Drag a file here from the library, or click to import one. Then mark the good part and put it on the timeline.";
    let color = if r.hovered() { theme::TEXT } else { theme::DIM };
    let galley = ui.painter().layout(text.into(), FontId::proportional(13.0), color, (all.width() - 32.0).min(300.0));
    ui.painter().galley(all.center() - galley.size() / 2.0, galley, color);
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
        button(ed, ui, "Insert", Action::SourceInsert);
        if !hidden.overwrite {
            button(ed, ui, "Overwrite", Action::SourceOverwrite);
        }
        button(ed, ui, "Add at end", Action::SourceEnd);
    });
    row(ui, add, true, |ui| {
        if hidden.take {
            ui.menu_button("...", |ui| more(ed, ui, &m, &hidden)).response.on_hover_text("More");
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

fn tip(ed: &Editor, a: Action) -> String {
    let key = keys::bound(&ed.settings.keys, a);
    if key.is_empty() { a.info().0.into() } else { format!("{} ({key})", a.info().0) }
}

fn button(ed: &mut Editor, ui: &mut Ui, name: &str, a: Action) {
    if ui.button(name).on_hover_text(tip(ed, a)).clicked() {
        ed.act(a);
    }
}

fn icon(ed: &mut Editor, ui: &mut Ui, shape: Icon, a: Action, hint: &str) {
    let (r, resp) = ui.allocate_exact_size(vec2(ROW, ROW), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 3.0, theme::RAISED);
    }
    for part in shape {
        let points = part.iter().map(|[x, y]| r.min + vec2(*x, *y) * ROW).collect();
        ui.painter().add(egui::Shape::convex_polygon(points, theme::TEXT, Stroke::NONE));
    }
    let key = keys::bound(&ed.settings.keys, a).to_string();
    if resp.on_hover_text(format!("{hint} ({key})")).clicked() {
        // the press gave the source the keyboard, so this acts on it
        ed.act(a);
    }
}

fn mark(ed: &mut Editor, ui: &mut Ui, name: &str, hint: &str, a: Action, on: bool) {
    let key = keys::bound(&ed.settings.keys, a).to_string();
    if ui.add_enabled(on, egui::Button::new(name)).on_hover_text(format!("{hint} ({key})")).clicked() {
        ed.act(a);
    }
}

fn play_button(ed: &mut Editor, ui: &mut Ui) {
    icon(ed, ui, if ed.viewer.rate == 0.0 { PLAY } else { PAUSE }, Action::Play, "Play or pause");
}

/// minutes : seconds : frames
fn clock(frame: i64, fps: Fps) -> String {
    let s = (fps.secs(frame) + 1e-6).floor();
    let rest = frame - (s * fps.f64() - 1e-6).ceil() as i64;
    format!("{}:{:02}:{:02}", s as i64 / 60, s as i64 % 60, rest)
}

fn title(ed: &mut Editor, ui: &mut Ui, m: &Media) {
    let info = match (m.video, m.still) {
        (true, false) => format!("{} x {}, {} fps", m.w, m.h, (m.fps * 100.0).round() / 100.0),
        (true, true) => format!("{} x {}, image", m.w, m.h),
        _ => "sound".into(),
    };
    let wide = ui.available_width() > 300.0;
    let room = ui.available_width() - if wide { 170.0 } else { 0.0 };
    ui.scope(|ui| {
        ui.set_max_width(room);
        let b = egui::Button::new(format!("{}     ", m.name)).truncate().fill(Color32::TRANSPARENT);
        let (r, _) = egui::containers::menu::MenuButton::from_button(b).ui(ui, |ui| files(ed, ui));
        let tip = pos2(r.rect.right() - 12.0, r.rect.center().y + 3.0); // the fonts have no arrow
        let arrow = vec![tip - vec2(4.0, 5.0), tip - vec2(-4.0, 5.0), tip];
        ui.painter().add(egui::Shape::convex_polygon(arrow, theme::DIM, Stroke::NONE));
        r.on_hover_text(format!("{}\nClick for the other files", m.path.display()));
    });
    if wide {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(info).color(theme::DIM)));
    }
}

fn files(ed: &mut Editor, ui: &mut Ui) {
    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
        for m in &ed.p.clone().media {
            if ui.selectable_label(ed.source == Some(m.id), &m.name).clicked() {
                ed.source = Some(m.id);
                ui.close();
            }
        }
    });
}

fn controls(ed: &mut Editor, ui: &mut Ui, r: Rect, p: &Project) {
    let w = r.width();
    let steps = w >= 300.0;
    let middle = Rect::from_center_size(r.center(), vec2(if steps { 3.0 * ROW } else { ROW }, r.height()));
    let left = Rect::from_min_max(r.min, pos2(middle.left() - GAP, r.bottom()));
    let right = Rect::from_min_max(pos2(middle.right() + GAP, r.top()), r.max);
    let now = clock(ed.source_now(), p.fps);
    let mono = |s: String| RichText::new(s).monospace().size(12.0);
    row(ui, left, false, |ui| {
        ui.label(mono(now)).on_hover_text("Minutes, seconds, frames");
        if w >= 380.0 {
            ui.label(mono(format!("/ {}", clock(p.duration(), p.fps))).color(theme::DIM));
        }
    });
    row(ui, middle, false, |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if steps {
            icon(ed, ui, BACK, Action::StepBack, "One frame back");
        }
        play_button(ed, ui);
        if steps {
            icon(ed, ui, FORWARD, Action::StepForward, "One frame forward");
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
            ui.label(mono(clock(len, p.fps)).color(theme::DIM)).on_hover_text("Length of the marked part");
        }
    });
}

fn take(ed: &mut Editor, ui: &mut Ui, m: &Media) {
    let (mut picture, mut sound) = (ed.viewer.take != Take::Sound, ed.viewer.take != Take::Picture);
    let both = m.video && m.audio;
    let b = |on: bool, name: &str| {
        let (fill, text) = if on { (theme::LINE, theme::TEXT) } else { (Color32::TRANSPARENT, theme::DIM) };
        egui::Button::new(RichText::new(name).color(text)).fill(fill)
    };
    let mut order = ["Picture", "Sound"];
    if ui.layout().prefer_right_to_left() {
        order.reverse();
    }
    for name in order {
        let (on, other, has) = if name == "Picture" { (&mut picture, &mut sound, m.video) } else { (&mut sound, &mut picture, m.audio) };
        let hint = format!("Put the {} on the timeline", name.to_lowercase());
        if ui.add_enabled(both, b(*on && has, name)).on_hover_text(hint).clicked() {
            *on = !*on;
            *other |= !*on; // switching off the last one switches to the other
        }
    }
    ed.viewer.take = match (picture, sound) {
        (true, false) => Take::Picture,
        (false, true) => Take::Sound,
        _ => Take::Both,
    };
}

fn keep(ed: &mut Editor, ui: &mut Ui) {
    let marked = ed.viewer.marks() != (None, None);
    let r = ui.add_enabled(marked, egui::Button::new("Keep part"));
    let r = r.on_hover_text("Remember the marked part under a name").on_disabled_hover_text("Mark a part with I and O first");
    if r.clicked() {
        ed.source_keep();
    }
}

fn more(ed: &mut Editor, ui: &mut Ui, m: &Media, hidden: &Hidden) {
    let mut item = |ui: &mut Ui, name: &str, a: Action| {
        if ui.add(egui::Button::new(name).shortcut_text(keys::bound(&ed.settings.keys, a))).clicked() {
            ed.source_focus = true;
            ed.act(a);
            ui.close();
        }
    };
    if hidden.overwrite {
        item(ui, "Overwrite", Action::SourceOverwrite);
    }
    if hidden.marks {
        item(ui, "Part starts here", Action::RangeIn);
        item(ui, "Part ends here", Action::RangeOut);
        item(ui, "Use the whole file", Action::RangeClear);
    }
    ui.horizontal(|ui| take(ed, ui, m));
    keep(ed, ui);
    ui.menu_button("Kept parts", |ui| kept(ed, ui, m));
    ui.menu_button("Other file", |ui| files(ed, ui));
}

/// the parts kept of this file, a click marks one again
fn kept(ed: &mut Editor, ui: &mut Ui, m: &Media) {
    egui::ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
        let now = ed.viewer.marks();
        for (i, part) in m.parts.iter().enumerate() {
            let on = now == (Some(part.from), Some(part.to));
            let r = ui.add(egui::Button::selectable(on, part.name.as_str()).fill(if on { theme::LINE } else { theme::RAISED }));
            if r.clicked() {
                ed.viewer.mark(Some(part.from), Some(part.to), true);
                let fps = ed.viewer.p.as_ref().map_or(ed.p.fps, |p| p.fps);
                ed.source_seek((part.from * fps.f64()).round() as i64);
            }
            let stay = egui::PopupCloseBehavior::CloseOnClickOutside;
            egui::Popup::context_menu(&r).close_behavior(stay).show(|ui| {
                let mut name = part.name.clone();
                if ui.add(egui::TextEdit::singleline(&mut name).desired_width(140.0)).changed()
                    && let Some(m) = ed.edit().media.iter_mut().find(|x| x.id == m.id)
                {
                    m.parts[i].name = name;
                }
                if ui.button("Remove").clicked()
                    && let Some(m) = ed.edit().media.iter_mut().find(|x| x.id == m.id)
                {
                    m.parts.remove(i);
                    ui.close();
                }
            });
            r.on_hover_text("Click to mark this part again, right click to rename or remove it");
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
    } else if let Some(pcm) = ed.bank.get(m, 1.0) {
        bar::wave(&paint, area.shrink2(vec2(0.0, 8.0)), &pcm, part.from, part.to, theme::GOOD);
        let x = (p.fps.secs(now) - part.from) / (part.to - part.from).max(1e-6);
        if (0.0..=1.0).contains(&x) {
            paint.vline(area.left() + x as f32 * area.width(), area.y_range(), Stroke::new(2.0, theme::ACCENT));
        }
    }

    let r = ui.interact(area, ui.scope_id().with("picture"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Grab);
    r.dnd_set_drag_payload::<SourcePart>(part);
    if let Some(at) = ui.ctx().pointer_latest_pos().filter(|_| r.dragged()) {
        let paint = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, ui.scope_id().with("ghost")));
        let len = ((part.to - part.from) * p.fps.f64()).round() as i64;
        let mut box_ = Rect::from_min_size(at + vec2(12.0, 12.0), vec2(96.0, 20.0));
        if let Some(Some(strip)) = ed.strips.get(&m.path) {
            box_.max.y += 96.0 / strip.aspect;
            let pic = box_.with_max_y(box_.bottom() - 20.0);
            paint.image(strip.tex.id(), pic, strip.uv(part.from), Color32::WHITE);
        }
        let label = box_.with_min_y(box_.bottom() - 20.0);
        paint.rect_filled(label, 0.0, theme::RAISED);
        paint.text(label.center(), Align2::CENTER_CENTER, clock(len, p.fps), FontId::monospace(12.0), theme::TEXT);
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
