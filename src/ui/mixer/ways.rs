//! Where the sound of a strip goes: into a group, to shared effects, and around the listener.
use super::parts;
use crate::model::*;
use crate::ui::widgets::{icons, side_name, slider, under};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Button, CornerRadius, Rect, Response, RichText, Sense, Slider, Stroke, StrokeKind, Ui, pos2, vec2};

/// a menu that stays open while things in it are changed
fn popup(r: &Response, width: f32, add: impl FnOnce(&mut Ui)) {
    egui::Popup::menu(r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 5.0;
        add(ui);
    });
}

/// a gain from silent to +12 dB
fn gain(ui: &mut Ui, now: f32) -> Option<f32> {
    let mut h = fader_place(to_db(now));
    let text = |h: f64| if h <= 0.0 { "off".into() } else { tf!("{:+.1} dB", fader_level(h as f32)) };
    let read = |s: &str| crate::ui::widgets::math(s).map(|db| fader_place(db as f32) as f64);
    ui.spacing_mut().slider_width = 110.0;
    let s = Slider::new(&mut h, 0.0..=1.0).custom_formatter(move |h, _| text(h)).custom_parser(read).update_while_editing(false);
    slider(ui, s).changed().then(|| fader_gain(fader_level(h)))
}

/// the button under mute and solo: "Main", or the group and how many shared effects
pub fn button(ed: &mut Editor, ui: &mut Ui, rect: Rect, t: usize) {
    let p = ed.p.clone();
    let Some(tr) = p.strip(t) else { return };
    let out = p.bus(tr.out).map_or(crate::lang::text_in("mixer", "Main").into(), |b| crate::lang::given(&p.buses[b].name));
    let text = if rect.width() < 40.0 {
        if tr.out == 0 && tr.sends.is_empty() { ">".into() } else { format!(">{}", tr.goes().filter(|g| *g != 0).count()) }
    } else if tr.sends.is_empty() {
        format!("> {out}")
    } else {
        format!("> {out} +{}", tr.sends.len())
    };
    let r = ui.interact(rect, ui.scope_id().with("ways"), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Where it goes")));
    under(ui.painter(), rect, &r, false, theme::RAISED);
    crate::ui::widgets::elide(ui.painter(), rect.left_center() + vec2(6.0, 0.0), rect.width() - 10.0, &text, theme::SMALL, theme::TEXT);
    popup(&r, 250.0, |ui| menu(ed, ui, t));
    r.on_hover_text(t!("Where it goes: into a group, or also to effects that several tracks share"));
}

fn menu(ed: &mut Editor, ui: &mut Ui, t: usize) {
    let p = ed.p.clone();
    let Some(tr) = p.strip(t) else { return };
    let bus = t.checked_sub(p.tracks.len());
    if bus.is_some() {
        ui.horizontal(|ui| {
            ui.weak(t!("Name"));
            let mut name = crate::lang::given(&tr.name).into();
            if ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY)).changed() {
                ed.edit().strip_mut(t).unwrap().name = name;
            }
        });
    }
    let may = p.may_feed(t);
    let name = |id: Id| p.bus(id).map_or(crate::lang::text_in("mixer", "Main").into(), |b| crate::lang::given(&p.buses[b].name));
    ui.weak(t!("Goes into"));
    ui.horizontal_wrapped(|ui| {
        for id in std::iter::once(0).chain(may.iter().copied()) {
            if ui.selectable_label(tr.out == id, name(id)).clicked() {
                ed.edit().strip_mut(t).unwrap().out = id;
            }
        }
    });
    ui.separator();
    ui.weak(t!("Also to, as much as you want"));
    for &id in may.iter().filter(|id| **id != tr.out) {
        ui.push_id(id, |ui| {
            let send = tr.sends.iter().find(|s| s.to == id);
            ui.horizontal(|ui| {
                crate::ui::widgets::elide(
                    ui.painter(),
                    ui.cursor().left_top() + vec2(0.0, 11.0),
                    62.0,
                    &name(id),
                    theme::BODY,
                    theme::TEXT,
                );
                ui.add_space(66.0);
                let now = if send.is_some() { ed.strip_value(t, Lane::Send(id)) } else { 0.0 };
                let Some(v) = gain(ui, now) else { return };
                if send.is_some() {
                    ed.set_strip(t, Lane::Send(id), v);
                } else {
                    let level = Anim { v, ..Default::default() };
                    ed.edit().strip_mut(t).unwrap().sends.push(Feed { to: id, level, pre: false });
                }
            });
            if let Some(s) = send {
                ui.horizontal(|ui| {
                    ui.add_space(66.0);
                    let mut pre = s.pre;
                    let hint = t!("On: it keeps going there when the fader is down. Off: the fader turns it down too");
                    if ui.checkbox(&mut pre, t!("Before the fader")).on_hover_text(hint).changed() {
                        ed.edit().strip_mut(t).unwrap().sends.iter_mut().filter(|s| s.to == id).for_each(|s| s.pre = pre);
                    }
                    if ui.small_button(t!("Remove")).clicked() {
                        ed.edit().strip_mut(t).unwrap().sends.retain(|s| s.to != id);
                    }
                });
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(t!("+ Group")).on_hover_text(t!("One fader and one list of effects for several tracks")).clicked() {
            let p = ed.edit();
            let id = p.add_bus("Group");
            p.strip_mut(t).unwrap().out = id;
        }
        if ui.button(t!("+ Shared reverb")).on_hover_text(t!("One reverb for as many tracks as you like")).clicked() {
            let p = ed.edit();
            let id = shared_reverb(p);
            p.strip_mut(t).unwrap().sends.push(Feed { to: id, level: Anim { v: from_db(-12.0), ..Default::default() }, pre: false });
        }
    });
    if let Some(b) = bus {
        ui.separator();
        if ui.button(t!("Remove this strip")).on_hover_text(t!("What went into it goes to the main mix again")).clicked() {
            ed.edit().remove_bus(b);
            ed.mixer.modes.remove(&t);
            ui.close();
        }
    }
}

/// a bus with nothing but the reverb itself in it
fn shared_reverb(p: &mut Project) -> Id {
    let id = p.add_bus("Reverb");
    let b = p.buses.last_mut().unwrap();
    b.effects = preset("Plate");
    if let Fx::Reverb(r) = &mut b.effects[0].fx {
        r.mix = 1.0;
    }
    id
}

/// at the end of the strips
pub fn more(ed: &mut Editor, ui: &mut Ui, rect: Rect) {
    let r = crate::ui::widgets::icon_at(ui, rect, ui.scope_id().with("more strips"), icons::PLUS, None, "New group or shared effect");
    popup(&r, 190.0, |ui| {
        for (name, hint) in [
            (t!("New group"), t!("One fader and one list of effects for several tracks. Choose it below mute and solo of a track")),
            (t!("New shared reverb"), t!("One reverb for as many tracks as you like")),
            (t!("New empty strip"), t!("For any other effect that several tracks share")),
        ] {
            if ui.add(Button::new(name).min_size(vec2(180.0, theme::ROW))).on_hover_text(hint).clicked() {
                let p = ed.edit();
                match name {
                    "New group" => _ = p.add_bus("Group"),
                    "New shared reverb" => _ = shared_reverb(p),
                    _ => _ = p.add_bus("Shared"),
                }
                ui.close();
            }
        }
    });
    r.on_hover_text(t!("New group or shared effect"));
}

/// how the strip treats moves while playing, and which line is shown under the track
pub fn automation(ed: &mut Editor, ui: &mut Ui, rect: Rect, t: usize) {
    let mode = ed.record_mode(t);
    let live = ed.mixer.live.iter().any(|l| l.strip == t);
    let r = parts::toggle(
        ui,
        rect,
        "A",
        mode != Record::Off,
        if live { theme::BAD } else { theme::MUTED },
        "Moves over time: play them, or record them while the video plays",
    );
    popup(&r, 250.0, |ui| {
        ui.weak(t!("When you move something while it plays"));
        for (m, name, hint) in Record::ALL {
            if ui.radio(mode == m, format!("{}: {}", t!(name), t!(hint).to_lowercase())).clicked() {
                ed.mixer.modes.insert(t, m);
            }
        }
        ui.separator();
        ui.weak(t!("Line under the track"));
        lines(ed, ui, t);
    });
}

/// choose the line that is drawn under the track
pub fn lines(ed: &mut Editor, ui: &mut Ui, t: usize) {
    let p = ed.p.clone();
    let Some(tr) = p.strip(t) else { return };
    let mut pick = tr.shown;
    let has = |l: Lane| tr.lane(l).is_some_and(|a| !a.keys.is_empty());
    let entry = |ui: &mut Ui, l: Lane, name: &str, pick: &mut Option<Lane>| {
        let text = RichText::new(name).color(if has(l) { theme::KEY } else { theme::TEXT });
        if ui.selectable_label(tr.shown == Some(l), text).clicked() {
            *pick = Some(l);
        }
    };
    if ui.selectable_label(tr.shown.is_none(), t!("None")).clicked() {
        pick = None;
    }
    for l in tr.lanes(&p).into_iter().filter(|l| !matches!(l, Lane::Fx(..))) {
        entry(ui, l, &tr.lane_name(&p, l), &mut pick);
    }
    for (i, e) in tr.effects.iter().enumerate() {
        ui.push_id(i, |ui| {
            ui.menu_button(t!(e.fx.name()), |ui| {
                for (k, knob) in e.fx.clone().knobs().iter().enumerate() {
                    entry(ui, Lane::Fx(i, k as u8), t!(knob.name), &mut pick);
                }
            })
        });
    }
    if pick != tr.shown {
        ed.edit().strip_mut(t).unwrap().shown = pick;
    }
}

/// a tiny room with the dot, opens the large one
pub fn room_button(ed: &mut Editor, ui: &mut Ui, rect: Rect, t: usize) {
    let r = ui.interact(rect, ui.scope_id().with("room"), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Place in the room")));
    under(ui.painter(), rect, &r, false, theme::RAISED);
    let (pan, back) = (ed.strip_value(t, Lane::Pan), ed.strip_value(t, Lane::Back));
    let inner = rect.shrink(4.0);
    ui.painter().circle_filled(dot(inner, pan, back), 2.5, theme::TEXT);
    popup(&r, 200.0, |ui| room(ed, ui, t));
    r.on_hover_text(t!("Place in the room: left, right, in front or behind"));
}

fn dot(rect: Rect, pan: f32, back: f32) -> egui::Pos2 {
    pos2(rect.center().x + pan * rect.width() / 2.0, rect.top() + back * rect.height())
}

fn room(ed: &mut Editor, ui: &mut Ui, t: usize) {
    let p = ed.p.clone();
    let Some(tr) = p.strip(t) else { return };
    let (rect, r) = ui.allocate_exact_size(vec2(200.0, 170.0), Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, t!("Place in the room")));
    let paint = ui.painter_at(rect);
    paint.rect_filled(rect, CornerRadius::from(theme::ROUND), theme::BACK);
    let inner = rect.shrink2(vec2(22.0, 22.0));
    paint.rect_stroke(inner, theme::ROUND, Stroke::new(1.0, theme::LINE), StrokeKind::Middle);
    // the speakers around and the head of the listener
    let all: &[(f32, f32, &str)] = match p.speakers {
        Speakers::Seven => {
            &[(-1.0, 0.0, "L"), (1.0, 0.0, "R"), (0.0, 0.0, "M"), (-1.0, 0.5, "SL"), (1.0, 0.5, "SR"), (-1.0, 1.0, "BL"), (1.0, 1.0, "BR")]
        }
        _ => &[(-1.0, 0.0, "L"), (1.0, 0.0, "R"), (0.0, 0.0, "M"), (-1.0, 1.0, "BL"), (1.0, 1.0, "BR")],
    };
    for (x, y, name) in all {
        let at = dot(inner, *x, *y)
            + vec2(
                x * 11.0,
                if *y == 0.0 {
                    -11.0
                } else if *y == 1.0 {
                    11.0
                } else {
                    0.0
                },
            );
        paint.text(at, egui::Align2::CENTER_CENTER, *name, theme::SMALL, theme::DIM);
    }
    paint.circle_stroke(dot(inner, 0.0, 0.5), 7.0, Stroke::new(1.0, theme::DIM));
    let (pan, back) = (ed.strip_value(t, Lane::Pan), ed.strip_value(t, Lane::Back));
    let at = dot(inner, pan, back);
    paint.circle_filled(at, if r.hovered() || r.dragged() { 7.0 } else { 6.0 }, theme::TEXT);
    if let Some(to) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked()) {
        // the middle and the walls hold on a little
        let hold = |v: f32, at: f32| if (v - at).abs() < 0.05 && !ui.input(|i| i.modifiers.shift) { at } else { v };
        let x = hold(((to.x - inner.center().x) / inner.width() * 2.0).clamp(-1.0, 1.0), 0.0);
        let y = hold(((to.y - inner.top()) / inner.height()).clamp(0.0, 1.0), 0.0);
        if x != pan {
            ed.set_strip(t, Lane::Pan, x);
        }
        if y != back {
            ed.set_strip(t, Lane::Back, y);
        }
    } else if r.double_clicked() {
        ed.set_strip(t, Lane::Pan, 0.0);
        ed.set_strip(t, Lane::Back, 0.0);
    }
    ui.label(tf!("{}, {:.0}% behind", side_name(pan as f64 * 100.0), back * 100.0));
    let mut place = tr.place;
    for (v, name, hint) in [
        (&mut place.middle, t!("Middle speaker"), t!("What both sides share comes out of the middle speaker, good for voices")),
        (&mut place.low, t!("Subwoofer"), t!("Send the bass below 120 Hz to the subwoofer too")),
    ] {
        ui.weak(name).on_hover_text(hint);
        ui.spacing_mut().slider_width = 130.0;
        let s = Slider::new(v, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0));
        slider(ui, s.custom_parser(|s| crate::ui::widgets::math(s).map(|v| v / 100.0)));
    }
    if place != tr.place {
        ed.edit().strip_mut(t).unwrap().place = Place { back: tr.place.back, ..place };
    }
}
