//! The window with the settings of one effect, whether it is on a track, a group or a clip.
use super::effects::{LOWERED, change, same};
use super::{Open, audible, learning, pictures};
use crate::audio::Whose;
use crate::model::*;
use crate::ui::widgets::{choice, dropdown, icons, math, slider, window as window_frame};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Context, Grid, Rect, RichText, Sense, Slider, SliderClamping, Ui, vec2};

/// Drawn by the program and not by the mixer, a clip has effects while no mixer is open.
pub fn window(ed: &mut Editor, ctx: &Context) {
    learning::follow(ed);
    let p = ed.p.clone();
    let there = |t: usize| p.strip(t).filter(|tr| t >= p.tracks.len() || audible(&p, tr));
    let title = match ed.mixer.open {
        Some(Open::Effect(w, i)) => {
            let of = match w {
                Whose::Strip(t) => there(t).map(|t| t.name.clone()),
                Whose::Clip(id) => p.clip(id).map(|c| p.media_of(c).map_or("clip".into(), |m| m.name.clone())),
            };
            of.and_then(|of| Some(format!("{}: {of}", w.effects(&p)?.get(i)?.fx.name())))
        }
        Some(Open::Duck(t)) => there(t).map(|tr| format!("{LOWERED}: {}", tr.name)),
        None => None,
    };
    let (Some(title), Some(what)) = (title, ed.mixer.open) else {
        ed.mixer.open = None;
        ed.player.meters().watch(None);
        return;
    };
    let watch = if let Open::Effect(w, i) = what { Some((w, i)) } else { None };
    ed.player.meters().watch(watch);
    let dt = ctx.input(|i| i.stable_dt).min(0.1);
    let now = ed.p.fps.sample(ed.head());
    let r = if ed.rate != 0.0 { ed.player.meters().read(0, now - SR / 30, now) } else { Default::default() };
    if ed.mixer.watched.follow(r, 2, dt) {
        ctx.request_repaint();
    }
    let mut open = true;
    // another effect may open somewhere else
    let id = match what {
        Open::Effect(Whose::Clip(_), _) => "effect of a clip",
        _ => "mixer settings",
    };
    window_frame(ctx, &title, id, &mut open, 360.0, Some(ed.mixer.at), |ui| match what {
        Open::Effect(w, i) => settings(ed, ui, w, i),
        Open::Duck(t) => duck(ed, ui, t),
    });
    if !open {
        ed.mixer.open = None;
    }
}

/// frame the lines of an effect count from
fn origin(p: &Project, whose: Whose) -> i64 {
    if let Whose::Clip(id) = whose { p.clip(id).map_or(0, |c| c.start) } else { 0 }
}

