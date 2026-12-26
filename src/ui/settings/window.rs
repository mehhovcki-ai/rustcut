use super::{UseProxies, config_dir, presets};
use crate::fetch;
use crate::lang;
use crate::media::{HWACCEL, cache_dir, cache_size, clean_cache};
use crate::ui::widgets::{dropdown, ring, room, scrolls, window};
use crate::ui::{Action, Editor, Settings, export, fetching, keys, theme, updating};
use crate::update::{self, Channel, State};
use eframe::egui::{self, Align, DragValue, Key, Layout, Modifiers, RichText, TextEdit, Ui, vec2};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, atomic::AtomicBool};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Section {
    #[default]
    General,
    Editing,
    Look,
    Playback,
    Storage,
    Updates,
    Shortcuts,
    Check,
}

impl Section {
    const ALL: [(Section, &'static str); 8] = [
        (Section::General, "General"),
        (Section::Editing, "Editing"),
        (Section::Look, "Look"),
        (Section::Playback, "Playback"),
        (Section::Storage, "Storage"),
        (Section::Updates, "Updates and internet"),
        (Section::Shortcuts, "Shortcuts"),
        (Section::Check, "Check this computer"),
    ];
}

/// what the rows of a section are drawn for
#[derive(Clone, Copy, Default)]
struct Find<'a> {
    /// only those with these words, in small letters
    words: &'a str,
    /// draw nothing, write down name and explanation of every row
    list: Option<&'a RefCell<Vec<(String, String)>>>,
    /// the one somebody came for, and whether they came just now
    spot: Option<(&'a str, bool)>,
}

/// Every setting: where it is, its name, and what is said about it.
pub fn all(ed: &mut Editor, ui: &mut Ui) -> Vec<(Section, String, String)> {
    let mut out = vec![];
    let v = View::default();
    let mut ui = ui.new_child(egui::UiBuilder::new().invisible());
    for (section, name) in Section::ALL {
        let list = RefCell::default();
        if !rows(section, ed, &v, Find { list: Some(&list), ..Default::default() }, &mut ui) {
            out.push((section, name.to_string(), "settings".to_string()));
        }
        out.extend(list.into_inner().into_iter().map(|(name, about)| (section, name, about)));
    }
    out
}

/// The rows of a section. The last two have none, they draw themselves.
fn rows(section: Section, ed: &mut Editor, v: &View, find: Find, ui: &mut Ui) -> bool {
    match section {
        Section::General => general(ed, find, ui),
        Section::Editing => editing(ed, find, ui),
        Section::Look => look(ed, find, ui),
        Section::Playback => playback(ed, find, ui),
        Section::Storage => storage(ed, v, find, ui),
        Section::Updates => updates(ed, find, ui),
        Section::Shortcuts | Section::Check => return false,
    }
    true
}

/// how long the setting somebody came for has a line around it
const SPOT: Duration = Duration::from_millis(2500);

/// Open the window at this setting.
pub fn go(ed: &mut Editor, section: Section, name: &str) {
    let v = &mut ed.settings_view;
    (v.section, v.spot) = (section, Some((name.into(), None)));
    v.search.clear();
    ed.show_settings = true;
}

#[derive(Default)]
pub struct View {
    /// see `go`, with the moment it was first seen
    spot: Option<(String, Option<Instant>)>,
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
    check: super::check::Check,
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
        window(ctx, "Settings", "settings", &mut open, 720.0, None, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(140.0);
                    ui.add(TextEdit::singleline(&mut v.search).hint_text(t!("Search")).desired_width(132.0));
                    ui.add_space(6.0);
                    for (s, name) in Section::ALL {
                        let on = v.section == s && v.search.is_empty();
                        let b = egui::Button::selectable(on, t!(name)).min_size(vec2(140.0, theme::BAR));
                        if ui.add(b).clicked() {
                            v.section = s;
                            v.search.clear();
                        }
                    }
                });
                // as high as the list beside it: a separator takes all there is, and by a hair more the window would scroll too
                let high = room(ctx) - 12.0;
                let line = ui.allocate_exact_size(vec2(6.0, high), egui::Sense::hover()).0;
                ui.painter().vline(line.center().x, line.y_range(), ui.visuals().widgets.noninteractive.bg_stroke);
                // the sections stay where they are
                scrolls(ui, "section", high, |ui| {
                    ui.set_min_height(430.0);
                    ui.set_width(ui.available_width().min(550.0));
                    let words = lang::low(v.search.trim());
                    if !words.is_empty() {
                        // everything that fits, wherever it is
                        let find = Find { words: &words, ..Default::default() };
                        for (s, _) in Section::ALL {
                            rows(s, ed, &v, find, ui);
                        }
                        shortcuts(ed, &mut v, &words, ui);
                        return;
                    }
                    let first = v.spot.as_ref().is_some_and(|s| s.1.is_none());
                    if let Some((_, seen)) = &mut v.spot {
                        seen.get_or_insert(Instant::now());
                        ui.ctx().request_repaint_after(SPOT);
                    }
                    v.spot = v.spot.take().filter(|s| s.1.is_some_and(|t| t.elapsed() < SPOT));
                    let find = Find { spot: v.spot.as_ref().map(|s| (s.0.as_str(), first)), ..Default::default() };
                    match v.section {
                        Section::Shortcuts => shortcuts(ed, &mut v, "", ui),
                        Section::Check => v.check.show(ed, ui),
                        s => _ = rows(s, ed, &v, find, ui),
                    }
                });
            });
        });
        ed.show_settings = open;
    }
    if !open {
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
        theme::set_accent(ed.settings.accent);
        let _ = update::set_proxy(&ed.settings.proxy);
        if v.saved.as_ref().is_some_and(|s| s.language != ed.settings.language) {
            ed.speak();
        }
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

/// The name over rows that belong together. A search shows only what it found.
fn group(ui: &mut Ui, find: Find, name: &str) {
    if find.list.is_some() || !find.words.is_empty() {
        return;
    }
    if ui.cursor().top() > ui.min_rect().top() + 1.0 {
        ui.add_space(10.0);
    }
    ui.label(RichText::new(t!(name)).font(theme::strong(15.0)));
    let line = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover()).0;
    ui.painter().hline(line.x_range(), line.center().y, ui.visuals().widgets.noninteractive.bg_stroke);
    ui.add_space(6.0);
}

