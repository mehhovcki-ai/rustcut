use super::*;
use crate::render::{Gpu, Renderer};
use egui::{Context, Event, FullOutput, PointerButton, Pos2, RawInput, Shape};

fn project() -> Project {
    let mut p = Project { w: 320, h: 180, next_id: 3, magnetic: false, ..Default::default() };
    let plate = MATERIAL_PRESETS.iter().find(|m| m.name == "Sunset").unwrap();
    let mut a = Clip { id: 1, len: 60, ..plate.clip(p.fps, 0) };
    let mut b = Clip { id: 2, start: 60, len: 60, ..plate.clip(p.fps, 0) };
    let colour = a.add_effect(EffectKind::find("colour").unwrap());
    let glow = a.add_effect(EffectKind::find("halation").unwrap());
    a.add_mask(colour, Form::Ellipse, [16.0 / 9.0, 1.0]).unwrap();
    let exposure = a.effects[0].slot("exposure", 0).unwrap();
    a.anim_mut(exposure).unwrap().key(15, 1.5);
    let control = |what, by| Drive { what, by, factor: 1.0, offset: 0.0, replace: true };
    a.drives.push(control(Address::Effect(colour, "contrast".into(), 0), Source::Formula("value + 12".into())));
    a.drives.push(control(Address::Effect(glow, "amount".into(), 0), Source::Value(1, Address::Effect(colour, "mix".into(), 0))));
    let old = b.add_effect(EffectKind::find("blur").unwrap());
    // Both stacks use id 1. Its drive stays on append, but must disappear on replacement.
    b.drives.push(control(Address::Effect(old, "mix".into(), 0), Source::Formula("35".into())));
    p.tracks[0].clips = vec![a, b];
    p
}

#[test]
fn pasting_an_effect_stack_preserves_the_whole_stack_or_skips_the_clip() {
    let p = project();
    let stack = EffectStack::copy(p.clip(1).unwrap(), &p);
    let mut c = p.clip(2).unwrap().clone();
    let blur = EffectKind::find("blur").unwrap();
    while c.effects.len() < MAX_EFFECTS - 1 {
        c.add_effect(blur);
    }
    let before = c.clone();
    assert!(!stack.append(&mut c, &p));
    assert_eq!(c, before);
    c.effects.pop();
    assert!(stack.append(&mut c, &p));
    assert_eq!((c.effects.len(), c.drives.len()), (MAX_EFFECTS, 3));
    let mut saved = c.effects.clone();
    tidy_effects(&mut saved);
    assert_eq!(saved, c.effects);
    let full = c.clone();
    assert!(!stack.append(&mut c, &p));
    assert_eq!(c, full);
}

#[test]
fn pasting_another_frame_rate_keeps_seconds_and_forgets_unrelated_links() {
    let mut p = project();
    let c = p.clip_mut(1).unwrap();
    c.drives.push(Drive {
        what: Address::Mask((1, 1), "width".into(), 0),
        by: Source::Value(2, Address::Clip(Param::X)),
        replace: true,
        factor: 1.0,
        offset: 0.0,
    });
    let p = Arc::new(p);
    let stack = EffectStack::copy(p.clip(1).unwrap(), &p);
    let mut same = p.clip(2).unwrap().clone();
    stack.append(&mut same, &p);
    assert_eq!(same.drives.len(), 4);
    assert_eq!(same.drives[3].what, Address::Mask((2, 1), "width".into(), 0));
    assert_eq!(same.drives[3].by, Source::Value(2, Address::Clip(Param::X)));
    let mut other = (*p).clone();
    other.set_fps(Fps { num: 60, den: 1 });
    let ctx = Context::default();
    ctx.data_mut(|d| d.insert_temp(EffectStack::key(), Arc::new(stack)));
    detach_stack(&ctx);
    let detached = ctx.data(|d| d.get_temp::<Arc<EffectStack>>(EffectStack::key())).unwrap();
    let mut c = other.clip(2).unwrap().clone();
    detached.append(&mut c, &other);
    assert_eq!(c.effects[1].values["exposure"][0].keys[0].t, 30);
    assert_eq!(c.drives.len(), 3);
}

fn frame(ed: &mut Editor, events: Vec<Event>) -> FullOutput {
    let ctx = ed.ctx.clone();
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(460.0, 1800.0)));
    let mut out = ctx.run_ui(RawInput { screen_rect, events, ..Default::default() }, |ui| {
        crate::ui::inspector::show(ed, ui);
        show(ed, &ctx);
    });
    ed.settle();
    out.textures_delta.clear();
    out
}

fn find(out: &FullOutput, name: &str, n: usize) -> Pos2 {
    out.shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == name => Some(t.visual_bounding_rect().center()),
            _ => None,
        })
        .nth(n)
        .unwrap_or_else(|| panic!("missing {name} #{n}"))
}

