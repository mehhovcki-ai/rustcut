use super::{config_dir, presets};
use crate::media::{HWACCEL, cache_dir, cache_size, clean_cache};
use crate::ui::{Action, Editor, Settings, export, keys, theme};
use eframe::egui::{self, Align, DragValue, Key, Layout, Modifiers, RichText, TextEdit, Ui, vec2};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, atomic::AtomicBool};

#[derive(Clone, Copy, PartialEq, Default)]
enum Section {
    #[default]
    General,
    Playback,
    Storage,
    Shortcuts,
}

#[derive(Default)]
pub struct View {
    section: Section,
    was_open: bool,
    /// as they are in the file
    saved: Option<Settings>,
    search: String,
    recording: Option<Action>,
    /// this action wants a key that another one has
    conflict: Option<(Action, String, Action)>,
    cache: Arc<AtomicU64>,
    busy: Arc<AtomicBool>,
}

/// The settings window, open while `ed.show_settings` is set.
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let mut v = std::mem::take(&mut ed.settings_view);
    let mut open = ed.show_settings;
    if open && !v.was_open {
        v.saved = Some(ed.settings.clone());
        measure(&v, ctx, None);
    }
    if open {
        let center = ctx.content_rect().center();
        let win = egui::Window::new("Settings").open(&mut open).collapsible(false).resizable(false);
        win.pivot(egui::Align2::CENTER_CENTER).default_pos(center).show(ctx, |ui| {
            ui.set_width(700.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(120.0);
                    for (s, name) in [
                        (Section::General, "General"),
                        (Section::Playback, "Playback"),
                        (Section::Storage, "Storage"),
                        (Section::Shortcuts, "Shortcuts"),
                    ] {
                        let b = egui::Button::selectable(v.section == s, name).min_size(vec2(120.0, 28.0));
                        if ui.add(b).clicked() {
                            v.section = s;
                        }
                    }
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_min_height(430.0);
                    ui.set_width(550.0);
                    match v.section {
                        Section::General => general(ed, ui),
                        Section::Playback => playback(ed, ui),
                        Section::Storage => storage(ed, &v, ui),
                        Section::Shortcuts => shortcuts(ed, &mut v, ui),
                    }
                });
            });
        });
        ed.show_settings = open;
    }
    if !open || v.section != Section::Shortcuts {
        v.recording = None;
        v.conflict = None;
    }
    keys::RECORDING.store(v.recording.is_some(), Ordering::Relaxed);
    // at once, but not with every step of a drag
    let changed = v.saved.as_ref().is_some_and(|s| *s != ed.settings);
    if changed && (!open || !ctx.input(|i| i.pointer.any_down())) {
        let less = v.saved.as_ref().is_some_and(|s| s.cache_gb != ed.settings.cache_gb);
        HWACCEL.store(ed.settings.hwaccel, Ordering::Relaxed);
        ctx.set_zoom_factor(ed.settings.ui_scale);
        if let Err(e) = ed.settings.save() {
            ed.complain(e);
        }
        if less {
            measure(&v, ctx, Some(ed.settings.cache_gb << 30));
        }
        v.saved = Some(ed.settings.clone());
    }
    v.was_open = open;
    ed.settings_view = v;
}

/// count the cache in the background, and clean it down to `max` before
fn measure(v: &View, ctx: &egui::Context, max: Option<u64>) {
    let (size, busy, ctx) = (v.cache.clone(), v.busy.clone(), ctx.clone());
    busy.store(true, Ordering::Relaxed);
    std::thread::spawn(move || {
        if let Some(m) = max {
            clean_cache(m);
        }
        size.store(cache_size(), Ordering::Relaxed);
        busy.store(false, Ordering::Relaxed);
        ctx.request_repaint();
    });
}

fn row(ui: &mut Ui, name: &str, about: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.vertical(|ui| {
            ui.set_width(370.0);
            ui.label(name);
            ui.label(RichText::new(about).color(theme::DIM).small());
        });
        ui.with_layout(Layout::right_to_left(Align::Center), add);
    });
    ui.add_space(8.0);
}

