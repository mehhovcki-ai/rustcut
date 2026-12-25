use crate::model::*;
use crate::render::{Uniform, bake, place};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align2, Color32, FontId, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, pos2, vec2};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    In,
    Out,
    Loop,
}

/// what the section remembers between frames
#[derive(Clone, Copy, Default)]
struct View {
    tab: Tab,
    /// changes to in or out go to both
    both: bool,
    /// playing an animation once: where to stop, where to leave the playhead
    once: Option<(i64, i64)>,
}

fn slot(c: &mut Clip, tab: Tab) -> &mut Option<Motion> {
    match tab {
        Tab::In => &mut c.anim_in,
        Tab::Out => &mut c.anim_out,
        Tab::Loop => &mut c.anim_loop,
    }
}

/// Ready-made animations of the clip `id`, and of every other selected clip with a picture.
pub fn show(ed: &mut Editor, ui: &mut egui::Ui, id: Id) {
    let key = egui::Id::unique("animation section");
    let mut view: View = ui.data(|d| d.get_temp(key)).unwrap_or_default();
    if let Some((stop, rest)) = view.once {
        if ed.head() >= stop {
            ed.play(0.0);
            ed.seek(rest);
            view.once = None;
        } else if ed.rate != 1.0 {
            view.once = None; // stopped by hand
        }
    }

    let p = ed.p.clone();
    let seen = |id: &Id| {
        let Some((t, i)) = p.find(*id) else { return false };
        let c = &p.tracks[t].clips[i];
        let picture = matches!(c.kind, Kind::Text(_)) || p.media_of(c).is_some_and(|m| m.video);
        p.tracks[t].kind == TrackKind::Video && !p.tracks[t].lock && picture
    };
    let ids: BTreeSet<Id> = ed.sel.iter().copied().chain([id]).filter(seen).collect();
    let Some(first) = ids.get(&id).and_then(|id| p.clip(*id)) else {
        ui.label(RichText::new("Unlock the track, or select a clip with a picture, to animate it.").color(theme::DIM));
        return;
    };

    ui.columns(3, |ui| {
        for (ui, (tab, name)) in ui.iter_mut().zip([(Tab::In, "In"), (Tab::Out, "Out"), (Tab::Loop, "Loop")]) {
            let used = slot(&mut first.clone(), tab).is_some();
            // a dot marks the tabs that hold something
            let text = if used { format!("{name}  •") } else { name.to_string() };
            if ui.add_sized([ui.available_width(), 28.0], egui::Button::selectable(view.tab == tab, text)).clicked() {
                view.tab = tab;
            }
        }
    });
    let tab = view.tab;
    let edges = tab != Tab::Loop;
    let now = *slot(&mut first.clone(), tab);
    let both = view.both && edges && first.anim_in == first.anim_out;
    let change = |ed: &mut Editor, both: bool, f: &dyn Fn(&mut Option<Motion>)| {
        let p = ed.edit();
        for id in &ids {
            let Some(c) = p.clip_mut(*id) else { continue };
            f(slot(c, tab));
            if both {
                let m = *slot(c, tab);
                (c.anim_in, c.anim_out) = (m, m);
            }
        }
    };

    let text = ids.iter().all(|id| p.clip(*id).is_some_and(|c| matches!(c.kind, Kind::Text(_))));
    let kinds: &[MotionKind] = if edges { &MotionKind::IN } else { &MotionKind::LOOP };
    let (letters, whole): (Vec<_>, Vec<_>) = kinds.iter().copied().partition(|k| k.info().letters);
    let tiles = std::iter::once(None).chain(letters.into_iter().filter(|_| text).chain(whole).map(Some));
    let mut picked = None;
    ui.add_space(2.0);
    // the grid scrolls on its own, so the length below it stays in sight
    let tall = (ui.clip_rect().height() * 0.5).clamp(80.0, 330.0);
    egui::ScrollArea::vertical().id_salt(("animation grid", tab as u8)).max_height(tall).show(ui, |ui| {
        let columns = ((ui.available_width() / 76.0) as usize).clamp(3, 12);
        let gap = 6.0;
        // the scroll bar gets its own space
        let w = (ui.available_width() - 8.0 - gap * (columns - 1) as f32) / columns as f32;
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for row in tiles.collect::<Vec<_>>().chunks(columns) {
            ui.horizontal(|ui| {
                for kind in row {
                    let on = now.map(|m| m.kind) == *kind;
                    if tile(ui, w, *kind, tab, on, now.filter(|_| on), p.fps).clicked() {
                        picked = Some(*kind);
                    }
                }
            });
        }
    });

    let mut play = false;
    let mut keys = false;
    if let Some(kind) = picked {
        let new = kind.filter(|k| now.map(|m| m.kind) != Some(*k)).map(|k| Motion::new(k, p.fps));
        change(ed, both, &|m| *m = new);
        play = new.is_some();
    }

    if let Some(mut m) = now.filter(|_| picked.is_none()) {
        let info = m.kind.info();
        let before = m;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(if edges { "Length" } else { "One round" });
            ui.spacing_mut().slider_width = (ui.available_width() - 66.0).max(60.0);
            let mut secs = p.fps.secs(m.len);
            let longest = if edges { p.fps.secs(first.len).clamp(0.2, 10.0) } else { 30.0 };
            let top = longest.max(secs);
            let r = ui.add(egui::Slider::new(&mut secs, 0.1..=top).logarithmic(!edges).max_decimals(2).suffix(" s"));
            if r.changed() {
                m.len = ((secs * p.fps.f64()).round() as i64).max(1);
            }
            play |= r.drag_stopped();
        });
        egui::CollapsingHeader::new("More").id_salt("animation more").show(ui, |ui| {
            egui::Grid::new("animation numbers").num_columns(2).spacing([10.0, 7.0]).show(ui, |ui| {
                if info.strong {
                    ui.label("Strength");
                    ui.spacing_mut().slider_width = (ui.available_width() - 66.0).max(60.0);
                    let mut percent = m.strength * 100.0;
                    let r = ui.add(egui::Slider::new(&mut percent, 0.0..=200.0).max_decimals(0).suffix(" %"));
                    if r.changed() {
                        m.strength = percent / 100.0;
                    }
                    play |= r.drag_stopped();
                    ui.end_row();
                }
                if !info.sides.is_empty() {
                    ui.label(match tab {
                        Tab::In => "From",
                        Tab::Out => "To",
                        Tab::Loop => "Direction",
                    });
                    ui.horizontal(|ui| {
                        for side in info.sides {
                            if arrow(ui, *side, m.side == *side).clicked() {
                                m.side = *side;
                                play = true;
                            }
                        }
                    });
                    ui.end_row();
                }
                if info.eased {
                    ui.label("Easing");
                    play |= ease_button(ui, &mut m.ease);
                    ui.end_row();
                }
            });
            if edges {
                let mut same = both;
                if ui
                    .checkbox(&mut same, "Same for in and out")
                    .on_hover_text("The clip leaves the way it came, played backwards")
                    .changed()
                {
                    view.both = same;
                    if same {
                        change(ed, true, &|_| {});
                    }
                }
            }
            let tip = "Writes it as keyframes on position, size, rotation and opacity, to change it in the Keyframes panel";
            keys = ui.button("Turn into keyframes").on_hover_text(tip).clicked();
        });
        // only what was touched, other selected clips keep the rest of their settings
        if m != before {
            change(ed, both, &|x| {
                if let Some(x) = x {
                    x.len = if m.len != before.len { m.len } else { x.len };
                    x.ease = if m.ease != before.ease { m.ease } else { x.ease };
                    x.side = if m.side != before.side { m.side } else { x.side };
                    x.strength = if m.strength != before.strength { m.strength } else { x.strength };
                }
            });
        }
    }

    if keys {
        let slots: &[usize] = match tab {
            _ if both => &[1, 2],
            Tab::Loop => &[0],
            Tab::In => &[1],
            Tab::Out => &[2],
        };
        let mut done = 0;
        for id in &ids {
            for slot in slots {
                let p = ed.p.clone();
                let Some(c) = p.clip(*id) else { continue };
                let natural = ed.renderer.natural(&p, c);
                if let Some(new) = bake(&p, c, *slot, natural)
                    && let Some(c) = ed.edit().clip_mut(*id)
                {
                    *c = new;
                    done += 1;
                }
            }
        }
        if done == 0 {
            ed.complain("this one does more than keyframes can, such as a mask, blur or perspective");
        } else {
            ed.say("the animation is now keyframes, change them in the Keyframes panel");
        }
    }

    if play && let Some(c) = ed.p.clip(id).cloned() {
        let tail = ed.p.find(id).map_or(0, |(t, i)| ed.p.tracks[t].tail(i));
        let end = c.end() + tail;
        let len = |m: Option<Motion>| m.map_or(0, |m| m.len).min(end - c.start);
        let (from, stop) = match tab {
            Tab::In => (c.start, c.start + len(c.anim_in)),
            Tab::Out => (end - len(c.anim_out), end),
            Tab::Loop => {
                let from = if (c.start..c.end() - 1).contains(&ed.head()) { ed.head() } else { c.start };
                (from, (from + len(c.anim_loop)).min(c.end()))
            }
        };
        ed.play(0.0);
        ed.seek(from);
        ed.play(1.0);
        // end on a frame where the clip is there
        let rest = if tab == Tab::In { stop.min(c.end() - 1) } else { from };
        view.once = Some((stop.min(ed.p.duration()), rest));
    }
    ui.data_mut(|d| d.insert_temp(key, view));
}

