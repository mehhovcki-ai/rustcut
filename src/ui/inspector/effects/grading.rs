//! Direct controls for the same slots as the numeric rows, including their keys and undo.
use super::{Editor, Sel, line, row, theme};
use crate::media::Frame;
use crate::model::*;
use crate::ui::preview::pipette::{can_sample, pixel};
use eframe::egui::{self, Align2, Button, Mesh, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};

pub(super) fn visible(ed: &Editor, sel: &Sel, e: &VisualEffect, s: Slot) -> bool {
    let Slot::Effect(_, v, _) = s else { return true };
    let mode = |key| row::now(ed, sel, e.slot(key, 0).unwrap()).0.round() as u32;
    match (e.kind.as_str(), v.key) {
        ("selective", "sample_rgb") => mode("which") == 0,
        ("selective", "width") => mode("which") != 1,
        ("selective", "even") => mode("which") == 2 && mode("invert") == 0,
        ("curves", "k8") => !(4..=6).contains(&mode("channel")),
        _ => true,
    }
}

// Grey-world estimate for one source frame. Ignore clear borders, deep noise and clipped
// channels, which would otherwise make a neutral object take on the cast of the border.
fn estimate(f: &Frame) -> Option<[f32; 3]> {
    let mut total = [0.0; 3];
    let mut n = 0;
    for y in 0..36 {
        for x in 0..64 {
            let x = (2 * x + 1) * f.w as i64 / 128;
            let y = (2 * y + 1) * f.h as i64 / 72;
            if f.rgba && f.data[((y * f.w as i64 + x) * 4 + 3) as usize] < 128 {
                continue;
            }
            let rgb = pixel(f, x, y);
            if rgb.iter().any(|v| !(0.02..0.99).contains(v)) {
                continue;
            }
            for i in 0..3 {
                total[i] += rgb[i];
            }
            n += 1;
        }
    }
    (n >= 16).then(|| total.map(|v| v / n as f32))
}

fn set_balance(ed: &mut Editor, sel: &Sel, e: &VisualEffect, sample: [f32; 3], target: Option<[f32; 3]>) {
    for (key, rgb) in [("neutral", sample), ("goal", target.unwrap_or([1.0; 3]))] {
        for (i, v) in rgb.into_iter().enumerate() {
            row::set(ed, sel, e.slot(key, i as u8).unwrap(), v);
        }
    }
    row::set(ed, sel, e.slot("match_light", 0).unwrap(), f32::from(target.is_some()));
}

pub(super) fn balance(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, e: &VisualEffect) {
    if !can_sample(&sel.p, first) {
        if sel.p.media_of(first).is_some_and(Media::is_line) {
            ui.weak("Open the compound clip to sample the original footage.");
        }
        return;
    }
    ui.weak("Pick a grey or white area with the Sample eyedropper.");
    let id = egui::Id::unique("colour reference");
    let reference = ui.data(|d| d.get_temp::<[f32; 3]>(id));
    ui.horizontal_wrapped(|ui| {
        let auto = ui.button("Auto").on_hover_text("Remove the average colour cast of this source frame, before effects.").clicked();
        let store = ui
            .button("Set reference")
            .on_hover_text("Remember the average colour of this source frame to match another clip to it.")
            .clicked();
        let apply = ui
            .add_enabled(reference.is_some(), Button::new("Match"))
            .on_hover_text("Match the average colour and brightness of this frame to the reference.")
            .clicked();
        if !(auto || store || apply) {
            return;
        }
        let frame = ed.renderer.source_picture(first.id).filter(|_| (first.start..first.end()).contains(&ed.head()));
        let Some(frame) = frame else {
            ed.say("Move the playhead onto the selected clip and wait for its picture.");
            return;
        };
        let Some(rgb) = estimate(&frame) else {
            ed.say("Too few midtones to measure. Try another frame or pick a neutral area.");
            return;
        };
        if store {
            ui.data_mut(|d| d.insert_temp(id, rgb));
            ed.say("Reference set. Open White balance on another clip and choose Match.");
        } else {
            set_balance(ed, sel, e, rgb, if apply { reference } else { None });
        }
    });
}

fn unit(p: Vec2) -> Vec2 {
    p / p.length().max(1.0)
}

