//! The settings page that tries what this computer can do, and shows the report.
use crate::checkup::{self, Shared, State};
use crate::ui::widgets::{big, main};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align, Layout, RichText, ScrollArea, Ui, vec2};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// What this computer can do, tried for real. Kept while the program runs.
#[derive(Default)]
pub struct Check {
    report: Option<Shared>,
    stop: Arc<AtomicBool>,
}

impl Check {
    pub fn show(&mut self, ed: &mut Editor, ui: &mut Ui) {
        let running = self.report.as_ref().is_some_and(|r| r.lock().unwrap().now.is_some());
        if self.report.is_none() {
            ui.label(t!("Tries every way to read and write videos on your graphics card, plays one and exports one."));
            ui.weak(t!("It takes about a minute and changes nothing. Useful when videos stutter, look wrong or do not export."));
            ui.add_space(8.0);
        }
        ui.horizontal(|ui| {
            if running {
                if ui.add(big("Stop")).clicked() {
                    self.stop.store(true, Ordering::Relaxed);
                }
                ui.spinner();
            } else if ui
                .add(if self.report.is_none() { main(crate::lang::text_in("command", "Start")) } else { big("Try again") })
                .clicked()
            {
                self.start(ed);
            }
            let Some(r) = self.report.as_ref().map(|r| r.lock().unwrap()) else { return };
            if let Some(now) = &r.now {
                ui.weak(t!(now));
            } else {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(12.0);
                    let copy = ui.add(big("Copy report")).on_hover_text(t!("For a bug report. It has no names, files or folders in it"));
                    if copy.clicked() {
                        ui.ctx().copy_text(r.text());
                        ed.say("Copied, paste it where you report the problem");
                    }
                });
            }
        });
        let Some(r) = self.report.as_ref().map(|r| r.lock().unwrap()) else { return };
        ui.add_space(6.0);
        if let Some(s) = r.summary() {
            ui.label(RichText::new(s).font(theme::strong(theme::BODY.size)));
            ui.add_space(4.0);
        }
        let room = (ui.ctx().content_rect().height() * 0.8 - 150.0).clamp(160.0, 390.0);
        ScrollArea::vertical().max_height(room).auto_shrink(false).show(ui, |ui| {
            for (name, lines) in &r.groups {
                ui.label(RichText::new(t!(name)).font(theme::strong(theme::BODY.size)));
                let (away, here): (Vec<_>, Vec<_>) = lines.iter().partition(|l| l.state == State::NotHere);
                for l in here {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(vec2(190.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_min_width(190.0);
                            ui.add(egui::Label::new(&l.what).truncate());
                        });
                        let text = RichText::new(&l.result);
                        let text = if l.state == State::Bad { text.color(theme::BAD) } else { text };
                        let said = ui.add(egui::Label::new(text).wrap());
                        if !l.said.is_empty() {
                            said.on_hover_text(&l.said);
                        }
                    });
                }
                if !away.is_empty() {
                    let all: Vec<_> = away.iter().map(|l| l.what.as_str()).collect();
                    ui.weak(tf!("Not in this computer: {}", all.join("; ")));
                }
                ui.add_space(8.0);
            }
            for a in &r.about {
                ui.weak(a);
            }
        });
    }

    fn start(&mut self, ed: &mut Editor) {
        ed.play(0.0);
        let shared = Shared::default();
        shared.lock().unwrap().now = Some(t!("Starting").into());
        self.stop = Arc::new(AtomicBool::new(false));
        self.report = Some(shared.clone());
        let (gpu, ctx, stop) = (ed.renderer.gpu.clone(), ed.ctx.clone(), self.stop.clone());
        std::thread::spawn(move || {
            let job = std::panic::AssertUnwindSafe(|| checkup::run(&gpu, &shared, &stop, &|| ctx.request_repaint()));
            let _ = std::panic::catch_unwind(job);
            shared.lock().unwrap_or_else(|e| e.into_inner()).now = None;
            ctx.request_repaint();
        });
    }
}
