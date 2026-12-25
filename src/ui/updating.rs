use crate::ui::files::{accent, big};
use crate::ui::{Editor, theme};
use crate::update::State;
use eframe::egui::{self, RichText, vec2};

/// "There is a new version, do you want it?" Once per version and start, when nothing else is going on.
/// It can be switched off, but a security fix asks anyway.
pub fn ask(ed: &mut Editor, ctx: &egui::Context) {
    let state = ed.update.lock().unwrap().clone();
    if let State::Failed(e) = &state
        && std::mem::take(&mut ed.updating)
    {
        ed.complain(e);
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
    let mut yes = false;
    let version = offer.version.clone();
    let tick = egui::Id::unique("never ask about updates");
    let mut never = ctx.data(|d| d.get_temp(tick).unwrap_or(false));
    let r = egui::Modal::new(egui::Id::unique("update")).show(ctx, |ui| {
        ui.set_width(440.0);
        let title = if offer.required.is_some() { "Important update" } else { "A new version is out" };
        ui.label(RichText::new(title).size(17.0));
        ui.label(RichText::new(format!("rustcut {}, you have {}", offer.version, env!("CARGO_PKG_VERSION"))).color(theme::DIM));
        if let Some(why) = &offer.required {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("This one closes a security hole: {why}. Please do not skip it.")).color(theme::KEY));
        }
        if !offer.notes.is_empty() {
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| ui.label(&offer.notes));
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            yes = ui.add(accent("Update").min_size(vec2(120.0, 32.0))).clicked();
            if ui.add(big("Not now").min_size(vec2(100.0, 32.0))).clicked() {
                ui.close();
            }
        });
        ui.label(RichText::new("It downloads while you work and goes in when you close rustcut.").color(theme::DIM));
        if offer.required.is_none() {
            ui.checkbox(&mut never, "Do not ask at every start");
        }
    });
    if yes {
        ed.accept_update(offer);
        ed.say("Downloading the update");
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
