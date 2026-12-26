use super::*;
use crate::media::tests::{clear, dir, make};
use crate::render::{Gpu, Renderer};
use crate::ui::Drop;
use eframe::egui::{Modifiers, PointerButton, Pos2, RawInput};
use std::time::{Duration, Instant};

const FILE: &str = "1\n00:00:01,000 --> 00:00:03,000\none two three\n\n2\n00:00:03,000 --> 00:00:0x,000\nbroken\n\n3\n00:00:04,000 --> 00:00:05,000\nfour\n";

fn editor() -> Editor {
    let ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    theme::apply(&ed.ctx);
    ed
}
/// until everything that was dropped is there
fn wait(ed: &mut Editor, captions: usize) {
    let start = Instant::now();
    while ed.importing > 0 || ed.p.tracks.iter().filter(|t| t.captions).map(|t| t.clips.len()).sum::<usize>() != captions {
        assert!(start.elapsed() < Duration::from_secs(60), "{:?}", ed.toasts);
        std::thread::sleep(Duration::from_millis(5));
        ed.tick();
        ed.settle();
    }
}
fn frame(ed: &mut Editor, events: Vec<Event>) {
    let ctx = ed.ctx.clone();
    let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 500.0))), events, ..Default::default() };
    ctx.run_ui(input, |ui| {
        ed.tick();
        show(ed, ui);
        ed.settle();
    })
    .textures_delta
    .clear();
}
fn press(ed: &mut Editor, key: Key, modifiers: Modifiers) {
    frame(ed, vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
    // the keyboard goes to the next one when that is drawn
    (0..3).for_each(|_| frame(ed, vec![Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers }]));
}
fn click(ed: &mut Editor, pos: Pos2) {
    for pressed in [true, false] {
        frame(
            ed,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ],
        );
    }
}
fn list(ed: &Editor) -> Vec<(i64, i64, String)> {
    let t = ed.p.tracks.iter().find(|t| t.captions);
    t.map_or(vec![], |t| t.clips.iter().map(|c| (c.start, c.end(), c.words().unwrap().to_string())).collect())
}
#[track_caller]
fn is(ed: &Editor, want: &[(i64, i64, &str)]) {
    assert_eq!(list(ed), want.iter().map(|w| (w.0, w.1, w.2.to_string())).collect::<Vec<_>>());
}

