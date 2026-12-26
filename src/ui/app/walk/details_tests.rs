//! Details has to be seen when somebody clicks or adds a clip, or the field for a new text lies behind another panel.
use super::*;

fn film() -> Project {
    let mut p = Project::default();
    p.media.push(Media {
        id: 9,
        path: "a.png".into(),
        name: "a.png".into(),
        dur: 5.0,
        still: true,
        video: true,
        w: 640,
        h: 360,
        ..Default::default()
    });
    p.tracks[0].clips = vec![Clip::new(1, Kind::Media(9), 0, 300), Clip::new(2, Kind::Media(9), 300, 300)];
    p.next_id = 20;
    p
}

fn window() -> Walk {
    let mut w = Walk::new(film(), vec2(1600.0, 900.0));
    w.app.ed.settings.language = "en".into();
    w.app.ed.speak();
    w.app.space.open(Panel::Record);
    w.look("record in front");
    w
}

impl Walk {
    fn front(&self, panel: Panel) -> bool {
        self.app.space.is_in_front(panel)
    }
    fn clip(&self, n: usize) -> Pos2 {
        self.now.iter().filter(|t| t.0.ends_with("a.png") && t.1.top() > 550.0).nth(n).unwrap().1.center()
    }
}

#[test]
fn details_come_to_the_front() {
    let mut w = window();
    assert!(w.front(Panel::Record) && !w.front(Panel::Details));
    let first = w.clip(0);
    w.click_at(first, PointerButton::Primary);
    w.look("a clip was clicked");
    assert!(w.front(Panel::Details) && !w.front(Panel::Record));
    w.app.space.open(Panel::Record);
    w.look("record again");
    w.click_at(first, PointerButton::Primary);
    w.look("the same clip again");
    assert!(w.front(Panel::Details));
    w.app.space.open(Panel::Record);
    w.app.ed.act(Action::SelectAll);
    w.look("all, with a key");
    assert!(w.front(Panel::Record));

    let mut w = window();
    crate::ui::library::open_first(&w.ctx, "Text");
    (0..20).for_each(|_| w.frame(vec![]));
    w.click("Plain");
    w.look("a text from the library");
    assert!(w.front(Panel::Details) && w.ctx.text_edit_focused());
    w.frame(vec![Event::Text("Hello".into())]);
    w.look("typed");
    let words = |w: &Walk| w.app.ed.p.tracks.iter().flat_map(|t| &t.clips).find_map(|c| c.words().map(String::from));
    assert_eq!(words(&w).as_deref(), Some("Hello"));
}

#[test]
fn details_stay_away_where_they_disturb() {
    let mut w = window();
    let d = dir("details");
    w.app.ed.path = Some(d.join("a.rustcut"));
    (w.app.ed.settings.record.countdown, w.app.ed.settings.record.mic) = (0, "test".into());
    w.app.ed.act(Action::Record);
    for _ in 0..500 {
        if w.app.ed.recording() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        w.frame(vec![]);
    }
    assert!(w.app.ed.recording());
    let first = w.clip(0);
    w.click_at(first, PointerButton::Primary);
    w.look("while it records");
    assert!(w.front(Panel::Record));
    w.app.ed.end_recording();
    drop(w);
    clear(&d);

    let mut w = Walk::new(film(), vec2(1600.0, 900.0));
    w.app.space = Workspace::stacked(Panel::Details, Panel::Timeline);
    w.look("one place for the timeline and the details");
    let first = w.clip(0);
    w.click_at(first, PointerButton::Primary);
    w.look("clicked");
    assert!(w.front(Panel::Timeline) && !w.app.ed.sel.is_empty());

    let mut w = Walk::new(film(), vec2(1600.0, 900.0));
    w.app.space.close(Panel::Details);
    w.look("closed");
    let first = w.clip(0);
    w.click_at(first, PointerButton::Primary);
    w.look("a clip was clicked");
    assert!(!w.front(Panel::Details));
    w.app.ed.act(Action::AddText);
    w.look("a text to type");
    assert!(w.front(Panel::Details) && w.ctx.text_edit_focused());
}
