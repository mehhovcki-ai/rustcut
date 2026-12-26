use super::row::{GAP, Num, group, line, number, slider, take};
use super::{Sel, ramp};
use crate::model::*;
use crate::ui::widgets::{choice, icons, math, toggle, under};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align2, DragValue, Rect, Sense, Ui, UiBuilder, vec2};

pub fn fits(_: &Track, _: &Clip, m: Option<&Media>) -> bool {
    m.is_some_and(|m| !m.still)
}

/// what these edits are called, both let the pitch go along
const STYLES: [(&str, f64, &str); 2] =
    [("Slowed", 0.8, "Slower and deeper, 0.8x with the pitch along"), ("Nightcore", 1.2, "Faster and higher, 1.2x with the pitch along")];
const QUICK: [f64; 6] = [0.25, 0.5, 1.0, 1.5, 2.0, 4.0];

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(fits) else { return };
    // grouped clips go along, or a detached sound would run away from its picture
    let sel = Sel::new(&sel.p, &sel.p.with_groups(&sel.ids), fits);
    let frozen = sel.clips().all(|c| c.freeze);
    if let Some(moving) = sel.only(|_, c, _| !c.freeze) {
        speed(ed, ui, &moving);
        ramp::between(ed, ui, &moving);
    }
    if group(ui, "Direction", sel.clips().any(|c| c.reverse)) {
        sel.change(ed, |c| c.reverse = false);
    }
    let mut rest = line(ui, theme::BAR);
    let w = ((rest.width() - GAP) / 2.0).min(116.0);
    let (back, _) = sel.same(|c| c.reverse);
    if toggle(ui, take(&mut rest, w), icons::REWIND, "Reverse", back).on_hover_text(t!("Play it backwards")).clicked() {
        sel.change(ed, Clip::turn_around);
    }
    // music has no picture that could stand still
    if !frozen && sel.only(|t, _, _| t.kind == TrackKind::Video).is_none() {
        return;
    }
    let hint = t!("Hold the first picture for the whole clip. Shift+F holds the one at the playhead for two seconds instead");
    if toggle(ui, take(&mut rest, w), icons::SNOWFLAKE, "Freeze", frozen).on_hover_text(hint).clicked() {
        let p = sel.p.clone();
        sel.change(ed, |c| {
            c.freeze = !frozen;
            // held it can be longer than the file is
            if let Some(m) = p.media_of(c).filter(|_| frozen) {
                let most = (c.run_to(m.dur) * p.fps.f64()) as i64;
                c.len = c.len.min(most.max(1));
            }
        });
    }
}

/// one speed, a curve, or keyframes
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Normal,
    Curve,
    Keys,
}

fn way(c: &Clip) -> Way {
    match () {
        _ if c.remapped() => Way::Keys,
        _ if c.ramp.is_some() => Way::Curve,
        _ => Way::Normal,
    }
}