/// One setting, left out when it does not fit the search
fn row(ui: &mut Ui, find: Find, name: &str, about: &str, add: impl FnOnce(&mut Ui)) {
    if let Some(list) = find.list {
        return list.borrow_mut().push((name.into(), about.into()));
    }
    if !lang::both(name).contains(find.words) && !lang::both(about).contains(find.words) {
        return;
    }
    let top = ui.cursor().top();
    // what there is to set comes first, the words get the room that is left
    let words = |ui: &mut Ui| {
        ui.vertical(|ui| {
            ui.set_max_width(ui.available_width().min(370.0));
            ui.label(t!(name));
            ui.weak(t!(about));
        })
    };
    egui::Sides::new().height(theme::BAR).spacing(16.0).shrink_left().wrap_mode(egui::TextWrapMode::Wrap).show(ui, words, add);
    if let Some((_, first)) = find.spot.filter(|s| s.0 == name) {
        let rect = egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top() - ui.spacing().item_spacing.y)
            .expand2(vec2(4.0, 3.0));
        ring(ui.painter(), rect, true);
        if first {
            ui.scroll_to_rect(rect, Some(Align::Center));
        }
    }
    ui.add_space(8.0);
}

fn pick<T: PartialEq + Copy>(ui: &mut Ui, id: &str, value: &mut T, all: &[(T, &str)]) {
    let name = all.iter().find(|a| a.0 == *value).map_or(t!("Own value"), |a| a.1);
    dropdown(id, 150.0, t!(name)).show_ui(ui, |ui| {
        for (v, name) in all {
            ui.selectable_value(value, *v, t!(name));
        }
    });
}

fn general(ed: &mut Editor, find: Find, ui: &mut Ui) {
    let s = &mut ed.settings;
    row(ui, find, "Language", "Of the program. Your projects and files stay as they are", |ui| {
        let mut all = vec![(0, t!("As the system"))];
        all.extend(lang::ALL.iter().enumerate().map(|(i, l)| (i + 1, l.name)));
        let was = lang::ALL.iter().position(|l| l.code == s.language).map_or(0, |i| i + 1);
        let mut now = was;
        // each in its own words, so everybody finds back from a language they can not read
        dropdown("language", 150.0, all[was].1).show_ui(ui, |ui| {
            for (i, name) in &all {
                ui.selectable_value(&mut now, *i, *name);
            }
        });
        if now != was {
            s.language = now.checked_sub(1).map_or("", |i| lang::ALL[i].code).into();
        }
    });
    row(
        ui,
        find,
        "Begin with the last projects",
        "When you open rustcut, choose what to go on with. Off: it opens an empty project",
        |ui| {
            ui.checkbox(&mut s.start_page, "");
        },
    );
    let about = t!("Your profile there says what you do, how long the video is, and since when. Never a name or a picture of it");
    row(ui, find, "Show rustcut in Discord", about, |ui| {
        ui.checkbox(&mut s.discord, "");
    });
}

