//! The inspector of a visualiser: what it shows, what moves it and how it looks.
use super::Sel;
use super::row::{self, GAP, Num, Row, group, line, take};
use crate::model::*;
use crate::ui::widgets::{choice, dropdown, icons, toggle};
use crate::ui::{Editor, theme};
use eframe::egui::{Rect, Ui, UiBuilder, vec2};

pub fn fits(_: &Track, c: &Clip, _: Option<&Media>) -> bool {
    matches!(c.kind, Kind::Visual(_))
}

fn look<T: PartialEq>(sel: &Sel, get: impl Fn(&Visual) -> T) -> (T, bool) {
    sel.same(|c| match &c.kind {
        Kind::Visual(v) => get(v),
        _ => unreachable!("only visualisers are in here"),
    })
}

fn change(ed: &mut Editor, sel: &Sel, f: impl Fn(&mut Visual)) {
    sel.change(ed, |c| {
        if let Kind::Visual(v) = &mut c.kind {
            f(v);
            v.tidy();
        }
    });
}

/// what moves with the sound: which sound, and how it looks
pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(fits) else { return };
    let new = Visual::default();
    group(ui, "Shape", false);
    let (shown, mixed) = look(&sel, |v| v.shown);
    let area = line(ui, theme::BAR);
    let all = [
        (crate::lang::text_in("visualiser", "Bars"), Shown::Bars),
        (t!("Line"), Shown::Line),
        (t!("Wave"), Shown::Wave),
        (t!("Circle"), Shown::Circle),
        (t!("Dots"), Shown::Dots),
    ];
    if let Some(i) = choice(ui, area.with_max_x(area.right().min(area.left() + 400.0)), &all.map(|(n, s)| (n, "", !mixed && s == shown))) {
        change(ed, &sel, |v| {
            // a wave needs many points, bars that thin would be a carpet
            if (all[i].1 == Shown::Wave) != (v.shown == Shown::Wave) {
                v.count = if all[i].1 == Shown::Wave { 220 } else { 48 };
            }
            v.shown = all[i].1;
        });
    }
    if shown != Shown::Wave {
        let mut rest = line(ui, theme::BAR);
        let w = ((rest.width() - GAP) / 2.0).min(140.0);
        let (sides, both) = (look(&sel, |v| v.sides).0, look(&sel, |v| v.both).0);
        let hint = t!("The deep tones in the middle, the same to both sides");
        if toggle(ui, take(&mut rest, w), icons::FLIP_HORIZONTAL, "Mirrored", sides).on_hover_text(hint).clicked() {
            change(ed, &sel, |v| v.sides = !sides);
        }
        if shown != Shown::Dots
            && toggle(ui, take(&mut rest, w), icons::FLIP_VERTICAL, "Both ways", both)
                .on_hover_text(t!("Up and down from the middle"))
                .clicked()
        {
            change(ed, &sel, |v| v.both = !both);
        }
    }

    group(ui, "Moves with", false);
    source(ed, ui, &sel);
    let n = |max: f64, step: f64, unit| Num { min: 0.0, max, slide: (0.0, max), log: false, step, decimals: 2, unit };
    let num = |get: fn(&Visual) -> f32, k: f64| {
        let (v, m) = look(&sel, get);
        ((v as f64 * k * 100.0).round() / 100.0, m)
    };
    if let Some(v) = row::plain(ui, "Strength", num(|v| v.strength, 100.0), &Num { decimals: 0, ..n(300.0, 1.0, "%") }, 100.0) {
        change(ed, &sel, |x| x.strength = v as f32 / 100.0);
    }
    if shown != Shown::Wave {
        if let Some(v) = row::plain(ui, "Falls in", num(|v| v.smooth, 1.0), &n(2.0, 0.01, " s"), new.smooth as f64) {
            change(ed, &sel, |x| x.smooth = v as f32);
        }
        let tones = Num { min: 30.0, max: 16000.0, slide: (30.0, 16000.0), log: true, step: 5.0, decimals: 0, unit: " Hz" };
        if let Some(v) = row::plain(ui, "From", num(|v| v.from, 1.0), &tones, new.from as f64) {
            change(ed, &sel, |x| x.from = (v as f32).min(x.to));
        }
        if let Some(v) = row::plain(ui, "To", num(|v| v.to, 1.0), &tones, new.to as f64) {
            change(ed, &sel, |x| x.to = (v as f32).max(x.from));
        }
    }

    let looks = |v: &Visual| (v.color, v.color2, v.high, v.thick);
    if group(ui, "Look", look(&sel, looks) != (looks(&new), false)) {
        change(ed, &sel, |v| (v.color, v.color2, v.high, v.thick) = ([255; 4], [255; 4], 0.4, 0.6));
    }
    let mut row = Row::new(ui, "Colours");
    let swatch = |x: f32, r: Rect| Rect::from_min_size(r.min + vec2(x, 0.0), vec2(40.0, theme::ROW));
    let area = row.control;
    if let Some(c) = row.color(swatch(0.0, area), look(&sel, |v| v.color).0) {
        change(ed, &sel, |v| v.color = c);
    }
    if let Some(c) = row.color(swatch(44.0, area), look(&sel, |v| v.color2).0) {
        change(ed, &sel, |v| v.color2 = c);
    }
    let count = Num { min: 4.0, max: Visual::MOST as f64, slide: (4.0, Visual::MOST as f64), log: true, step: 0.3, decimals: 0, unit: "" };
    let name = match shown {
        Shown::Bars | Shown::Circle => crate::lang::text_in("visualiser", "Bars"),
        Shown::Dots => t!("Columns"),
        _ => crate::lang::text_in("visualiser", "Points"),
    };
    if let Some(v) = row::plain(ui, name, num(|v| v.count as f32, 1.0), &count, if shown == Shown::Wave { 220.0 } else { 48.0 }) {
        change(ed, &sel, |x| x.count = v.round() as u32);
    }
    if let Some(v) = row::plain(ui, "Thickness", num(|v| v.thick, 100.0), &Num { min: 2.0, decimals: 0, ..n(100.0, 0.5, "%") }, 60.0) {
        change(ed, &sel, |x| x.thick = v as f32 / 100.0);
    }
    if let Some(v) =
        row::plain(ui, "Height", num(|v| v.high, 100.0), &Num { min: 2.0, decimals: 0, max: 200.0, ..n(100.0, 0.5, "%") }, 40.0)
    {
        change(ed, &sel, |x| x.high = v as f32 / 100.0);
    }
}

