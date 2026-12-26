//! Taking a colour from the picture of a clip, as it is before its effects.
use super::handles::View;
use crate::media::Frame;
use crate::model::*;
use crate::render::placed;
use crate::ui::{Editor, theme};
use eframe::egui::{Color32, CursorIcon, Painter, PointerButton, Pos2, Rect, Response, Stroke, StrokeKind, Ui, Vec2, vec2};
use std::sync::Arc;

/// red, green and blue of a pixel, the same way the shader does it
pub(crate) fn pixel(f: &Frame, x: i64, y: i64) -> [f32; 3] {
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

/// Only decoded video and stills have source pixels. A compound clip lives on the GPU.
pub(crate) fn can_sample(p: &Project, c: &Clip) -> bool {
    !c.off
        && p.media_of(c).is_some_and(|m| m.video && !m.is_line())
        && p.find(c.id).is_some_and(|(t, _)| {
            let track = &p.tracks[t];
            track.kind == TrackKind::Video && !track.hide && !track.lock
        })
}

fn source(p: &Project, id: Id, slot: Slot, head: i64) -> Option<(usize, usize)> {
    let (t, i) = p.find(id)?;
    let c = &p.tracks[t].clips[i];
    let Slot::Effect(e, v, part) = slot else { return None };
    (can_sample(p, c) && (c.start..c.end()).contains(&head) && c.effect(e)?.slot(v.key, part) == Some(slot)).then_some((t, i))
}

fn apply(ed: &mut Editor, first: &Clip, slot: Slot, head: i64, new: [f32; 3]) {
    // The selection can include locked or audio clips that the inspector skips.
    for id in crate::ui::inspector::effects::targets(ed) {
        let Some(c) = ed.edit().clip_mut(id) else { continue };
        let at = (head - c.start).clamp(0, c.len - 1);
        let Some(slot) = c.like(first, slot) else { continue };
        for (part, v) in slot.parts().into_iter().zip(new) {
            c.anim_mut(part).into_iter().for_each(|a| a.set(at, v));
        }
    }
}

/// While a colour is taken show the original source without earlier effects that
/// would change the colour of the pixel or move it away from the mouse.
/// True while that goes on.
pub fn edit(ed: &mut Editor, r: &Response, v: View, ui: &Ui) -> bool {
    let Some((id, slot)) = ed.pipette else { return false };
    let p = ed.p.clone();
    let place = source(&p, id, slot, v.head).filter(|_| ed.sel.contains(&id));
    let Some((t, i)) = place else {
        ed.pipette = None;
        return false;
    };
    if ed.rate != 0.0 {
        ed.play(0.0);
    }
    let mut bare = (*p).clone();
    bare.tracks[t].clips[i].effects.clear();
    bare.tracks.iter_mut().skip(t + 1).filter(|t| t.kind == TrackKind::Video).for_each(|t| t.hide = true);
    ed.trial = Some(Arc::new(bare));
    if r.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    if r.clicked_by(PointerButton::Primary)
        && let Some((f, x, y)) = r.interact_pointer_pos().and_then(|at| under(ed, v, at))
    {
        let new = around(&f, x, y);
        let first = &p.tracks[t].clips[i];
        apply(ed, first, slot, v.head, new);
        ed.pipette = None;
        let grey = new.iter().copied().fold(0.0, f32::max) - new.iter().copied().fold(1.0, f32::min) < 0.12;
        if grey && matches!(slot, Slot::Effect(id, ..) if first.effect(id).is_some_and(|e| e.kind == "chroma_key")) {
            ed.say("This is almost grey. \"Remove by brightness\" is made for black and white backgrounds.");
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
            if !can_sample(&p, c) {
                continue;
            }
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

    fn footage() -> (Project, Slot) {
        let mut p = Project { magnetic: false, next_id: 100, ..Default::default() };
        p.media.push(Media { id: 80, video: true, w: 128, h: 72, dur: 1.0, fps: 30., ..Default::default() });
        let mut c = Clip::new(1, Kind::Media(80), 0, 30);
        c.add_effect(EffectKind::find("colour").unwrap());
        let e = c.add_effect(EffectKind::find("balance").unwrap());
        let slot = c.effect(e).unwrap().slot("neutral", 0).unwrap();
        p.tracks[0].clips.push(c);
        (p, slot)
    }

    #[test]
    fn a_picker_requires_the_original_visible_decoded_source_and_value() {
        let (mut p, slot) = footage();
        assert_eq!(source(&p, 1, slot, 0), Some((0, 0)));
        assert!(source(&p, 1, slot, 30).is_none());
        p.tracks[0].hide = true;
        assert!(source(&p, 1, slot, 0).is_none());
        p.tracks[0].hide = false;
        p.tracks[0].clips[0].off = true;
        assert!(source(&p, 1, slot, 0).is_none());
        p.tracks[0].clips[0].off = false;
        let stack = p.tracks[0].clips[0].effects.clone();
        p.tracks[0].clips[0].effects[1].kind = "blur".into();
        assert!(source(&p, 1, slot, 0).is_none(), "effect ID reused after a change");
        let id = p.make_compound(&[1].into()).unwrap().0;
        p.clip_mut(id).unwrap().effects = stack;
        assert!(p.media_of(p.clip(id).unwrap()).unwrap().is_line());
        assert!(source(&p, id, slot, 0).is_none());
    }

    #[test]
    fn sampling_previews_the_raw_source_and_skips_locked_and_audio_tracks() {
        use crate::render::{Gpu, Renderer};
        use eframe::egui::{Context, Sense};

        let (mut p, slot) = footage();
        let first = p.clip(1).unwrap().clone();
        let locked = p.add_track(TrackKind::Video);
        p.tracks[locked].lock = true;
        p.tracks[locked].clips.push(Clip { id: 2, ..first.clone() });
        p.tracks[1].clips.push(Clip { id: 3, ..first.clone() });
        p.tracks[0].clips.push(Clip { id: 4, start: 30, ..first.clone() });
        let ctx = Context::default();
        let mut ed = Editor::new(ctx.clone(), Renderer::new(Gpu::headless().unwrap()));
        ed.replace_project(p, None);
        ed.sel = [1, 2, 3, 4].into();
        let mut start = |id| {
            ed.pipette = Some((id, slot));
            ed.trial = None;
            let mut out = ctx.run_ui(Default::default(), |ui| {
                let (canvas, r) = ui.allocate_exact_size(vec2(128., 72.), Sense::click());
                let active = edit(&mut ed, &r, View { canvas, k: 1.0, head: 0, pick: false }, ui);
                assert_eq!(active, id == 1);
            });
            out.textures_delta.clear();
            assert_eq!(ed.pipette.is_some(), id == 1);
            assert_eq!(ed.trial.is_some(), id == 1);
        };
        start(2);
        start(3);
        start(1);
        assert!(ed.trial.as_ref().unwrap().clip(1).unwrap().effects.is_empty());
        assert_eq!(ed.p.clip(1).unwrap().effects.len(), 2);
        let rgb = [0.2, 0.6, 0.9];
        apply(&mut ed, &first, slot, 0, rgb);
        for id in [1, 4] {
            let c = ed.p.clip(id).unwrap();
            let values: Vec<_> = slot.parts().into_iter().map(|s| c.get(s, 0.)).collect();
            assert_eq!(values, [rgb[0], rgb[1], rgb[2], 1.0], "picking a colour keeps the original alpha");
        }
        for id in [2, 3] {
            assert_eq!(ed.p.clip(id).unwrap().effects, first.effects);
        }
    }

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
