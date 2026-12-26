use crate::ui::widgets::{big, main, modal};
use crate::ui::{Editor, theme};
use crate::update::{self, Offer, State};
use eframe::egui::{self, RichText, Ui};

/// "There is a new version, do you want it?" Once per version and start, when nothing else is going on.
/// It can be switched off, but a security fix asks anyway.
pub fn ask(ed: &mut Editor, ctx: &egui::Context) {
    let state = ed.update.lock().unwrap().clone();
    if let State::Failed(e) = &state
        && std::mem::take(&mut ed.updating)
    {
        ed.complain(e);
    }
    if let State::Ready(r) = &state
        && ed.restart_after
    {
        return restart(ed, ctx, &r.version);
    }
    let State::Found(offer) = state else { return };
    let open = egui::Id::unique("asking about an update");
    let asking = ctx.data(|d| d.get_temp(open).unwrap_or(false));
    if ed.declined.as_ref() == Some(&offer.version) || (!ed.settings.ask_update && offer.required.is_none()) {
        return;
    }
    if !asking && !ed.idle() {
        // not in the middle of something, look again in a moment
        return ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }
    ctx.data_mut(|d| d.insert_temp(open, true));
    let (mut now, mut later) = (false, false);
    let version = offer.version.clone();
    let tick = egui::Id::unique("never ask about updates");
    let mut never = ctx.data(|d| d.get_temp(tick).unwrap_or(false));
    let r = modal(ctx, "update", 440.0, |ui| {
        let title = if offer.required.is_some() { "Important update" } else { "A new version is out" };
        ui.heading(title);
        ui.weak(format!("rustcut {}, you have {}", offer.version, env!("CARGO_PKG_VERSION")));
        if let Some(why) = &offer.required {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("This one closes a security hole: {why}. Please do not skip it.")).color(theme::KEY));
        }
        if !offer.notes.is_empty() {
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| notes(ui, &offer.notes));
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            now = ui.add(main("Update and restart")).clicked();
            later = ui.add(big("Update when I close it")).clicked();
            if ui.add(big("Not now")).clicked() {
                ui.close();
            }
        });
        ui.weak("It downloads while you work. After a restart your project is open again.");
        if offer.required.is_none() {
            ui.checkbox(&mut never, "Do not ask at every start");
        }
    });
    let yes = now || later;
    if yes {
        ed.accept_update(offer);
        ed.restart_after = now;
    }
    ctx.data_mut(|d| d.insert_temp(tick, never));
    if yes || r.should_close() {
        ed.declined = Some(version);
        ctx.data_mut(|d| d.insert_temp(open, false));
        // only now, the tick alone would make the window vanish
        if never {
            ed.settings.ask_update = false;
            let _ = ed.settings.save();
        }
    }
}

/// They said yes to this already, but may be in the middle of something by now. So wait for a quiet moment and count down.
fn restart(ed: &mut Editor, ctx: &egui::Context, version: &str) {
    const WAIT: f64 = 10.0;
    let id = egui::Id::unique("when to restart");
    let time = ctx.input(|i| i.time);
    let Some(at) = ctx.data(|d| d.get_temp::<f64>(id)) else {
        if ed.idle() {
            ctx.data_mut(|d| d.insert_temp(id, time + WAIT));
        }
        return ctx.request_repaint_after(std::time::Duration::from_millis(500));
    };
    let mut now = time >= at;
    let r = modal(ctx, "restart", 360.0, |ui| {
        ui.heading(format!("rustcut {version} is ready"));
        ui.weak(format!("It restarts in {:.0} seconds and opens your project again.", (at - time).max(0.0).ceil()));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            now |= ui.add(main("Restart now")).clicked();
            if ui.add(big("Later, when I close it")).clicked() {
                ui.close();
            }
        });
    });
    if now || r.should_close() {
        ed.restart_after = false;
        ctx.data_mut(|d| d.remove::<f64>(id));
    }
    if now {
        ed.restart = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(200));
}

/// Release notes are written for GitHub. A line in stars is a heading, a dash begins a point, other signs only disturb.
fn line(l: &str) -> (bool, String) {
    let l = l.trim();
    let title = l.starts_with('#') || l.len() > 4 && l.starts_with("**") && l.ends_with("**");
    let l = l.trim_start_matches('#').trim().replace("**", "").replace('`', "");
    (title, l.strip_prefix("- ").map_or(l.clone(), |p| format!("• {p}")))
}
fn notes(ui: &mut Ui, text: &str) {
    for l in text.lines() {
        match line(l) {
            (_, l) if l.is_empty() => ui.add_space(4.0),
            (true, l) => _ = ui.label(RichText::new(l).font(theme::strong(theme::BODY.size))),
            (false, l) => _ = ui.label(l),
        }
    }
}

/// how far a download is from 0 to 1, and in words
pub fn progress(version: &str, bytes: Option<(u64, u64)>) -> (f32, String) {
    let mb = |b: u64| b as f64 / 1e6;
    match bytes {
        // the signature is checked and the files are unpacked
        Some((got, all)) if got >= all => (1.0, format!("Checking version {version}")),
        Some((got, all)) => (got as f32 / all as f32, format!("Downloading version {version}, {:.1} of {:.1} MB", mb(got), mb(all))),
        None => (0.0, format!("Downloading version {version}")),
    }
}

/// a line that grows while the update comes in
pub fn bar(ui: &mut Ui, o: &Offer, width: f32) {
    let (part, about) = progress(&o.version, update::progress(o));
    let bar = egui::ProgressBar::new(part).desired_width(width).desired_height(6.0).corner_radius(theme::ROUND).fill(theme::TEXT);
    ui.add(bar).on_hover_text(about);
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
}

#[test]
fn progress_in_words() {
    assert_eq!(progress("1.2.0", Some((5_700_000, 22_800_000))), (0.25, "Downloading version 1.2.0, 5.7 of 22.8 MB".into()));
    assert_eq!(progress("1.2.0", Some((10, 10))).1, "Checking version 1.2.0");
    assert_eq!(progress("1.2.0", None).0, 0.0);
}

#[test]
fn notes_without_signs() {
    assert_eq!(line("**New**"), (true, "New".into()));
    assert_eq!(line("## Fixed"), (true, "Fixed".into()));
    assert_eq!(line("- start `rustcut.exe`, **not** the other"), (false, "• start rustcut.exe, not the other".into()));
}
