//! Run the same frame and keyboard dispatch as the native window, without a display server.
use super::*;
use egui::{Event, Key, Modifiers};

mod scopes;

fn editor() -> App {
    let found = Gpu::headless().unwrap();
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = found.backend.into();
    setup.device_descriptor = Arc::new(Gpu::wants);
    let instance = wgpu::Instance::new(setup.clone().instance_descriptor);
    let config = egui_wgpu::WgpuConfiguration { wgpu_setup: setup.into(), ..Default::default() };
    let state = pollster::block_on(egui_wgpu::RenderState::create(&config, &instance, None, Default::default())).unwrap();
    let gpu = Gpu { device: state.device.clone(), queue: state.queue.clone(), backend: found.backend, name: found.name };
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut ed = Editor::new(ctx, Renderer::new(gpu));
    ed.settings = Default::default();
    ed.files.isolate_drafts(&ed.ctx);
    ed.settings.poll_update = false;
    ed.settings.ask_update = false;
    App {
        ed,
        screen: Screen::new(state),
        space: Workspace::default(),
        title: String::new(),
        broken: 0,
        outside: false,
        exe: std::env::current_exe(),
    }
}

fn frame(app: &mut App, events: Vec<Event>, time: f64, capture: bool) {
    let ctx = app.ed.ctx.clone();
    let size = [1280, 720];
    let input = egui::RawInput {
        time: Some(time),
        events,
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(size[0] as f32, size[1] as f32))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.draw(ui));
    let state = &app.screen.state;
    let (device, queue) = (&state.device, &state.queue);
    let mut paint = state.renderer.write();
    for (&id, deltas) in &out.textures_delta.set {
        for delta in deltas {
            paint.update_texture(device, queue, id, delta);
        }
    }
    let free = std::mem::take(&mut out.textures_delta.free);
    out.textures_delta.clear();
    let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
    assert!(!jobs.is_empty());
    let desc = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: out.pixels_per_point };
    let mut encoder = device.create_command_encoder(&Default::default());
    let commands = paint.update_buffers(device, queue, &mut encoder, &jobs, &desc);
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: state.target_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            })
            .forget_lifetime();
        paint.render(&mut pass, &jobs, &desc);
    }
    let buffer = capture.then(|| {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (size[0] * size[1] * 4) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size[0] * 4), rows_per_image: None };
        encoder.copy_texture_to_buffer(target.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, target.size());
        buffer
    });
    let at = queue.submit(commands.into_iter().chain([encoder.finish()]));
    for id in free {
        paint.free_texture(&id);
    }
    if let Some(buffer) = buffer {
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |r| tx.send(r).unwrap());
        device.poll(wgpu::PollType::Wait { submission_index: Some(at), timeout: None }).unwrap();
        rx.recv().unwrap().unwrap();
        let image = buffer.get_mapped_range(..).unwrap();
        assert!(image.chunks_exact(4).filter(|p| p[0].max(p[1]).max(p[2]) > 120).count() > 1500);
        if let Some(dir) = std::env::var_os("RUSTCUT_UI_SHOTS") {
            let path = PathBuf::from(dir).join(format!("frame-{time:.0}.raw"));
            println!("{:?} 1280x720 {}", state.target_format, path.display());
            std::fs::write(path, &*image).unwrap();
        }
    }
}

#[test]
fn editor_keyboard_to_palette_to_timeline_and_back() {
    let mut app = editor();
    let key = |key, modifiers| Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers };
    frame(&mut app, vec![], 0.0, false);
    frame(&mut app, vec![], 0.1, false);
    frame(&mut app, vec![key(Key::P, Modifiers::COMMAND | Modifiers::SHIFT)], 1.0, false);
    assert!(app.ed.search.is_some());
    frame(&mut app, vec![Event::Text("add text".into())], 2.0, true);
    frame(&mut app, vec![], 2.2, true);
    frame(&mut app, vec![key(Key::Enter, Modifiers::NONE)], 3.0, false);
    assert!(app.ed.search.is_none());
    assert_eq!(app.ed.p.duration(), 90);
    frame(&mut app, vec![], 4.0, true);
    assert_eq!(app.ed.steps().1, 1, "{:?}", app.ed.steps());
    assert!(!app.ed.ctx.text_edit_focused(), "search kept text focus");
    assert!(app.ed.ctx.memory(|m| m.top_modal_layer().is_none()), "search kept the modal layer");
    frame(&mut app, vec![key(Key::Z, Modifiers::COMMAND)], 5.0, false);
    assert_eq!(app.ed.p.duration(), 0);
}