fn settings(ed: &mut Editor, ui: &mut Ui, whose: Whose, i: usize) {
    let p = ed.p.clone();
    let Some(e) = whose.effects(&p).and_then(|l| l.get(i)) else { return };
    let mut t = ed.head() - origin(&p, whose);
    if let Whose::Clip(id) = whose {
        t = t.clamp(0, p.clip(id).map_or(1, |c| c.len) - 1);
    }
    let mut fx = e.at(t as f64);
    if let Whose::Strip(s) = whose {
        // what is being recorded is not in the project yet
        for (k, knob) in fx.knobs().into_iter().enumerate() {
            *knob.v = ed.strip_value(s, Lane::Fx(i, k as u8));
        }
    }
    let was = fx;
    let mut off = e.off;
    let fresh = Fx::by_name(fx.name()).unwrap_or(fx);
    ui.horizontal(|ui| {
        let mut on = !off;
        ui.checkbox(&mut on, "On");
        off = !on;
        let ready = fx.presets();
        if !ready.is_empty() {
            let name = ready.iter().find(|(_, p)| *p == fx).map_or("Ready-made", |p| p.0);
            dropdown("presets", 150.0, name).show_ui(ui, |ui| {
                for (name, new) in ready {
                    if ui.selectable_label(new == fx, name).clicked() {
                        fx = new;
                    }
                }
            });
        }
        if ui.button("Reset").clicked() {
            let learned = fx;
            fx = fresh;
            fx.learn_from(&learned);
        }
    });
    ui.weak(fx.hint());
    if let Some((names, now)) = fx.sorts() {
        let rect = ui.allocate_exact_size(vec2(360.0, theme::ROW), Sense::hover()).0;
        let items: Vec<_> = names.iter().enumerate().map(|(k, n)| (*n, "", k == now)).collect();
        if let Some(k) = choice(ui, rect, &items) {
            fx.set_sort(k);
        }
    }
    let (level, cut) = (ed.mixer.watched.level, ed.mixer.watched.cut);
    let keys = Keys { whose, i, t, e: e.clone() };
    match &mut fx {
        Fx::Eq(eq) => {
            pictures::equaliser(ui, eq, &mut ed.mixer.band);
            let b = ed.mixer.band;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (k, name) in Eq::NAMES.iter().enumerate() {
                    let color = if eq.bands[k].on || k == b { theme::TEXT } else { theme::DIM };
                    if ui.selectable_label(k == b, RichText::new(*name).color(color)).clicked() {
                        ed.mixer.band = k;
                    }
                }
            });
            ui.checkbox(&mut eq.bands[b].on, "Use this band");
            knobs(ed, ui, eq.band_knobs(b), Some(&keys));
        }
        Fx::Enhance(x) => {
            enhance(ed, ui, x, &keys);
            if ui.button("Take it apart").on_hover_text("Puts the effects it is made of in its place, to change each of them").clicked() {
                let parts: Vec<Effect> = x.chain().into_iter().map(Effect::new).collect();
                change(ed, whose, |l| drop(l.splice(i..=i, parts.clone())));
                ed.mixer.open = None;
                return;
            }
        }
        fx => {
            pictures::show(ed, ui, whose, fx, (level, cut));
            if matches!(fx, Fx::Noise(_) | Fx::Hum(_) | Fx::Declip(_)) {
                listen(ed, ui, fx, &keys);
            }
            // the bit crusher alone has bits
            let crush = matches!(fx, Fx::Distortion(d) if d.kind == Dirt::Crush);
            let pitch = !matches!(fx, Fx::Voice(v) if v.kind != Speech::Natural);
            let list = fx.knobs().into_iter().filter(|k| crush || !["bits", "rate"].contains(&k.key) || k.unit == " Hz" && k.max < 21.0);
            knobs(ed, ui, list.filter(|k| pitch || k.key != "pitch").collect(), Some(&keys));
        }
    }
    if off != e.off {
        change(ed, whose, |l| l[i].off = off);
    }
    if fx != was {
        apply(ed, whose, i, t, was, fx);
    }
}

/// what was changed goes into the project, into a line, or is recorded
fn apply(ed: &mut Editor, whose: Whose, i: usize, t: i64, mut was: Fx, mut new: Fx) {
    if let Whose::Strip(s) = whose
        && ed.rate > 0.0
        && ed.record_mode(s) != Record::Off
        && new.name() == was.name()
    {
        let old: Vec<f32> = was.knobs().iter().map(|k| *k.v).collect();
        for (k, (knob, old)) in new.knobs().into_iter().zip(old).enumerate() {
            if *knob.v != old {
                ed.set_strip(s, Lane::Fx(i, k as u8), *knob.v);
            }
        }
        return;
    }
    let base = origin(&ed.p, whose);
    for w in same(ed, whose) {
        let t = t + base - origin(&ed.p, w);
        if let Some(e) = w.effects_mut(ed.edit()).and_then(|l| l.get_mut(i)) {
            e.take(new, t);
        }
    }
}

/// whose lines the buttons next to the numbers change
struct Keys {
    whose: Whose,
    i: usize,
    t: i64,
    e: Effect,
}

/// A slider with a number for each and the button for keys. A double click on the name takes it back.
fn knobs(ed: &mut Editor, ui: &mut Ui, list: Vec<Knob>, keys: Option<&Keys>) {
    Grid::new("knobs").num_columns(3).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        ui.spacing_mut().slider_width = 160.0;
        for k in list {
            let of = k.of;
            let name = ui
                .add(egui::Label::new(RichText::new(of.name).weak()).sense(Sense::click()))
                .on_hover_text("Double click: back to the start value");
            if name.double_clicked() {
                *k.v = of.default[0];
            }
            let s = Slider::new(k.v, of.min..=of.max)
                .logarithmic(of.scale == Scale::Log)
                .clamping(SliderClamping::Always)
                .update_while_editing(false);
            let s = if of.unit == "%" {
                s.custom_formatter(|v, _| format!("{:.0} %", v * 100.0)).custom_parser(|s| math(s).map(|v| v / 100.0))
            } else {
                s.suffix(of.unit).custom_parser(math).max_decimals(if of.max > 1000.0 { 0 } else { 1 + (of.max <= 10.0) as usize })
            };
            let r = slider(ui, s);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, of.name));
            if let Some(keys) = keys {
                key(ed, ui, keys, of);
            }
            ui.end_row();
        }
    });
}