fn editing(ed: &mut Editor, find: Find, ui: &mut Ui) {
    let s = &mut ed.settings;
    group(ui, find, "Library and timeline");
    row(
        ui,
        find,
        "One click adds from the library",
        "Effects, texts, shapes, transitions and all other cards. Off: a click only selects one, a double click or its + adds it",
        |ui| {
            ui.checkbox(&mut s.one_click, "");
        },
    );
    row(ui, find, "Remove tracks that become empty", "When their last clip is moved away or deleted. Tracks you add yourself stay", |ui| {
        ui.checkbox(&mut s.drop_empty_tracks, "");
    });
    group(ui, find, "Saving and undo");
    row(
        ui,
        find,
        "Save at least every",
        "Every change is saved at once. While you keep dragging something, it is saved this often",
        |ui| {
            ui.add(DragValue::new(&mut s.autosave_secs).range(1..=600).suffix(t!(" s")));
        },
    );
    row(ui, find, "Steps to undo", "More steps need more memory", |ui| {
        ui.add(DragValue::new(&mut s.undo_steps).range(10..=10_000));
    });
    row(ui, find, "Older versions of projects", "The last 10 versions of every project are kept in case something went wrong", |ui| {
        if ui.button(t!("Show folder")).clicked() {
            let dir = config_dir().join("backups");
            let _ = std::fs::create_dir_all(&dir);
            export::open_with_system(&dir);
        }
    });
}

fn updates(ed: &mut Editor, find: Find, ui: &mut Ui) {
    group(ui, find, "Updates");
    let state = ed.update.lock().unwrap().clone();
    let about = match &state {
        State::Idle => tf!("This is version {}", env!("CARGO_PKG_VERSION")),
        State::Looking => t!("Looking for a new version").into(),
        State::Newest => tf!("Version {} is the newest", env!("CARGO_PKG_VERSION")),
        State::Ready(r) => tf!("Version {} is ready and goes in when you close rustcut", r.version),
        State::Found(o) => tf!("Version {} is out", o.version),
        State::Loading(o) => updating::progress(&o.version, crate::update::progress(o)).1,
        State::Failed(e) => e.clone(),
    };
    row(ui, find, "Version", &about, |ui| match state {
        State::Found(o) => {
            if ui.button(t!("Update")).clicked() {
                ed.accept_update(o);
            }
        }
        State::Looking => _ = ui.spinner(),
        State::Loading(o) => updating::bar(ui, &o, 150.0),
        State::Ready(_) => {}
        _ => {
            if ui.button(t!("Look for updates")).clicked() {
                ed.look_for_update(false);
            }
        }
    });
    let mut channel = ed.channel();
    row(ui, find, "Update channel", channel.about(), |ui| pick(ui, "channel", &mut channel, &Channel::ALL));
    if channel != ed.channel() {
        ed.settings.channel = Some(channel);
        // what was found may not be on the new one
        ed.declined = None;
        ed.look_for_update(false);
    }
    row(ui, find, "Ask about updates", "When there is a new version. Important security fixes are always announced", |ui| {
        ui.checkbox(&mut ed.settings.ask_update, "");
    });
    row(ui, find, "Keep looking for updates", "While rustcut is open. Off: only when it starts", |ui| {
        let s = &mut ed.settings;
        ui.add_enabled(s.poll_update, DragValue::new(&mut s.poll_minutes).range(5..=1440).prefix(t!("every ")).suffix(t!(" min")));
        ui.checkbox(&mut s.poll_update, "");
    });
    group(ui, find, "Internet");
    let wrong = update::proxy(&ed.settings.proxy).err();
    let hint = wrong.unwrap_or(
        t!("For updates, models and Freesound, when their address is slow or blocked for you. Empty: as your system is set up").into(),
    );
    row(ui, find, "Proxy for downloads", &hint, |ui| {
        ui.add(TextEdit::singleline(&mut ed.settings.proxy).hint_text("socks5://127.0.0.1:1080").desired_width(190.0));
    });
    row(
        ui,
        find,
        "Freesound key",
        "To search sounds in the library, under Sound. You get one for free at freesound.org/apiv2/apply",
        |ui| {
            ui.add(TextEdit::singleline(&mut ed.settings.freesound_key).password(true).hint_text(t!("Paste the key")).desired_width(190.0));
        },
    );
}

