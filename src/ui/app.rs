use crate::media::HWACCEL;
use crate::render::{Gpu, Renderer};
use crate::ui::preview::Screen;
use crate::ui::widgets::{self, item};
use crate::ui::workspace::Workspace;
use crate::ui::{
    Action, Drop, Editor, export, files, inspector, keys, mark, mixer, music, preview, prompter, settings, theme, trouble, updating,
};
use crate::update::State;
use eframe::egui::{self, Align2, Color32, RichText, vec2};
use eframe::{egui_wgpu, wgpu};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

struct App {
    ed: Editor,
    screen: Screen,
    space: Workspace,
    title: String,
    /// how many pictures in a row ended in a panic
    broken: u32,
    /// files from another program were over the window
    outside: bool,
    /// looked up at the start, later the running file has moved away
    exe: std::io::Result<PathBuf>,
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
            .with_icon(mark::window_icon())
            .with_inner_size([1440.0, 860.0])
            .with_min_inner_size([900.0, 560.0]),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: egui_wgpu::WgpuConfiguration { wgpu_setup: setup.into(), ..Default::default() },
        ..Default::default()
    };
    let make = move |cc: &eframe::CreationContext| -> Result<Box<dyn eframe::App>, Box<dyn std::error::Error + Send + Sync>> {
        theme::apply(&cc.egui_ctx);
        trouble::watch(&cc.egui_ctx);
        let state = cc.wgpu_render_state.clone().ok_or("no graphics")?;
        let gpu = Gpu { device: state.device.clone(), queue: state.queue.clone(), backend: state.adapter.get_info().backend, name };
        let mut ed = Editor::new(cc.egui_ctx.clone(), Renderer::new(gpu));

        HWACCEL.store(ed.settings.hwaccel, Ordering::Relaxed);
        theme::set_accent(ed.settings.accent);
        let _ = crate::update::set_proxy(&ed.settings.proxy); // the settings say when it is wrong
        cc.egui_ctx.set_zoom_factor(ed.settings.ui_scale.clamp(0.5, 3.0));
        if let Some(parent) = &ed.settings.cache_parent
            && let Err(e) = crate::media::use_cache(parent)
        {
            ed.complain(format!("{e}. Using the default cache folder"));
        }
        let max = ed.settings.cache_gb << 30;
        std::thread::spawn(move || crate::media::clean_cache(max));
        crate::update::clean();
        ed.updated();
        if let Some(path) = open {
            // a project, or a video dropped on the program
            ed.import(vec![path], Some(Drop { row: None, frame: 0 }));
        } else if ed.settings.start_page {
            ed.start_page();
        }
        Ok(Box::new(App {
            ed,
            screen: Screen::new(state),
            space: Workspace::load(),
            title: String::new(),
            broken: 0,
            outside: false,
            exe: std::env::current_exe(),
        }))
    };
    eframe::run_native("rustcut", options, Box::new(make)).map_err(|e| format!("could not open the window: {e}"))
}

/// Where the mouse is in the window and which keys are down, for the time in which nobody says so: while files are dragged in from another program.
/// ponytail: only Windows tells it to whoever asks, elsewhere such files go to the library. winit 0.31 will report it everywhere
fn mouse(ctx: &egui::Context, raw: &egui::RawInput) -> Option<(egui::Pos2, egui::Modifiers)> {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetCursorPos(at: *mut [i32; 2]) -> i32;
            fn GetAsyncKeyState(key: i32) -> i16;
        }
        let mut at = [0; 2];
        let known = unsafe { GetCursorPos(&mut at) } != 0;
        let window = raw.viewports.get(&raw.viewport_id)?.inner_rect?.min;
        let down = |key| unsafe { GetAsyncKeyState(key) } < 0;
        let keys = egui::Modifiers { alt: down(0x12), shift: down(0x10), ..ctx.input(|i| i.modifiers) };
        known.then(|| (egui::pos2(at[0] as f32, at[1] as f32) / ctx.pixels_per_point() - window.to_vec2(), keys))
    }
    #[cfg(not(windows))]
    {
        let _ = (ctx, raw);
        None
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if raw.hovered_files.is_empty() && raw.dropped_files.is_empty() {
            if std::mem::take(&mut self.outside) {
                // nobody tells when a key is let go while the other program has the keyboard
                raw.events.push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
            }
            return;
        }
        if let Some((at, keys)) = mouse(ctx, raw) {
            raw.events.push(egui::Event::ModifiersChanged(keys));
            self.outside = true;
            raw.events.push(egui::Event::PointerMoved(at));
            ctx.request_repaint(); // no other event will come while it moves
        }
    }

    fn on_exit(&mut self) {
        self.ed.stop_transcription();
        self.space.save();
        self.ed.proxies.keep(&[], 0); // stops the ffmpeg that is making one, before an update replaces it
        let ready = match &*self.ed.update.lock().unwrap() {
            State::Ready(r) => Some(r.clone()),
            _ => None,
        };
        if let Some(r) = ready {
            // the window is gone, a problem shows up as the same version again
            self.ed.let_go();
            let done = crate::update::install(&r).is_ok();
            if self.ed.restart
                && done
                && let Ok(exe) = &self.exe
            {
                let _ = std::process::Command::new(exe).args(&self.ed.path).spawn();
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        // a bug in one panel should not take the window and the work with it
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.draw(ui)));
        self.broken = if r.is_err() { self.broken + 1 } else { 0 };
        if let Some(e) = r.err().filter(|_| self.broken > 20) {
            std::panic::resume_unwind(e); // nothing works any more, the project is saved all the time
        }
        trouble::show(&mut self.ed, ui.ctx());
    }
}