fn drag(ed: &mut Editor, from: Pos2, to: Pos2) {
    let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    frame(ed, vec![Event::PointerMoved(from)]);
    frame(ed, vec![press(from, true)]);
    if to != from {
        frame(ed, vec![Event::PointerMoved(to)]);
    }
    frame(ed, vec![press(to, false)]);
}

fn click(ed: &mut Editor, name: &str, n: usize) {
    let at = find(&frame(ed, vec![]), name, n);
    drag(ed, at, at);
}

#[test]
fn copy_append_mix_switch_and_reorder_an_effect_stack_in_the_inspector() {
    let ctx = Context::default();
    theme::apply(&ctx);
    let mut ed = Editor::new(ctx, Renderer::new(Gpu::headless().unwrap()));
    let p = project();
    ed.replace_project(p.clone(), None);
    ed.sel = [1].into();
    ed.open_tab = Some("Effects");
    // The title row copies the whole clip. The second pair of buttons copies and appends just the effects.
    click(&mut ed, icons::COPY, 1);
    ed.sel = [2].into();
    ed.seek(75);
    click(&mut ed, icons::CLIPBOARD, 1);
    let appended = ed.p.clone();
    let c = appended.clip(2).unwrap();
    assert_eq!(c.effects.iter().map(|e| (e.id, e.kind.as_str())).collect::<Vec<_>>(), [(1, "blur"), (2, "colour"), (3, "halation")]);
    assert_eq!(c.effects[1].masks, p.clip(1).unwrap().effects[0].masks);
    assert_eq!(c.drives.len(), 3);
    assert_eq!(c.drives[1].what, Address::Effect(2, "contrast".into(), 0));
    assert_eq!(c.drives[2].what, Address::Effect(3, "amount".into(), 0));
    assert_eq!(c.drives[2].by, Source::Value(2, Address::Effect(2, "mix".into(), 0)));
    ed.undo();
    assert_eq!(*ed.p, p);
    ed.redo();
    assert_eq!(ed.p, appended);

    let mix = find(&frame(&mut ed, vec![]), "Mix", 1) + vec2(150.0, 0.0);
    drag(&mut ed, mix, mix);
    let mixed = ed.p.clone();
    let level = mixed.clip(2).unwrap().effects_at(15.0)[1].mix;
    assert!((0.05..0.95).contains(&level), "slider gave {level}");
    let out = frame(&mut ed, vec![]);
    let y = find(&out, "Halation", 0).y;
    let eye = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == icons::EYE && (t.visual_bounding_rect().center().y - y).abs() < 4.0 => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .expect("switch on the halation row");
    drag(&mut ed, eye, eye);
    let off = ed.p.clone();
    assert!(off.clip(2).unwrap().effects[2].off);
    assert_eq!(off.clip(2).unwrap().effects_at(15.0).len(), 2);
    let out = frame(&mut ed, vec![]);
    drag(&mut ed, find(&out, "Halation", 0), find(&out, "Colour", 0) - vec2(0.0, 8.0));
    let moved = ed.p.clip(2).unwrap();
    assert_eq!(moved.effects.iter().map(|e| e.id).collect::<Vec<_>>(), [1, 3, 2]);
    assert!(moved.effects[1].off);
    assert_eq!(moved.effects_at(15.0)[1].mix, level);
    assert_eq!(ed.p.clip(1), p.clip(1));
    for before in [&off, &mixed, &appended] {
        ed.undo();
        assert_eq!(&ed.p, before);
    }

    // Paste settings replaces the whole stack. Preview, cancellation, confirmation and undo use the real dialog.
    ed.sel = [1].into();
    click(&mut ed, icons::COPY, 0);
    ed.sel = [2].into();
    click(&mut ed, icons::CLIPBOARD, 0);
    assert_eq!(ed.pasting.as_ref().unwrap().on, [Part::Effects]);
    frame(&mut ed, vec![]);
    let trial = ed.trial.clone().unwrap();
    click(&mut ed, "Cancel", 0);
    assert_eq!(ed.p, appended);
    assert!(ed.pasting.is_none());
    click(&mut ed, icons::CLIPBOARD, 0);
    frame(&mut ed, vec![]);
    click(&mut ed, "Paste", 0);
    assert_eq!(ed.p, trial);
    let c = ed.p.clip(2).unwrap();
    assert_eq!(c.effects, ed.p.clip(1).unwrap().effects);
    assert_eq!(c.drives.len(), 2);
    assert_eq!(c.drives[1].by, Source::Value(2, Address::Effect(1, "mix".into(), 0)));
    let mut shot = |f| {
        assert!(ed.renderer.draw(&ed.p, f, (320, 180), true));
        ed.renderer.grab(false).read(&ed.renderer.gpu).unwrap()
    };
    assert!(shot(15) == shot(75), "the grade should match at the same local frame");
    ed.undo();
    assert_eq!(ed.p, appended);
}