#[test]
fn playback_options_change_the_live_cache() {
    let mut app = editor();
    app.ed.show_settings = true;
    frame(&mut app, vec![], 30., false);
    frame(&mut app, vec![], 30.5, false);
    assert_eq!(app.ed.renderer.pool.keep, 512 << 20);
    assert!(app.ed.settings.adaptive_preview);
    scopes::click(&mut app, "Playback", 31.);
    scopes::click(&mut app, "Use less memory", 32.);
    assert!(app.ed.settings.low_memory);
    assert_eq!(app.ed.renderer.pool.keep, 96 << 20);
    scopes::click(&mut app, "Adapt during playback", 33.);
    assert!(!app.ed.settings.adaptive_preview);
    frame(&mut app, vec![], 34., true);
    scopes::click(&mut app, "Use less memory", 35.);
    assert_eq!(app.ed.renderer.pool.keep, 512 << 20);
    assert!(!app.ed.unsaved());
}

#[test]
fn edit_inside_a_compound_clip_from_the_menu_and_return_to_the_main_timeline() {
    let mut app = editor();
    app.ed.act(Action::AddText);
    frame(&mut app, vec![], 40., false);
    frame(&mut app, vec![], 40.2, false);
    let id = *app.ed.sel.first().unwrap();
    let choose = |app: &mut App, item: &str, time| {
        scopes::click(app, "Timelines", time);
        scopes::click(app, item, time + 0.6);
    };
    choose(&mut app, "Make compound clip", 41.);
    let main = app.ed.p.main_line();
    assert_ne!(main, 0);
    let child = app.ed.p.clip(*app.ed.sel.first().unwrap()).unwrap().media().unwrap();
    assert_eq!(app.ed.p.open, main);
    assert_eq!(app.ed.p.duration(), 90);
    choose(&mut app, "Edit inside", 43.);
    assert_eq!(app.ed.p.open, child);
    assert!(app.ed.sel.is_empty());
    assert!(app.ed.p.clip(id).is_some());
    app.ed.seek(90);
    app.ed.act(Action::AddText);
    frame(&mut app, vec![], 45., false);
    assert_eq!(app.ed.p.duration(), 180);
    choose(&mut app, "Main", 46.);
    assert_eq!(app.ed.p.open, main);
    assert_eq!(app.ed.p.duration(), 180);
    let d = crate::media::tests::dir("compound-menu");
    let file = d.join("nested.rustcut");
    app.ed.p.save(&file).unwrap();
    let loaded = crate::model::Project::load(&file).unwrap();
    assert_eq!(loaded.duration(), 180);
    assert_eq!(loaded.inside(loaded.media(child).unwrap()).unwrap().duration(), 180);
    crate::media::tests::clear(&d);
    choose(&mut app, "New timeline", 48.);
    let other = app.ed.p.open;
    assert_ne!(main, other);
    assert_eq!(app.ed.p.duration(), 0);
    app.ed.undo();
    assert_eq!(app.ed.p.open, main);
    assert_eq!(app.ed.p.duration(), 180);
    app.ed.redo();
    assert_eq!(app.ed.p.open, other);
    choose(&mut app, "Main", 50.);
    app.ed.act(Action::SelectAll);
    choose(&mut app, "Take apart", 52.);
    assert!(app.ed.p.clip(id).is_some());
    assert_eq!(app.ed.p.duration(), 180);
    assert!(app.ed.p.media(child).is_none());
    app.ed.undo();
    assert!(app.ed.p.media(child).is_some());
    choose(&mut app, "Timeline 1", 54.);
    assert_eq!(app.ed.p.open, other);
    choose(&mut app, "Add clip", 56.);
    assert_eq!(app.ed.p.duration(), 180);
    let linked = *app.ed.sel.first().unwrap();
    assert_eq!(app.ed.p.clip(linked).unwrap().media(), Some(child));
    choose(&mut app, "Make independent", 58.);
    let own = app.ed.p.clip(linked).unwrap().media().unwrap();
    assert_ne!(own, child);
    assert_eq!(app.ed.p.uses(child), 1);
    app.ed.undo();
    assert_eq!(app.ed.p.clip(linked).unwrap().media(), Some(child));
}
