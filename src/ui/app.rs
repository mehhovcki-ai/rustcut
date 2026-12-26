use crate::media::HWACCEL;
use crate::presence::{self, Doing, Now};
use crate::render::{Gpu, Renderer};
#[cfg(target_os = "macos")]
use crate::ui::mac;
use crate::ui::preview::Screen;
use crate::ui::widgets::{self, item};
use crate::ui::workspace::Workspace;
use crate::ui::{
    Action, Drop, Editor, export, files, inspector, keys, mark, mixer, music, preview, prompter, search, settings, speech, theme, trouble,
    tutorial, updating,
};
use crate::update::State;
use eframe::egui::{self, Align2, Color32, RichText, vec2};
use eframe::{egui_wgpu, wgpu};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// tells the rustcut that is started again why it is still the old one
const NOT_UPDATED: &str = "RUSTCUT_NOT_UPDATED";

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
    // before anything can go wrong and has to be told
    crate::lang::speak(&settings::Settings::load().language);
    let first = !settings::Settings::there();
    // find out which driver works before the window depends on it
    let found = Gpu::headless()?;
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = found.backend.into();
    setup.power_preference = wgpu::PowerPreference::HighPerformance;
    setup.device_descriptor = Arc::new(Gpu::wants);
    let name = found.name.clone();
    drop(found);

    // on a Mac the Dock shows the icon of the package
    let icon = if cfg!(target_os = "macos") { Default::default() } else { mark::window_icon() };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("rustcut")
            .with_icon(icon)
            .with_inner_size([1440.0, 860.0])
            .with_min_inner_size([900.0, 560.0]),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: egui_wgpu::WgpuConfiguration { wgpu_setup: setup.into(), ..Default::default() },
        #[cfg(target_os = "macos")]
        event_loop_builder: Some(Box::new(|_| mac::prepare())),
        ..Default::default()
    };
    let make = move |cc: &eframe::CreationContext| -> Result<Box<dyn eframe::App>, Box<dyn std::error::Error + Send + Sync>> {
        theme::apply(&cc.egui_ctx);
        trouble::watch(&cc.egui_ctx);
        let state = cc.wgpu_render_state.clone().ok_or(t!("no graphics"))?;
        let gpu = Gpu { device: state.device.clone(), queue: state.queue.clone(), backend: state.adapter.get_info().backend, name };
        let mut ed = Editor::new(cc.egui_ctx.clone(), Renderer::new(gpu));
        ed.renderer.pool.keep = crate::media::room_for_pictures(crate::media::memory());
        HWACCEL.store(ed.settings.hwaccel, Ordering::Relaxed);
        theme::set_accent(ed.settings.accent);
        let _ = crate::update::set_proxy(&ed.settings.proxy); // the settings say when it is wrong
        cc.egui_ctx.set_zoom_factor(ed.settings.ui_scale.clamp(0.5, 3.0));
        let max = ed.settings.cache_gb << 30;
        std::thread::spawn(move || crate::media::clean_cache(max));
        crate::update::clean();
        ed.updated();
        std::env::var(NOT_UPDATED).into_iter().for_each(|e| ed.complain(e));
        ed.look_for_ffmpeg();
        if let Some(path) = open {
            // a project, or a video dropped on the program
            ed.import(vec![path], Some(Drop { row: None, frame: 0 }));
        } else if ed.settings.start_page {
            ed.start_page();
        }
        ed.tutorial.welcome = first;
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
    eframe::run_native("rustcut", options, Box::new(make)).map_err(|e| tf!("could not open the window: {e}"))
}

