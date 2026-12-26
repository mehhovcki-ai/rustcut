//! Taking a colour from the picture of a clip, as it is before its effects.
use super::handles::View;
use crate::media::Frame;
use crate::model::*;
use crate::render::placed;
use crate::ui::{Editor, theme};
use eframe::egui::{Color32, CursorIcon, Painter, PointerButton, Pos2, Rect, Response, Stroke, StrokeKind, Ui, Vec2, vec2};
use std::sync::Arc;

/// red, green and blue of a pixel, the same way the shader does it
fn pixel(f: &Frame, x: i64, y: i64) -> [f32; 3] {
    let (w, h) = (f.w as usize, f.h as usize);
    let (x, y) = (x.clamp(0, w as i64 - 1) as usize, y.clamp(0, h as i64 - 1) as usize);
    if f.rgba {
        let p = &f.data[(y * w + x) * 4..];
        return [p[0], p[1], p[2]].map(|v| v as f32 / 255.0);
    }
    let l = (f.data[y * w + x] as f32 - 16.0) / 219.0;
    let c = &f.data[w * h + y / 2 * w + x / 2 * 2..];
    let (b, r) = ((c[0] as f32 - 128.0) / 224.0, (c[1] as f32 - 128.0) / 224.0);
    [l + 1.5748 * r, l - 0.187324 * b - 0.468124 * r, l + 1.8556 * b].map(|v| v.clamp(0.0, 1.0))
}

/// The average around a pixel. One alone is mostly noise.
fn around(f: &Frame, x: i64, y: i64) -> [f32; 3] {
    let r = (f.h as i64 / 270).max(1);
    let all: Vec<[f32; 3]> = (-r..=r).flat_map(|b| (-r..=r).map(move |a| (a, b))).map(|(a, b)| pixel(f, x + a, y + b)).collect();
    [0, 1, 2].map(|k| all.iter().map(|c| c[k]).sum::<f32>() / all.len() as f32)
}

/// colours from everywhere in a picture, those one can see
pub fn spread(f: &Frame) -> Vec<[f32; 3]> {
    let at = |(a, b): (i64, i64)| ((2 * a + 1) * f.w as i64 / 128, (2 * b + 1) * f.h as i64 / 72);
    let all = (0..36).flat_map(|b| (0..64).map(move |a| at((a, b))));
    all.filter(|(x, y)| !f.rgba || f.data[(y * f.w as i64 + x) as usize * 4 + 3] > 127).map(|(x, y)| pixel(f, x, y)).collect()
}

/// These colours of the picture as the effect gets them, after the colour effects that come before it.
pub fn before(ed: &mut Editor, c: &Clip, effect: Id, t: i64, all: Vec<[f32; 3]>) -> Vec<[f32; 3]> {
    let first: Vec<Id> = c.effects.iter().map(|e| e.id).take_while(|id| *id != effect).collect();
    let mut now = ed.renderer.leads(&ed.p, c).live(&ed.p, c, t as f64).effects_at(t as f64);
    now.retain(|e| first.contains(&e.id) && e.kind.group == COLOUR && e.masks.is_empty());
    ed.renderer.colours_through(&now, &all).unwrap_or(all)
}