/// the whole mix or one track, also a muted one
fn source(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (hear, mixed) = look(sel, |v| v.hear);
    let p = ed.p.clone();
    let sounding = |t: &&Track| t.clips.iter().any(|c| p.media_of(c).is_some_and(|m| m.audio));
    let name = match hear {
        _ if mixed => t!("mixed").into(),
        Hear::Mix => t!("Everything").into(),
        Hear::Track(id) => {
            p.tracks.iter().find(|t| t.id == id).map_or(t!("A track that is gone").into(), |t| crate::lang::given(&t.name).into())
        }
        Hear::Clip(id) => p.clip(id).and_then(|c| p.media_of(c)).map_or(t!("A clip that is gone").into(), |m| m.name.clone()),
    };
    let mut row = Row::new(ui, "Sound");
    let area = row.wide();
    let mut pick = None;
    row.ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        dropdown("hears", area.width(), name).show_ui(ui, |ui| {
            if ui.selectable_label(hear == Hear::Mix && !mixed, t!("Everything")).clicked() {
                pick = Some(None);
            }
            for (i, t) in p.tracks.iter().enumerate().filter(|(_, t)| sounding(t)) {
                if ui
                    .selectable_label(t.id != 0 && hear == Hear::Track(t.id), &*crate::lang::given(&t.name))
                    .on_hover_text(t!("Also when the track is muted"))
                    .clicked()
                {
                    pick = Some(Some(i));
                }
            }
        })
    });
    if let Some(p) = pick {
        let hear = p.map_or(Hear::Mix, |i| Hear::Track(ed.edit().track_id(i)));
        change(ed, sel, |v| v.hear = hear);
    }
}
