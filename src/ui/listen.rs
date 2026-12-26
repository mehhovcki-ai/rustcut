//! What a loop listens to: parts of the sound with plain names, a small equaliser to draw the part in, and the line a hit has to
//! reach. Below it the seconds around the playhead, so one sees what starts the movement before it plays.
use crate::model::*;
use crate::ui::editor::Msg;
use crate::ui::inspector::drive;
use crate::ui::widgets::choice;
use crate::ui::{Editor, theme};
use eframe::egui::{self, CursorIcon, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use std::collections::BTreeSet;
use std::time::Duration;

/// parts with a name, what they are for, and how far a hit usually stands out there
const PARTS: [(&str, &str, Tones, f32); 5] = [
    ("Kick or bass", "Below 160 Hz", Tones::Low, 6.0),
    ("Snare or claps", "1 to 5 kHz", Tones::From(1000.0, 5000.0), 6.0),
    ("Voice", "300 Hz to 3 kHz", Tones::Mid, 5.0),
    ("Hats", "Above 7 kHz", Tones::From(7000.0, 16000.0), 5.0),
    ("Everything", "However deep or high", Tones::All, 5.0),
];
/// seconds in the strip below
const SECS: f64 = 4.0;
/// dB at the lower edge, 0 is at the upper one
const LOW: f32 = -66.0;

#[derive(Clone, Copy, PartialEq)]
enum Grip {
    From,
    To,
    /// the whole range, from where the mouse took it
    Range(f32, f32, f32),
    New(f32),
    Line,
}

/// is there any sound while one of these clips is seen
pub fn hears(p: &Project, ids: &BTreeSet<Id>) -> bool {
    let seen: Vec<&Clip> = ids.iter().filter_map(|id| p.clip(*id)).collect();
    let with = |c: &Clip| seen.iter().any(|s| s.start < c.end() && c.start < s.end());
    p.tracks.iter().filter(|t| p.hears(t)).flat_map(|t| &t.clips).any(|c| p.sounds(c) && with(c))
}

/// A loop begins to listen: to where rustcut finds the beat, and in the way that fits it.
pub fn start(ed: &mut Editor, m: &mut Motion, ids: &BTreeSet<Id>) {
    m.listen = Some(Listen { level: m.kind.goes_on(), auto: true, ..Default::default() });
    if !m.kind.goes_on() {
        m.len = m.len.min(m.kind.quick(ed.p.fps));
    }
    look(ed, m, ids, Hear::Mix);
    ed.music.unfolded = true;
}

/// Find in the background where hits stand out most around these clips.
fn look(ed: &mut Editor, m: &Motion, ids: &BTreeSet<Id>, hear: Hear) {
    let p = ed.p.clone();
    let clips = || ids.iter().filter_map(|id| p.clip(*id));
    // a short clip alone would say little about the song
    let more = (p.fps.f64() * 15.0) as i64;
    let Some(from) = clips().map(|c| c.start - more).min() else { return };
    let to = clips().map(|c| c.end() + more).max().unwrap_or(from).min(p.duration());
    let (bank, kind, ids) = (ed.bank.clone(), m.kind, ids.clone());
    ed.music.looking += 1;
    ed.spawn_here(move || {
        let got = bank.stands_out(&p, hear, (from.max(0), to));
        Msg::Do(Box::new(move |ed| {
            ed.music.looking = ed.music.looking.saturating_sub(1);
            let Some((tones, rise)) = got else {
                return ed.say("No beat stands out here, choose a part of the sound yourself");
            };
            // it belongs to the click that asked for it, nobody wants to undo it by itself
            ed.quietly(|p| {
                for id in &ids {
                    let all = p.clip_mut(*id).into_iter().flat_map(|c| &mut c.anim_loop).filter(|m| m.kind == kind);
                    let auto = all.filter_map(|m| m.listen.as_mut()).filter(|l| l.auto && l.hear == hear);
                    auto.for_each(|l| (l.tones, l.rise) = (tones, rise));
                }
            });
        }))
    });
}

/// The rows below "Sound". True when something was chosen that is worth to be played.
pub fn show(ed: &mut Editor, ui: &mut Ui, m: &mut Motion, ids: &BTreeSet<Id>) -> bool {
    let kind = m.kind;
    let Some(mut l) = m.listen.clone() else { return false };
    let before = l.clone();
    let p = ed.p.clone();
    let mut chosen = false;
    let top = ui.cursor().top();
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        let mut chip = |ui: &mut Ui, on: bool, name: &str, hint: &str| {
            let hit = ui.add(egui::Button::selectable(on, t!(name))).on_hover_text(t!(hint)).clicked();
            chosen |= hit;
            hit
        };
        if chip(ui, l.auto, "Automatic", "Finds the part in which the beat of this song stands out most") {
            (l.auto, l.marks) = (true, None);
            look(ed, m, ids, l.hear);
        }
        let own = !l.auto && l.marks.is_none();
        for (name, hint, tones, rise) in PARTS {
            if chip(ui, own && l.tones == tones, name, hint) {
                (l.tones, l.rise, l.auto, l.marks) = (tones, rise, false, None);
            }
        }
        for (name, _, count) in p.found_marks() {
            let hint = tf!("The {count} markers {name}, the most exact way");
            if chip(ui, l.marks.as_ref() == Some(&name), &tf!("Markers {name}"), &hint) {
                (l.marks, l.auto) = (Some(name), false);
            }
        }
        if own && !PARTS.iter().any(|p| p.2 == l.tones) {
            chip(ui, true, "Own range", "Drawn in the picture below");
        }
        if ed.music.looking > 0 {
            ui.spinner();
        }
    });
    if l.marks.is_none() {
        ui.add_space(2.0);
        equaliser(ed, ui, &mut l);
        if kind.can_be_loud() {
            ui.add_space(4.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::hover());
            let all = [
                (t!("Each hit"), t!("Every hit starts the movement anew, a louder one is stronger"), !l.level),
                (t!("As loud as it is"), t!("The movement is as strong as the sound is loud right now"), l.level),
            ];
            if let Some(i) = choice(ui, rect, &all) {
                (l.level, chosen) = (i == 1, true);
            }
        }
        ui.add_space(4.0);
        let hear = l.hear;
        drive::listen(ui, &p, &mut l.hear);
        if l.hear != hear && l.auto {
            look(ed, m, ids, l.hear);
        }
    }
    ui.add_space(2.0);
    if std::mem::take(&mut ed.music.unfolded) {
        // in a low panel it would open below the edge
        ui.scroll_to_rect(ui.min_rect().with_min_y(top), None);
    }
    if l != before {
        m.listen = Some(l);
    }
    chosen
}

