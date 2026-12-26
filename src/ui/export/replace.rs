use super::{State, begin, size_name};
use crate::export::free_name;
use crate::ui::Editor;
use crate::ui::widgets::{big, main, modal};
use eframe::egui::{self, RichText};
use std::time::SystemTime;

/// There is a file with this name already. Nothing happens to it without a clear yes.
pub fn show(ed: &mut Editor, st: &mut State, ctx: &egui::Context) {
    let Some(set) = &st.ask else { return };
    let name = |p: &std::path::Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let free = free_name(&set.path);
    let old = std::fs::metadata(&set.path).ok();
    let mut go = None;
    let r = modal(ctx, "replace export", 420.0, |ui| {
        ui.heading(format!("Replace {}?", name(&set.path)));
        let age = old.as_ref().and_then(|m| m.modified().ok()).and_then(|t| SystemTime::now().duration_since(t).ok());
        let size = size_name(old.map_or(0, |m| m.len()));
        let old = age.map_or(size.clone(), |a| format!("{size}, from {}", ago(a.as_secs())));
        ui.label(
            RichText::new(format!("There is already a file with this name in this folder: {old}. Replacing it can not be undone.")).weak(),
        );
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if let Some(free) = &free
                && ui.add(main("Keep both")).on_hover_text(format!("Export as {}", name(free))).clicked()
            {
                go = Some((free.clone(), false));
            }
            if ui.add(big("Replace")).clicked() {
                go = Some((set.path.clone(), true));
            }
            if ui.add(big("Cancel")).clicked() {
                ui.close();
            }
        });
    });
    if let Some((path, replace)) = go {
        let set = crate::export::Settings { path, replace, ..st.ask.take().unwrap() };
        // from inside of a compound clip it is still the whole video
        let main = st.main.as_ref().filter(|m| !st.inner && std::sync::Arc::ptr_eq(&m.0, &ed.p));
        let p = main.map_or_else(|| ed.p.clone(), |m| m.1.clone());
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
