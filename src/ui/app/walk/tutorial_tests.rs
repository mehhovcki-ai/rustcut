//! A new person goes through the tutorial: reads the bubble, looks for the ring around something and uses that. Whoever moves or
//! renames a button takes the ring along. Without it a step points at nothing, and this fails.
use super::*;
use crate::ui::tutorial::{At, Step, place};
use crate::ui::widgets::icons;

const NEW: [egui::Vec2; 4] = [vec2(1600.0, 900.0), vec2(1280.0, 720.0), vec2(880.0, 520.0), vec2(853.0, 480.0)];

fn begin(size: egui::Vec2, language: &str) -> Walk {
    let mut w = Walk::new(Project::default(), size);
    w.app.ed.settings.language = language.into();
    w.app.ed.speak();
    w.app.ed.tutorial.welcome = true;
    w.look("start");
    w.place = format!("{language}, {size:?}, welcome");
    let at = w.find(t!("Show me")).unwrap();
    w.press(at);
    w.look("start");
    w
}

impl Walk {
    fn step(&self) -> Option<Step> {
        Step::ALL.get(self.app.ed.tutorial.tour.as_ref()?.step()).copied()
    }
    fn asks(&self) -> At {
        self.app.ed.tutorial.tour.as_ref().unwrap().say.as_ref().unwrap().at
    }
    fn ring(&self) -> Rect {
        let say = self.app.ed.tutorial.tour.as_ref().unwrap().say.as_ref().unwrap();
        place(&self.app.ed, say).unwrap_or_else(|| panic!("{}: the tutorial points at nothing: {say:?}", self.place))
    }
    fn ring_of(&self, at: At) -> Rect {
        let mut say = self.app.ed.tutorial.tour.as_ref().unwrap().say.clone().unwrap();
        say.at = at;
        place(&self.app.ed, &say).unwrap()
    }
    /// Said aloud, to do the same with tools/shot.sh: `cargo test a_new_person -- --nocapture`.
    fn press(&mut self, at: Pos2) {
        println!("click {:.0} {:.0}, {}", at.x, at.y, self.place);
        self.click_at(at, PointerButton::Primary);
    }
    fn pull(&mut self, from: Pos2, to: Pos2) {
        println!("pull {:.0} {:.0} {:.0} {:.0}, {}", from.x, from.y, to.x, to.y, self.place);
        let button = |pos, pressed| vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }];
        self.go(from);
        self.frame(button(from, true));
        (1..=5).for_each(|i| self.go(from.lerp(to, i as f32 / 5.0)));
        self.frame(button(to, false));
    }
    fn wait(&mut self) {
        (0..40).for_each(|_| self.frame(vec![]));
    }
    fn wait_for_news(&mut self) {
        let now = |w: &Walk| (w.step(), w.app.ed.tutorial.tour.as_ref().and_then(|t| t.say.as_ref()).map(|s| s.at));
        let was = now(self);
        for _ in 0..40 {
            self.frame(vec![]);
            if now(self) != was {
                break;
            }
        }
        (0..3).for_each(|_| self.frame(vec![]));
    }
    fn obey(&mut self) {
        let ring = self.ring();
        match self.asks() {
            At::Frame(_) => {
                let ruler = ring.center().y;
                let head = self.app.ed.head() as f64;
                let x = ring.center().x;
                let at = |ed: &Editor, f: f64, know: (f32, i64)| know.0 + ((f - know.1 as f64) * ed.scale as f64) as f32;
                let At::Frame(f) = self.asks() else { unreachable!() };
                let from = pos2(at(&self.app.ed, head, (x, f)).min(self.size.x - 12.0), ruler);
                self.pull(from, ring.center());
            }
            At::Named("words") => {
                assert!(self.ctx.text_edit_focused(), "one has to click first to type");
                println!("type 0 0, {}", self.place);
                self.frame(vec![Event::Text("Мой фильм".into())]);
            }
            At::Named("Library") => {
                let names = crate::ui::library::styles().into_iter().map(|s| crate::lang::text_in("text style", s.0));
                let at = names.filter_map(|n| self.find(n)).find(|at| ring.contains(*at)).expect("no style to click");
                self.press(at);
            }
            At::Named("picture") => match self.find(t!("Go on")) {
                Some(at) => self.press(at),
                None => self.pull_frame(ring),
            },
            At::Named("export_now") => {
                let window = self.ctx.memory(|m| m.area_rect(egui::Id::unique("export"))).unwrap();
                let cross = self.now.iter().find(|n| n.0 == icons::X && window.contains(n.1.center())).unwrap().1.center();
                self.press(cross);
            }
            At::File(_) => {
                let from = crate::ui::tutorial::find(&self.ctx, "ruler").unwrap().left();
                self.pull(ring.center(), pos2(from + 3.0, self.size.y - 12.0))
            }
            At::Named(_) | At::Tab(_) | At::Clip(_) | At::Seen(_) => self.press(ring.center()),
        }
    }
    fn pull_frame(&mut self, canvas: Rect) {
        (0..3).for_each(|part| self.pull_part(canvas, part));
    }
    fn pull_part(&mut self, canvas: Rect, part: usize) {
        {
            let ed = &mut self.app.ed;
            let (p, id) = (ed.p.clone(), *ed.sel.first().unwrap());
            let c = p.clip(id).unwrap();
            let get = |a| c.get(a, 0.0);
            let k = canvas.width() / p.w as f32;
            let size: egui::Vec2 = ed.renderer.natural(&p, c).into();
            let half = size * vec2(get(Param::Width), get(Param::Height)) * get(Param::Scale) * k / 2.0;
            let mid = canvas.min + canvas.size() * vec2(0.5 + get(Param::X), 0.5 + get(Param::Y));
            match part {
                0 => self.pull(mid, mid - vec2(canvas.width() * 0.1, 0.0)),
                1 => self.pull(mid - half, mid - half * 1.3),
                _ => self.pull(mid - vec2(half.x, 0.0), mid - vec2(half.x * 1.5, 0.0)),
            }
            self.frame(vec![]);
        }
    }
    fn see_bubble(&self) {
        if self.size.y > 800.0 && matches!(self.asks(), At::Frame(_)) {
            let bubble = self.ctx.memory(|m| m.area_rect(egui::Id::unique("tutorial"))).unwrap();
            let film = self.ring_of(At::Clip(self.app.ed.p.tracks[0].clips[0].id));
            assert!(!bubble.intersect(film).is_positive(), "{}: the film can not be seen", self.place);
        }
        let bubble = self.ctx.memory(|m| m.area_rect(egui::Id::unique("tutorial"))).unwrap();
        assert!(Rect::from_min_size(Pos2::ZERO, self.size).contains_rect(bubble), "{}: {bubble:?}", self.place);
        let over = bubble.intersect(self.ring());
        assert!(!over.is_positive(), "{}: the bubble {bubble:?} lies on {:?}", self.place, self.ring());
    }
    fn hide(&mut self, panels: &[&str]) {
        for p in panels {
            if !egui::Popup::is_any_open(&self.ctx) {
                self.click("View");
                self.look("menu");
            }
            let at = self.now.iter().rfind(|n| n.0 == *p).unwrap_or_else(|| panic!("no {p} in {:?}", self.now)).1.center();
            self.click_at(at, PointerButton::Primary);
        }
        if egui::Popup::is_any_open(&self.ctx) {
            self.key(Key::Escape);
        }
    }
    fn has(&self, picture: i64) -> bool {
        let film = self.app.ed.p.media[0].id;
        !self.app.ed.p.uses_of(film, picture).is_empty()
    }
}