fn look(ed: &mut Editor, find: Find, ui: &mut Ui) {
    let s = &mut ed.settings;
    row(ui, find, "Size of texts and buttons", "Larger is easier to read, smaller leaves more room for the timeline", |ui| {
        let all = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];
        let names = all.map(|x| format!("{:.0}%", x * 100.0));
        let all: Vec<(f32, &str)> = all.into_iter().zip(names.iter().map(|n| n.as_str())).collect();
        pick(ui, "scale", &mut s.ui_scale, &all);
    });
    row(ui, find, "Accent colour", "Playhead, selection and the export button. Dark colours are made lighter so they show", |ui| {
        ui.color_edit_button_srgb(&mut s.accent).on_hover_text(t!("Any other colour"));
        for (c, name) in theme::ACCENTS.iter().rev() {
            let (rect, r) = ui.allocate_exact_size(vec2(18.0, theme::BAR), egui::Sense::click());
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, s.accent == *c, t!(name)));
            ui.painter().circle_filled(rect.center(), 6.0, theme::rgb(*c));
            if s.accent == *c || r.hovered() || r.has_focus() {
                ui.painter().circle_stroke(rect.center(), 8.0, egui::Stroke::new(1.5, theme::TEXT));
            }
            if r.on_hover_text(t!(name)).clicked() {
                s.accent = *c;
            }
        }
    });
    row(
        ui,
        find,
        "Pages and panels",
        "Right click a page at the top to rename, copy, move or remove it. View > Arrange panels lets you drag every panel",
        |_| {},
    );
}

fn playback(ed: &mut Editor, find: Find, ui: &mut Ui) {
    let s = &mut ed.settings;
    group(ui, find, "Player");
    row(ui, find, "Preview quality", "Lower plays more smoothly on a slow PC. The exported video is not affected", |ui| {
        let all =
            [(360, t!("360p, fastest")), (540, "540p"), (720, "720p"), (1080, "1080p"), (1440, "1440p"), (2160, t!("2160p, sharpest"))];
        pick(ui, "preview", &mut s.preview_height, &all);
    });
    row(ui, find, "Smooth before sharp", "Playing gets less sharp when your computer can not keep up, until you stop", |ui| {
        ui.checkbox(&mut s.smooth, "");
    });
    row(ui, find, "Sound while moving the playhead", "A short piece wherever it gets to, silence as soon as it rests", |ui| {
        ui.checkbox(&mut s.scrub_sound, "");
    });
    group(ui, find, "Reading videos");
    row(ui, find, "Proxies", "Small copies of your videos, so moving through them is instant. Exports never use them", |ui| {
        let all = [(UseProxies::Auto, t!("Automatic")), (UseProxies::Always, t!("Always play them")), (UseProxies::Never, t!("Off"))];
        pick(ui, "proxies", &mut s.proxies, &all);
    });
    row(ui, find, "Use the graphics card to read videos", "Faster. Switch it off when the picture flickers or shows wrong colours", |ui| {
        ui.checkbox(&mut s.hwaccel, "");
    });
}

fn storage(ed: &mut Editor, v: &View, find: Find, ui: &mut Ui) {
    group(ui, find, "Cache");
    if find.words.is_empty() && find.list.is_none() {
        let about =
            t!("rustcut keeps the sound of your files and small copies of your videos ready. It makes them again when they are needed.");
        ui.weak(about);
        ui.add_space(8.0);
    }
    let busy = v.busy.load(Ordering::Relaxed);
    let size = export::size_name(v.cache.load(Ordering::Relaxed));
    row(ui, find, "Space used now", "Files of the open project are never deleted", |ui| {
        if ui.add_enabled(!busy, egui::Button::new(t!("Clear"))).clicked() {
            measure(v, &ed.ctx, Some(0));
        }
        ui.label(if busy { t!("counting").into() } else { size });
    });
    row(ui, find, "Use at most", "What was not used for longest is deleted first", |ui| {
        ui.add(DragValue::new(&mut ed.settings.cache_gb).range(1..=2000).suffix(t!(" GB")));
    });
    row(ui, find, "Folder", &cache_dir().display().to_string(), |ui| {
        if ui.button(t!("Show folder")).clicked() {
            export::open_with_system(&cache_dir());
        }
    });
    let here: Vec<_> = fetch::ALL.iter().filter(|i| i.state() != fetch::State::Absent).collect();
    let about = if here.is_empty() {
        t!("Some tools need a large file. They fetch it when you say so, none is here yet")
    } else {
        t!("Large files that tools have fetched. Deleting one only means that it has to be fetched again")
    };
    group(ui, find, "Fetched files");
    row(ui, find, "Models", about, |ui| {
        if ui.button(t!("Show folder")).clicked() {
            export::open_with_system(&fetch::folder());
        }
    });
    for i in here {
        row(ui, find, i.name, i.about, |ui| fetching::manage(ed, ui, i));
    }
}