/// Where the mouse is in the window and which keys are down, for the time in which nobody says so: while files are dragged in from another program.
/// ponytail: Linux tells it to nobody, there such files go to the library. winit 0.31 will report it everywhere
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
    #[cfg(target_os = "macos")]
    {
        let window = raw.viewports.get(&raw.viewport_id)?.inner_rect?.min;
        mac::mouse(ctx).map(|(at, keys)| (at - window.to_vec2(), keys))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (ctx, raw);
        None
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        #[cfg(target_os = "macos")]
        mac::right_click(&mut raw.events);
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
        crate::update::stop();
        crate::speech::stop();
        crate::media::people_leave();
        self.space.save();
        self.ed.proxies.keep(&[], 0); // stops the ffmpeg that is making one, before an update replaces it
        let ready = match std::mem::take(&mut *self.ed.update.lock().unwrap()) {
            State::Ready(r) => Some(r),
            _ => None,
        };
        if let Some(r) = ready {
            // the window is gone, a problem shows up as the same version again
            self.ed.let_go();
            let failed = crate::update::install(&r).err();
            drop(r);
            if self.ed.restart
                && let Ok(exe) = &self.exe
            {
                #[cfg(target_os = "macos")]
                mac::again(exe, self.ed.path.as_deref());
                #[cfg(not(target_os = "macos"))]
                let _ = std::process::Command::new(exe)
                    .args(&self.ed.path)
                    .env_remove(NOT_UPDATED)
                    .envs(failed.as_ref().map(|e| (NOT_UPDATED, e)))
                    .spawn();
            }
            #[cfg(target_os = "macos")]
            drop(failed);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        #[cfg(debug_assertions)]
        let (begin, pictures) = (std::time::Instant::now(), self.screen.pictures);
        // a bug in one panel should not take the window and the work with it
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.draw(ui)));
        #[cfg(debug_assertions)]
        pace(begin, (self.screen.pictures - pictures) * (1 + self.screen.finished() as u64), ui.ctx());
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
        ed.tick();
        presence::set(ed.settings.discord.then(|| {
            let part = ed.export.progress().map(|p| Doing::Exporting((p * 100.0) as u8));
            Now { doing: part.unwrap_or(self.space.doing()), video: ed.p.fps.secs(ed.p.duration()) }
        }));
        ed.tutorial_keys();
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
            if starting {
                files::start_page(ed, ui)
            } else {
                self.space.show(ed, &mut self.screen, ui)
            }
            tutorial::dim(ed, ui);
        }
        // the timeline took those that were let go over it
        #[cfg_attr(not(target_os = "macos"), expect(unused_mut))]
        let mut dropped = std::mem::take(&mut ed.dropped);
        #[cfg(target_os = "macos")]
        dropped.extend(mac::frame(ed, &ctx));
        if !dropped.is_empty() {
            // into an empty project they go straight on the timeline
            let at = ed.p.only_captions().then_some(Drop { row: None, frame: 0 });
            ed.import(dropped, at);
        }
        files::show(ed, &ctx);
        crate::ui::lines::naming(ed);
        inspector::attributes::show(ed, &ctx);
        export::show(ed, &ctx);
        mixer::window(ed, &ctx);
        settings::show(ed, &ctx);
        search::show(ed, &ctx);
        music::show(ed, &ctx);
        if ed.tutorial.tour.is_none() && !ed.tutorial.welcome {
            updating::ask(ed, &ctx);
        }
        prompter::window(ed, &ctx);
        super::record::screen::badge(ed, &ctx);
        speech::show(ed, &ctx);
        trouble::no_ffmpeg(ed, &ctx);
        tutorial::show(ed, &ctx);

        let mut up = 14.0;
        for (text, bad, at) in &ed.toasts {
            // each has its own, or a new one gets the width of the one that was there before
            let area = egui::Area::new(egui::Id::unique(("toast", at, text))).order(egui::Order::Tooltip).interactable(false);
            let r = area.anchor(Align2::CENTER_BOTTOM, vec2(0.0, -up)).show(&ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::symmetric(12, 7))
                    .show(ui, |ui| ui.label(RichText::new(widgets::seen(text)).color(if *bad { theme::BAD } else { theme::TEXT })));
            });
            up += r.response.rect.height() + 4.0;
        }
        ed.settle();
        if ed.tried && ed.trial.is_none() {
            ctx.request_repaint(); // the player still shows what was tried on
        }
        ed.renderer.pool.close_unused(std::time::Duration::from_secs(3));

        let file = ed.path.as_ref().and_then(|p| p.file_stem()).map_or("untitled".into(), |s| s.to_string_lossy().into_owned());
        let title = tf!("{}{file} - rustcut", if ed.path.is_none() && ed.unsaved() { "* " } else { "" });
        // sent once, every command to the window makes it draw again
        if self.title != title {
            self.title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }
}

/// `RUSTCUT_PACE=file` in a debug build writes down each time the window is drawn: when, for how many ms, with a new picture (2: with
/// all that belongs into it), and who asked for it.
#[cfg(debug_assertions)]
fn pace(begin: std::time::Instant, pictures: u64, ctx: &egui::Context) {
    use std::io::Write;
    static LOG: std::sync::LazyLock<Option<std::fs::File>> =
        std::sync::LazyLock::new(|| std::fs::File::create(std::env::var_os("RUSTCUT_PACE")?).ok());
    if let Some(mut f) = LOG.as_ref() {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64();
        let _ = writeln!(f, "{now:.4} {:.2} {pictures} {:?}", begin.elapsed().as_secs_f64() * 1e3, ctx.repaint_causes());
    }
}