#[test]
fn a_new_person_goes_through_the_tutorial() {
    for (size, language) in NEW.into_iter().flat_map(|s| [(s, "en"), (s, "ru")]) {
        let mut w = begin(size, language);
        w.english.clear();
        assert!(!w.app.ed.tutorial.welcome && w.app.ed.p.duration() == 360);
        let (mut steps, mut did) = (vec![], 0);
        while let Some(step) = w.step() {
            w.place = format!("{language}, {size:?}, {step:?}");
            if steps.last() != Some(&step) {
                steps.push(step);
            }
            w.wait();
            if w.step() != Some(step) {
                continue;
            }
            w.see_bubble();
            w.obey();
            did += 1;
            assert!(did < 40, "{}: it goes nowhere, {:?}", w.place, w.asks());
        }
        assert_eq!(steps, Step::ALL, "{language}, {size:?}");
        let p = w.app.ed.p.clone();
        assert!((230..=250).contains(&p.duration()), "{}", p.duration());
        assert!(w.has(60) && !w.has(180) && w.has(300));
        let clips = || p.tracks.iter().flat_map(|t| &t.clips);
        assert!(clips().any(|c| c.words() == Some("Мой фильм")) && clips().any(|c| c.kind == Kind::Media(p.media[1].id)));
        let tune = clips().find(|c| c.kind == Kind::Media(p.media[1].id)).unwrap();
        assert!(tune.start < 15 && (tune.end() - p.duration()).abs() < 15, "the tune fits: {} and {}", tune.end(), p.duration());
        assert!(clips().any(|c| c.get(Param::Scale, 0.0) > 0.9 && c.get(Param::Width, 0.0) > 1.2));
        println!("{language}, {size:?}: {did} things to do");
        if language == "ru" {
            let ours = |t: &String| !t.contains("os error") && !t.contains(".mp4") && !t.contains(".ogg");
            assert!(w.english.keys().all(|t| !ours(t)), "{:?}", w.english);
        }
        w.click(t!("Start my own video"));
        w.look("after it");
        assert!(w.app.ed.tutorial.tour.is_none() && *w.app.ed.p == Project::default() && !w.app.ed.unsaved(), "{:?}", w.now);
    }
}

