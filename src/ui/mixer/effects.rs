//! The effects of a track: the list in its strip and the window with their settings.
use super::{Open, View, audible, dim};
use crate::audio::eq_db;
use crate::model::{Shape as Band_, *};
use crate::ui::{Editor, theme};
use eframe::egui::containers::menu::{MenuButton, MenuConfig};
use eframe::egui::{
    self, Align2, Button, Color32, Context, FontId, Grid, Id, Painter, PopupCloseBehavior, Pos2, Rect, RichText, ScrollArea, Sense, Shape,
    Slider, SliderClamping, Stroke, Ui, UiBuilder, pos2, remap, vec2,
};

const ROW: f32 = 21.0;
const LOWERED: &str = "Lower under others";

/// what is dragged: track and effect
#[derive(Clone, Copy)]
struct Held(usize, usize);

/// for strips without room for the list
pub fn button(ed: &mut Editor, view: &mut View, ui: &mut Ui, rect: Rect, t: usize) {
    let n = ed.p.tracks[t].effects.len() + !ed.p.tracks[t].duck.by.is_empty() as usize;
    let text = RichText::new(if n == 0 { "Fx".into() } else { format!("Fx {n}") }).size(11.0);
    let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("fx"));
    ui.spacing_mut().button_padding.x = 1.0;
    let config = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let b = MenuButton::from_button(Button::new(text).min_size(rect.size())).config(config).ui(&mut ui, |ui| {
        let rect = ui.allocate_exact_size(vec2(150.0, (n + 1) as f32 * (ROW + 2.0) + 4.0), Sense::hover()).0;
        list(ed, view, ui, rect, t);
    });
    b.0.on_hover_text("Effects");
}

pub fn list(ed: &mut Editor, view: &mut View, ui: &mut Ui, rect: Rect, t: usize) {
    let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("effects"));
    ui.painter().rect_filled(rect, 3.0, theme::PANEL);
    ui.spacing_mut().item_spacing.y = 2.0;
    ScrollArea::vertical().auto_shrink(false).show(&mut ui, |ui| {
        for i in 0..ed.p.tracks[t].effects.len() {
            let e = ed.p.tracks[t].effects[i];
            let open = view.open == Some(Open::Effect(t, i));
            let r = row(ui, i, e.fx.name(), !e.off, open);
            r.main.dnd_set_drag_payload(Held(t, i));
            if r.main.clicked() {
                view.open = (!open).then_some(Open::Effect(t, i));
            }
            if r.power {
                ed.edit().tracks[t].effects[i].off = !e.off;
            }
            if r.remove {
                ed.edit().tracks[t].effects.remove(i);
                view.open = None;
                return;
            }
            // the line shows where it will land
            let low = ui.input(|p| p.pointer.latest_pos()).is_some_and(|p| p.y > r.main.rect.center().y);
            if r.main.dnd_hover_payload::<Held>().is_some() {
                let y = if low { r.main.rect.bottom() + 1.0 } else { r.main.rect.top() - 1.0 };
                ui.painter().hline(r.main.rect.x_range(), y, Stroke::new(2.0, theme::ACCENT));
            }
            if let Some(from) = r.main.dnd_release_payload::<Held>() {
                put(ed, view, *from, (t, i + low as usize));
                return;
            }
        }
        if !ed.p.tracks[t].duck.by.is_empty() {
            let r = row(ui, usize::MAX, LOWERED, true, view.open == Some(Open::Duck(t)));
            if r.main.clicked() {
                view.open = Some(Open::Duck(t));
            }
            if r.remove || r.power {
                ed.edit().tracks[t].duck.by.clear();
            }
        }
        add(ed, view, ui, t);
    });
    // an empty list and the space under it take effects from other tracks
    let r = ui.interact(rect, ui.scope_id().with("end"), Sense::hover());
    if let Some(from) = r.dnd_release_payload::<Held>() {
        let end = ed.p.tracks[t].effects.len();
        put(ed, view, *from, (t, end));
    }
}

