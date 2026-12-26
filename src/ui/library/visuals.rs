use crate::model::*;
use crate::ui::Editor;
use crate::ui::widgets::Card;
use eframe::egui::{Color32, Painter, Rect, Stroke, Ui, pos2, vec2};
use std::f32::consts::TAU;

const WHITE: [u8; 4] = [255; 4];

/// name, look, and how far below the middle it sits
fn styles() -> Vec<(&'static str, Visual, f32)> {
    let v = Visual::default;
    vec![
        ("Bars", v(), 0.3),
        ("Mirrored bars", Visual { sides: true, count: 64, color: [90, 200, 250, 255], color2: [190, 120, 255, 255], ..v() }, 0.3),
        ("Middle bars", Visual { both: true, sides: true, count: 80, high: 0.5, thick: 0.45, ..v() }, 0.0),
        ("Wave", Visual { shown: Shown::Wave, count: 220, high: 0.35, thick: 0.35, ..v() }, 0.0),
        ("Line", Visual { shown: Shown::Line, count: 40, high: 0.35, thick: 0.3, color2: [255, 170, 60, 255], ..v() }, 0.32),
        ("Circle", Visual { shown: Shown::Circle, count: 90, high: 0.8, sides: true, thick: 0.55, ..v() }, 0.0),
        (
            "Neon ring",
            Visual {
                shown: Shown::Circle,
                both: true,
                sides: true,
                count: 120,
                high: 0.8,
                thick: 0.4,
                color: [255, 60, 160, 255],
                color2: [80, 220, 255, 255],
                ..v()
            },
            0.0,
        ),
        (
            "Rising dots",
            Visual { shown: Shown::Dots, count: 48, high: 0.7, thick: 0.6, smooth: 0.4, color: [255, 200, 90, 255], color2: WHITE, ..v() },
            0.15,
        ),
    ]
}

/// how the effects tab calls them
pub const GROUP: &str = "Visualisers";

/// those whose name fits, as in the search of the effects
pub fn found(words: &str, group: &str) -> Vec<(&'static str, Visual, f32)> {
    let words = words.to_lowercase();
    let fits = |name: &str| words.split_whitespace().all(|w| format!("{name} {GROUP} music sound").to_lowercase().contains(w));
    styles().into_iter().filter(|s| (group.is_empty() || group == GROUP) && fits(s.0)).collect()
}

/// one of them, a clip of its own that moves with the sound
pub fn card(ed: &mut Editor, ui: &mut Ui, rect: Rect, (name, look, y): &(&'static str, Visual, f32)) {
    let card = Card::new(ui, rect, name);
    let mut t = 0.0;
    if card.over {
        // it moves like it will with music
        t = ui.input(|i| i.time) as f32;
        ui.ctx().request_repaint();
    }
    draw(&ui.painter().with_clip_rect(card.pic.intersect(ui.clip_rect())), card.pic, look, t);
    let clip = clip(ed, look, *y);
    if card.plus(ui, ed.settings.one_click, "Add at the playhead") {
        put(ed, look, *y);
    }
    card.drag(ui, (TrackKind::Video, clip), name, |paint, r| draw(paint, r, look, 0.0));
}

fn clip(ed: &Editor, look: &Visual, y: f32) -> Clip {
    // as long as what is there
    let len = (ed.p.duration() - ed.head()).max((ed.p.fps.f64() * 10.0) as i64);
    let mut c = Clip::new(0, Kind::Visual(look.clone()), 0, len);
    if y != 0.0 {
        c.anim(Param::Y).v = y;
    }
    c
}

pub fn put(ed: &mut Editor, look: &Visual, y: f32) {
    let mut c = clip(ed, look, y);
    c.start = ed.head();
    c.id = ed.edit().id();
    ed.sel = [c.id].into();
    ed.edit().place_above(c);
}

/// a small one with an invented sound, the real ones are drawn on the graphics card
pub fn draw(paint: &Painter, area: Rect, v: &Visual, t: f32) {
    let n = (v.count / 3).clamp(10, 40) as usize;
    let mid = n as f32 / 2.0;
    let value = |i: usize| {
        let x = if v.sides { (i as f32 + 0.5 - mid).abs() / mid } else { i as f32 / n as f32 };
        let beat = 0.75 + 0.25 * (t * TAU * 2.0).cos();
        ((1.0 - x * 0.8) * beat * (0.65 + 0.35 * (i as f32 * 1.7 + t * 5.0).sin() * (i as f32 * 0.6 - t * 3.0).cos())).clamp(0.05, 1.0)
    };
    let mix = |x: f32| {
        let c: [u8; 4] = std::array::from_fn(|i| (v.color[i] as f32 * (1.0 - x) + v.color2[i] as f32 * x) as u8);
        Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
    };
    let r = area.shrink2(vec2(10.0, 8.0));
    let step = r.width() / n as f32;
    let x = |i: usize| r.left() + (i as f32 + 0.5) * step;
    match v.shown {
        Shown::Bars => {
            for i in 0..n {
                let h = value(i) * r.height();
                let y = if v.both { r.center().y - h / 2.0 } else { r.bottom() - h };
                paint.rect_filled(
                    Rect::from_min_size(pos2(x(i) - step * v.thick / 2.0, y), vec2((step * v.thick).max(1.0), h)),
                    1.0,
                    mix(value(i) * 0.7),
                );
            }
        }
        Shown::Line => {
            paint.line((0..n).map(|i| pos2(x(i), r.bottom() - value(i) * r.height())).collect(), Stroke::new(2.0, mix(0.5)));
        }
        Shown::Wave => {
            let y = |i: usize| {
                let s = i as f32 / 40.0;
                r.center().y - (s * 26.0 + t * 9.0).sin() * (s * 7.0 - t * 4.0).cos() * (std::f32::consts::PI * s).sin() * r.height() * 0.45
            };
            paint.line((0..=40).map(|i| pos2(r.left() + r.width() * i as f32 / 40.0, y(i))).collect(), Stroke::new(2.0, mix(0.0)));
        }
        Shown::Circle => {
            let base = r.height() * if v.both { 0.36 } else { 0.26 };
            for i in 0..n {
                let a = TAU * (i as f32 + 0.5) / n as f32;
                // the deep tones at the top
                let h = value((i + n / 2) % n) * r.height() * 0.2;
                let (s, c) = a.sin_cos();
                let at = |d: f32| r.center() + vec2(s, -c) * d;
                paint.line_segment(
                    [at(if v.both { base - h * 0.6 } else { base }), at(base + h.max(1.0))],
                    Stroke::new(1.5, mix(value(i) * 0.7)),
                );
            }
        }
        Shown::Dots => {
            for i in 0..n {
                for k in 0..5 {
                    let up = ((k as f32 + (i as f32 * 0.37).fract()) / 5.0 + t * 0.3).fract();
                    if up < value(i) {
                        paint.circle_filled(
                            pos2(x(i), r.bottom() - up * r.height()),
                            step * 0.32 * (1.0 - up / value(i)).sqrt() + 0.4,
                            mix(up),
                        );
                    }
                }
            }
        }
    }
}