#[test]
fn what_people_do_instead() {
    let mut w = begin(NEW[0], "en");
    let to = |w: &mut Walk, step: Step| {
        for _ in 0..40 {
            if w.step() == Some(step) {
                return w.wait();
            }
            w.wait();
            if w.step() != Some(step) {
                w.obey();
            }
        }
        panic!("never came to {step:?}");
    };
    w.hide(&["Player"]);
    (0..80).for_each(|_| w.frame(vec![]));
    w.see_bubble();
    to(&mut w, Step::Cut);
    assert!(matches!(w.asks(), At::Named(_)));
    w.obey();
    w.wait();
    assert!(matches!(w.asks(), At::Frame(240)));
    w.app.ed.act(Action::Undo);
    w.wait();
    assert_eq!((w.step(), w.asks()), (Some(Step::Cut), At::Named("Split at playhead")));
    to(&mut w, Step::Remove);
    let first = w.app.ed.p.tracks[0].clips[0].id;
    w.app.ed.sel = [first].into();
    w.app.ed.act(Action::Delete);
    w.wait();
    assert_eq!((w.step(), w.asks()), (Some(Step::Remove), At::Named("Undo")));
    w.obey();
    w.wait();
    assert!(matches!(w.asks(), At::Clip(_)) && w.has(60));
    w.click("Back");
    w.look("back");
    assert_eq!((w.step(), w.app.ed.p.tracks[0].clips.len()), (Some(Step::Cut), 1));
    w.app.ed.act(Action::Undo);
    assert_eq!(w.app.ed.p.tracks[0].clips.len(), 3);
    w.app.ed.act(Action::Redo);
    for step in [Step::Cut, Step::Remove, Step::Title, Step::Frame, Step::Music, Step::Export] {
        assert_eq!(w.step(), Some(step));
        w.click("Skip this step");
        w.look("skipped");
    }
    assert!(w.app.ed.p.tracks[0].clips.len() == 2 && w.app.ed.p.duration() == 240 && w.step().is_none());

    let mut w = begin(NEW[0], "en");
    w.key(Key::Escape);
    w.look("asked");
    w.click("Go on");
    w.look("goes on");
    assert_eq!(w.step(), Some(Step::Play));
    w.app.ed.edit().tracks[0].clips[0].len = 200;
    assert!(!w.app.ed.unsaved());
    w.app.ed.edit().media.push(Media { id: 99, path: "own.mp4".into(), ..Default::default() });
    assert!(w.app.ed.unsaved());
    w.app.ed.undo();
    w.app.ed.edit().media.retain(|m| m.id != 99);
    (0..2).for_each(|_| w.key(Key::Escape));
    w.look("left");
    assert!(w.app.ed.tutorial.tour.is_none() && *w.app.ed.p == Project::default());

    let d = dir("tutorial");
    let mine = d.join("mine.rustcut");
    Project { w: 640, h: 360, ..Default::default() }.save(&mine).unwrap();
    w.app.ed.open(&mine);
    (0..2).for_each(|_| w.app.ed.act(Action::Tutorial));
    w.look("from a project");
    assert!(w.app.ed.path.is_none() && w.app.ed.p.w == 1280);
    (0..2).for_each(|_| w.key(Key::Escape));
    w.look("back in it");
    assert_eq!((w.app.ed.path.as_ref(), w.app.ed.p.w), (Some(&mine), 640));
    w.app.ed.act(Action::Tutorial);
    w.app.ed.open(&mine);
    w.look("opened");
    assert!(w.app.ed.tutorial.tour.is_none() && w.app.ed.p.w == 640);
    w.app.ed.act(Action::Tutorial);
    w.look("again");
    w.key(Key::Escape);
    w.look("asked");
    w.click("Keep the example");
    w.look("kept");
    assert!(w.app.ed.tutorial.tour.is_none() && w.app.ed.unsaved() && w.find("Save project").is_some());
    drop(w);
    clear(&d);
}