fn put(ed: &mut Editor, view: &mut View, Held(from, i): Held, (to, mut at): (usize, usize)) {
    if ed.p.tracks.get(from).is_none_or(|t| i >= t.effects.len()) || (from == to && (at == i || at == i + 1)) {
        return;
    }
    let p = ed.edit();
    let e = p.tracks[from].effects.remove(i);
    if from == to && at > i {
        at -= 1;
    }
    p.tracks[to].effects.insert(at, e);
    view.open = view.open.map(|_| Open::Effect(to, at));
}

struct Row {
    main: egui::Response,
    power: bool,
    remove: bool,
}

fn row(ui: &mut Ui, i: usize, name: &str, on: bool, open: bool) -> Row {
    let rect = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover()).0;
    let id = ui.scope_id().with(("effect", i));
    let main = ui.interact(rect, id, Sense::click_and_drag());
    main.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let over = main.contains_pointer();
    let paint = ui.painter_at(rect);
    paint.rect_filled(rect, 3.0, if open || over { theme::LINE } else { theme::RAISED });
    let color = if on { theme::TEXT } else { theme::DIM };
    paint.text(pos2(rect.left() + 18.0, rect.center().y), Align2::LEFT_CENTER, name, FontId::proportional(11.0), color);

    let left = rect.with_max_x(rect.left() + 17.0);
    let power = ui.interact(left, id.with("power"), Sense::click()).on_hover_text(if on { "Switch off" } else { "Switch on" });
    if on {
        paint.circle_filled(left.center(), 3.5, theme::GOOD);
    } else {
        paint.circle_stroke(left.center(), 3.0, Stroke::new(1.0, theme::DIM));
    }
    let mut remove = false;
    if over {
        let right = rect.with_min_x(rect.right() - 17.0);
        paint.rect_filled(right, 3.0, theme::LINE);
        let r = ui.interact(right, id.with("remove"), Sense::click()).on_hover_text("Remove");
        let (c, s) = (right.center(), Stroke::new(1.3, if r.hovered() { Color32::WHITE } else { theme::DIM }));
        paint.line_segment([c - vec2(3.0, 3.0), c + vec2(3.0, 3.0)], s);
        paint.line_segment([c - vec2(3.0, -3.0), c + vec2(3.0, -3.0)], s);
        remove = r.clicked();
    }
    Row { main, power: power.clicked(), remove }
}

fn add(ed: &mut Editor, view: &mut View, ui: &mut Ui, t: usize) {
    let size = vec2(ui.available_width(), ROW);
    let button = Button::new(RichText::new("+ Effect").size(11.0).color(theme::DIM)).min_size(size).fill(Color32::TRANSPARENT);
    MenuButton::from_button(button).ui(ui, |ui| {
        for fx in Fx::all() {
            if ui.button(fx.name()).on_hover_text(fx.hint()).clicked() {
                let list = &mut ed.edit().tracks[t].effects;
                list.push(Effect { off: false, fx });
                view.open = Some(Open::Effect(t, list.len() - 1));
                ui.close();
            }
        }
        if ui.button(LOWERED).on_hover_text("Turns this track down while others sound, for music under a voice").clicked() {
            view.open = Some(Open::Duck(t));
            ui.close();
        }
        ui.separator();
        ui.label(RichText::new("Ready-made, replaces the list").size(11.0).color(theme::DIM));
        for name in PRESETS {
            if ui.button(name).clicked() {
                let others = if name == "Music under voice" { others(ed, t) } else { vec![] };
                let p = ed.edit();
                p.tracks[t].effects = preset(name);
                if !others.is_empty() {
                    p.tracks[t].duck.by = others.into_iter().map(|o| p.track_id(o)).collect();
                }
                view.open = None;
                ui.close();
            }
        }
    });
}