/// The sound at the playhead from deep to high, with the part that counts and the line a hit has to reach. All of it can be
/// dragged.
fn equaliser(ed: &mut Editor, ui: &mut Ui, l: &mut Listen) {
    let (all, r) = ui.allocate_exact_size(vec2(ui.available_width(), 112.0), Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, t!("Part of the sound")));
    let (rect, strip) = (all.with_max_y(all.top() + 72.0), all.with_min_y(all.top() + 76.0));
    let paint = ui.painter_at(all);
    for r in [rect, strip] {
        paint.rect_filled(r, theme::ROUND, theme::BACK);
    }
    let (p, t) = (ed.p.clone(), ed.head() as f64 + 0.5);
    let x = |hz: f32| rect.left() + (hz / Tones::LOWEST).ln() / (Tones::HIGHEST / Tones::LOWEST).ln() * rect.width();
    let hz = |x: f32| Tones::LOWEST * (Tones::HIGHEST / Tones::LOWEST).powf(((x - rect.left()) / rect.width()).clamp(0.0, 1.0));
    let y = |r: Rect, db: f32| r.bottom() - ((db - LOW) / -LOW).clamp(0.0, 1.0) * r.height();
    let heard = ed.bank.ask(&p, Ask::Hit(l.hear, l.tones, l.rise), t, false);
    let bands = ed.bank.levels(&p, l.hear, 0.1, t, false);
    let (Ok(heard), Ok(bands)) = (heard, bands) else {
        // the first look at a long song takes a moment
        ui.ctx().request_repaint_after(Duration::from_millis(150));
        paint.text(rect.center(), egui::Align2::CENTER_CENTER, t!("Listening to it"), theme::SMALL, theme::DIM);
        return;
    };

    let (from, to) = l.tones.hz();
    let part = Rect::from_x_y_ranges(x(from)..=x(to), rect.y_range());
    // it lights up with a hit
    let lit = if l.level { 0.0 } else { (1.0 - heard.since / 0.25).clamp(0.0, 1.0) };
    paint.rect_filled(part, 0.0, theme::RAISED);
    paint.rect_filled(part, 0.0, theme::KEY.gamma_multiply(0.35 * lit));
    let wide = rect.width() / bands.len() as f32;
    for (i, v) in bands.iter().enumerate() {
        let mid = rect.left() + (i as f32 + 0.5) * wide;
        let bar = Rect::from_x_y_ranges(mid - wide * 0.38..=mid + wide * 0.38, rect.bottom() - v * rect.height()..=rect.bottom());
        paint.rect_filled(bar, 0.0, theme::TEXT.gamma_multiply(if part.x_range().contains(mid) { 0.75 } else { 0.22 }));
    }
    let line = y(rect, heard.line);
    let loud = y(rect, heard.loud);
    paint.hline(part.x_range(), loud, Stroke::new(3.0, theme::TEXT));
    if !l.level {
        paint.hline(part.x_range(), line, Stroke::new(2.0, theme::KEY));
    }
    for x in [part.left(), part.right()] {
        paint.vline(x.clamp(rect.left() + 1.0, rect.right() - 1.0), rect.y_range(), Stroke::new(2.0, theme::TEXT));
    }

    // what is coming and what was
    if let Ok(around) = ed.bank.hits_around(&p, l.hear, l.tones, l.rise, t, SECS) {
        let at = |i: usize| strip.left() + i as f32 / (around.len() - 1).max(1) as f32 * strip.width();
        let wave = |get: &dyn Fn(&(f32, f32, bool)) -> f32| around.iter().enumerate().map(|(i, v)| pos2(at(i), y(strip, get(v)))).collect();
        for (i, v) in around.iter().enumerate() {
            if v.2 && !l.level {
                paint.vline(at(i), strip.y_range(), Stroke::new(2.0, theme::KEY));
            }
        }
        paint.add(Shape::line(wave(&|v| v.0), Stroke::new(1.0, theme::TEXT)));
        if !l.level {
            paint.add(Shape::line(wave(&|v| v.1), Stroke::new(1.0, theme::KEY.gamma_multiply(0.6))));
        }
        paint.vline(strip.center().x, strip.y_range(), Stroke::new(1.5, theme::accent()));
    }

    // the mouse
    let id = r.id.with("grip");
    let mouse = r.interact_pointer_pos().or(r.hover_pos()).filter(|m| r.dragged() || m.y <= rect.bottom());
    let Some(mouse) = mouse else { return };
    let near = |x: f32| (mouse.x - x).abs() <= 6.0;
    let over = match () {
        _ if near(part.left()) => Grip::From,
        _ if near(part.right()) => Grip::To,
        _ if part.x_range().contains(mouse.x) && !l.level && (mouse.y - line).abs() <= 6.0 => Grip::Line,
        _ if part.x_range().contains(mouse.x) => Grip::Range(hz(mouse.x), from, to),
        _ => Grip::New(hz(mouse.x)),
    };
    if r.drag_started() {
        // where it was pressed and not where the mouse is by now
        ui.data_mut(|d| d.insert_temp(id, over));
    }
    let grip = ui.data(|d| d.get_temp::<Grip>(id)).filter(|_| r.dragged()).unwrap_or(over);
    ui.set_cursor_icon(match grip {
        Grip::From | Grip::To => CursorIcon::ResizeHorizontal,
        Grip::Line => CursorIcon::ResizeVertical,
        Grip::Range(..) => CursorIcon::Grab,
        Grip::New(_) => CursorIcon::Crosshair,
    });
    let tip = match grip {
        Grip::Line => t!("How far a hit has to stand out").into(),
        _ => tf!("{} to {}", tone(from), tone(to)),
    };
    crate::ui::widgets::readout(ui.painter(), mouse, all, tip);
    if !r.dragged() {
        return;
    }
    let now = hz(mouse.x);
    // a part is a third of an octave at least
    const LEAST: f32 = 1.26;
    let new = match grip {
        Grip::From => Some((now.min(to / LEAST), to)),
        Grip::To => Some((from, now.max(from * LEAST))),
        Grip::New(a) if now > a * LEAST || now < a / LEAST => Some((a.min(now), a.max(now))),
        Grip::New(_) => None,
        Grip::Range(at, a, b) => {
            // it stops at both ends and keeps its width
            let by = (now / at).clamp(Tones::LOWEST / a, Tones::HIGHEST / b);
            Some((a * by, b * by))
        }
        Grip::Line => {
            let db = LOW + (rect.bottom() - mouse.y) / rect.height() * -LOW;
            l.rise = (l.rise + db - heard.line).clamp(1.0, 40.0).round();
            l.auto = false;
            None
        }
    };
    if let Some((a, b)) = new {
        (l.tones, l.auto) = (Tones::From(a.max(Tones::LOWEST).round(), b.min(Tones::HIGHEST).round()), false);
    }
}

fn tone(hz: f32) -> String {
    if hz < 1000.0 { tf!("{hz:.0} Hz") } else { tf!("{:.1} kHz", hz / 1000.0) }
}