#[test]
fn there_is_more_than_one_way() {
    let mut w = begin(NEW[0], "en");
    let skip_to = |w: &mut Walk, step: Step| {
        while w.step() != Some(step) {
            w.click("Skip this step");
            w.look("skipped");
        }
    };
    let ways: [&dyn Fn(&mut Walk); 3] = [
        &|w| {
            let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
            let key = |pressed| Event::Key { key: Key::B, physical_key: None, pressed, repeat: false, modifiers: ctrl };
            w.frame(vec![Event::ModifiersChanged(ctrl), key(true)]);
            w.frame(vec![key(false)]);
            w.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        },
        &|w| {
            w.click("Edit");
            w.click("Split at playhead");
        },
        &|w| {
            let at = w.app.ed.head();
            let x = w.ring_of(At::Frame(at)).center().x;
            w.app.ed.seek(30);
            w.app.ed.blade = true;
            let clip = w.app.ed.p.tracks[0].clips.last().unwrap().id;
            let y = w.ring_of(At::Clip(clip)).center().y;
            w.click_at(pos2(x, y), PointerButton::Primary);
        },
    ];
    for (n, way) in ways.into_iter().enumerate() {
        w.app.ed.act(Action::Tutorial);
        w.look("again");
        skip_to(&mut w, Step::Cut);
        for at in [118, 243] {
            w.app.ed.seek(at);
            w.look("there");
            way(&mut w);
            w.look("cut");
        }
        w.wait();
        assert_eq!((w.step(), w.app.ed.p.tracks[0].clips.len()), (Some(Step::Remove), 3), "way {n}");
        assert!(!w.app.ed.blade);
    }
    skip_to(&mut w, Step::Frame);
    w.wait();
    w.obey();
    w.wait();
    let canvas = w.ring();
    w.pull_part(canvas, 2);
    w.wait();
    assert!(w.step() == Some(Step::Frame) && w.find("Go on").is_some() && w.find("Skip this step").is_none());
    (0..5).for_each(|_| w.wait());
    assert_eq!(w.step(), Some(Step::Music));
}

