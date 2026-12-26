//! Goes through the whole window in Russian without a screen, reads every text that is drawn, and says which are still
//! English and which do not fit. `cargo test everything_in_russian -- --ignored --nocapture` also puts the mouse everywhere.
use super::*;
use crate::media::tests::{clear, dir, make};
use crate::model::*;
use crate::ui::workspace::Panel;
use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Shape, pos2};
use std::collections::{BTreeMap, BTreeSet};

mod details_tests;
mod tutorial_tests;
mod typing_tests;

struct Walk {
    app: App,
    ctx: egui::Context,
    size: egui::Vec2,
    time: f64,
    mouse: Pos2,
    cursor: egui::CursorIcon,
    /// what stood in the last picture, where, and what part of the window that is in
    now: Vec<(String, Rect, Rect)>,
    place: String,
    english: BTreeMap<String, String>,
    cut: BTreeMap<String, String>,
    /// all there was to read
    seen: BTreeSet<String>,
    /// what microphones and the like are called on this computer, nobody translates that
    devices: Vec<String>,
}

/// Latin words that are not the same in every language. `known` are those, names of keys and what the project has.
fn foreign(text: &str, known: &BTreeSet<&str>) -> bool {
    let signs = |c: char| !(c.is_alphanumeric() || "-./_+".contains(c));
    let text = &text.replace("RGB-", "").replace("libx264", "");
    // folders, on Windows they begin with a letter and on a server with two strokes
    if text.starts_with(['/', '~']) || text.starts_with(r"\\") || text.get(1..3) == Some(r":\") {
        return false;
    }
    text.split(signs)
        .flat_map(|w| if known.contains(w) { vec![] } else { w.split(['+', '/', '_', '.']).collect() })
        .map(|w| w.trim_matches(['.', '-']))
        .any(|w| {
            w.chars().filter(|c| c.is_ascii_alphabetic()).count() > 1 && !known.contains(w) && !w.starts_with(|c: char| c.is_ascii_digit())
        })
}

/// At once, because all of it takes long. Shown with --nocapture.
fn tell(what: &str, text: &str, place: &str, all: &mut BTreeMap<String, String>) {
    if all.insert(text.into(), place.into()).is_none() {
        println!("{what}: {text:?}, {place}");
    }
}