fn pick<T: PartialEq + Copy>(ui: &mut Ui, id: &str, value: &mut T, all: &[(T, &str)]) {
    let name = all.iter().find(|a| a.0 == *value).map_or("Own value", |a| a.1);
    egui::ComboBox::from_id_salt(id).selected_text(name).width(150.0).show_ui(ui, |ui| {
        for (v, name) in all {
            ui.selectable_value(value, *v, *name);
        }
    });
}

fn general(ed: &mut Editor, ui: &mut Ui) {
    let s = &mut ed.settings;
    row(ui, "Size of texts and buttons", "Larger is easier to read, smaller leaves more room for the timeline", |ui| {
        let all = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];
        let names = all.map(|x| format!("{:.0}%", x * 100.0));
        let all: Vec<(f32, &str)> = all.into_iter().zip(names.iter().map(|n| n.as_str())).collect();
        pick(ui, "scale", &mut s.ui_scale, &all);
    });
    row(ui, "Save at the latest after", "Projects save themselves a moment after each change. During long changes, this often", |ui| {
        ui.add(DragValue::new(&mut s.autosave_secs).range(5..=600).suffix(" s"));
    });
    row(ui, "Steps to undo", "More steps need more memory", |ui| {
        ui.add(DragValue::new(&mut s.undo_steps).range(10..=10_000));
    });
    row(ui, "Older versions of projects", "The last 10 versions of every project are kept in case something went wrong", |ui| {
        if ui.button("Show folder").clicked() {
            let dir = config_dir().join("backups");
            let _ = std::fs::create_dir_all(&dir);
            export::open_with_system(&dir);
        }
    });
}

fn playback(ed: &mut Editor, ui: &mut Ui) {
    let s = &mut ed.settings;
    row(ui, "Preview quality", "Lower plays more smoothly on a slow PC. The exported video is not affected", |ui| {
        let all = [(360, "360p, fastest"), (540, "540p"), (720, "720p"), (1080, "1080p"), (1440, "1440p"), (2160, "2160p, sharpest")];
        pick(ui, "preview", &mut s.preview_height, &all);
    });
    row(ui, "Use the graphics card to read videos", "Faster. Switch it off when the picture flickers or shows wrong colours", |ui| {
        ui.checkbox(&mut s.hwaccel, "");
    });
}

fn storage(ed: &mut Editor, v: &View, ui: &mut Ui) {
    ui.label(RichText::new("rustcut keeps the sound of your files ready to play. It makes it again when it is needed.").color(theme::DIM));
    ui.add_space(8.0);
    let busy = v.busy.load(Ordering::Relaxed);
    let size = export::size_name(v.cache.load(Ordering::Relaxed));
    row(ui, "Space used now", "Files of the open project are never deleted", |ui| {
        if ui.add_enabled(!busy, egui::Button::new("Clear")).clicked() {
            measure(v, &ed.ctx, Some(0));
        }
        ui.label(if busy { "counting".into() } else { size });
    });
    row(ui, "Use at most", "What was not used for longest is deleted first", |ui| {
        ui.add(DragValue::new(&mut ed.settings.cache_gb).range(1..=2000).suffix(" GB"));
    });
    row(ui, "Folder", &cache_dir().display().to_string(), |ui| {
        if ui.button("Show folder").clicked() {
            export::open_with_system(&cache_dir());
        }
    });
}

