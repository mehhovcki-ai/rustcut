//! Exercise the real preview and inspector in the same window, including
//! registration and release of the chart texture with egui's renderer.
use super::{App, editor, egui, frame, inspector};
use crate::model::{Clip, Ease, EffectKind, Key, MATERIAL_PRESETS, Project};

fn colour_bars() -> App {
    let mut app = editor();
    let mut p = Project { w: 320, h: 180, next_id: 8, ..Default::default() };
    let preset = MATERIAL_PRESETS.iter().find(|p| p.name == "Colour bars").unwrap();
    let mut bars = Clip { id: 7, ..preset.clip(p.fps, 0) };
    let id = bars.add_effect(EffectKind::find("colour").unwrap());
    let slot = bars.effect(id).unwrap().slot("saturation", 0).unwrap();
    bars.anim_mut(slot).unwrap().keys = vec![Key { t: 0, v: 0., ease: Ease::Linear }, Key { t: 30, v: -1., ease: Ease::Linear }];
    p.tracks[0].clips.push(bars);
    app.ed.replace_project(p, None);
    app.ed.sel = [7].into();
    app.ed.open_tab = Some(inspector::effects::TAB);
    app
}

#[test]
fn scopes_follow_the_live_preview_only_while_open() {
    let mut app = colour_bars();
    let ctx = app.ed.ctx.clone();
    let open = |on| ctx.data_mut(|d| d.insert_temp(egui::Id::unique(("fold", "Colour scopes")), on));
    let texture = || inspector::effects::scope_texture(&ctx);
    frame(&mut app, vec![], 10., false);
    assert!(texture().is_none());
    open(true);
    frame(&mut app, vec![], 11., false);
    frame(&mut app, vec![], 12., false);
    let id = texture().expect("a chart appeared in the Effects inspector");
    frame(&mut app, vec![], 13., true);
    assert_eq!(texture(), Some(id));
    assert!(app.screen.state.renderer.read().texture(&id).is_some());
    open(false);
    frame(&mut app, vec![], 14., false);
    frame(&mut app, vec![], 15., false);
    assert!(texture().is_none());
    assert!(app.screen.state.renderer.read().texture(&id).is_none());
    assert!(!app.ed.unsaved());
}

/// Inspect the same egui draw list the application submits. Button coordinates
/// come from actual text bounds, independent of the window scale or font.
fn draw_list(app: &mut App, time: f64) -> Vec<egui::epaint::ClippedShape> {
    let ctx = app.ed.ctx.clone();
    let input = egui::RawInput {
        time: Some(time),
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280., 720.))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.draw(ui));
    // Even a pass used only for hit testing can introduce new font glyphs.
    // Keep the atlas in sync for the next frame submitted to the GPU.
    let state = &app.screen.state;
    let mut paint = state.renderer.write();
    for (&id, deltas) in &out.textures_delta.set {
        for delta in deltas {
            paint.update_texture(&state.device, &state.queue, id, delta);
        }
    }
    for id in &out.textures_delta.free {
        paint.free_texture(id);
    }
    out.textures_delta.clear();
    out.shapes
}

pub(super) fn click(app: &mut App, name: &str, time: f64) {
    let shapes = draw_list(app, time);
    let at = shapes
        .iter()
        .rev() // a popup can have the same label as the inspector behind it
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == name => {
                let at = s.shape.visual_bounding_rect().center();
                s.clip_rect.contains(at).then_some(at)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing control: {name}"));
    let event =
        |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    frame(app, vec![egui::Event::PointerMoved(at), event(true)], time + 0.1, false);
    frame(app, vec![event(false)], time + 0.2, false);
    frame(app, vec![], time + 0.3, false);
}

#[test]
fn gallery_capture_wipe_and_delete_leave_project_and_render_target_alone() {
    let mut app = colour_bars();
    frame(&mut app, vec![], 20., false);
    frame(&mut app, vec![], 20.5, false);
    click(&mut app, "Still gallery", 21.);
    click(&mut app, "Capture still", 22.);
    // The stored colour bars should now be compared with a greyscale preview.
    app.ed.seek(30);
    click(&mut app, "Compare in preview", 23.);
    frame(&mut app, vec![], 24., true);
    let shapes = draw_list(&mut app, 24.5);
    let still = shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Mesh(mesh) if mesh.calc_bounds().width() > 200. => {
                let bounds = mesh.calc_bounds();
                let shown = s.clip_rect.intersect(bounds).width() / bounds.width();
                ((shown - 0.5).abs() < 0.01).then_some(mesh.texture_id)
            }
            _ => None,
        })
        .expect("reference still covers the left half of the live preview");
    assert!(app.screen.state.renderer.read().texture(&still).is_some());
    let gpu = app.ed.renderer.gpu.clone();
    let compared = app.ed.renderer.grab(false).read(&gpu).unwrap();
    assert!(compared.chunks_exact(4).all(|p| p[0].abs_diff(p[1]) <= 1 && p[1].abs_diff(p[2]) <= 1));
    click(&mut app, "Delete still", 25.);
    frame(&mut app, vec![], 26., true);
    assert!(app.screen.state.renderer.read().texture(&still).is_none());
    assert!(app.ed.renderer.grab(false).read(&gpu).unwrap() == compared);
    assert!(!app.ed.unsaved());
}

#[test]
fn grading_menu_creates_one_neutral_timeline_adjustment() {
    let mut app = colour_bars();
    frame(&mut app, vec![], 30., false);
    frame(&mut app, vec![], 30.5, false);
    let original = app.ed.p.clone();
    click(&mut app, "Add effect", 31.);
    click(&mut app, "Colour", 32.);
    click(&mut app, "New timeline grade", 33.);
    frame(&mut app, vec![], 34., true);
    let id = *app.ed.sel.first().unwrap();
    let layer = app.ed.p.clip(id).unwrap();
    assert_eq!(layer.kind, crate::model::Kind::Adjust);
    assert_eq!((layer.start, layer.end()), (0, original.duration()));
    assert_eq!(layer.effects[0].kind, "colour");
    app.ed.undo();
    assert_eq!(*app.ed.p, *original);
    assert!(!app.ed.can_undo());
}