#[test]
fn no_step_can_be_spoiled() {
    type Mess<'a> = (&'a str, &'a (dyn Fn(&mut Walk) + Sync));
    let messes: [Mess; 11] = [
        ("panels are hidden", &|w| w.hide(&["Player", "Timeline", "Library", "Details"])),
        ("another page", &|w| w.click("Assemble")),
        ("a page with the mixer", &|w| w.click_at(pos2(495.0, 21.0), PointerButton::Primary)),
        ("zoomed in at the end", &|w| (w.app.ed.scale, w.app.ed.scroll) = (40.0, 1e6)),
        ("another tab", &|w| w.click("Effects")),
        ("the search for sounds", &|w| {
            crate::ui::library::open_first(&w.ctx, "Sound");
            w.look("sound");
            w.click("Freesound");
        }),
        ("everything is deleted", &|w| {
            w.app.ed.act(Action::SelectAll);
            w.app.ed.act(Action::Delete);
        }),
        ("the blade, and the playhead far away", &|w| {
            w.app.ed.act(Action::SelectAll);
            w.app.ed.act(Action::Blade);
            w.app.ed.seek(5);
        }),
        ("another timeline", &|w| w.app.ed.act(Action::NewTimeline)),
        ("it plays", &|w| w.app.ed.play(1.0)),
        ("a smaller window", &|w| w.size = NEW[3]),
    ];
    let wrong: Vec<String> = std::thread::scope(|s| {
        let all: Vec<_> =
            messes.chunks(3).map(|some| s.spawn(move || some.iter().flat_map(|m| spoil(m.0, m.1)).collect::<Vec<_>>())).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Says which steps could not be done any more after this.
fn spoil(name: &str, mess: &dyn Fn(&mut Walk)) -> Vec<String> {
    let mut wrong = vec![];
    let mut w = begin(NEW[0], "en");
    for step in Step::ALL {
        w.app.space = Workspace::default();
        w.size = NEW[0];
        w.app.ed.show_export = false;
        w.app.ed.act(Action::Tutorial);
        w.look(&format!("again, {name}, {step:?}"));
        while w.step() != Some(step) {
            assert!(w.find("Skip this step").is_some(), "{}: {:?}", w.place, w.now.iter().rev().take(12).collect::<Vec<_>>());
            w.click("Skip this step");
            w.look("skipped");
        }
        mess(&mut w);
        w.place = format!("{step:?}, {name}");
        w.wait();
        let mut did = 0;
        while w.step() == Some(step) && did < 14 {
            if place(&w.app.ed, w.app.ed.tutorial.tour.as_ref().unwrap().say.as_ref().unwrap()).is_some() {
                w.obey();
            }
            w.wait_for_news();
            did += 1;
        }
        if w.step() == Some(step) {
            wrong.push(format!("{}: {:?}", w.place, w.asks()));
        }
    }
    wrong
}

#[test]
fn the_welcome_waits() {
    let mut w = Walk::new(Project::default(), NEW[0]);
    w.app.ed.tutorial.welcome = true;
    w.app.ed.edit().w = 640;
    w.look("a project");
    assert!(w.find("Показать").is_none());
    w.app.ed.undo();
    w.look("nothing");
    assert!(w.find("Показать").is_some());
    let recent = w.app.ed.settings.recent.clone();
    w.click("Я уже умею");
    w.look("gone");
    assert!(!w.app.ed.tutorial.welcome && w.app.ed.tutorial.tour.is_none() && *w.app.ed.p == Project::default());
    assert_eq!(w.app.ed.settings.recent, recent);
}

#[test]
fn the_search_finds_it() {
    let mut w = Walk::new(Project::default(), NEW[0]);
    for (language, words) in [("en", ["tutorial", "help", "learn"]), ("ru", ["обучение", "помощь", "туториал"])] {
        w.app.ed.settings.language = language.into();
        w.app.ed.speak();
        for word in words {
            w.app.ed.act(Action::Search);
            w.look("search");
            w.frame(vec![Event::Text(word.into())]);
            w.look("typed");
            w.key(Key::Enter);
            w.look("chosen");
            assert!(w.app.ed.tutorial.tour.is_some(), "{word}");
            (0..2).for_each(|_| w.key(Key::Escape));
        }
    }
}