fn frame(ui: &egui::Ui, r: &egui::Response, rect: Rect, on: bool) {
    let fill = if r.hovered() { theme::RAISED } else { theme::BACK };
    ui.painter().rect_filled(rect, 4.0, fill);
    if on {
        ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.5, theme::ACCENT), StrokeKind::Inside);
    }
}

/// one kind with a small example of it, which moves while the mouse is on it
fn tile(ui: &mut egui::Ui, w: f32, kind: Option<MotionKind>, tab: Tab, on: bool, now: Option<Motion>, fps: Fps) -> egui::Response {
    let (all, r) = ui.allocate_exact_size(vec2(w, w * 0.62 + 17.0), Sense::click());
    if !ui.is_rect_visible(all) {
        return r;
    }
    let name = kind.map_or("None", |k| k.info().name);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    let rect = Rect::from_min_size(all.min, vec2(w, w * 0.62));
    frame(ui, &r, rect, on);
    let color = if on || r.hovered() { theme::TEXT } else { theme::DIM };
    ui.painter().text(all.center_bottom() - vec2(0.0, 1.0), Align2::CENTER_BOTTOM, name, FontId::proportional(11.0), color);
    let Some(kind) = kind else {
        ui.painter().circle_stroke(rect.center(), 9.0, Stroke::new(1.5, theme::DIM));
        ui.painter().line_segment([rect.center() + vec2(-6.0, 6.0), rect.center() + vec2(6.0, -6.0)], Stroke::new(1.5, theme::DIM));
        return r;
    };

    let m = now.unwrap_or_else(|| Motion::new(kind, fps));
    // a clip as the renderer would get it: the animation, and a moment of rest next to it
    let pause = (fps.f64() * 0.6) as i64;
    let mut c = Clip::new(kind as Id + 2, Kind::Text(TextStyle::default()), 0, if tab == Tab::Loop { m.len } else { m.len + pause });
    *slot(&mut c, tab) = Some(m);
    let time = r.id.with("since");
    let t = if r.hovered() {
        let now = ui.input(|i| i.time);
        let since = ui.data_mut(|d| *d.get_temp_mut_or(time, now));
        ui.ctx().request_repaint();
        (now - since) * fps.f64() % c.len as f64
    } else {
        ui.data_mut(|d| d.remove::<f64>(time));
        // a moment that shows what it is about
        let half = matches!(kind, MotionKind::Wipe | MotionKind::Curtain | MotionKind::Iris | MotionKind::SwitchOn | MotionKind::Pixels);
        let part = m.len as f64 * if half { 0.55 } else { 0.2 };
        if tab == Tab::Out { c.len as f64 - part } else { part }
    };
    example(&ui.painter().with_clip_rect(rect.shrink(1.5).intersect(ui.clip_rect())), rect, &c, t, fps, !r.hovered());
    r
}