/// add or remove a key at the playhead
fn key(ed: &mut Editor, ui: &mut Ui, k: &Keys, of: &'static Value) {
    let line = k.e.lines.get(of.key).filter(|a| !a.keys.is_empty());
    let on = line.is_some_and(|a| a.keys.iter().any(|x| x.t == k.t));
    let (id, rect) = ui.allocate_space(vec2(18.0, 18.0));
    let r = ui.interact(rect, id, Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, format!("Key for {}", of.name)));
    let color = if line.is_some() {
        theme::KEY
    } else if r.hovered() {
        theme::TEXT
    } else {
        theme::ON
    };
    icons::paint(ui.painter(), rect.center(), icons::DIAMOND, 14.0, color, on);
    let set = |e: &mut Effect, f: &dyn Fn(&mut Anim)| {
        if let Some(a) = e.line(of.key) {
            f(a);
            let (none, v) = (a.keys.is_empty(), a.v);
            // without keys it is a plain number again
            if none {
                e.lines.remove(of.key);
                e.fx.knobs().into_iter().filter(|k| k.key == of.key).for_each(|k| *k.v = v);
            }
        }
    };
    let toggle = |a: &mut Anim| {
        let v = a.at(k.t as f64);
        if on {
            a.keys.retain(|x| x.t != k.t)
        } else {
            a.key(k.t, v)
        }
        a.v = v;
    };
    let clear = |a: &mut Anim| (a.v, a.keys) = (a.at(k.t as f64), vec![]);
    let mut do_it = |f: &dyn Fn(&mut Anim)| match k.whose {
        Whose::Clip(id) => {
            let p = ed.edit();
            let Some(c) = p.clip_mut(id) else { return };
            if let Some(a) = c.anim_mut(Slot::Sound(k.e.id, of)) {
                f(a);
            }
            if let Some(e) = c.sound_effects.get_mut(k.i) {
                set(e, &|_| {});
            }
        }
        Whose::Strip(_) => {
            if let Some(e) = k.whose.effects_mut(ed.edit()).and_then(|l| l.get_mut(k.i)) {
                set(e, f);
            }
        }
    };
    let (mut none, mut show) = (false, false);
    r.context_menu(|ui| {
        none = ui.add_enabled(line.is_some(), egui::Button::new("Remove all keys")).clicked();
        if matches!(k.whose, Whose::Strip(_)) && ui.button("Show the line under the track").clicked() {
            show = true;
        }
    });
    if r.clicked() {
        do_it(&toggle);
    } else if none {
        do_it(&clear);
    }
    if let (true, Whose::Strip(s)) = (show, k.whose) {
        let n = k.e.fx.clone().knobs().iter().position(|x| x.key == of.key).unwrap_or(0);
        ed.edit().strip_mut(s).unwrap().shown = Some(Lane::Fx(k.i, n as u8));
    }
    r.on_hover_text(if on { "Remove the key at the playhead" } else { "Add a key at the playhead: the value changes over time" });
}

/// what an effect learned, and how to let it listen again
fn listen(ed: &mut Editor, ui: &mut Ui, fx: &Fx, k: &Keys) {
    let busy = ed.mixer.learning.as_ref().is_some_and(|l| l.whose == k.whose && l.fx == k.i);
    let text = match fx {
        _ if busy => "Listening to the sound".into(),
        _ if fx.unlearned() => "There was nothing to listen to yet".into(),
        Fx::Hum(h) if h.found && h.amount == 0.0 => "No hum was found".into(),
        Fx::Hum(h) => format!("Hums at {:.2} Hz", h.freq),
        Fx::Declip(d) if !d.cut.known() => "Nothing was cut off in this recording".into(),
        Fx::Declip(d) => format!("The tops were cut off at {:.1} dB", to_db(d.cut.up.max(d.cut.down))),
        Fx::Enhance(e) if e.gain != 0.0 => format!("The voice is at {:.1} LUFS", e.voice),
        _ => "Knows the noise".to_string(),
    };
    ui.horizontal(|ui| {
        if busy {
            ui.spinner();
        }
        ui.label(text);
    });
    ui.horizontal(|ui| {
        let hint = if matches!(fx, Fx::Declip(_)) {
            "Goes through the loudest places of the sound"
        } else {
            "Finds the quietest moments of the whole sound"
        };
        if ui.add_enabled(!busy, egui::Button::new("Listen again")).on_hover_text(hint).clicked() {
            learning::start(ed, k.whose, k.i, None, true);
        }
        if matches!(fx, Fx::Hum(_) | Fx::Declip(_)) {
            return;
        }
        let range = ed.p.range;
        let b = ui.add_enabled(!busy && range.is_some(), egui::Button::new("Learn from the marked part"));
        let b = b.on_hover_text("Takes the noise from the part between the marks, where nobody speaks");
        if b.on_disabled_hover_text("Mark a part where only the noise is heard first, with I and O").clicked() {
            learning::start(ed, k.whose, k.i, range, true);
        }
    });
}