fn speed(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (now, unlike) = sel.same(way);
    ui.add_space(6.0);
    let area = line(ui, theme::BAR);
    let area = area.with_max_x(area.right().min(area.left() + 400.0));
    let ways = [
        (Way::Normal, crate::lang::text_in("speed", "Normal"), t!("The same speed all the way")),
        (Way::Curve, t!("Curve"), t!("The speed changes on the way, with a curve you can bend here or on the clip")),
        (Way::Keys, t!("Keyframes"), t!("Keyframes say which moment of the footage is shown when")),
    ];
    if let Some(i) = choice(ui, area, &ways.map(|w| (w.1, w.2, w.0 == now && !unlike))) {
        let to = ways[i].0;
        if to != now || unlike {
            let p = ed.edit();
            for id in &sel.ids {
                match to {
                    Way::Normal => p.set_ramp(*id, None),
                    Way::Curve => p.start_ramp(*id),
                    Way::Keys => p.remap(*id),
                }
            }
        }
        return;
    }
    if unlike {
        ui.weak(t!("These clips are not played the same way. Choose one for all of them."));
        return;
    }
    match now {
        Way::Normal => {}
        Way::Curve => ramp::show(ed, ui, sel),
        Way::Keys => {
            ui.add_space(4.0);
            ui.weak(t!("Change \"Source time\" in the keyframes panel: a rising line plays, a flat one holds the picture, a falling one plays backwards."));
            if ui.button(t!("Show the keyframes")).clicked() {
                ed.show_keys = true;
            }
            pitch(ed, ui, sel);
            return;
        }
    }
    let curve = now == Way::Curve;
    let fps = sel.p.fps;
    let (speed, mixed) = sel.same(|c| c.speed);
    let (len, other) = sel.same(|c| c.len);
    let mut new: Option<Box<dyn Fn(&Clip) -> f64>> = None;
    let (tape, unclear) = sel.same(|c| c.tape);
    let mut along = None;
    if !curve && group(ui, "Speed", mixed || unclear || speed != 1.0 || tape) {
        new = Some(Box::new(|_| 1.0));
        along = Some(false);
    }
    let mut soft = None;
    if curve {
        pitch(ed, ui, sel);
    } else {
        let area = line(ui, 34.0);
        let w = (area.width().min(400.0) + GAP) / QUICK.len() as f32;
        for (i, v) in QUICK.into_iter().enumerate() {
            let rect = Rect::from_min_size(area.min + vec2(w * i as f32, 0.0), vec2(w - GAP, area.height()));
            let r = ui.interact(rect, ui.scope_id().with(("speed", i)), Sense::click());
            let (name, on) = (tf!("{}x", crate::lang::point(v)), !mixed && v == speed);
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &name));
            under(ui.painter(), rect, &r, on, theme::RAISED);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, name, theme::BODY, theme::TEXT);
            if r.clicked() {
                new = Some(Box::new(move |_| v));
            }
        }
        // A film without sound has no pitch and nothing that could echo.
        if heard(sel) || tape {
            // always in the same three places, also while there is no pitch to talk about
            let mut rest = line(ui, theme::BAR);
            let w = (rest.width().min(400.0) - 2.0 * GAP) / 3.0;
            // the reverb and the bass that belong to a style, on the clips that sound
            let echo = tape && sel.clips().any(|c| style(c).is_some());
            for (name, v, hint) in STYLES {
                let rect = take(&mut rest, w);
                let r = ui.interact(rect, ui.scope_id().with(name), Sense::click());
                let on = tape && !unclear && !mixed && v == speed && !echo;
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, t!(name)));
                under(ui.painter(), rect, &r, on, theme::RAISED);
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, t!(name), theme::BODY, theme::TEXT);
                if r.on_hover_text(t!(hint)).clicked() {
                    new = Some(Box::new(move |_| v));
                    along = Some(true);
                    soft = echo.then_some(false);
                }
            }
            if speed != 1.0 || mixed {
                pitch_toggle(ed, ui, sel, take(&mut rest, w));
            }
            let mut row = line(ui, theme::BAR);
            let name = t!("Slowed + reverb");
            let rect = take(&mut row, 2.0 * w + GAP);
            let r = ui.interact(rect, ui.scope_id().with(name), Sense::click());
            let on = echo && !unclear && !mixed && speed == STYLES[0].1;
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
            under(ui.painter(), rect, &r, on, theme::RAISED);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, name, theme::BODY, theme::TEXT);
            if r.on_hover_text(t!("Slowed, with more bass and a soft reverb that rings on after the end")).clicked() {
                new = Some(Box::new(|_| STYLES[0].1));
                (along, soft) = (Some(true), Some(true));
            }
            if echo {
                reverb(ed, ui, sel);
            }
        }
        let mut rest = line(ui, theme::ROW);
        let n = Num { min: 0.1, max: 100.0, slide: (0.1, 100.0), log: true, step: 0.01, decimals: 2, unit: "x" };
        let wide = (rest.width() - 60.0 - GAP).min(232.0);
        let slid = slider(ui, take(&mut rest, wide), speed, &n);
        if let Some(v) = number(ui, take(&mut rest, 60.0), "", (speed, mixed), &n).or(slid) {
            new = Some(Box::new(move |_| v));
        }
    }

    group(ui, "Length", false);
    let (before, _) = sel.same(|c| {
        let part = c.part(fps);
        ((part.1 - part.0) * 100.0).round() / 100.0
    });
    let after = fps.secs(len);
    for (name, secs, field) in [(t!("Before"), before, false), (t!("Now"), after, true)] {
        let mut rest = line(ui, theme::ROW);
        let label = take(&mut rest, 46.0);
        ui.painter().text(label.left_center(), Align2::LEFT_CENTER, name, theme::BODY, theme::DIM);
        let time = take(&mut rest, 66.0);
        if !field {
            ui.painter().text(time.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, show_time(secs), theme::BODY, theme::DIM);
        } else if let Some(to) = time_field(ui, time, (secs, other)) {
            let k = after / to.max(fps.secs(1));
            new = Some(Box::new(move |c| c.speed * k));
        }
        rest.max.x = rest.right().min(rest.left() + 240.0);
        let share = (secs / before.max(after).max(1e-6)) as f32;
        let bar = Rect::from_min_size(rest.min + vec2(4.0, 7.0), vec2((rest.width() - 4.0) * share, rest.height() - 14.0));
        ui.painter().rect_filled(bar, 0.0, if field { theme::TEXT } else { theme::ON });
    }
    if let Some(new) = new {
        // from the start of the drag, or lengths rounded on the way would add up
        let to: Vec<(Id, f64)> = sel.clips().map(|c| (c.id, new(c))).collect();
        ed.redo_drag(|p| to.iter().for_each(|(id, v)| p.set_speed(*id, *v)));
    }
    if let Some(on) = along {
        sel.change(ed, |c| c.tape = on);
    }
    if let Some(on) = soft {
        let p = sel.p.clone();
        sel.change(ed, |c| {
            if let Some((bass, reverb)) = style(c).filter(|_| !on) {
                c.sound_effects.retain(|e| e.id != bass && e.id != reverb);
            } else if on && style(c).is_none() && p.sounds(c) {
                slowed().into_iter().for_each(|e| _ = c.add_sound_effect(e));
            }
        });
    }
}