const A: &[[f32; 4]] = &[[0.24, 0.82, 0.5, 0.18], [0.5, 0.18, 0.76, 0.82], [0.34, 0.6, 0.66, 0.6]];
const T: &[[f32; 4]] = &[[0.1, 0.1, 0.9, 0.1], [0.5, 0.1, 0.5, 0.9]];
const E: &[[f32; 4]] = &[[0.2, 0.1, 0.2, 0.9], [0.2, 0.1, 0.85, 0.1], [0.2, 0.5, 0.75, 0.5], [0.2, 0.9, 0.85, 0.9]];
const X: &[[f32; 4]] = &[[0.12, 0.1, 0.88, 0.9], [0.88, 0.1, 0.12, 0.9]];

/// Place and visibility come from the renderer. Blur, colour split, strips and squares are only hinted at.
fn example(painter: &egui::Painter, rect: Rect, c: &Clip, t: f64, fps: Fps, still: bool) {
    let canvas = (rect.width(), rect.height());
    let poses = c.poses(t, 0, fps);
    let to = |p: [f32; 2]| rect.min + vec2(p[0], p[1]);
    let faint = |a: f32| if still { a.max(0.45) } else { a };
    if [c.anim_in, c.anim_out, c.anim_loop].into_iter().flatten().any(|m| m.kind.info().letters) {
        let size = canvas.1 * 0.36;
        let frame = (size * 3.6, size);
        let u = place(c, t, &poses, frame, canvas);
        for (i, lines) in [T, E, X, T].iter().enumerate() {
            let part = [i as f32 / 4.0, 0.0, (i + 1) as f32 / 4.0, 1.0];
            let l = u.letter(i, part, &c.letter(t, 0, fps, i, 4), frame, size);
            // letters that are not there yet stay away, or it would not read as one by one
            let color = theme::TEXT.gamma_multiply(l.more[0]);
            for [x0, y0, x1, y1] in *lines {
                let at = |x: f32, y: f32| to(l.at((i as f32 + 0.1 + x * 0.8) / 4.0, y));
                painter.line_segment([at(*x0, *y0), at(*x1, *y1)], Stroke::new(2.0, color));
            }
        }
        return;
    }

    let size = canvas.1 * 0.58;
    let u = place(c, t, &poses, (size, size), canvas);
    let a = faint(u.more[0]);
    let blur = [u.blur[0], u.blur[1]];
    let split = u.blur[2];
    if split != 0.0 {
        // added up they are white again
        for (d, [r, g, b]) in [(-split, [200, 0, 0]), (0.0, [0, 200, 0]), (split, [0, 0, 200])] {
            let k = |v: u8| (v as f32 * a) as u8;
            square(painter, &to, &u, [d, 0.0], Color32::from_rgba_premultiplied(k(r), k(g), k(b), 0));
        }
    } else if blur != [0.0; 2] {
        for i in 0..9 {
            let d = [(i % 3 - 1) as f32 * blur[0] * 0.7, (i / 3 - 1) as f32 * blur[1] * 0.7];
            square(painter, &to, &u, d, theme::TEXT.gamma_multiply(a * 0.22));
        }
    } else {
        square(painter, &to, &u, [0.0; 2], theme::TEXT.gamma_multiply(a));
    }
    let soft = blur[0].max(blur[1]) / size;
    let ink = theme::BACK.gamma_multiply(a * (1.0 - soft * 4.0).clamp(0.0, 1.0));
    // the letter in short pieces, so a wipe can cut it
    for [x0, y0, x1, y1] in A {
        let n = if u.fx != [0.0; 4] || u.mask[2] - u.mask[0] < 9.0 || u.mask[3] - u.mask[1] < 9.0 || u.iris[2] < size { 6 } else { 1 };
        let at = |i: usize| {
            let k = i as f32 / n as f32;
            let (x, y) = (x0 + (x1 - x0) * k, y0 + (y1 - y0) * k);
            // squares: the corners of the letter snap to them
            let b = (u.fx[0] / size).min(0.34);
            if b > 0.02 { (((x / b).floor() + 0.5) * b, ((y / b).floor() + 0.5) * b) } else { (x, y) }
        };
        for i in 0..n {
            let (p, q) = (at(i), at(i + 1));
            let open = u.open((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
            let wide = if u.fx[0] > 1.0 { u.fx[0].clamp(2.2, 8.0) } else { 2.2 };
            let shift = vec2(strip(&u, p.1), 0.0);
            painter.line_segment([to(u.at(p.0, p.1)) + shift, to(u.at(q.0, q.1)) + shift], Stroke::new(wide, ink.gamma_multiply(open)));
        }
    }
}

/// sideways jump of a strip of the picture
fn strip(u: &Uniform, y: f32) -> f32 {
    let n = (y.clamp(0.0, 0.99) * 6.0) as i32 * 7 + u.fx[2] as i32;
    if u.fx[1] > 0.0 && n % 5 < 2 { u.fx[1] * ((n * 13 % 11) as f32 / 10.0 - 0.5) } else { 0.0 }
}

fn square(painter: &egui::Painter, to: &dyn Fn([f32; 2]) -> Pos2, u: &Uniform, by: [f32; 2], color: Color32) {
    const N: usize = 12;
    let mut mesh = Mesh::default();
    for row in 0..N {
        let jump = strip(u, (row as f32 + 0.5) / N as f32);
        for (y, x) in [row, row + 1].into_iter().flat_map(|y| (0..=N).map(move |x| (y, x))) {
            let (x, y) = (x as f32 / N as f32, y as f32 / N as f32);
            mesh.colored_vertex(to(u.at(x, y)) + vec2(by[0] + jump, by[1]), color.gamma_multiply(u.open(x, y)));
        }
        let first = (row * 2 * (N + 1)) as u32;
        for x in first..first + N as u32 {
            let below = x + N as u32 + 1;
            mesh.add_triangle(x, x + 1, below);
            mesh.add_triangle(x + 1, below, below + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn arrow(ui: &mut egui::Ui, side: Side, on: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(32.0, 28.0), Sense::click());
    let name = ["Left", "Right", "Top", "Bottom"][side as usize];
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    frame(ui, &r, rect, on);
    let [x, y] = side.vec();
    let d = vec2(x, y);
    let color = if on || r.hovered() { theme::TEXT } else { theme::DIM };
    ui.painter().arrow(rect.center() - d * 7.0, d * 14.0, Stroke::new(1.5, color));
    r.on_hover_text(name)
}

fn curve(painter: &egui::Painter, rect: Rect, e: Ease, stroke: Stroke) {
    // room above and below for the curves that overshoot
    let r = rect.shrink2(vec2(rect.width() * 0.12, rect.height() * 0.24));
    let points = (0..=48).map(|i| i as f32 / 48.0).map(|x| pos2(r.left() + x * r.width(), r.bottom() - e.at(x) * r.height()));
    painter.with_clip_rect(rect.intersect(painter.clip_rect())).add(Shape::line(points.collect(), stroke));
}

/// Shows an easing and opens a menu of all of them. True when one was picked.
pub fn ease_button(ui: &mut egui::Ui, ease: &mut Ease) -> bool {
    let mut done = false;
    ui.vertical(|ui| {
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width().min(170.0), 28.0), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Easing: {}", ease.name())));
        frame(ui, &r, rect, false);
        curve(ui.painter(), Rect::from_min_size(rect.min, vec2(44.0, 28.0)), *ease, Stroke::new(1.5, theme::TEXT));
        ui.painter().text(rect.left_center() + vec2(50.0, 0.0), Align2::LEFT_CENTER, ease.name(), FontId::proportional(13.0), theme::TEXT);
        egui::Popup::menu(&r).show(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                // the list comes in threes: in, out, both
                for row in Ease::all().chunks(3) {
                    ui.horizontal(|ui| {
                        for e in row {
                            let (rect, r) = ui.allocate_exact_size(vec2(74.0, 50.0), Sense::click());
                            let on = e.name() == ease.name();
                            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, e.name()));
                            frame(ui, &r, rect, on);
                            let color = if on || r.hovered() { theme::TEXT } else { theme::DIM };
                            curve(ui.painter(), Rect::from_min_size(rect.min, vec2(74.0, 36.0)), *e, Stroke::new(1.5, color));
                            let at = rect.center_bottom() - vec2(0.0, 2.0);
                            ui.painter().text(at, Align2::CENTER_BOTTOM, e.name(), FontId::proportional(10.5), color);
                            if r.clicked() {
                                *ease = *e;
                                done = true;
                                ui.close();
                            }
                        }
                    });
                }
            });
        });
        let mut number = |ui: &mut egui::Ui, v: &mut f32, name: &str, low: f32, high: f32| {
            let r = ui.add(egui::DragValue::new(v).range(low..=high).speed((high - low) / 300.0).max_decimals(2)).on_hover_text(name);
            done |= r.drag_stopped() || r.lost_focus();
        };
        match ease {
            Ease::Bezier(x1, y1, x2, y2) => {
                ui.horizontal(|ui| {
                    number(ui, x1, "First handle, time", 0.0, 1.0);
                    number(ui, y1, "First handle, value", -3.0, 4.0);
                    number(ui, x2, "Second handle, time", 0.0, 1.0);
                    number(ui, y2, "Second handle, value", -3.0, 4.0);
                });
            }
            Ease::Steps(n) => {
                done |= ui.add(egui::Slider::new(n, 1..=60).text("steps")).drag_stopped();
            }
            Ease::Spring { stiffness, damping, mass } => {
                ui.horizontal(|ui| {
                    number(ui, stiffness, "Stiffness", 1.0, 2000.0);
                    number(ui, damping, "Damping", 0.0, 200.0);
                    number(ui, mass, "Mass", 0.1, 20.0);
                });
            }
            _ => {}
        }
    });
    done
}