/// While a colour is taken the clip is shown without the effect the colour is for, and nothing covers it.
/// True while that goes on.
pub fn edit(ed: &mut Editor, r: &Response, v: View, ui: &Ui) -> bool {
    let Some((id, slot)) = ed.pipette else { return false };
    let p = ed.p.clone();
    let place = p.find(id).filter(|&(t, i)| {
        let c = &p.tracks[t].clips[i];
        ed.sel.contains(&id) && matches!(slot, Slot::Effect(e, ..) if c.effect(e).is_some()) && (c.start..c.end()).contains(&v.head)
    });
    let Some((t, i)) = place else {
        ed.pipette = None;
        return false;
    };
    if ed.rate != 0.0 {
        ed.play(0.0);
    }
    let mut bare = (*p).clone();
    if let Slot::Effect(effect, ..) = slot {
        let effects = &mut bare.tracks[t].clips[i].effects;
        let at = effects.iter().position(|e| e.id == effect).unwrap_or(0);
        effects.truncate(at);
    }
    bare.tracks.iter_mut().skip(t + 1).filter(|t| t.kind == TrackKind::Video).for_each(|t| t.hide = true);
    ed.trial = Some(Arc::new(bare));
    if r.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    if r.clicked_by(PointerButton::Primary)
        && let Some((f, x, y)) = r.interact_pointer_pos().and_then(|at| under(ed, v, at))
    {
        let first = p.tracks[t].clips[i].clone();
        let new = around(&f, x, y);
        let new = match slot {
            Slot::Effect(id, ..) => before(ed, &first, id, v.head - first.start, vec![new])[0],
            _ => new,
        };
        for c in ed.sel.clone() {
            let head = v.head;
            let Some(c) = ed.edit().clip_mut(c) else { continue };
            let at = (head - c.start).clamp(0, c.len - 1);
            let Some(slot) = c.like(&first, slot) else { continue };
            for (part, v) in slot.parts().into_iter().zip(new) {
                c.anim_mut(part).into_iter().for_each(|a| a.set(at, v));
            }
        }
        ed.pipette = None;
        let grey = new.iter().copied().fold(0.0, f32::max) - new.iter().copied().fold(1.0, f32::min) < 0.12;
        if grey && matches!(slot, Slot::Effect(id, ..) if first.effect(id).is_some_and(|e| e.kind == "chroma_key")) {
            ed.say("This is almost grey. \"Black screen\" is made for black and white backgrounds.");
        }
    }
    true
}

/// the picture of the clip and which of its pixels is at this place on the screen
fn under(ed: &mut Editor, v: View, at: Pos2) -> Option<(Arc<Frame>, i64, i64)> {
    let (id, _) = ed.pipette?;
    let p = ed.p.clone();
    let c = p.clip(id)?;
    let natural = ed.renderer.natural(&p, c);
    let leads = ed.renderer.leads(&p, c);
    let f = ed.renderer.source_picture(id)?;
    let at = v.find(at);
    let [x, y] = placed(&p, c, v.head, natural, &leads).find(at.x, at.y).filter(|p| p.iter().all(|x| (0.0..1.0).contains(x)))?;
    let (x, y) = (if c.flip_h { 1.0 - x } else { x }, if c.flip_v { 1.0 - y } else { y });
    let (x, y) = ((x * f.w as f32) as i64, (y * f.h as f32) as i64);
    Some((f, x, y))
}

