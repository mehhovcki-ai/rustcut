use super::{State, begin, size_name};
use crate::export::free_name;
use crate::ui::files::{accent, big};
use crate::ui::{Editor, theme};
use eframe::egui::{self, RichText, vec2};
use std::time::SystemTime;

/// There is a file with this name already. Nothing happens to it without a clear yes.
pub fn show(ed: &mut Editor, st: &mut State, ctx: &egui::Context) {
    let Some(set) = &st.ask else { return };
    let name = |p: &std::path::Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let free = free_name(&set.path);
    let old = std::fs::metadata(&set.path).ok();
    let mut go = None;
    let r = egui::Modal::new(egui::Id::unique("replace export")).show(ctx, |ui| {
        ui.set_width(420.0);
        ui.label(RichText::new(format!("Replace {}?", name(&set.path))).size(17.0));
        let age = old.as_ref().and_then(|m| m.modified().ok()).and_then(|t| SystemTime::now().duration_since(t).ok());
        let size = size_name(old.map_or(0, |m| m.len()));
        let old = age.map_or(size.clone(), |a| format!("{size}, from {}", ago(a.as_secs())));
        ui.label(
            RichText::new(format!("There is already a file with this name in this folder: {old}. Replacing it can not be undone."))
                .color(theme::DIM),
        );
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if let Some(free) = &free
                && ui.add(accent("Keep both").min_size(vec2(120.0, 32.0))).on_hover_text(format!("Export as {}", name(free))).clicked()
            {
                go = Some((free.clone(), false));
            }
            if ui.add(big("Replace").min_size(vec2(100.0, 32.0))).clicked() {
                go = Some((set.path.clone(), true));
            }
            if ui.add(big("Cancel").min_size(vec2(100.0, 32.0))).clicked() {
                ui.close();
            }
        });
    });
    if let Some((path, replace)) = go {
        let set = crate::export::Settings { path, replace, ..st.ask.take().unwrap() };
        let p = ed.p.clone();
        begin(ed, st, &p, set);
    } else if r.should_close() {
        st.ask = None;
    }
}

fn ago(secs: u64) -> String {
    let (n, what) = match secs {
        0..60 => return "just now".into(),
        60..3600 => (secs / 60, "minute"),
        3600..86400 => (secs / 3600, "hour"),
        _ => (secs / 86400, "day"),
    };
    format!("{n} {what}{} ago", if n == 1 { "" } else { "s" })
}

#[test]
fn ages_in_words() {
    assert_eq!([5, 60, 7300, 200000].map(ago), ["just now", "1 minute ago", "2 hours ago", "2 days ago"]);
}