/// tracks that can lower this one: not the ones that are lowered themselves
fn others(ed: &Editor, t: usize) -> Vec<usize> {
    let p = &ed.p;
    let fits = |&o: &usize| o != t && !p.tracks[o].clips.is_empty() && audible(p, &p.tracks[o]) && p.tracks[o].duck.by.is_empty();
    (0..p.tracks.len()).filter(fits).collect()
}

/// settings of the effect that was clicked
pub fn window(ed: &mut Editor, view: &mut View, ctx: &Context) {
    let there = |t: usize| ed.p.tracks.get(t).filter(|t| audible(&ed.p, t));
    let title = match view.open {
        Some(Open::Effect(t, i)) => there(t).and_then(|tr| Some(format!("{}: {}", tr.name, tr.effects.get(i)?.fx.name()))),
        Some(Open::Duck(t)) => there(t).map(|tr| format!("{}: {}", tr.name, LOWERED.to_lowercase())),
        None => None,
    };
    let (Some(title), Some(what)) = (title, view.open) else {
        view.open = None;
        return;
    };
    let mut open = true;
    let window = egui::Window::new(title).id(Id::unique("mixer settings")).open(&mut open).resizable(false).collapsible(false);
    let at = ctx.input(|i| i.pointer.latest_pos()).unwrap_or(pos2(200.0, 200.0)) + vec2(60.0, -40.0);
    window.default_pos(at).show(ctx, |ui| {
        ui.set_width(360.0);
        match what {
            Open::Effect(t, i) => settings(ed, view, ui, t, i),
            Open::Duck(t) => duck(ed, ui, t),
        }
    });
    if !open {
        view.open = None;
    }
}

fn settings(ed: &mut Editor, view: &mut View, ui: &mut Ui, t: usize, i: usize) {
    let mut e = ed.p.tracks[t].effects[i];
    let fresh = Fx::all().into_iter().find(|f| std::mem::discriminant(f) == std::mem::discriminant(&e.fx)).unwrap();
    ui.horizontal(|ui| {
        let mut on = !e.off;
        ui.checkbox(&mut on, "On");
        e.off = !on;
        if ui.button("Reset").clicked() {
            e.fx = fresh;
        }
        ui.label(RichText::new(e.fx.hint()).size(11.0).color(theme::DIM));
    });
    let (level, cut) = view.needles.get(t + 1).map_or((-100.0, 0.0), |n| (n.level, n.cut));
    match (&mut e.fx, fresh) {
        (Fx::Eq(eq), Fx::Eq(mut old)) => {
            curve(ui, eq, &mut view.band);
            let b = view.band;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (k, name) in Eq::NAMES.iter().enumerate() {
                    let color = if eq.bands[k].on { theme::TEXT } else { theme::DIM };
                    if ui.selectable_label(k == b, RichText::new(*name).size(11.5).color(color)).clicked() {
                        view.band = k;
                    }
                }
            });
            ui.checkbox(&mut eq.bands[b].on, "Use this band");
            knobs(ui, eq.bands[b].knobs(Eq::SHAPES[b]), old.bands[b].knobs(Eq::SHAPES[b]));
        }
        (fx, mut fresh) => {
            match fx {
                Fx::Compressor(c) => {
                    let c = *c;
                    ui.horizontal(|ui| {
                        transfer(ui, &c, level);
                        reduction(ui, cut, 160.0);
                    });
                }
                Fx::Gate(_) | Fx::DeEsser(_) => reduction(ui, cut, 0.0),
                _ => {}
            }
            knobs(ui, fx.knobs(), fresh.knobs());
        }
    }
    if e != ed.p.tracks[t].effects[i] {
        ed.edit().tracks[t].effects[i] = e;
    }
}