impl Walk {
    fn new(p: Project, size: egui::Vec2) -> Walk {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        ctx.all_styles_mut(|s| (s.interaction.tooltip_delay, s.interaction.show_tooltips_only_when_still) = (0.0, false));
        let gpu = Gpu::headless().unwrap();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let setup = egui_wgpu::WgpuSetupCreateNew {
            device_descriptor: Arc::new(Gpu::wants),
            ..egui_wgpu::WgpuSetupCreateNew::without_display_handle()
        };
        let config = egui_wgpu::WgpuConfiguration { wgpu_setup: setup.into(), ..Default::default() };
        let state = pollster::block_on(egui_wgpu::RenderState::create(&config, &instance, None, Default::default())).unwrap();
        let gpu = Gpu { device: state.device.clone(), queue: state.queue.clone(), ..gpu };
        let mut ed = Editor::new(ctx.clone(), Renderer::new(gpu));
        ed.settings = Default::default();
        ed.settings.language = "ru".into();
        ed.speak();
        ed.replace_project(p, None);
        let app = App {
            ed,
            screen: Screen::new(state),
            space: Workspace::default(),
            title: String::new(),
            broken: 0,
            outside: false,
            exe: std::env::current_exe(),
        };
        let mut w = Walk {
            app,
            ctx,
            size,
            time: 0.0,
            mouse: Pos2::ZERO,
            cursor: Default::default(),
            now: vec![],
            place: String::new(),
            english: BTreeMap::new(),
            cut: BTreeMap::new(),
            seen: BTreeSet::new(),
            devices: crate::audio::mics().into_iter().map(|m| m.name).filter(|n| !n.trim().is_empty()).collect(),
        };
        w.look("start");
        // drafts of programs that were killed on this machine are offered in a window over everything
        w.key(Key::Escape);
        w
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| app.draw(ui));
        out.textures_delta.clear();
        self.cursor = out.platform_output.cursor_icon;
        self.now.clear();
        for s in &out.shapes {
            self.read(&s.shape, s.clip_rect);
        }
        // two texts of one place that lie on each other
        for (i, (a, at, clip)) in self.now.iter().enumerate() {
            for (b, _, _) in self.now[i + 1..].iter().filter(|b| b.2 == *clip && b.1.shrink2(vec2(2.0, 4.0)).intersects(*at)) {
                tell("lies on each other", &format!("{a} / {b}"), &self.place, &mut self.cut);
            }
        }
    }
    fn read(&mut self, s: &Shape, clip: Rect) {
        match s {
            Shape::Vec(all) => all.iter().for_each(|s| self.read(s, clip)),
            Shape::Text(t) => {
                let (text, rect) = (t.galley.text().to_string(), t.visual_bounding_rect());
                if !clip.intersects(rect) || text.trim().is_empty() {
                    return;
                }
                let known: BTreeSet<&str> = include_str!("../../../lang/same.txt").split_whitespace().chain(OURS).collect();
                let device = self.devices.iter().any(|d| text.contains(d));
                // what others have said is looked for last, that takes long
                if crate::lang::now().code == "ru"
                    && foreign(&text, &known)
                    && !device
                    && foreign(&crate::lang::without_others(&text), &known)
                {
                    tell("still English", &text, &self.place, &mut self.english);
                }
                // dots at the end, or an edge through the letters of a text that is not in a list one can scroll
                let edge = rect.left() < clip.left() - 2.0 || rect.right() > clip.right() + 2.0;
                // clips and rulers are cut by the window, not by a lack of room
                let lane = self.place == "start" || text.contains("фильм") || !text.contains(char::is_alphabetic);
                if (t.galley.elided || edge) && !lane {
                    let why = if t.galley.elided { "dots" } else { "edge" };
                    let place = format!("{why}, {:.0} wide, {}", clip.width().min(rect.width()), self.place);
                    tell("does not fit", &text, &place, &mut self.cut);
                }
                self.seen.insert(text.clone());
                self.now.push((text, rect, clip));
            }
            _ => {}
        }
    }
    /// a few pictures, until everything has its size
    fn look(&mut self, place: &str) {
        self.place = place.into();
        (0..3).for_each(|_| self.frame(vec![]));
    }
    fn go(&mut self, to: Pos2) {
        self.mouse = to;
        self.frame(vec![Event::PointerMoved(to)]);
    }
    fn click_at(&mut self, at: Pos2, button: PointerButton) {
        self.go(at);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE }]);
        }
        self.frame(vec![]);
    }
    fn find(&self, text: &str) -> Option<Pos2> {
        self.now.iter().find(|n| n.0 == text).map(|n| n.1.center())
    }
    /// on the first text that says this
    fn click(&mut self, text: &str) {
        let at = self.find(text).unwrap_or_else(|| panic!("{}: there is no {text}: {:?}", self.place, self.now));
        self.click_at(at, PointerButton::Primary);
    }
    /// what is folded away
    fn click_rows(&mut self, text: &str) {
        for at in self.now.iter().filter(|n| n.0 == text).map(|n| n.1.center()).collect::<Vec<_>>() {
            self.click_at(at, PointerButton::Primary);
        }
    }
    fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }]);
        }
        self.frame(vec![]);
    }
    /// the mouse over everything, for what is said about it
    fn sweep(&mut self, area: Rect, step: f32) {
        let (mut y, was) = (area.top() + 4.0, self.place.clone());
        self.place += ", hint";
        while y < area.bottom() {
            let mut x = area.left() + 4.0;
            while x < area.right() {
                self.go(pos2(x, y));
                x += step;
            }
            y += step;
        }
        self.place = was;
    }
}

/// names of keys, and what the project of the test has
const OURS: [&str; 25] = [
    "English",
    "Ctrl",
    "Shift",
    "Alt",
    "Enter",
    "Escape",
    "Esc",
    "Tab",
    "Backspace",
    "Delete",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Insert",
    "Fx",
    "value",
    "wiggle",
    "cube",
    "mp4",
    "mp3",
    "wav",
    "png",
    "UTF-8",
    "rustcut-test",
];