pub(super) fn wheels(ed: &mut Editor, ui: &mut Ui, sel: &Sel, e: &VisualEffect) {
    let points: Vec<_> = e.kind().unwrap().values.iter().filter(|v| v.kind == ValueKind::Point).collect();
    let columns = if points.len() == 4 && ui.available_width() < 280.0 { 2 } else { points.len() };
    for group in points.chunks(columns) {
        let width = ui.available_width() / columns as f32;
        let radius = (width * 0.5 - 7.0).clamp(20.0, 48.0);
        let all = line(ui, radius * 2.0 + 26.0);
        for (i, &v) in group.iter().enumerate() {
            let centre = all.left_top() + vec2(width * (i as f32 + 0.5), radius + 5.0);
            let at = Rect::from_center_size(centre, Vec2::splat(2.0 * radius + 6.0));
            let slots = [0, 1].map(|j| Slot::Effect(e.id, v, j));
            let r = ui.interact(at, ui.scope_id().with(v.key), Sense::click_and_drag());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, v.name));
            let values = slots.map(|s| row::now(ed, sel, s));
            let [x, y] = values.map(|(n, _)| n as f32 / v.show);
            let mut p = unit(vec2(x, y));
            if r.double_clicked() {
                row::reset(ed, sel, &slots);
                p = Vec2::ZERO;
            } else if (r.clicked() || r.dragged())
                && let Some(mouse) = r.interact_pointer_pos()
            {
                p = unit((mouse - centre) / radius);
                if p.length() < 0.04 && !ui.input(|i| i.modifiers.shift) {
                    p = Vec2::ZERO;
                }
                row::set(ed, sel, slots[0], p.x);
                row::set(ed, sel, slots[1], p.y);
            }
            r.on_hover_text("Drag towards a colour. Double click to reset, or open More for exact values and keys.");
            if !ui.is_rect_visible(all) {
                continue;
            }
            let mut mesh = Mesh::default();
            mesh.colored_vertex(centre, theme::TEXT);
            for j in 0..=48 {
                let hue = j as f32 / 48.0;
                let dir = Vec2::angled(-std::f32::consts::TAU * hue);
                let colour = egui::ecolor::Hsva::new(hue, 1.0, 0.85, 1.0);
                mesh.colored_vertex(centre + dir * radius, colour.into());
                if j > 0 {
                    mesh.add_triangle(0, j, j + 1);
                }
            }
            let paint = ui.painter();
            paint.add(Shape::mesh(mesh));
            paint.circle_stroke(centre, radius, Stroke::new(1.0, theme::LINE));
            paint.circle_stroke(centre + p * radius, 4.0, theme::edge(1.5));
            paint.circle_stroke(centre + p * radius, 4.0, Stroke::new(1.5, theme::TEXT));
            let mixed = values.iter().any(|v| v.1);
            let name = if mixed { "mixed" } else { v.name.split_whitespace().next().unwrap_or(v.name) };
            paint.text(at.center_bottom() + vec2(0.0, 2.0), Align2::CENTER_TOP, name, theme::SMALL, theme::TEXT);
        }
    }
}