/// a slider with a number for each, a double click on the name takes it back
fn knobs(ui: &mut Ui, list: Vec<Knob>, old: Vec<Knob>) {
    Grid::new("knobs").num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
        ui.spacing_mut().slider_width = 190.0;
        for (k, old) in list.into_iter().zip(old) {
            let name = ui.add(egui::Label::new(k.name).sense(Sense::click())).on_hover_text("Double click: back to the start value");
            if name.double_clicked() {
                *k.v = *old.v;
            }
            let share = k.unit == "%";
            let s = Slider::new(k.v, k.min..=k.max).logarithmic(k.log).clamping(SliderClamping::Always).update_while_editing(false);
            let s = if share {
                s.custom_formatter(|v, _| format!("{:.0} %", v * 100.0))
                    .custom_parser(|s| s.replace('%', "").trim().parse::<f64>().ok().map(|v| v / 100.0))
            } else {
                s.suffix(k.unit).max_decimals(if k.max > 1000.0 { 0 } else { 1 + (k.max <= 10.0) as usize })
            };
            let r = ui.add(s);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, k.name));
            ui.end_row();
        }
    });
}

fn grid(paint: &Painter, lines: impl Iterator<Item = ([Pos2; 2], bool)>) {
    for (l, strong) in lines {
        paint.line_segment(l, Stroke::new(1.0, if strong { theme::LINE } else { dim(theme::LINE) }));
    }
}

/// the equaliser as a curve with a point for each band
fn curve(ui: &mut Ui, eq: &mut Eq, band: &mut usize) {
    let (rect, _) = ui.allocate_exact_size(vec2(360.0, 180.0), Sense::hover());
    let paint = ui.painter_at(rect);
    let all = |f: f32| (f / 20.0).ln() / 1000f32.ln(); // 20 Hz to 20 kHz
    let x = |f: f32| rect.left() + all(f) * rect.width();
    let y = |db: f32| remap(db, 24.0..=-24.0, rect.y_range());
    paint.rect_filled(rect, 3.0, theme::BACK);
    let up = [50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0];
    grid(&paint, up.into_iter().map(|f| ([pos2(x(f), rect.top()), pos2(x(f), rect.bottom())], f.log10().fract() == 0.0)));
    let across = [-18.0, -12.0, -6.0, 0.0, 6.0, 12.0, 18.0];
    grid(&paint, across.into_iter().map(|d| ([pos2(rect.left(), y(d)), pos2(rect.right(), y(d))], d == 0.0)));
    let small = FontId::proportional(9.5);
    for (f, text) in [(100.0, "100"), (1000.0, "1k"), (10000.0, "10k")] {
        paint.text(pos2(x(f) + 3.0, rect.bottom() - 2.0), Align2::LEFT_BOTTOM, text, small.clone(), theme::DIM);
    }
    for d in [-12.0, 12.0] {
        paint.text(pos2(rect.left() + 3.0, y(d)), Align2::LEFT_BOTTOM, format!("{d:+}"), small.clone(), theme::DIM);
    }
    let points = (0..=180).map(|i| {
        let f = 20.0 * 1000f32.powf(i as f32 / 180.0);
        pos2(x(f), y(eq_db(eq, f)))
    });
    paint.add(Shape::line(points.collect(), Stroke::new(2.0, theme::TEXT)));

    for (i, shape) in Eq::SHAPES.into_iter().enumerate() {
        let b = &mut eq.bands[i];
        let flat = matches!(shape, Band_::LowCut | Band_::HighCut);
        let at = pos2(x(b.freq), y(if flat { 0.0 } else { b.gain }));
        let r = ui.interact(Rect::from_center_size(at, vec2(18.0, 18.0)), ui.scope_id().with(("band", i)), Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, Eq::NAMES[i]));
        if r.clicked() || r.drag_started() {
            *band = i;
        }
        if r.double_clicked() {
            b.on = !b.on;
        }
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged() && r.drag_delta() != egui::Vec2::ZERO) {
            b.on = true;
            b.freq = (20.0 * 1000f32.powf((p.x - rect.left()) / rect.width())).clamp(20.0, 20000.0);
            if !flat {
                b.gain = remap(p.y, rect.y_range(), 24.0..=-24.0).clamp(-24.0, 24.0);
            }
        }
        if r.hovered() {
            let turn = ui.input(|i| i.smooth_scroll_delta().y);
            if turn != 0.0 {
                b.q = (b.q * (turn * 0.005).exp()).clamp(0.1, 10.0);
            }
        }
        let color = if i == *band { theme::ACCENT } else { theme::TEXT };
        if b.on {
            paint.circle_filled(at, 5.0, color);
        } else {
            paint.circle(at, 4.5, theme::BACK, Stroke::new(1.0, dim(color)));
        }
        r.on_hover_text(format!("{}. Wheel: sharpness. Double click: on or off", Eq::NAMES[i]));
    }
}

