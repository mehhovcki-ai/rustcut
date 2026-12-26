//! Typing on a text in the player, with the mouse and the keys.
use super::*;

const SIZE: egui::Vec2 = vec2(1600.0, 900.0);

/// A text in the middle of the canvas, selected, and the four corners of its picture.
fn window(change: impl FnOnce(&mut Clip)) -> Walk {
    let mut c = Clip::new(1, Kind::Text(TextStyle { text: "Hello world".into(), ..Default::default() }), 0, 300);
    change(&mut c);
    let mut p = Project::default();
    p.place_above(c);
    p.next_id = 20;
    let mut w = Walk::new(p, SIZE);
    w.app.ed.settings.language = "en".into();
    w.app.ed.speak();
    w.look("a text");
    w
}

impl Walk {
    fn says(&self) -> String {
        self.app.ed.p.clip(1).unwrap().words().unwrap().to_string()
    }
    fn write(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.into())]);
        self.frame(vec![]);
    }
    fn with(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
        }
    }
    /// The place in the window of a part of the text's picture, from 0 to 1.
    fn on(&mut self, x: f32, y: f32) -> Pos2 {
        let p = self.app.ed.p.clone();
        let c = p.clip(1).unwrap();
        let size: egui::Vec2 = self.app.ed.renderer.natural(&p, c).into();
        let canvas = crate::ui::tutorial::find(&self.ctx, "picture").unwrap();
        let get = |a| c.get(a, 0.0);
        let k = canvas.width() / p.w as f32 * get(Param::Scale);
        let from = size * vec2(x - 0.5, y - 0.5) * k;
        let turn = egui::emath::Rot2::from_angle(get(Param::Rotation).to_radians());
        canvas.min + canvas.size() * vec2(0.5 + get(Param::X), 0.5 + get(Param::Y)) + turn * from
    }
    fn tap(&mut self, at: Pos2) {
        self.click_at(at, PointerButton::Primary);
        (0..12).for_each(|_| self.frame(vec![]));
    }
}

#[test]
fn a_text_is_typed_in_the_player() {
    let mut w = window(|_| {});
    let end = w.on(0.97, 0.3);
    w.tap(end);
    assert!(w.app.ed.typing.is_none() && w.app.ed.sel.len() == 1, "the first click selects");
    w.tap(end);
    assert!(w.app.ed.typing.is_some() && w.ctx.text_edit_focused());
    w.write("!");
    w.write("!");
    assert_eq!(w.says(), "Hello world!!");
    w.key(Key::ArrowLeft);
    w.key(Key::Backspace);
    w.write("?");
    assert_eq!(w.says(), "Hello world?!");
    assert!(w.find("Hello world?!").is_some(), "the field in Details says the same: {:?}", w.now);
    let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
    w.with(Key::A, ctrl);
    w.frame(vec![Event::Paste("New".into())]);
    w.frame(vec![]);
    assert_eq!(w.says(), "New");
    w.key(Key::Escape);
    assert!(w.app.ed.typing.is_none() && w.app.ed.sel.len() == 1 && !w.ctx.text_edit_focused());
    w.app.ed.act(Action::Undo);
    assert_eq!((w.says(), w.app.ed.can_undo()), ("Hello world".into(), false), "one step for all of it");
}

#[test]
fn the_mouse_finds_the_letters_of_a_turned_text() {
    for (turn, scale) in [(0.0, 1.0), (90.0, 1.0), (-30.0, 1.6), (180.0, 0.7)] {
        let mut w = window(|c| {
            for (p, v) in [(Param::Rotation, turn), (Param::Scale, scale), (Param::X, 0.05)] {
                c.anim(p).v = v;
            }
        });
        let end = w.on(0.97, 0.3);
        (0..2).for_each(|_| w.click_at(end, PointerButton::Primary));
        w.look("a word");
        w.write("you");
        assert_eq!(w.says(), "Hello you", "{turn} degrees");
        (0..12).for_each(|_| w.frame(vec![]));
        let begin = w.on(0.03, 0.3);
        w.tap(begin);
        w.write(">");
        assert_eq!(w.says(), ">Hello you", "{turn} degrees");
    }
}

#[test]
fn what_ends_typing() {
    let mut w = window(|_| {});
    let middle = w.on(0.5, 0.5);
    let begin = |w: &mut Walk| {
        w.app.ed.sel = [1].into();
        w.look("selected");
        w.tap(middle);
        assert!(w.app.ed.typing.is_some());
    };
    begin(&mut w);
    w.tap(middle + vec2(0.0, 200.0));
    assert!(w.app.ed.typing.is_none() && w.app.ed.sel.is_empty());
    begin(&mut w);
    w.app.ed.act(Action::Play);
    w.look("it plays");
    assert!(w.app.ed.typing.is_none());
    w.app.ed.play(0.0);
    w.app.ed.seek(0);

    // everything taken away, and written again
    begin(&mut w);
    let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
    w.with(Key::A, ctrl);
    w.key(Key::Backspace);
    assert_eq!((w.says(), w.app.ed.typing.is_some()), (String::new(), true));
    w.write("Again");
    w.key(Key::Enter);
    w.write("and on");
    assert_eq!(w.says(), "Again\nand on");
    w.key(Key::Escape);

    // a drag still moves it, and an emoji is a picture
    let at = w.app.ed.p.clip(1).unwrap().get(Param::X, 0.0);
    let button = |pos, pressed| vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }];
    w.go(middle);
    w.frame(button(middle, true));
    (1..=5).for_each(|i| w.go(middle + vec2(20.0 * i as f32, 0.0)));
    w.frame(button(middle + vec2(100.0, 0.0), false));
    w.look("moved");
    assert!(w.app.ed.typing.is_none() && w.app.ed.p.clip(1).unwrap().get(Param::X, 0.0) > at + 0.05);
    let mut w = window(|c| c.kind = Kind::Text(Emoji::style("🎈")));
    let middle = w.on(0.5, 0.5);
    (0..2).for_each(|_| w.tap(middle));
    assert!(w.app.ed.typing.is_none());
}