/// one clip of every kind, and something in every list
fn film(d: &std::path::Path) -> Project {
    make(
        &["-f", "lavfi", "-i", "testsrc=s=320x180:r=30:d=8", "-f", "lavfi", "-i", "sine=440:d=8", "-pix_fmt", "yuv420p", "-c:a", "aac"],
        &d.join("фильм.mp4"),
    );
    let mut p = Project { magnetic: false, ..Default::default() };
    let mut m = crate::media::probe(&d.join("фильм.mp4")).unwrap();
    m.id = p.id();
    let (file, fps) = (m.id, p.fps);
    let sight = |i: i64| Sight { at: [[-0.2, -0.2], [0.1, -0.2], [0.1, 0.2], [-0.2, 0.2]], sure: if i % 40 < 30 { 0.9 } else { 0.2 } };
    for (name, flat) in [("Thing", false), ("Surface 2", true)] {
        let trail = Arc::new(Trail { fps: Fps::nearest(m.fps), first: 0, spots: (0..60).map(sight).collect() });
        m.traces.push(Trace { id: p.id(), name: name.into(), flat, smooth: 0.2, hand: [0].into(), trail });
    }
    p.media.push(m);
    let put = |p: &mut Project, mut c: Clip, start: i64| {
        (c.id, c.start, c.len) = (p.id(), start, 60);
        p.place_above(c);
    };
    let one = Clip::new(p.id(), Kind::Media(file), 0, 90);
    let mut two = Clip::new(p.id(), Kind::Media(file), 90, 90);
    two.trans = Some(Trans::new("to_dissolve", 10));
    p.tracks[0].clips = vec![one, two];
    let text = TextStyle { text: "привет".into(), ..Default::default() };
    put(&mut p, Clip::new(0, Kind::Text(text), 0, 60), 0);
    put(&mut p, Clip::new(0, Kind::Text(Emoji::style("🔥")), 0, 60), 0);
    put(&mut p, Clip::new(0, Kind::Adjust, 0, 60), 0);
    put(&mut p, Clip::new(0, Kind::Controller, 0, 60), 0);
    put(&mut p, Clip::new(0, Kind::Visual(Visual::default()), 0, 60), 0);
    put(&mut p, SHAPE_PRESETS[0].clip(fps), 0);
    put(&mut p, MATERIAL_PRESETS[0].clip(fps, 60), 0);
    p.markers.push(Marker { t: 20, name: "припев".into(), ..Default::default() });
    p.check().unwrap();
    p
}