fn help(ed: &mut Editor, ui: &mut egui::Ui) {
    ui.menu_button(t!("Help"), |ui| {
        ui.set_min_width(220.0);
        item(ed, ui, Action::Tutorial, true);
        item(ed, ui, Action::Search, true);
        ui.separator();
        if ui.button(t!("Ask on Discord")).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(tutorial::DISCORD));
        }
    });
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
            ui.menu_button(t!("File"), |ui| {
                ui.set_min_width(220.0);
                for a in [
                    Action::New,
                    Action::Open,
                    Action::Projects,
                    Action::Save,
                    Action::SaveAs,
                    Action::Import,
                    Action::ImportCaptions,
                    Action::Export,
                    Action::Settings,
                ] {
                    item(ed, ui, a, true);
                }
                ui.menu_button(t!("Recent projects"), |ui| {
                    for p in ed.settings.recent.clone() {
                        if ui
                            .button(widgets::seen(&p.file_stem().unwrap_or_default().to_string_lossy()))
                            .on_hover_text(p.display().to_string())
                            .clicked()
                        {
                            ed.open(&p);
                            ui.close();
                        }
                    }
                });
                if ed.has_missing() && ui.button(t!("Find missing files")).clicked() {
                    ed.find_missing();
                }
                ui.separator();
                let key = if cfg!(target_os = "macos") { keys::pretty("Ctrl+Q") } else { String::new() };
                if ui.add(egui::Button::new(t!("Quit")).shortcut_text(RichText::new(key).weak())).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            if ed.files.start.open {
                return help(ed, ui);
            }
            ui.menu_button(t!("Edit"), |ui| {
                widgets::long_menu(ui, |ui| {
                    ui.set_min_width(220.0);
                    let (undo, redo) = (ed.can_undo(), ed.can_redo());
                    item(ed, ui, Action::Undo, undo);
                    item(ed, ui, Action::Redo, redo);
                    item(ed, ui, Action::ShowHistory, true);
                    item(ed, ui, Action::Search, true);
                    use Action::*;
                    for a in [Cut, Copy, Paste, PasteSettings, Duplicate, Delete, RippleDelete] {
                        item(ed, ui, a, ed.can(a));
                    }
                    ui.separator();
                    ui.menu_button(t!("Select"), |ui| {
                        ui.set_min_width(290.0);
                        for a in [SelectAll, SelectAfter, SelectBefore, SelectAfterHere, SelectBeforeHere] {
                            item(ed, ui, a, true);
                        }
                    });
                    ui.menu_button(t!("Gaps and marked range"), |ui| {
                        ui.set_min_width(290.0);
                        for a in [Lift, Extract, CloseGaps, CloseAllGaps] {
                            item(ed, ui, a, ed.can(a));
                        }
                    });
                    ui.menu_button(t!("Add"), |ui| {
                        ui.set_min_width(230.0);
                        for a in [AddText, AddAdjustment, AddCamera] {
                            item(ed, ui, a, true);
                        }
                    });
                    ui.separator();
                    for a in [Split, Freeze, Capture, OnOff, Rename, DetachAudio, Group, Ungroup, Stand3D] {
                        item(ed, ui, a, ed.can(a));
                    }
                    ui.separator();
                    ui.menu_button(t!("Compound clip"), |ui| {
                        ui.set_min_width(330.0);
                        for a in [MakeCompound, OpenCompound, LeaveTimeline, TakeApart, MakeIndependent, NewTimeline] {
                            item(ed, ui, a, ed.can(a));
                        }
                    });
                })
            });
            ui.menu_button(t!("Tools"), |ui| {
                ui.set_min_width(240.0);
                use Action::*;
                for a in [Listen, ShowCaptions, Record, RecordScreen, ShowPrompter, SyncSound, FillRoom, CopyCredits] {
                    item(ed, ui, a, true);
                }
                ui.separator();
                for a in [FindBeats, TapBeat, CutBeats, CutBeats2, CutBeats4, PlaceBeats, PlaceBeats2, PlaceBeats4] {
                    item(ed, ui, a, true);
                }
                ui.separator();
                for a in [FindAlike, CutMarkers, PlaceMarkers] {
                    item(ed, ui, a, true);
                }
                ui.separator();
                for a in [FitMusic, ShowTones, ShowLoudness, ShowScopes] {
                    item(ed, ui, a, true);
                }
            });
            ui.menu_button(t!("View"), |ui| space.menu(ui));
            help(ed, ui);
            ui.add_space(20.0);
            space.pages(ui);
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let page = ed.files.start.open;
            if !page {
                let r = ui.add_enabled(ed.p.duration() > 0 || ed.export.running(), widgets::export(&ed.export.title()));
                tutorial::spot(ui, "export", r.rect);
                if r.clicked() {
                    ed.act(Action::Export);
                }
            }
            if ed.importing > 0 {
                ui.spinner();
            }
            speech::progress(ed, ui);
            let ready = if let State::Ready(r) = &*ed.update.lock().unwrap() { Some(r.version.clone()) } else { None };
            if let Some(version) = ready {
                let about = tf!("rustcut {} is downloaded and goes in by itself when you close rustcut. Click to do it now", version);
                if ui.add(widgets::big("Restart to update")).on_hover_text(about).clicked() {
                    ed.restart_to_update();
                }
            }
            if let State::Loading(o) = &*ed.update.clone().lock().unwrap() {
                let (part, about) = updating::progress(&o.version, crate::update::progress(o));
                updating::bar(ui, o, 80.0);
                ui.weak(if part < 1.0 { tf!("Updating {:.0}%", (part * 100.0).floor()) } else { t!("Checking").into() })
                    .on_hover_text(about);
            }
            let mut accept = None;
            if let State::Found(o) = &*ed.update.clone().lock().unwrap()
                && ui.add(widgets::big("Update")).on_hover_text(tf!("rustcut {} is out", o.version)).clicked()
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
mod walk;