/// Where a group in the list of shortcuts begins, in the order of `Action::ALL`
pub(super) const GROUPS: [(Action, &str); 9] = [
    (Action::New, "File"),
    (Action::Undo, "Edit"),
    (Action::Split, "Clips"),
    (Action::Play, "Playing"),
    (Action::Marker, "Markers and range"),
    (Action::ZoomIn, "Timeline"),
    (Action::Fullscreen, "Player"),
    (Action::Record, "Recording, music and beat"),
    (Action::ShowTones, "Panels and tools"),
];

fn shortcuts(ed: &mut Editor, v: &mut View, words: &str, ui: &mut Ui) {
    let keys = &mut ed.settings.keys;
    let fits = |a: Action, keys: &std::collections::BTreeMap<Action, String>| {
        lang::both(a.info().0).contains(words) || keys::typed_out(keys::bound(keys, a)).to_lowercase().contains(words)
    };
    if words.is_empty() {
        ui.horizontal(|ui| {
            ui.label(t!("Same keys as in"));
            let all = presets::all();
            let now = all.iter().find(|p| p.1 == *keys).map_or(t!("My own"), |p| p.0);
            dropdown("preset", 130.0, now).show_ui(ui, |ui| {
                for (name, map) in &all {
                    if ui.selectable_label(now == *name, *name).clicked() {
                        *keys = map.clone();
                        v.conflict = None;
                    }
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(12.0);
                if ui.add_enabled(!keys.is_empty(), egui::Button::new(t!("Reset all"))).clicked() {
                    keys.clear();
                    v.conflict = None;
                }
            });
        });
    } else if !Action::ALL.iter().any(|&a| fits(a, keys)) {
        return;
    } else {
        ui.weak(t!("Shortcuts"));
    }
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

    // to the lower edge of the window, under other things that were found it is a list among them
    let high = if words.is_empty() { (ui.clip_rect().bottom() - ui.cursor().top() - 4.0).max(200.0) } else { 390.0 };
    egui::ScrollArea::vertical().max_height(high).auto_shrink(false).show(ui, |ui| {
        for &a in Action::ALL {
            if let Some((_, name)) = GROUPS.iter().find(|g| g.0 == a) {
                group(ui, Find { words, ..Default::default() }, name);
            }
            let key = keys::bound(keys, a).to_string();
            let shown = keys::pretty(&key);
            if !fits(a, keys) {
                continue;
            }
            let line = egui::Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 26.0));
            let near = ui.rect_contains_pointer(line);
            ui.horizontal(|ui| {
                ui.set_min_height(26.0);
                ui.label(a.name());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(12.0);
                    let own = keys.contains_key(&a);
                    let hint = tf!("Back to {}", keys::pretty(a.info().1));
                    ui.scope(|ui| {
                        if !own {
                            ui.set_invisible();
                        }
                        if ui.add(egui::Button::new(t!("Reset")).small()).on_hover_text(hint).clicked() {
                            match presets::user_of(keys, a.info().1, a) {
                                Some(other) => v.conflict = Some((a, a.info().1.into(), other)),
                                None => presets::bind(keys, a, a.info().1),
                            }
                        }
                    });
                    ui.scope(|ui| {
                        if key.is_empty() || !near {
                            ui.set_invisible();
                        }
                        if ui.add(egui::Button::new(t!("Remove")).small()).on_hover_text(t!("Leave this action without a key")).clicked() {
                            keys.insert(a, String::new());
                            v.conflict = None;
                        }
                    });
                    let text = if v.recording == Some(a) {
                        let held = keys::held(ui.input(|i| i.modifiers));
                        RichText::new(if held.is_empty() { t!("Press a key").into() } else { held }).color(theme::KEY)
                    } else if key.is_empty() {
                        RichText::new(t!("no key")).weak()
                    } else {
                        RichText::new(shown)
                    };
                    let b = ui
                        .add(egui::Button::new(text).min_size(vec2(130.0, theme::ROW)))
                        .on_hover_text(t!("Click, then press the new key"));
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
                    ui.label(RichText::new(tf!("{} is used by \"{}\".", keys::pretty(&k), other.name())).color(theme::KEY));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(12.0);
                        if ui.button(t!("Leave it")).clicked() {
                            v.conflict = None;
                        }
                        if ui.button(t!("Use it here")).on_hover_text(t!("The other action is left without a key")).clicked() {
                            presets::bind(keys, who, &k);
                            v.conflict = None;
                        }
                    });
                });
            }
        }
    });
}