/// `step`: how far apart the places are the mouse goes to, None for only looking
fn walk(p: &Project, size: egui::Vec2, step: Option<f32>) -> Walk {
    let mut w = Walk::new(p.clone(), size);
    let whole = Rect::from_min_size(Pos2::ZERO, size);
    let sweep = |w: &mut Walk, part: Rect| step.into_iter().for_each(|s| w.sweep(part, s));
    sweep(&mut w, whole);
    // the library is at the left, with all its tabs and their parts
    let library = Rect::from_min_max(pos2(0.0, 40.0), pos2(size.x * 0.25, size.y * 0.6));
    for tab in ["Медиа", "Текст", "Элементы", "Эффекты", "Фильтры", "Переходы", "Звук"] {
        w.place = format!("library {tab}");
        w.click(tab);
        let parts: &[&str] = match tab {
            "Текст" => &["Плоский", "3D"],
            "Элементы" => &["Фигуры", "Рисовать", "Эмодзи", "Фоны", "3D", "Раскладки"],
            "Звук" => &["Файлы", "Freesound", "Голос", "Музыка", "Визуализаторы"],
            _ => &[],
        };
        w.look(&format!("library {tab}"));
        sweep(&mut w, library);
        for part in parts {
            if w.find(part).is_some() {
                w.click(part);
            }
            w.look(&format!("library {tab} {part}"));
            // cards get their pictures one after the other
            (0..12).for_each(|_| w.frame(vec![]));
            sweep(&mut w, library);
        }
    }
    // every kind of clip with every tab of its details
    let details = Rect::from_min_max(pos2(size.x * 0.75, 40.0), pos2(size.x, size.y * 0.6));
    let ids: Vec<Id> = p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    for id in ids {
        for tab in
            ["Video", "Text", "Emoji", "Position", "Visualiser", "Material", "Shape", "Effects", "Sound", "Speed", "Tracking", "Animation"]
        {
            (w.app.ed.sel, w.app.ed.open_tab) = ([id].into(), Some(tab));
            w.look(&format!("details of {}, {tab}", p.called(p.clip(id).unwrap())));
            sweep(&mut w, details);
            // what is further down
            w.go(details.center());
            for _ in 0..6 {
                let delta = egui::vec2(0.0, -400.0);
                let (unit, source, phase) = (egui::MouseWheelUnit::Point, egui::MouseWheelSource::Wheel, egui::TouchPhase::Move);
                w.frame(vec![Event::MouseWheel { source, unit, delta, phase, modifiers: Modifiers::NONE }]);
                w.frame(vec![]);
            }
            sweep(&mut w, details);
        }
    }
    // each thing that is followed, open
    let clip = p.tracks[0].clips[0].id;
    (w.app.ed.sel, w.app.ed.open_tab) = ([clip].into(), Some("Tracking"));
    for t in &p.media[0].traces {
        w.app.ed.tracing.open = Some((clip, t.id));
        w.look(&format!("tracking, {}", t.name));
        sweep(&mut w, details);
    }
    w.app.ed.sel = p.tracks[0].clips.iter().map(|c| c.id).collect();
    w.look("details of two clips");
    w.app.ed.sel.clear();
    w.look("details of the project");
    // all panels
    for (panel, name) in Panel::ALL {
        w.app.ed.show_panel = Some(panel);
        w.look(&format!("panel {name}"));
        sweep(&mut w, whole);
    }
    w.app.space = Workspace::default();
    // menus of the bar with those inside of them
    for menu in ["Файл", "Правка", "Инструменты", "Вид"] {
        w.look("bar");
        w.click(menu);
        w.look(&format!("menu {menu}"));
        for inside in ["Недавние проекты", "Выделение", "Промежутки и отрезок", "Добавить", "Составной клип"]
        {
            if let Some(at) = w.find(inside) {
                w.go(at);
                w.look(&format!("menu {menu}, {inside}"));
            }
        }
        w.key(Key::Escape);
        w.key(Key::Escape);
    }
    // the right button on what lies in the window
    for name in ["Видео 1", "Аудио 1", "фильм.mp4", "Монтаж", "привет", "Нет"] {
        let Some(at) = w.now.iter().rfind(|n| n.0 == name).map(|n| n.1.center()) else { continue };
        w.place = format!("right click on {name}");
        w.click_at(at, PointerButton::Secondary);
        w.look(&format!("right click on {name}"));
        w.key(Key::Escape);
        w.key(Key::Escape);
    }
    // every effect with all it has, for the picture and for the sound, and every transition
    let clip = p.tracks[0].clips[1].id;
    (w.app.ed.sel, w.app.ed.open_tab) = ([clip].into(), Some("Effects"));
    for kind in EffectKind::all() {
        let c = w.app.ed.edit().clip_mut(clip).unwrap();
        c.effects.clear();
        c.add_effect(kind);
        w.app.ed.open_tab = Some("Effects");
        w.look(&format!("effect {}", kind.name));
        w.click_rows("Ещё");
    }
    w.app.ed.open_tab = Some("Video");
    for kind in TransKind::all() {
        w.app.ed.edit().clip_mut(clip).unwrap().turn_into(kind.look.key, 30);
        w.look(&format!("transition {}", kind.look.name));
    }
    for (_, names) in GROUPS {
        for name in names.iter() {
            w.app.ed.edit().tracks[0].effects = vec![Effect::new(Fx::by_name(name).unwrap())];
            w.app.ed.mixer.open_effect(0, 0);
            w.look(&format!("sound effect {name}"));
            // some listen to the sound first and show then what they found
            for _ in 0..200 {
                if !w.app.ed.mixer.listens() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
                w.frame(vec![]);
            }
            w.look(&format!("sound effect {name}, it has listened"));
        }
    }
    w.app.ed.mixer.forget();
    // a line with the pen, point by point
    w.app.space = Workspace::default();
    w.app.ed.draw.tool = Some(crate::ui::preview::draw::Tool::Pen);
    w.look("pen");
    let count = |w: &Walk| w.app.ed.p.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    let before = count(&w);
    w.click_at(pos2(size.x * 0.5, size.y * 0.3), PointerButton::Primary);
    w.look("pen, first point");
    assert_eq!(count(&w), before + 1, "the pen has made nothing");
    w.app.ed.undo();
    // the source with a file, captions, and the question for a name
    w.app.ed.source_open(p.media[0].id, None);
    w.app.ed.show_panel = Some(Panel::Source);
    w.look("source with a file");
    sweep(&mut w, whole);
    let heard = |i: i64| vec![Said { text: "фраза".into(), start: i * 30, end: i * 30 + 20, sure: 20 }];
    let cue = |i: i64| Cue { start: i * 30, end: i * 30 + 30, text: format!("фраза {i}"), said: heard(i) };
    let like = Clip::new(0, Kind::Text(TextStyle::default()), 0, 30);
    w.app.ed.edit().add_captions("Captions", (0..3).map(cue).collect(), 0, &like);
    w.app.ed.show_panel = Some(Panel::Captions);
    w.look("captions with a list");
    sweep(&mut w, whole);
    w.app.space = Workspace::default();
    // windows
    w.app.ed.act(Action::Settings);
    for section in ["Общие", "Вид", "Просмотр", "Хранение", "Сочетания клавиш", "Проверка компьютера"]
    {
        w.look("settings");
        let at = w.now.iter().rfind(|n| n.0 == section).unwrap().1.center();
        w.click_at(at, PointerButton::Primary);
        w.look(&format!("settings {section}"));
        sweep(&mut w, whole.shrink2(size * 0.2));
    }
    // languages are called as their own people call them, and the title is on the screen however much there is
    w.click("Общие");
    let title = w.now.iter().rfind(|n| n.0 == "Настройки").unwrap().1;
    assert!(title.top() > 8.0, "the settings are higher than the window: {title:?}");
    w.click("Русский");
    w.look("settings, languages");
    assert!(w.find("English").is_some(), "{:?}", w.now);
    w.key(Key::Escape);
    w.app.ed.show_settings = false;
    w.look("settings closed");
    w.app.ed.act(Action::Search);
    w.look("search");
    for typed in ["с", "разм", "zoom"] {
        w.frame(vec![Event::Text(typed.into())]);
        w.look(&format!("search {typed}"));
        (0..6).for_each(|_| w.key(Key::Backspace));
    }
    w.key(Key::Escape);
    w.app.ed.act(Action::Export);
    w.look("export");
    if w.find("Ещё").is_some() {
        w.click("Ещё");
    }
    w.look("export, more");
    sweep(&mut w, whole.shrink2(size * 0.2));
    w
}

