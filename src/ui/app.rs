use crate::media::HWACCEL;
use crate::model::Project;
use crate::render::{Gpu, Renderer};
use crate::ui::preview::Screen;
use crate::ui::{Action, Drop, Editor, export, inspector, keys, media_bin, preview, settings, theme, timeline, transport};
use eframe::egui::{self, Align2, RichText, vec2};
use eframe::{egui_wgpu, wgpu};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

struct App {
    ed: Editor,
    screen: Screen,
}

/// Open the window. Returns when it is closed.
pub fn start(open: Option<PathBuf>) -> Result<(), String> {
    // find out which driver works before the window depends on it
    let found = Gpu::headless()?;
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = found.backend.into();
    setup.power_preference = wgpu::PowerPreference::HighPerformance;
    setup.device_descriptor = Arc::new(Gpu::wants);
    let name = found.name.clone();
    drop(found);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("rustcut")
            .with_inner_size([1440.0, 860.0])
            .with_min_inner_size([900.0, 560.0]),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: egui_wgpu::WgpuConfiguration { wgpu_setup: setup.into(), ..Default::default() },
        ..Default::default()
    };
    let make = move |cc: &eframe::CreationContext| -> Result<Box<dyn eframe::App>, Box<dyn std::error::Error + Send + Sync>> {
        theme::apply(&cc.egui_ctx);
        let state = cc.wgpu_render_state.clone().ok_or("no graphics")?;
        let gpu = Gpu { device: state.device.clone(), queue: state.queue.clone(), backend: state.adapter.get_info().backend, name };
        let mut ed = Editor::new(cc.egui_ctx.clone(), Renderer::new(gpu));
        ed.renderer.pool.keep = 512 << 20;
        HWACCEL.store(ed.settings.hwaccel, Ordering::Relaxed);
        cc.egui_ctx.set_zoom_factor(ed.settings.ui_scale.clamp(0.5, 3.0));
        let max = ed.settings.cache_gb << 30;
        std::thread::spawn(move || crate::media::clean_cache(max));
        if let Some(path) = open {
            ed.open(&path);
        }
        Ok(Box::new(App { ed, screen: Screen::new(state) }))
    };
    eframe::run_native("rustcut", options, Box::new(make)).map_err(|e| format!("could not open the window: {e}"))
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let ed = &mut self.ed;
        ed.tick();
        for a in keys::pressed(&ctx, &ed.settings.keys) {
            ed.act(a);
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            // into an empty project they go straight on the timeline
            let at = (ed.p.duration() == 0).then_some(Drop { track: None, frame: 0 });
            ed.import(dropped, at);
        }

        if ed.fullscreen {
            egui::CentralPanel::no_frame().show(ui, |ui| preview::show(ed, &mut self.screen, ui));
        } else {
            egui::Panel::top("bar").show(ui, |ui| bar(ed, ui));
            egui::Panel::bottom("timeline")
                .resizable(true)
                .default_size(320.0)
                .size_range(140.0..=700.0)
                .show(ui, |ui| timeline::show(ed, ui));
            egui::Panel::left("bin").resizable(true).default_size(270.0).size_range(180.0..=520.0).show(ui, |ui| media_bin::show(ed, ui));
            egui::Panel::right("inspector")
                .resizable(true)
                .default_size(310.0)
                .size_range(240.0..=520.0)
                .show(ui, |ui| inspector::show(ed, ui));
            egui::CentralPanel::no_frame().show(ui, |ui| {
                egui::Panel::bottom("transport").show(ui, |ui| transport::show(ed, ui));
                preview::show(ed, &mut self.screen, ui);
            });
        }
        export::show(ed, &ctx);
        settings::show(ed, &ctx);

        for (i, (text, bad, _)) in ed.toasts.iter().enumerate() {
            let id = egui::Id::new(("toast", i));
            egui::Area::new(id).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -14.0 - 34.0 * i as f32)).order(egui::Order::Tooltip).show(
                &ctx,
                |ui| {
                    egui::Frame::popup(ui.style())
                        .show(ui, |ui| ui.label(RichText::new(text).color(if *bad { theme::BAD } else { theme::TEXT })));
                },
            );
        }
        ed.settle();
        ed.renderer.pool.close_unused(std::time::Duration::from_secs(3));

        let file = ed.path.as_ref().and_then(|p| p.file_stem()).map_or("untitled".into(), |s| s.to_string_lossy().into_owned());
        let title = format!("{}{file} - rustcut", if ed.unsaved() { "* " } else { "" });
        if ctx.input(|i| i.viewport().title.as_deref() != Some(&title)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }
}

fn bar(ed: &mut Editor, ui: &mut egui::Ui) {
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        let mut run = None;
        let item = |ed: &Editor, ui: &mut egui::Ui, a: Action, on: bool, run: &mut Option<Action>| {
            let (name, _) = a.info();
            if ui.add_enabled(on, egui::Button::new(name).shortcut_text(keys::bound(&ed.settings.keys, a))).clicked() {
                *run = Some(a);
                ui.close();
            }
        };
        ui.menu_button("File", |ui| {
            for a in [Action::New, Action::Open, Action::Save, Action::SaveAs, Action::Import, Action::Export, Action::Settings] {
                item(ed, ui, a, true, &mut run);
            }
            ui.menu_button("Recent projects", |ui| {
                for p in ed.settings.recent.clone() {
                    if ui.button(p.file_stem().unwrap_or_default().to_string_lossy()).on_hover_text(p.display().to_string()).clicked() {
                        ed.open(&p);
                        ui.close();
                    }
                }
            });
        });
        ui.menu_button("Edit", |ui| {
            item(ed, ui, Action::Undo, ed.can_undo(), &mut run);
            item(ed, ui, Action::Redo, ed.can_redo(), &mut run);
            use Action::*;
            for a in [Cut, Copy, Paste, Duplicate, SelectAll, Delete, RippleDelete, Split, Freeze, DetachAudio, Group, Ungroup, AddText] {
                item(ed, ui, a, true, &mut run);
            }
        });
        if let Some(a) = run {
            ed.act(a);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let b = egui::Button::new(RichText::new("Export").color(theme::BACK).strong()).fill(theme::ACCENT);
            if ui.add_enabled(ed.p.duration() > 0, b).clicked() {
                ed.act(Action::Export);
            }
            let p: &Project = &ed.p;
            ui.label(RichText::new(format!("{} x {}, {:.2} fps", p.w, p.h, p.fps.f64())).color(theme::DIM));
            if ed.importing > 0 {
                ui.spinner();
            }
        });
    });
    ui.add_space(2.0);
}
