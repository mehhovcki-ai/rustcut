use super::row::{self, GAP, Row, group, line};
use super::{Sel, drive};
use crate::model::*;
use crate::ui::widgets::{choice, dropdown};
use crate::ui::{Editor, theme};
use eframe::egui::{Ui, UiBuilder};

pub fn fits(_: &Track, c: &Clip, _: Option<&Media>) -> bool {
    matches!(c.kind, Kind::Visual(_))
}

/// what moves with the sound: which sound, and how it looks
pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(fits) else { return };
    group(ui, "Shape", false);
    let (shown, mixed) = row::now(ed, &sel, Param::VisualShape);
    let shown = Shown::ALL[shown.round() as usize];
    let area = line(ui, theme::BAR);
    let width = if area.width() < 300.0 { 18.0 } else { 60.0 };
    let buttons = area.with_max_x((area.right() - width - GAP).min(area.left() + 400.0));
    let keys = area.with_min_x(buttons.right() + GAP).with_max_x(buttons.right() + GAP + width);
    let labels = Shown::ALL.map(|s| (Shown::NAMES[s as usize], "", !mixed && s == shown));
    if let Some(i) = choice(ui, buttons, &labels) {
        row::each(ed, &sel, Param::VisualShape.into(), |c, s, t| {
            // A wave needs many points. Leave the count alone when a shape or count is animated.
            let fixed = |p| c.anim_at(p).is_none_or(|a| a.keys.is_empty()) && c.drive(p).is_none();
            let wave = Shown::ALL[i] == Shown::Wave;
            if fixed(s) && fixed(Param::VisualCount.into()) && wave != (c.get(s, t as f64) == Shown::Wave as u8 as f32) {
                c.anim(Param::VisualCount).v = if wave { 220.0 } else { 48.0 };
            }
            c.anim(Param::VisualShape).set(t, i as f32);
        });
    }
    drive::right_click(ed, ui, &sel, buttons, Param::VisualShape.into());
    row::keys(ed, ui, keys, area, &sel, &[Param::VisualShape]);
    if shown != Shown::Wave || mixed {
        row::show(ed, ui, &sel, "Mirrored", Param::VisualSides);
        if shown != Shown::Dots || mixed {
            row::show(ed, ui, &sel, "Both ways", Param::VisualBoth);
        }
    }

    group(ui, "Moves with", false);
    source(ed, ui, &sel);
    row::show(ed, ui, &sel, "Strength", Param::VisualStrength);
    if shown != Shown::Wave || mixed {
        row::show(ed, ui, &sel, "Falls in", Param::VisualSmooth);
        row::show(ed, ui, &sel, "From", Param::VisualFrom);
        row::show(ed, ui, &sel, "To", Param::VisualTo);
    }

    let look = [Param::VisualR, Param::VisualTopR, Param::VisualCount, Param::VisualThick, Param::VisualHigh];
    if group(ui, "Look", row::changed(&sel, &look)) {
        row::reset(ed, &sel, &look);
    }
    let count = match shown {
        Shown::Bars | Shown::Circle => "Bars",
        Shown::Dots => "Columns",
        _ => "Points",
    };
    for p in look {
        row::show(ed, ui, &sel, if p == Param::VisualCount { count } else { p.info().name }, p);
    }
}

/// the whole mix or one track, also a muted one
fn source(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (hear, mixed) = sel.same(|c| match &c.kind {
        Kind::Visual(v) => v.hear,
        _ => unreachable!("only visualisers are in here"),
    });
    let p = ed.p.clone();
    let sounding = |t: &&Track| t.clips.iter().any(|c| p.media_of(c).is_some_and(|m| m.audio));
    let name = match hear {
        _ if mixed => "mixed".into(),
        Hear::Mix => "Everything".into(),
        Hear::Track(id) => p.tracks.iter().find(|t| t.id == id).map_or("A track that is gone".into(), |t| t.name.clone()),
        Hear::Clip(id) => p.clip(id).and_then(|c| p.media_of(c)).map_or("A clip that is gone".into(), |m| m.name.clone()),
    };
    let mut row = Row::new(ui, "Sound");
    let area = row.wide();
    let mut pick = None;
    row.ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        dropdown("hears", area.width(), name).show_ui(ui, |ui| {
            if ui.selectable_label(hear == Hear::Mix && !mixed, "Everything").clicked() {
                pick = Some(None);
            }
            for (i, t) in p.tracks.iter().enumerate().filter(|(_, t)| sounding(t)) {
                if ui
                    .selectable_label(t.id != 0 && hear == Hear::Track(t.id), &t.name)
                    .on_hover_text("Also when the track is muted")
                    .clicked()
                {
                    pick = Some(Some(i));
                }
            }
        })
    });
    if let Some(p) = pick {
        let hear = p.map_or(Hear::Mix, |i| Hear::Track(ed.edit().track_id(i)));
        sel.change(ed, |c| {
            if let Kind::Visual(v) = &mut c.kind {
                v.hear = hear;
            }
        });
    }
}

#[test]
fn visualiser_inspector_records_a_shape_change_and_undoes_it() {
    use crate::render::{Gpu, Renderer};
    use eframe::egui::{Context, Event, FullOutput, PointerButton, Pos2, RawInput, Rect, Shape, vec2};

    let ctx = Context::default();
    theme::apply(&ctx);
    let mut ed = Editor::new(ctx.clone(), Renderer::new(Gpu::headless().unwrap()));
    let mut p = Project::default();
    p.tracks[0].clips.push(Clip::new(1, Kind::Visual(Visual::default()), 0, 100));
    ed.replace_project(p, None);
    ed.sel.insert(1);
    let frame = |ed: &mut Editor, events| {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(380.0, 820.0)));
        let mut out = ctx.run_ui(RawInput { screen_rect, events, ..Default::default() }, |ui| super::show(ed, ui));
        out.textures_delta.clear();
        out
    };
    let label = |out: &FullOutput, name: &str| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == name => Some(t.visual_bounding_rect().center()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {name}"))
    };
    let click = |ed: &mut Editor, pos| {
        frame(ed, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(ed, vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() }]);
        }
        ed.settle();
    };
    // Hover the row first, as the diamond is only there when the pointer is over it.
    let out = frame(&mut ed, vec![]);
    let dots = label(&out, "Dots");
    let w = dots.x - label(&out, "Circle").x;
    click(&mut ed, dots + vec2(w / 2.0 + GAP + 22.5, 0.0));
    let value = |ed: &Editor, t| ed.p.clip(1).unwrap().get(Param::VisualShape, t);
    assert_eq!(ed.p.clip(1).unwrap().anim_at(Param::VisualShape).unwrap().keys.len(), 1);
    ed.seek(20);
    click(&mut ed, label(&out, "Circle"));
    assert_eq!(value(&ed, 19.0), Shown::Bars as u8 as f32);
    assert_eq!(value(&ed, 20.0), Shown::Circle as u8 as f32);
    ed.undo();
    assert_eq!(value(&ed, 20.0), Shown::Bars as u8 as f32);
    ed.redo();
    assert_eq!(value(&ed, 20.0), Shown::Circle as u8 as f32);

    click(&mut ed, label(&out, "Animation"));
    let out = frame(&mut ed, vec![]);
    click(&mut ed, label(&out, "Loop"));
    let out = frame(&mut ed, vec![]);
    click(&mut ed, label(&out, "Beat"));
    assert!(ed.p.clip(1).unwrap().anim_loop.iter().any(|m| m.kind == MotionKind::Beat && m.beat == 1));
}