#[test]
fn folders_are_no_english() {
    let is = |text: &str| foreign(text, &BTreeSet::new());
    for folder in [r"C:\Users\somebody\Videos", r"\\server\films", "/Users/somebody/Movies", "/home/somebody/Videos", "~/Videos"] {
        assert!(!is(folder), "{folder}");
    }
    assert!(is("Folder") && is("Папка: here") && !is("Папка"));
}

#[test]
fn everything_is_translated() {
    let d = dir("walk");
    let p = film(&d);
    let mut w = walk(&p, vec2(1600.0, 900.0), None);
    let english = std::mem::take(&mut w.english);
    drop(w);
    clear(&d);
    // what the test types into the search
    let ours = |t: &&String| "zoom".starts_with(t.as_str());
    let english: Vec<_> = english.keys().filter(|t| !ours(t)).collect();
    assert!(english.is_empty(), "still English, see docs/RECIPES.md, A text on the screen: {english:#?}");
}

#[test]
#[ignore]
fn everything_in_russian() {
    let d = dir("walk-all");
    let p = film(&d);
    let number = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<f32>().ok());
    let size = vec2(number("WIDE").unwrap_or(1600.0), number("HIGH").unwrap_or(900.0));
    let w = walk(&p, size, number("STEP"));
    println!("{} texts were read, {} are too long", w.seen.len(), w.cut.len());
    drop(w);
    clear(&d);
}