#[test]
fn a_dropped_file_can_be_corrected_with_the_keyboard() {
    let d = dir("caption-list");
    let f = d.join("Film.SRT");
    std::fs::write(&f, FILE).unwrap();
    let mut ed = editor();
    ed.import(vec![f], Some(Drop { row: None, frame: 0 }));
    wait(&mut ed, 2);
    let first = [(30, 90, "one two three"), (120, 150, "four")];
    is(&ed, &first);
    assert_eq!((ed.head(), ed.captions.notice.len()), (30, 1), "it shows the first one, and says what is missing");
    assert_eq!(ed.show_panel, Some(Panel::Captions));

    // a click into the words, behind the last letter
    ed.seek(0);
    frame(&mut ed, vec![]);
    let id = ed.p.tracks[2].clips[0].id;
    let area = ed.ctx.read_response(field(id)).unwrap().rect;
    click(&mut ed, area.right_center() - vec2(3.0, 0.0));
    assert_eq!((ed.head(), ed.sel.first()), (30, Some(&id)), "a click goes to that moment");
    frame(&mut ed, vec![Event::Text("!".into())]);
    is(&ed, &[(30, 90, "one two three!"), first[1]]);
    // back to between two and three, and split there
    (0..7).for_each(|_| press(&mut ed, Key::ArrowLeft, Modifiers::NONE));
    press(&mut ed, Key::Enter, Modifiers::NONE);
    is(&ed, &[(30, 60, "one two"), (60, 90, "three!"), first[1]]);
    assert_eq!(ed.head(), 60);
    // the keyboard is at the start of the new one: write there, then join both again
    frame(&mut ed, vec![Event::Text("x".into())]);
    is(&ed, &[(30, 60, "one two"), (60, 90, "xthree!"), first[1]]);
    press(&mut ed, Key::Backspace, Modifiers::NONE);
    press(&mut ed, Key::Backspace, Modifiers::NONE);
    is(&ed, &[(30, 90, "one two three!"), first[1]]);
    frame(&mut ed, vec![Event::Text("and ".into())]);
    is(&ed, &[(30, 90, "one two and three!"), first[1]]);
    // a new line, and down to the next caption and back
    press(&mut ed, Key::Enter, Modifiers::SHIFT);
    is(&ed, &[(30, 90, "one two and \nthree!"), first[1]]);
    press(&mut ed, Key::Tab, Modifiers::NONE);
    assert_eq!(ed.head(), 120);
    frame(&mut ed, vec![Event::Text("ty".into())]);
    press(&mut ed, Key::Tab, Modifiers::SHIFT);
    press(&mut ed, Key::ArrowDown, Modifiers::NONE);
    frame(&mut ed, vec![Event::Text("-".into())]);
    is(&ed, &[(30, 90, "one two and \nthree!"), (120, 150, "-fourty")]);
    // held down it only empties the text, pressed once more the caption goes
    (0..9).for_each(|_| press(&mut ed, Key::ArrowRight, Modifiers::NONE));
    let key = |pressed| Event::Key { key: Key::Backspace, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
    (0..12).for_each(|_| frame(&mut ed, vec![key(true)])); // egui sees by itself that it was not let go
    frame(&mut ed, vec![key(false)]);
    is(&ed, &[(30, 90, "one two and \nthree!"), (120, 150, "")]);
    press(&mut ed, Key::Backspace, Modifiers::NONE);
    is(&ed, &[(30, 90, "one two and \nthree!")]);

    // every step can be taken back, down to the file as it was and to nothing
    frame(&mut ed, vec![]);
    ed.ctx.memory_mut(|m| m.stop_text_input());
    frame(&mut ed, vec![]);
    let steps = ed.steps().1;
    assert!((5..15).contains(&steps), "{:?}", ed.steps().0);
    (0..steps - 1).for_each(|_| ed.undo());
    is(&ed, &first);
    ed.undo();
    assert_eq!(*ed.p, Project::default());
    (0..steps).for_each(|_| ed.redo());
    is(&ed, &[(30, 90, "one two and \nthree!")]);
    clear(&d);
}

/// A video and its captions let go together, and captions that were there before the video: the video says how large and how
/// fast the project is, and the captions keep their time.
#[test]
fn captions_and_the_first_video() {
    let d = dir("caption-video");
    let (srt, mp4) = (d.join("a.srt"), d.join("a.mp4"));
    std::fs::write(&srt, FILE).unwrap();
    make(&["-f", "lavfi", "-i", "testsrc=s=360x640:r=24000/1001:d=4.5", "-pix_fmt", "yuv420p"], &mp4);
    let film = Fps { num: 24000, den: 1001 };
    for together in [true, false] {
        let mut ed = editor();
        let at = Some(Drop { row: None, frame: 0 });
        if together {
            ed.import(vec![srt.clone(), mp4.clone()], at);
        } else {
            ed.import(vec![srt.clone()], at);
            wait(&mut ed, 2);
            ed.import(vec![mp4.clone()], at);
        }
        wait(&mut ed, 2);
        assert_eq!((ed.p.w, ed.p.h, ed.p.fps), (360, 640, film), "together: {together}");
        assert_eq!(ed.p.tracks[0].clips[0].start, 0);
        is(&ed, &[(24, 72, "one two three"), (96, 120, "four")]);
        assert_eq!(ed.p.duration(), 108, "the last caption does not make it longer");
    }
    clear(&d);
}

#[test]
fn thousands_of_captions_stay_quick() {
    let mut ed = editor();
    let cues = (0..3000)
        .map(|i| Cue { start: i * 2000, end: i * 2000 + 1500, text: format!("Caption number {i}, which has some words"), said: vec![] })
        .collect();
    let found = files::Found { cues, ..Default::default() };
    put(&mut ed, "Long", found, 0, &look(&Project::default(), false));
    frame(&mut ed, vec![]);
    let took = |ed: &mut Editor, what: &str, limit: f64, f: &mut dyn FnMut(&mut Editor, usize)| {
        let start = Instant::now();
        (0..20).for_each(|i| f(ed, i));
        let ms = start.elapsed().as_secs_f64() * 50.0;
        println!("{what}: {ms:.2} ms");
        assert!(ms < limit, "{what} takes {ms:.1} ms");
    };
    took(&mut ed, "a frame", 40.0, &mut |ed, _| frame(ed, vec![]));
    ed.ctx.memory_mut(|m| m.request_focus(field(ed.p.tracks[2].clips[2500].id)));
    ed.captions.grab = Some((ed.p.tracks[2].clips[2500].id, 0));
    (0..3).for_each(|_| frame(&mut ed, vec![]));
    took(&mut ed, "a letter", 80.0, &mut |ed, _| frame(ed, vec![Event::Text("a".into())]));
    assert!(ed.p.tracks[2].clips[2500].words().unwrap().starts_with(&"a".repeat(20)));
    took(&mut ed, "next one", 150.0, &mut |ed, _| press(ed, Key::Tab, Modifiers::NONE));
    assert_eq!(ed.head(), ed.p.tracks[2].clips[2520].start);
    took(&mut ed, "split", 400.0, &mut |ed, i| {
        let id = ed.p.tracks[2].clips[i * 100].id;
        act(ed, &mut State::default(), Do::Split(id, SplitAt::Letter(8)));
        frame(ed, vec![]);
    });
    assert_eq!(ed.p.tracks[2].clips.len(), 3020);
    // all of them move along when something comes in front of the film
    let long = ed.p.end() + 100;
    let film = Clip::new(ed.edit().id(), Kind::Material(MATERIAL_PRESETS[0].clip(ed.p.fps, long).material().unwrap().clone()), 0, long);
    let last = ed.p.end();
    ed.edit().tracks[0].clips.push(film.clone());
    ed.commit(); // the keyboard is still in a caption
    took(&mut ed, "a drag", 200.0, &mut |ed, _| {
        let front = Clip { id: ed.edit().id(), start: 0, len: 1, ..film.clone() };
        ed.redo_drag(|p| p.insert(0, front));
        frame(ed, vec![]);
    });
    assert_eq!(ed.p.tracks[2].clips.last().unwrap().end(), last + 1, "each time from how it was before the drag");
}

#[test]
fn the_look_of_one_is_the_look_of_all() {
    let mut ed = editor();
    let cue = |i: i64| Cue { start: i * 1000, end: i * 1000 + 900, text: format!("{i}"), said: vec![] };
    ed.edit().add_captions("A", (0..5).map(cue).collect(), 0, &look(&Project::default(), false));
    ed.edit().add_captions("B", (0..5).map(cue).collect(), 0, &look(&Project::default(), false));
    ed.sel = [ed.p.tracks[2].clips[1].id].into();
    let ctx = ed.ctx.clone();
    let all = |ed: &mut Editor, id: &'static str| {
        let ids = std::cell::RefCell::new(BTreeSet::new());
        ctx.run_ui(Default::default(), |ui| {
            let sel = crate::ui::inspector::Sel::new(&ed.p, &ed.sel, |_, _, _| true);
            *ids.borrow_mut() = crate::ui::inspector::text::whole_list(ed, ui, sel).ids;
        })
        .textures_delta
        .clear();
        assert_eq!(ids.borrow().len(), if id == "locked" { 1 } else { 5 }, "{id}");
        ids.into_inner()
    };
    let ids = all(&mut ed, "own list");
    assert!(ed.p.tracks[2].clips.iter().all(|c| ids.contains(&c.id)), "and not the other language");
    ed.edit().tracks[2].captions = false;
    all(&mut ed, "locked"); // a title stands for itself
}

#[test]
fn times_are_written_and_read() {
    assert_eq!([0.0, 65.44, 3723.96].map(stamp), ["0:00.0", "1:05.4", "1:02:04.0"]);
    assert_eq!(["1:05.4", "1:02:04", "7,5", "x", "-3"].map(unstamp), [Some(65.4), Some(3724.0), Some(7.5), None, None]);
}