fn enhance(ed: &mut Editor, ui: &mut Ui, x: &mut Enhance, k: &Keys) {
    ui.add_space(4.0);
    listen(ed, ui, &Fx::Enhance(*x), k);
    let target = x.target;
    knobs(ed, ui, x.knobs().into_iter().filter(|k| k.key != "gain").collect(), Some(k));
    // measured for the old target
    x.gain = (x.gain + x.target - target).clamp(-30.0, 40.0);
    let what = ["Too loud", "Hum", "Noise", "Muddy lows, clarity", "Sharp s", "Loudness"];
    let a = x.amount;
    if !x.profile.known() {
        return; // it does not know yet what there is to do
    }
    let now = [
        if x.cut.known() {
            format!("tops cut at {:.1} dB are repaired", to_db(x.cut.up.max(x.cut.down)))
        } else {
            "no, nothing was cut off".into()
        },
        if x.hum > 0.0 { format!("-{:.0} dB at {:.0} Hz", 40.0 * a, x.hum) } else { "none found".into() },
        format!("-{:.0} dB", 18.0 * a),
        format!("-{:.1} and +{:.1} dB", 3.0 * a, 2.5 * a),
        format!("up to -{:.0} dB", 6.0 * a),
        format!("{:+.1} dB", x.gain * a),
    ];
    Grid::new("parts").num_columns(2).spacing(vec2(16.0, 2.0)).show(ui, |ui| {
        for (what, now) in what.into_iter().zip(now) {
            ui.weak(what);
            ui.weak(now);
            ui.end_row();
        }
    });
}

fn duck(ed: &mut Editor, ui: &mut Ui, t: usize) {
    let p = ed.p.clone();
    let Some(tr) = p.strip(t) else { return };
    let mut d = tr.duck.clone();
    ui.horizontal(|ui| {
        let mut on = !d.how.off;
        ui.checkbox(&mut on, "On");
        d.how.off = !on;
        ui.checkbox(&mut d.how.speech, "Focus on speech")
            .on_hover_text("Listen to speech frequencies and ignore brief clicks. Choose tracks with a separate voice recording.");
        if ui.button("Reset").clicked() {
            d.how = Ducking { speech: d.how.speech, ..Default::default() };
        }
    });
    ui.label(if d.how.speech { "Choose the voice tracks" } else { "Lower this track while these sound" });
    egui::ScrollArea::vertical().max_height(5.0 * theme::ROW).show(ui, |ui| {
        let mut any = false;
        for (o, other) in p.strips().enumerate() {
            if o == t || (o < p.tracks.len() && !audible(&p, other)) {
                continue;
            }
            any = true;
            let mut on = other.id != 0 && d.by.contains(&other.id);
            if ui.checkbox(&mut on, &other.name).changed() {
                let id = ed.edit().track_id(o);
                d.by.retain(|k| *k != id);
                if on {
                    d.by.push(id);
                }
            }
        }
        if !any {
            ui.weak("Add another track with sound to get started.");
        }
    });
    let speech = d.how.speech;
    knobs(ed, ui, d.how.knobs().into_iter().filter(|k| speech || k.key != "threshold").collect(), None);
    if d != tr.duck {
        ed.edit().strip_mut(t).unwrap().duck = d;
    }
}

/// used by the pictures
pub(super) fn field(ui: &mut Ui, high: f32) -> (Rect, egui::Painter) {
    let rect = ui.allocate_exact_size(vec2(360.0, high), Sense::hover()).0;
    let paint = ui.painter_at(rect);
    paint.rect_filled(rect, theme::ROUND, theme::BACK);
    (rect, paint)
}