#[test]
fn an_effect_dropped_beside_the_clips_becomes_one() {
    let mut p = Project::default();
    p.media.push(Media {
        id: 9,
        path: "a.mp4".into(),
        name: "a.mp4".into(),
        dur: 20.0,
        w: 64,
        h: 36,
        fps: 30.0,
        video: true,
        ..Default::default()
    });
    p.tracks[0].clips.push(Clip::new(1, Kind::Media(9), 0, 600));
    p.next_id = 20;
    let mut w = Walk::new(p.clone(), vec2(1600.0, 900.0));
    w.click("Эффекты");
    (0..12).for_each(|_| w.frame(vec![]));
    let kind = EffectKind::all().find(|k| w.find(t!(k.name)).is_some()).unwrap();
    let card = w.find(t!(kind.name)).unwrap() - vec2(0.0, 40.0);
    let clip = w.now.iter().rfind(|n| n.0.ends_with("a.mp4")).unwrap().1.center();
    let button = |pos, pressed| vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }];
    let layers = |w: &Walk| {
        let all = w.app.ed.p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.kind == Kind::Adjust);
        all.map(|c| (c.len, c.effects.iter().map(|e| e.kind.clone()).collect::<Vec<_>>())).collect::<Vec<_>>()
    };
    let on = |w: &Walk| w.app.ed.p.clip(1).unwrap().effects.len();
    w.go(card);
    w.frame(button(card, true));
    w.go(card + vec2(20.0, 20.0));
    // over the clip it is on the clip, above it a layer is seen before the mouse lets go, and away from there nothing is left
    w.go(clip + vec2(60.0, 20.0));
    assert_eq!((on(&w), layers(&w).len()), (1, 0));
    let above = clip + vec2(60.0, -60.0);
    w.go(above);
    assert_eq!((on(&w), layers(&w)), (0, vec![(150, vec![kind.key.to_string()])]));
    w.go(card);
    assert_eq!(w.app.ed.p, p.clone().into());
    w.go(above);
    w.frame(button(above, false));
    w.look("dropped");
    let c = w.app.ed.p.tracks.iter().flat_map(|t| &t.clips).find(|c| c.kind == Kind::Adjust).unwrap().clone();
    assert_eq!((on(&w), layers(&w).len(), w.app.ed.sel.clone()), (0, 1, [c.id].into()));
    assert!(w.now.iter().filter(|n| n.0 == t!(kind.name)).count() > 1, "its clip has the name of the effect");
    w.app.ed.undo();
    assert_eq!((on(&w), layers(&w).len(), w.app.ed.can_undo()), (0, 0, false));

    // a right click on the card does it at the playhead
    w.app.ed.sel.clear();
    w.app.ed.seek(90);
    w.click_at(card, PointerButton::Secondary);
    w.look("menu of a card");
    w.click(t!("Put it on the timeline"));
    w.look("from the menu");
    let start = |w: &Walk| w.app.ed.p.clip(*w.app.ed.sel.first().unwrap()).map(|c| (c.kind == Kind::Adjust, c.start, c.len));
    assert_eq!((on(&w), layers(&w).len(), start(&w)), (0, 1, Some((true, 90, 150))));
    w.app.ed.undo();
    // a click takes the clip at the playhead. At the end there is none, so it is a layer for the last seconds.
    w.app.ed.sel.clear();
    crate::ui::library::effects::put(&mut w.app.ed, kind);
    assert_eq!((on(&w), layers(&w).len()), (1, 0));
    w.look("on the clip");
    w.app.ed.undo();
    w.app.ed.sel.clear();
    w.app.ed.seek(600);
    crate::ui::library::effects::put(&mut w.app.ed, kind);
    assert_eq!((on(&w), layers(&w).len(), start(&w)), (0, 1, Some((true, 450, 150))));
}