pub(super) fn curve(ed: &mut Editor, ui: &mut Ui, sel: &Sel, e: &VisualEffect) {
    let channel = row::now(ed, sel, e.slot("channel", 0).unwrap()).0.round() as u32;
    let rgb = channel < 4;
    let hue = (4..=6).contains(&channel);
    let slot = |i: usize| e.slot(&format!("k{}", if hue && i == 8 { 0 } else { i }), 0).unwrap();
    let all = line(ui, 144.0);
    let graph = all.shrink(8.0);
    let r = ui.interact(all, ui.scope_id().with("curve"), Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, "Curve points"));
    let start = ui.input(|i| i.pointer.press_origin()).or_else(|| r.interact_pointer_pos());
    if (r.clicked() || r.dragged())
        && let (Some(start), Some(mouse)) = (start, r.interact_pointer_pos())
    {
        let i = (((start.x - graph.left()) / graph.width()).clamp(0.0, 1.0) * 8.0).round() as usize;
        let y = ((graph.bottom() - mouse.y) / graph.height()).clamp(0.0, 1.0);
        let amount = if rgb { y - i as f32 / 8.0 } else { y * 2.0 - 1.0 };
        if r.double_clicked() {
            row::reset(ed, sel, &[slot(i)]);
        } else {
            row::set(ed, sel, slot(i), amount);
        }
    }
    r.on_hover_text("Drag a point up or down. Double click to reset it. More has exact changes and keys.");
    let paint = ui.painter();
    paint.rect_filled(all, theme::ROUND, theme::BACK);
    let at = |x: f32, y: f32| pos2(graph.left() + x * graph.width(), graph.bottom() - y * graph.height());
    let grid = Stroke::new(1.0, theme::LINE);
    let mut points = vec![];
    for i in 0..=8 {
        let x = i as f32 / 8.0;
        let change = row::now(ed, sel, slot(i)).0 as f32 / 100.0;
        let y = if rgb { x + change } else { (1.0 + change) * 0.5 };
        paint.line_segment([at(x, 0.0), at(x, 1.0)], grid);
        if i % 2 == 0 {
            paint.line_segment([at(0.0, x), at(1.0, x)], grid);
        }
        if hue {
            paint.circle_filled(at(x, 0.0) + vec2(0.0, 4.0), 2.5, egui::ecolor::Hsva::new(x, 1.0, 1.0, 1.0));
        }
        points.push(at(x, y.clamp(0.0, 1.0)));
    }
    let guide = if rgb { [at(0.0, 0.0), at(1.0, 1.0)] } else { [at(0.0, 0.5), at(1.0, 0.5)] };
    paint.line_segment(guide, Stroke::new(1.0, theme::DIM));
    paint.line(points.clone(), Stroke::new(1.5, theme::TEXT));
    for point in points {
        paint.circle_filled(point, 3.5, theme::TEXT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Gpu, Renderer};
    use eframe::egui::{Context, Event, Modifiers, PointerButton, RawInput};

    #[test]
    fn balance_ignores_transparency_and_clipping_and_reads_nv12() {
        let rgba = |pixels: &[[u8; 4]]| Frame { w: pixels.len() as u32, h: 1, rgba: true, data: pixels.concat() };
        let frame = rgba(&[[100, 140, 180, 255], [100, 100, 80, 0], [255; 4], [120, 120, 100, 255]]);
        assert_eq!(estimate(&frame).unwrap().map(|x| (255.0 * x).round() as u8), [110, 130, 140]);
        assert!(estimate(&rgba(&[[0; 4], [255; 4]])).is_none());
        let frame = Frame { w: 2, h: 2, rgba: false, data: vec![126, 126, 126, 126, 128, 128] };
        assert!(estimate(&frame).unwrap().iter().all(|v| (v - 0.5).abs() < 0.003));
    }

    #[test]
    fn dragging_in_the_effects_panel_changes_both_clips_in_one_undo() {
        let ctx = Context::default();
        theme::apply(&ctx);
        let mut ed = Editor::new(ctx.clone(), Renderer::new(Gpu::headless().unwrap()));
        for (kind, key) in [("wheels", "lift_xy"), ("log_wheels", "shadows_xy"), ("curves", "k4")] {
            let mut p = Project { next_id: 3, ..Default::default() };
            for id in [1, 2] {
                let mut c = Clip::new(id, Kind::Adjust, (id as i64 - 1) * 50, 50);
                c.add_effect(EffectKind::find(kind).unwrap());
                p.tracks[0].clips.push(c);
            }
            ed.replace_project(p, None);
            ed.sel = [1, 2].into();
            let mut frame = |events| {
                let screen_rect = Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(240.0, 800.0)));
                let mut out = ctx.run_ui(RawInput { events, screen_rect, ..Default::default() }, |ui| {
                    let sel = Sel::new(&ed.p, &ed.sel, |_, _, _| true);
                    super::super::show(&mut ed, ui, &sel);
                });
                out.textures_delta.clear();
                ed.settle();
                out
            };
            let graph = kind == "curves";
            let out = frame(vec![]);
            let mut circles = out.shapes.iter().filter_map(|s| match &s.shape {
                Shape::Circle(c) if if graph { c.radius == 3.5 } else { c.radius > 16.0 } => Some(c),
                _ => None,
            });
            let c = circles.nth(if graph { 4 } else { 0 }).expect("visible grading control");
            let start = c.center;
            let end = start + if graph { vec2(0.0, -32.0) } else { vec2(c.radius * 0.5, 0.0) };
            let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            frame(vec![Event::PointerMoved(start), press(start, true)]);
            frame(vec![Event::PointerMoved(end)]);
            frame(vec![press(end, false)]);
            let values = |ed: &Editor| {
                [1, 2].map(|id| {
                    let c = ed.p.clip(id).unwrap();
                    c.get(c.effects[0].slot(key, 0).unwrap(), 0.0)
                })
            };
            let want = if graph { 0.25 } else { 0.5 };
            assert!(values(&ed).iter().all(|v| (v - want).abs() < 0.01), "{kind} {:?}", values(&ed));
            assert!(ed.points.is_empty(), "a colour wheel must not put a handle in the player");
            ed.undo();
            assert_eq!(values(&ed), [0.0; 2]);
            assert!(!ed.can_undo());
        }
    }
}