impl App {
    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let ed = &mut self.ed;
        ed.renderer.pool.keep = if ed.settings.low_memory { 96 << 20 } else { 512 << 20 };
        ed.tick();
        for a in keys::pressed(&ctx, &ed.settings.keys) {
            ed.act(a);
        }
        ed.dropped = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());

        let starting = ed.starting();
        if ed.fullscreen {
            egui::CentralPanel::no_frame().show(ui, |ui| preview::show(ed, &mut self.screen, ui));
        } else {
            egui::Panel::top("bar").show_separator_line(false).show(ui, |ui| bar(ed, &mut self.space, ui));
            ui.painter().rect_filled(ui.available_rect_before_wrap(), 0.0, theme::BACK);
            ui.add_space(3.0);
            if let Some(p) = ed.show_panel.take() {
                self.space.open(p);
            }
            if starting { files::start_page(ed, ui) } else { self.space.show(ed, &mut self.screen, ui) }
        }
        // the timeline took those that were let go over it
        let dropped = std::mem::take(&mut ed.dropped);
        if !dropped.is_empty() {
            // into an empty project they go straight on the timeline
            let at = (ed.p.end() == 0).then_some(Drop { row: None, frame: 0 });
            ed.import(dropped, at);
        }
        files::show(ed, &ctx);
        super::video_scenes::show(ed, &ctx);
        inspector::attributes::show(ed, &ctx);
        export::show(ed, &ctx);
        mixer::window(ed, &ctx);
        settings::show(ed, &ctx);
        crate::ui::search::show(ed, &ctx);
        crate::ui::review::show(ed, &ctx);
        music::show(ed, &ctx);
        updating::ask(ed, &ctx);
        prompter::window(ed, &ctx);

        for (i, (text, bad, _)) in ed.toasts.iter().enumerate() {
            let id = egui::Id::unique(("toast", i));
            egui::Area::new(id).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -14.0 - 34.0 * i as f32)).order(egui::Order::Tooltip).show(
                &ctx,
                |ui| {
                    egui::Frame::popup(ui.style())
                        .inner_margin(egui::Margin::symmetric(12, 7))
                        .show(ui, |ui| ui.label(RichText::new(text).color(if *bad { theme::BAD } else { theme::TEXT })));
                },
            );
        }
        ed.settle();
        if ed.tried && ed.trial.is_none() {
            ctx.request_repaint(); // the player still shows what was tried on
        }
        ed.renderer.pool.close_unused(std::time::Duration::from_secs(3));

        let file = ed.path.as_ref().and_then(|p| p.file_stem()).map_or("untitled".into(), |s| s.to_string_lossy().into_owned());
        let line = ed.p.media(ed.p.open).filter(|m| m.is_line()).map_or(String::new(), |m| format!(" · {}", m.name));
        let title = format!("{}{file}{line} - rustcut", if ed.path.is_none() && ed.unsaved() { "* " } else { "" });
        // sent once, every command to the window makes it draw again
        if self.title != title {
            self.title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }
}