/// Nobody who never edited a video would find a key for it: the side of a photo is pulled, and twice on the dot is the way back.
#[test]
fn a_photo_is_stretched_at_its_side() {
    let mut p = Project::default();
    p.media.push(Media { id: 9, path: "a.png".into(), dur: 5.0, still: true, video: true, w: 640, h: 360, ..Default::default() });
    let mut c = Clip::new(1, Kind::Media(9), 0, 600);
    c.anim(Param::Scale).v = 0.5;
    p.tracks[0].clips.push(c);
    p.next_id = 20;
    let mut w = Walk::new(p, vec2(1600.0, 900.0));
    w.app.ed.sel = [1].into();
    w.look("selected");
    // the canvas fills the player, its middle is that of the photo
    let (mid, half) = (pos2(807.5, 281.0), vec2(202.75, 114.0));
    let button = |pos, pressed| vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }];
    let pull = |w: &mut Walk, from: Pos2, to: Pos2| {
        w.go(from);
        w.frame(button(from, true));
        w.go(from.lerp(to, 0.5));
        w.go(to);
        w.frame(button(to, false));
        w.look("pulled");
    };
    let is = |w: &Walk| {
        let c = w.app.ed.p.clip(1).unwrap();
        [Param::Scale, Param::Width, Param::Height, Param::X].map(|p| (c.get(p, 0.0) * 100.0).round() / 100.0)
    };
    let right = mid + vec2(half.x, 0.0);
    pull(&mut w, right, right + vec2(half.x * 0.5, 30.0));
    assert_eq!(is(&w), [0.5, 1.5, 1.0, 0.0]);
    assert!(w.find("Ш ").is_some(), "the panel shows it");
    let below = mid + vec2(0.0, half.y);
    pull(&mut w, below, below - vec2(0.0, half.y * 0.5));
    assert_eq!(is(&w), [0.5, 1.5, 0.5, 0.0]);
    // its edge beside the dot moves it
    let edge = mid + vec2(half.x * 1.5 - 3.0, 25.0);
    pull(&mut w, edge, edge + vec2(-81.1, 0.0));
    assert_eq!(is(&w), [0.5, 1.5, 0.5, -0.1]);
    w.app.ed.undo();
    let right = mid + vec2(half.x * 1.5, 0.0);
    (0..2).for_each(|_| w.click_at(right, PointerButton::Primary));
    w.look("clicked twice");
    assert_eq!((is(&w), w.app.ed.sel.len()), ([0.5, 1.0, 1.0, 0.0], 1));
    w.app.ed.undo();
    assert_eq!(is(&w), [0.5, 1.5, 0.5, 0.0]);
    // the mouse says which way it goes, also on one that is turned: its right side is below then
    w.go(right);
    assert_eq!(w.cursor, egui::CursorIcon::ResizeHorizontal);
    let c = w.app.ed.edit().clip_mut(1).unwrap();
    (c.anim(Param::Rotation).v, c.anim(Param::Width).v) = (90.0, 1.0);
    w.go(mid + vec2(0.0, half.x));
    w.go(mid + vec2(0.0, half.x));
    assert_eq!(w.cursor, egui::CursorIcon::ResizeVertical);
}

#[test]
fn escape_closes_windows() {
    let mut p = Project::default();
    let id = p.next_id;
    p.next_id += 1;
    p.tracks[0].clips.push(Clip::new(id, Kind::Text(TextStyle::default()), 0, 90));
    let mut w = Walk::new(p, vec2(1600.0, 900.0));
    w.app.ed.sel = [id].into();
    w.app.ed.act(Action::Settings);
    w.look("settings");
    w.key(Key::Escape);
    assert!(!w.app.ed.show_settings && w.app.ed.sel.len() == 1);
    w.app.ed.act(Action::Settings);
    w.look("settings");
    w.click("Поиск");
    assert!(w.ctx.text_edit_focused());
    w.key(Key::Escape);
    assert!(w.app.ed.show_settings && !w.ctx.text_edit_focused() && w.app.ed.sel.len() == 1);
    w.click("Русский");
    assert!(egui::Popup::is_any_open(&w.ctx));
    w.key(Key::Escape);
    assert!(w.app.ed.show_settings && !egui::Popup::is_any_open(&w.ctx) && w.app.ed.sel.len() == 1);
    crate::ui::speech::open(&mut w.app.ed, false);
    w.look("captions from speech");
    let there = |w: &Walk| w.now.iter().any(|n| n.0 == "Субтитры из речи");
    assert!(there(&w));
    w.key(Key::Escape);
    assert!(!there(&w) && w.app.ed.show_settings);
    w.key(Key::Escape);
    assert!(!w.app.ed.show_settings && w.app.ed.sel.len() == 1);
    w.key(Key::Escape);
    assert!(w.app.ed.sel.is_empty());
}