fn heard(sel: &Sel) -> bool {
    sel.clips().any(|c| sel.p.media_of(c).is_some_and(|m| m.audio))
}

/// whether voices keep their pitch
fn pitch(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    if !heard(sel) {
        return;
    }
    let mut rest = line(ui, theme::BAR);
    pitch_toggle(ed, ui, sel, take(&mut rest, 116.0));
}

fn pitch_toggle(ed: &mut Editor, ui: &mut Ui, sel: &Sel, rect: Rect) {
    let (tape, unclear) = sel.same(|c| c.tape);
    let word = if rect.width() > 100.0 { t!("Pitch follows") } else { t!("Pitch") };
    let hint = t!("On: the pitch goes up and down with the speed, like a tape. Off: voices keep their pitch");
    if toggle(ui, rect, icons::WAVEFORM, word, tape && !unclear).on_hover_text(hint).clicked() {
        let to = !tape || unclear;
        sel.change(ed, |c| c.tape = to);
    }
}

/// the two effects of "slowed + reverb" on a clip: bass, then reverb
fn style(c: &Clip) -> Option<(Id, Id)> {
    let i = c.sound_effects.windows(2).position(|w| matches!((w[0].fx, w[1].fx), (Fx::Eq(_), Fx::Reverb(_))))?;
    Some((c.sound_effects[i].id, c.sound_effects[i + 1].id))
}

/// how much reverb and bass, everything else about them is in the tab Sound
fn reverb(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let read = |c: &Clip| {
        let (bass, reverb) = style(c)?;
        match (c.sound_effect(bass)?.fx, c.sound_effect(reverb)?.fx) {
            (Fx::Eq(e), Fx::Reverb(r)) => Some((r.mix * 100.0, e.bands[1].gain)),
            _ => None,
        }
    };
    let Some(now) = sel.clips().find_map(read) else { return };
    let share = Num { min: 0.0, max: 100.0, slide: (0.0, 100.0), log: false, step: 0.5, decimals: 0, unit: "%" };
    let bass = Num { min: 0.0, max: 10.0, slide: (0.0, 10.0), log: false, step: 0.05, decimals: 1, unit: " dB" };
    let mix = super::row::plain(ui, "Reverb", (now.0 as f64, false), &share, 40.0);
    let gain = super::row::plain(ui, "Bass", (now.1 as f64, false), &bass, 4.0);
    if mix.is_none() && gain.is_none() {
        return;
    }
    sel.change(ed, |c| {
        let Some((a, b)) = style(c) else { return };
        for e in c.sound_effects.iter_mut().filter(|e| e.id == a || e.id == b) {
            match &mut e.fx {
                Fx::Eq(e) => gain.into_iter().for_each(|v| (e.bands[1].gain, e.bands[1].on) = (v as f32, true)),
                Fx::Reverb(r) => mix.into_iter().for_each(|v| r.mix = (v / 100.0) as f32),
                _ => {}
            }
        }
    });
}

/// 0:05.3
fn show_time(secs: f64) -> String {
    let tenths = (secs * 10.0).round() as i64;
    let (m, s) = (tenths / 600, tenths % 600);
    if m >= 60 { format!("{}:{:02}:{:02}", m / 60, m % 60, s / 10) } else { format!("{m}:{:02}.{}", s / 10, s % 10) }
}

/// "1:30" and "1:02:03", a number alone is seconds
fn read_time(s: &str) -> Option<f64> {
    s.split(':').try_fold(0.0, |all, part| Some(all * 60.0 + math(part)?))
}

fn time_field(ui: &mut Ui, rect: Rect, (secs, mixed): (f64, bool)) -> Option<f64> {
    let mut x = secs;
    let show = move |v: f64, _: std::ops::RangeInclusive<usize>| if mixed { t!("mixed").into() } else { show_time(v) };
    // while it is typed "1" is on the way to "1:30"
    let field = DragValue::new(&mut x).range(0.01..=360_000.0).speed(0.05).update_while_editing(false);
    let mut area = ui.new_child(UiBuilder::new().max_rect(rect));
    let r = area.put(rect, field.custom_formatter(show).custom_parser(read_time));
    r.on_hover_text(t!("Type how long it should be, like 1:30. The speed follows")).changed().then_some(x)
}

#[test]
fn times_can_be_typed() {
    assert_eq!(["1:30", "90", "1:02:03", "0:05.5", "x", ""].map(read_time), [Some(90.0), Some(90.0), Some(3723.0), Some(5.5), None, None]);
    assert_eq!([5.34, 90.0, 3723.0, 59.96].map(show_time), ["0:05.3", "1:30.0", "1:02:03", "1:00.0"]);
}