fn bar(ed: &mut Editor, space: &mut Workspace, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        ui.set_min_height(38.0);
        mark::show(ui);
        ui.scope(|ui| {
            ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().interact_size.y = theme::BAR;
            ui.menu_button("File", |ui| {
                ui.set_min_width(220.0);
                for a in [
                    Action::New,
                    Action::Open,
                    Action::Projects,
                    Action::Save,
                    Action::SaveAs,
                    Action::Import,
                    Action::CopyCard,
                    Action::Export,
                    Action::Settings,
                ] {
                    item(ed, ui, a, true);
                }
                if !ed.files.start.open && ui.button("Collect project and media…").clicked() {
                    ed.files.collecting = true;
                    ui.close();
                }
                ui.menu_button("Recent projects", |ui| {
                    for p in ed.settings.recent.clone() {
                        if ui.button(p.file_stem().unwrap_or_default().to_string_lossy()).on_hover_text(p.display().to_string()).clicked() {
                            ed.open(&p);
                            ui.close();
                        }
                    }
                });
                if ed.has_missing() && ui.button("Find missing files").clicked() {
                    ed.find_missing();
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            if ed.files.start.open {
                return; // nothing to edit yet, and no panels
            }
            ui.menu_button("Edit", |ui| {
                ui.set_min_width(220.0);
                let (undo, redo) = (ed.can_undo(), ed.can_redo());
                item(ed, ui, Action::Undo, undo);
                item(ed, ui, Action::Redo, redo);
                item(ed, ui, Action::ShowHistory, true);
                item(ed, ui, Action::Commands, true);
                item(ed, ui, Action::FindTimeline, true);
                use Action::*;
                for a in [Cut, Copy, Paste, PasteSettings, Duplicate, Delete, RippleDelete] {
                    item(ed, ui, a, true);
                }
                ui.separator();
                ui.menu_button("Select", |ui| {
                    ui.set_min_width(290.0);
                    for a in [SelectAll, SelectAfter, SelectBefore, SelectAfterHere, SelectBeforeHere, SameFile, SameColour, SameEffect] {
                        item(ed, ui, a, true);
                    }
                });
                let marked = ed.p.range.is_some();
                for a in [Lift, Extract] {
                    item(ed, ui, a, marked);
                }
                for a in [CloseGaps, CloseAllGaps] {
                    item(ed, ui, a, true);
                }
                ui.separator();
                for a in [Split, Freeze, Capture, OnOff, Rename, DetachAudio, Group, Ungroup, AddText, AddAdjustment] {
                    item(ed, ui, a, true);
                }
            });
            super::timelines::menu(ed, ui);
            ui.menu_button("Tools", |ui| {
                ui.set_min_width(240.0);
                use Action::*;
                crate::ui::macros::menu(ed, ui);
                if ui.button("Timeline report…").clicked() {
                    ed.report.open = true;
                    ui.close();
                }
                for a in [Record, ShowPrompter, NextTake, SyncSound, FillRoom] {
                    item(ed, ui, a, true);
                }
                ui.separator();
                item(ed, ui, FindScenes, true);
                ui.separator();
                for a in [FindBeats, TapBeat, CutBeats, CutBeats2, CutBeats4, PlaceBeats, PlaceBeats2, PlaceBeats4] {
                    item(ed, ui, a, true);
                }
                ui.separator();
                for a in [FitMusic, ShowTones, ShowLoudness] {
                    item(ed, ui, a, true);
                }
            });
            ui.menu_button("View", |ui| space.menu(ui));
            if ed.macros.active() && ui.button(RichText::new("Finish macro").color(theme::KEY)).clicked() {
                ed.act(Action::RecordMacro);
            }
            ui.add_space(20.0);
            space.pages(ui);
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let page = ed.files.start.open;
            let text = ed.export.progress().map_or("Export".into(), |p| format!("Exporting {:.0}%", (p * 100.0).floor()));
            if !page && ui.add_enabled(ed.p.duration() > 0 || ed.export.running(), widgets::export(&text)).clicked() {
                ed.act(Action::Export);
            }
            if ed.importing > 0 {
                ui.spinner();
            }
            if let State::Ready(r) = &*ed.update.clone().lock().unwrap() {
                let about = format!("rustcut {} is downloaded and goes in by itself when you close rustcut. Click to do it now", r.version);
                if ui.add(widgets::big("Restart to update")).on_hover_text(about).clicked() {
                    ed.restart = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            if let State::Loading(o) = &*ed.update.clone().lock().unwrap() {
                let (part, about) = updating::progress(&o.version, crate::update::progress(o));
                updating::bar(ui, o, 80.0);
                ui.weak(if part < 1.0 { format!("Updating {:.0}%", (part * 100.0).floor()) } else { "Checking".into() })
                    .on_hover_text(about);
            }
            let mut accept = None;
            if let State::Found(o) = &*ed.update.clone().lock().unwrap()
                && ui.add(widgets::big("Update")).on_hover_text(format!("rustcut {} is out", o.version)).clicked()
            {
                accept = Some(o.clone());
            }
            if let Some(o) = accept {
                ed.accept_update(o);
            }
            if !page {
                files::title(ed, ui);
            }
        });
    });
}

#[cfg(test)]
mod tests;