/// the pixels under the mouse, large, and the colour a click would take
pub fn paint(ed: &mut Editor, r: &Response, v: View, painter: &Painter) {
    let Some(at) = r.hover_pos() else { return };
    let Some((f, x, y)) = under(ed, v, at) else { return };
    let color = |c: [f32; 3]| {
        let [r, g, b] = c.map(|v| (v * 255.0).round() as u8);
        theme::rgb([r, g, b])
    };
    const N: i64 = 5;
    let cell = 9.0;
    let size = vec2(cell * (2 * N + 1) as f32, cell * (2 * N + 1) as f32 + 20.0);
    let room = painter.clip_rect().shrink(4.0);
    // beside the mouse, on the side where there is room
    let from = |i: usize| if at[i] + 18.0 + size[i] < room.max[i] { at[i] + 18.0 } else { at[i] - 18.0 - size[i] };
    let all = Rect::from_min_size(Pos2::new(from(0), from(1)), size);
    let step = (f.h as i64 / 540).max(1);
    for (a, b) in (-N..=N).flat_map(|b| (-N..=N).map(move |a| (a, b))) {
        let spot = Rect::from_min_size(all.min + vec2((a + N) as f32, (b + N) as f32) * cell, Vec2::splat(cell + 0.5));
        painter.rect_filled(spot, 0.0, color(pixel(&f, x + a * step, y + b * step)));
    }
    painter.rect_filled(all.with_min_y(all.max.y - 20.0), 0.0, color(around(&f, x, y)));
    let middle = Rect::from_center_size(all.min + Vec2::splat(cell * (N as f32 + 0.5)), Vec2::splat(cell * 3.0));
    painter.rect_stroke(middle, 0.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
    painter.rect_stroke(all, 0.0, Stroke::new(3.0, theme::BACK), StrokeKind::Outside);
    painter.rect_stroke(all, 0.0, Stroke::new(1.0, theme::TEXT), StrokeKind::Outside);
}

/// A green screen that nobody told a colour takes the one there is most of along the edges of the picture.
pub fn first_guess(ed: &mut Editor) {
    let head = ed.head();
    let p = ed.p.clone();
    for c in p.tracks.iter().filter_map(|t| Some(&t.clips[t.at(head)?])) {
        for e in c.effects.iter().filter(|e| e.kind == "chroma_key" && !e.values.contains_key("colour")) {
            let Some(f) = ed.renderer.source_picture(c.id) else { continue };
            let (Some(slot), Some(new)) = (e.slot("colour", 0), guess(&f)) else { continue };
            ed.quietly(|p| {
                let Some(c) = p.clip_mut(c.id) else { return };
                for (part, v) in slot.parts().into_iter().zip(new) {
                    c.anim_mut(part).into_iter().for_each(|a| a.v = v);
                }
            });
        }
    }
}

fn guess(f: &Frame) -> Option<[f32; 3]> {
    const BINS: usize = 24;
    let mut bins = vec![vec![]; BINS];
    let mut seen = 0;
    for (a, b) in (0..36).flat_map(|b| (0..64).map(move |a| (a, b))).filter(|(a, b)| *a < 8 || *a > 55 || *b < 5) {
        seen += 1;
        let c = pixel(f, (a * 2 + 1) * f.w as i64 / 128, (b * 2 + 1) * f.h as i64 / 72);
        let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let (u, v) = (c[2] - y, c[0] - y);
        if u.hypot(v) > 0.12 {
            let turn = v.atan2(u) / std::f32::consts::TAU + 0.5;
            bins[(turn * BINS as f32) as usize % BINS].push(c);
        }
    }
    // neighbours count, a colour can lie on the border
    let of = |i: usize| [i + BINS - 1, i, i + 1].map(|i| &bins[i % BINS]).into_iter().flatten();
    let best = (0..BINS).max_by_key(|i| of(*i).count())?;
    let n = of(best).count();
    (n * 4 > seen).then(|| [0, 1, 2].map(|k| of(best).map(|c| c[k]).sum::<f32>() / n as f32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_is_found_by_itself() {
        let (w, h) = (128u32, 72u32);
        let frame = |at: &dyn Fn(u32, u32) -> [u8; 3]| {
            let data = (0..w * h).flat_map(|i| [at(i % w, i / w), [255; 3]].concat()[..4].to_vec()).collect();
            Frame { w, h, rgba: true, data }
        };
        // someone in red in the middle, who reaches the lower edge
        let f = frame(&|x, y| if (40..90).contains(&x) && y > 14 { [200, 40, 30] } else { [30, 170 - (x / 8) as u8, 60] });
        let c = guess(&f).unwrap();
        assert!((c[1] - 162.0 / 255.0).abs() < 0.02 && c[0] < 0.15, "{c:?}");
        assert!(guess(&frame(&|x, _| [x as u8; 3])).is_none(), "a grey wall is no screen");
        assert!(guess(&frame(&|x, y| if x < 8 && y < 30 { [0, 200, 0] } else { [90; 3] })).is_none(), "a plant is none either");
    }

    #[test]
    fn a_pixel_has_the_colour_the_shader_gives_it() {
        // 709 red in nv12
        let f = Frame { w: 2, h: 2, rgba: false, data: vec![63, 63, 63, 63, 102, 240] };
        let c = pixel(&f, 1, 1);
        assert!(c[0] > 0.99 && c[1] < 0.01 && c[2] < 0.01, "{c:?}");
    }
}