/// what comes out for what goes in, with the level of this moment on it
fn transfer(ui: &mut Ui, c: &Compressor, level: f32) {
    let rect = ui.allocate_exact_size(vec2(160.0, 160.0), Sense::hover()).0;
    let paint = ui.painter_at(rect);
    let at = |i: f32, o: f32| pos2(remap(i, -60.0..=0.0, rect.x_range()), remap(o, 0.0..=-60.0, rect.y_range()));
    paint.rect_filled(rect, 3.0, theme::BACK);
    let marks = [-48.0, -36.0, -24.0, -12.0];
    grid(&paint, marks.into_iter().flat_map(|d| [([at(d, -60.0), at(d, 0.0)], false), ([at(-60.0, d), at(0.0, d)], false)]));
    grid(&paint, std::iter::once(([at(-60.0, -60.0), at(0.0, 0.0)], true)));
    let out = |i: f32| i - c.cut(i) + c.makeup;
    paint.add(Shape::line((0..=60).map(|i| at(i as f32 - 60.0, out(i as f32 - 60.0))).collect(), Stroke::new(2.0, theme::TEXT)));
    if level > -60.0 {
        paint.circle_filled(at(level, out(level)), 4.5, theme::ACCENT);
    }
    paint.text(rect.right_bottom() - vec2(4.0, 3.0), Align2::RIGHT_BOTTOM, "in", FontId::proportional(9.5), theme::DIM);
    paint.text(rect.left_top() + vec2(4.0, 3.0), Align2::LEFT_TOP, "out", FontId::proportional(9.5), theme::DIM);
}

/// how much an effect takes off right now, standing when it has a height
fn reduction(ui: &mut Ui, cut: f32, height: f32) {
    let stand = height > 0.0;
    ui.with_layout(if stand { egui::Layout::top_down(egui::Align::Min) } else { *ui.layout() }, |ui| {
        ui.label(RichText::new(format!("Takes off {cut:.1} dB")).size(11.5).color(theme::DIM));
        let size = if stand { vec2(16.0, height - 24.0) } else { vec2(ui.available_width(), 8.0) };
        let rect = ui.allocate_exact_size(size, Sense::hover()).0;
        ui.painter().rect_filled(rect, 2.0, theme::BACK);
        let part = (cut / 24.0).clamp(0.0, 1.0);
        let bar = if stand {
            rect.with_max_y(rect.top() + rect.height() * part)
        } else {
            rect.with_max_x(rect.left() + rect.width() * part)
        };
        ui.painter().rect_filled(bar, 2.0, theme::KEY);
    });
}

fn duck(ed: &mut Editor, ui: &mut Ui, t: usize) {
    let mut d = ed.p.tracks[t].duck.clone();
    ui.label("Lower this track while these sound:");
    for o in 0..ed.p.tracks.len() {
        if o == t || !audible(&ed.p, &ed.p.tracks[o]) {
            continue;
        }
        let id = ed.p.tracks[o].id;
        let mut on = id != 0 && d.by.contains(&id);
        if ui.checkbox(&mut on, &ed.p.tracks[o].name).changed() {
            let id = ed.edit().track_id(o);
            d.by.retain(|k| *k != id);
            if on {
                d.by.push(id);
            }
        }
    }
    let mut old = Duck::default();
    knobs(ui, d.knobs(), old.knobs());
    if d != ed.p.tracks[t].duck {
        ed.edit().tracks[t].duck = d;
    }
}