fn shortcuts(ed: &mut Editor, v: &mut View, ui: &mut Ui) {
    let keys = &mut ed.settings.keys;
    ui.horizontal(|ui| {
        ui.add(TextEdit::singleline(&mut v.search).hint_text("Search an action or a key").desired_width(220.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let all = presets::all();
            let now = all.iter().find(|p| p.1 == *keys).map_or("My own", |p| p.0);
            egui::ComboBox::from_id_salt("preset").selected_text(now).width(110.0).show_ui(ui, |ui| {
                for (name, map) in &all {
                    if ui.selectable_label(now == *name, *name).clicked() {
                        *keys = map.clone();
                        v.conflict = None;
                    }
                }
            });
            ui.label("Same keys as in");
        });
    });
    ui.add_space(4.0);

    if let Some(a) = v.recording {
        let (typed, click) = ui.input(|i| {
            let k = i.events.iter().find_map(|e| keys::typed(e, i.modifiers));
            (k, i.pointer.any_pressed())
        });
        match typed {
            // Escape gets out, except where Escape is the key to set
            Some((Modifiers::NONE, Key::Escape)) if a != Action::Deselect => v.recording = None,
            Some((m, k)) => {
                let k = keys::write(m, k);
                match presets::user_of(keys, &k, a) {
                    Some(other) => v.conflict = Some((a, k, other)),
                    None => presets::bind(keys, a, &k),
                }
                v.recording = None;
            }
            None if click => v.recording = None,
            None => {}
        }
    }

    let words = v.search.to_lowercase();
    egui::ScrollArea::vertical().max_height(370.0).auto_shrink(false).show(ui, |ui| {
        let mut any = false;
        for &a in Action::ALL {
            let key = keys::bound(keys, a).to_string();
            let shown = keys::pretty(&key);
            if !a.info().0.to_lowercase().contains(&words) && !shown.to_lowercase().contains(&words) {
                continue;
            }
            any = true;
            ui.horizontal(|ui| {
                ui.label(a.info().0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(12.0);
                    let own = keys.contains_key(&a);
                    let hint = format!("Back to {}", keys::pretty(a.info().1));
                    ui.scope(|ui| {
                        if !own {
                            ui.set_invisible();
                        }
                        if ui.add(egui::Button::new("Reset").small()).on_hover_text(hint).clicked() {
                            match presets::user_of(keys, a.info().1, a) {
                                Some(other) => v.conflict = Some((a, a.info().1.into(), other)),
                                None => presets::bind(keys, a, a.info().1),
                            }
                        }
                    });
                    ui.scope(|ui| {
                        if key.is_empty() {
                            ui.set_invisible();
                        }
                        if ui.add(egui::Button::new("Remove").small()).on_hover_text("Leave this action without a key").clicked() {
                            keys.insert(a, String::new());
                            v.conflict = None;
                        }
                    });
                    let text = if v.recording == Some(a) {
                        let held = keys::held(ui.input(|i| i.modifiers));
                        RichText::new(if held.is_empty() { "Press a key".into() } else { held }).color(theme::KEY)
                    } else if key.is_empty() {
                        RichText::new("no key").color(theme::DIM)
                    } else {
                        RichText::new(shown)
                    };
                    let b = ui.add(egui::Button::new(text).min_size(vec2(130.0, 24.0))).on_hover_text("Click, then press the new key");
                    if b.clicked() {
                        v.recording = Some(a);
                        v.conflict = None;
                        // a focused button would react to the space bar
                        ui.memory_mut(|m| m.surrender_focus(b.id));
                    }
                });
            });
            if let Some((who, k, other)) = v.conflict.clone().filter(|c| c.0 == a) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{} is used by \"{}\".", keys::pretty(&k), other.info().0)).color(theme::KEY));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(12.0);
                        if ui.button("Leave it").clicked() {
                            v.conflict = None;
                        }
                        if ui.button("Use it here").on_hover_text("The other action is left without a key").clicked() {
                            presets::bind(keys, who, &k);
                            v.conflict = None;
                        }
                    });
                });
            }
        }
        if !any {
            ui.label(RichText::new("Nothing found").color(theme::DIM));
        }
    });
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if ui.add_enabled(!keys.is_empty(), egui::Button::new("Reset all")).clicked() {
            keys.clear();
            v.conflict = None;
        }
    });
}
