//! The editor as a whole, without a window: random edits and commands, and whether undo, picture and sound hold.
use crate::audio::Mixer;
use crate::media::tests::{clear, dir, make};
use crate::model::fuzz::{Dice, sound, start, step};
use crate::model::*;
use crate::render::{Gpu, Renderer};
use crate::ui::{Action, Drop, Editor, Swap};
use std::sync::Arc;

/// The same project, whichever timeline is open: going to another one is no step.
fn same(a: &Project, b: &Project) -> bool {
    let mut b = b.clone();
    b.open_line(a.open);
    Project { next_id: a.next_id, ..b } == *a
}

#[test]
fn random_commands_can_be_undone() {
    let number = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let d = dir("commands");
    let video = |secs: &str| format!("testsrc=s=64x36:r=30:d={secs}");
    let tone = |secs: &str| format!("sine=440:d={secs}");
    let make = |name: &str, args: &[&str]| {
        let f = d.join(name);
        make(args, &f);
        f
    };
    let files = [
        make("a.mp4", &["-f", "lavfi", "-i", &video("10"), "-f", "lavfi", "-i", &tone("10"), "-pix_fmt", "yuv420p"]),
        make("b.mp4", &["-f", "lavfi", "-i", &video("0.21"), "-pix_fmt", "yuv420p"]),
        make(
            "c.mkv",
            &[
                "-f",
                "lavfi",
                "-i",
                &video("3.337"),
                "-f",
                "lavfi",
                "-i",
                &tone("3.3"),
                "-map",
                "0",
                "-map",
                "1",
                "-map",
                "1",
                "-map",
                "1",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
            ],
        ),
        make("d.png", &["-f", "lavfi", "-i", &video("1"), "-frames:v", "1"]),
        make("e.wav", &["-f", "lavfi", "-i", &tone("61.7")]),
    ];
    let mut first = start();
    first.media.iter_mut().zip(&files).for_each(|(m, f)| m.path = f.clone());

    // no dialogs, no files, no windows
    use Action::*;
    let no = [
        New,
        Open,
        Projects,
        Save,
        SaveAs,
        Import,
        ImportCaptions,
        Export,
        Settings,
        Tutorial,
        Undo,
        Redo,
        SourceInsert,
        SourceOverwrite,
        SourceEnd,
        Fullscreen,
        ScrubSound,
        FillRoom,
    ];
    let acts: Vec<Action> = Action::ALL.iter().copied().filter(|a| !no.contains(a)).collect();

    let ctx = eframe::egui::Context::default();
    let mut ed = Editor::new(ctx, Renderer::new(Gpu::headless().unwrap()));
    ed.settings.undo_steps = 10_000;
    let (mut mixer, mut block) = (Mixer::new(None), vec![[0f32; 2]; 700]);
    let begin = std::time::Instant::now();
    let more = |seed| number("FUZZ_SECS").map_or(seed <= 12, |s| begin.elapsed().as_secs() < s);
    let mut words = std::collections::BTreeSet::new();
    let mut seed = number("FUZZ_SEED").unwrap_or(1);
    while more(seed) {
        let mut dice = Dice::new(seed);
        ed.replace_project(first.clone(), None);
        let mut states = vec![ed.p.clone()];
        for n in 0..80 {
            let clips: Vec<Id> = ed.p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
            if dice.below(3) == 0 {
                ed.sel = (0..dice.below(4)).filter_map(|_| dice.pick(&clips)).collect();
                let f = dice.frame(ed.p.duration());
                ed.seek(f);
            }
            let what = match dice.below(4) {
                0 | 1 => step(ed.edit(), &mut dice),
                2 => {
                    // several steps of one drag count once
                    let (sel, by) = (ed.selected(), dice.below(200) as i64 - 100);
                    for part in [3, 2, 1] {
                        ed.redo_drag(|p| p.move_clips(&sel, by / part, TrackKind::Video, 0));
                    }
                    format!("drag {sel:?} by {by}")
                }
                _ => {
                    let a = dice.pick(&acts).unwrap();
                    ed.act(a);
                    format!("{a:?} at {}", ed.head())
                }
            };
            ed.play(0.0);
            ed.settle();
            let last = states.last_mut().unwrap();
            if !same(&ed.p, last) {
                states.push(ed.p.clone());
            } else {
                *last = ed.p.clone(); // no step for a number that was used up
            }
            let steps = ed.steps().1;
            assert!(steps == states.len() - 1, "seed {seed}, edit {n}, {what}: {steps} steps, {} states", states.len());
            if let Err(e) = sound(&ed.p) {
                panic!("seed {seed}, edit {n}, {what}\n{e}");
            }
            // decoders of all the clips that ever were would be too many
            if n % 8 == 0 {
                let f = dice.frame(ed.p.duration());
                ed.renderer.pool.step = dice.below(5) as i64 - 2;
                let p = ed.p.clone();
                ed.renderer.draw(&p, f, (160, 90), false);
                ed.renderer.pool.close_unused(std::time::Duration::ZERO);
                mixer.mix(&p, &ed.bank, p.fps.sample(f), if dice.yes() { 1 } else { -1 }, &mut block);
                assert!(block.iter().flatten().all(|v| v.is_finite()), "seed {seed}, edit {n}: {what}");
            }
            if ed.p.duration() > 5_000_000 {
                break;
            }
        }
        // every step has words, and leads to the state it says
        let (names, now) = ed.steps();
        assert!(
            (names.len(), now) == (states.len(), states.len() - 1) && names.iter().all(|n| !n.is_empty() && !n.contains("{}")),
            "{names:?}"
        );
        words.extend(names.iter().map(|n| n.to_string()));
        for n in [0, now / 2, now] {
            ed.go_to_step(n);
            assert!(same(&ed.p, &states[n]) && same(&ed.step(now).unwrap(), &states[now]), "seed {seed}: step {n}");
        }
        let last = ed.p.clone();
        for want in states.iter().rev().skip(1) {
            ed.undo();
            assert!(same(&ed.p, want), "seed {seed}: undo gives another project");
        }
        assert!(!ed.can_undo());
        while ed.can_redo() {
            ed.redo();
        }
        assert!(same(&ed.p, &last) && !Arc::ptr_eq(&ed.p, &states[0]), "seed {seed}: redo gives another project");
        seed += 1;
    }
    println!("{} projects, steps: {words:#?}", seed - 1);
    drop(ed);
    clear(&d);
}

#[test]
fn a_folder_lines_up_and_files_are_replaced() {
    let d = dir("lineup");
    std::fs::create_dir_all(d.join("in/deep")).unwrap();
    let video = |name: &str, secs: &str| {
        make(&["-f", "lavfi", "-i", &format!("color=red:s=64x36:r=30:d={secs}"), "-pix_fmt", "yuv420p"], &d.join(name));
    };
    video("in/1 long.mp4", "3");
    video("in/2.mp4", "0.5");
    video("in/deep/3.mp4", "1");
    video("other.mp4", "1");
    for name in ["in/a.wav", "in/b.wav"] {
        make(&["-f", "lavfi", "-i", "sine=440:d=2"], &d.join(name));
    }
    std::fs::write(d.join("in/broken.mp4"), "x").unwrap();
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.replace_project(Project::default(), None);
    let wait = |ed: &mut Editor, done: &dyn Fn(&Editor) -> bool| {
        let start = std::time::Instant::now();
        while !done(ed) {
            assert!(start.elapsed().as_secs() < 60);
            std::thread::sleep(std::time::Duration::from_millis(5));
            ed.tick();
            ed.settle();
        }
    };
    ed.import(vec![d.join("in")], Some(Drop { row: None, frame: 0 }));
    wait(&mut ed, &|ed| ed.importing == 0);
    let shown = |ed: &Editor, t: usize| {
        let name = |c: &Clip| ed.p.media_of(c).unwrap().name.clone();
        ed.p.tracks[t].clips.iter().map(|c| (name(c), c.start, c.len)).collect::<Vec<_>>()
    };
    let want = |all: &[(&str, i64, i64)]| all.iter().map(|(n, s, l)| (n.to_string(), *s, *l)).collect::<Vec<_>>();
    assert_eq!(shown(&ed, 0), want(&[("1 long.mp4", 0, 90), ("2.mp4", 90, 15), ("3.mp4", 105, 30)]));
    assert_eq!(shown(&ed, 1), want(&[("a.wav", 0, 60), ("b.wav", 60, 60)]));
    assert_eq!((ed.p.tracks.len(), ed.sel.len()), (2, 5));
    assert!(ed.toasts.iter().any(|t| t.0.starts_with("broken.mp4")));

    // let go between two clips of the main track, they make room
    ed.import(vec![d.join("other.mp4")], Some(Drop { row: Some((TrackKind::Video, 0)), frame: 88 }));
    wait(&mut ed, &|ed| ed.importing == 0);
    assert_eq!(shown(&ed, 0)[1..3], want(&[("other.mp4", 90, 30), ("2.mp4", 120, 15)]));

    let id = ed.p.tracks[0].clips[0].id;
    ed.replace_with(Swap::Clip(id), d.join("other.mp4"));
    wait(&mut ed, &|ed| ed.p.media_of(ed.p.clip(id).unwrap()).unwrap().name == "other.mp4");
    // shorter, and the magnet closes the gap
    assert_eq!(shown(&ed, 0)[..2], want(&[("other.mp4", 0, 30), ("other.mp4", 30, 30)]));
    ed.undo();
    assert_eq!(shown(&ed, 0)[0], want(&[("1 long.mp4", 0, 90)])[0]);
    drop(ed);
    clear(&d);
}

#[test]
fn into_a_compound_clip_and_back() {
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.replace_project(Project::default(), None);
    let done = |ed: &mut Editor, a: Action| {
        ed.act(a);
        ed.settle();
    };
    for at in [0, 90, 180] {
        let p = ed.edit();
        let id = p.id();
        p.tracks[0].clips.push(Clip::new(id, Kind::Text(TextStyle { text: format!("{at}"), ..Default::default() }), at, 90));
        ed.settle();
    }
    done(&mut ed, Action::LeaveTimeline);
    assert!(ed.way().is_empty(), "with a single timeline there is nothing to say");
    ed.sel = ed.p.tracks[0].clips[1..].iter().map(|c| c.id).collect();
    done(&mut ed, Action::MakeCompound);
    let clip = *ed.sel.first().unwrap();
    let (main, steps) = (ed.p.open, ed.steps().1);
    assert_eq!((ed.p.tracks[0].clips.len(), ed.way(), steps), (2, vec![main], 4));

    // in at the picture that is on screen, and back to where one was
    ed.seek(100);
    done(&mut ed, Action::OpenCompound);
    let inner = ed.p.open;
    assert_eq!((ed.way(), ed.head(), ed.steps().1), (vec![main, inner], 10, steps));
    ed.seek(33);
    let first = ed.p.tracks[0].clips[0].id;
    ed.edit().trim_end(first, 60, true);
    ed.settle();
    assert_eq!(ed.steps().1, steps + 1);
    done(&mut ed, Action::LeaveTimeline);
    assert_eq!((ed.p.open, ed.head(), ed.sel.clone(), ed.steps().1), (main, 100, [clip].into(), steps + 1));
    assert_eq!(ed.p.clip(clip).unwrap().len, 150);

    // seen from inside the main timeline still has all of it
    ed.enter(clip);
    let (around, at) = ed.seen_from(main);
    assert_eq!((at, around.tracks[0].clips.len()), (100, 2));
    let m = around.media_of(around.clip(clip).unwrap()).unwrap();
    assert_eq!(around.inside(m).unwrap().tracks[0].clips.len(), 2);
    ed.seek(33);
    ed.leave();

    // undo goes to where the change was, and redo shows it there too
    ed.undo();
    assert_eq!((ed.p.open, ed.head(), ed.p.tracks[0].clips[0].len), (inner, 33, 90));
    ed.open_line(main);
    assert_eq!((ed.p.clip(clip).unwrap().len, ed.can_redo()), (180, true), "looking around does not cost the redo");
    ed.redo();
    assert_eq!((ed.p.open, ed.p.tracks[0].clips[0].len), (inner, 60));
    // far back there was no such timeline
    ed.go_to_step(1);
    assert_eq!((ed.p.open, ed.p.tracks[0].clips.len(), ed.way().len()), (0, 1, 0));
    ed.go_to_step(steps + 1);
    ed.open_line(main);

    // put into itself it is refused, and the same clip in another place is not
    ed.sel = [clip].into();
    done(&mut ed, Action::Copy);
    done(&mut ed, Action::Paste);
    assert_eq!(ed.p.uses(inner), 2);
    ed.enter(clip);
    let before = ed.p.clone();
    done(&mut ed, Action::Paste);
    assert!(same(&ed.p, &before) && ed.toasts.iter().any(|t| t.0.contains("lie in itself")), "{:?}", ed.toasts);
    done(&mut ed, Action::LeaveTimeline);
    ed.sel = [clip].into();
    done(&mut ed, Action::MakeIndependent);
    assert_eq!(ed.p.uses(inner), 1);
    ed.sel = [clip].into();
    done(&mut ed, Action::TakeApart);
    assert!(ed.sel.len() == 2 && ed.p.clip(clip).is_none());
    done(&mut ed, Action::NewTimeline);
    assert_eq!((ed.p.end(), ed.way().len()), (0, 2));
}

/// Numbers mean other things in another project: a track that cuts, a file a transition goes by.
#[test]
fn clips_go_to_another_project() {
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    let mut p = Project::default();
    let file = |id, name: &str| Media {
        id,
        path: name.into(),
        name: name.into(),
        dur: 9.0,
        video: true,
        w: 64,
        h: 36,
        fps: 30.0,
        ..Default::default()
    };
    p.media = vec![file(20, "guide.png"), file(21, "film.mp4")];
    let mut c = Clip::new(30, Kind::Media(21), 0, 60);
    c.trans = Some(Trans { picture: Some(20), ..Trans::new("to_luma", 10) });
    c.matte = Some(Matte { track: 7, luma: false, invert: false });
    p.tracks[0].clips.push(c);
    p.next_id = 40;
    ed.replace_project(p, None);
    ed.sel = [30].into();
    ed.copy();
    let mut other = Project { next_id: 40, ..Default::default() };
    // the same numbers, and something else behind them
    other.media = vec![file(20, "holiday.mp4")];
    other.tracks[0].id = 7;
    ed.replace_project(other, None);
    ed.act(Action::Paste);
    ed.settle();
    let c = ed.p.tracks[0].clips[0].clone();
    assert_eq!(ed.p.media_of(&c).unwrap().name, "film.mp4");
    assert_eq!(ed.p.media(c.trans.unwrap().picture.unwrap()).unwrap().name, "guide.png");
    assert_eq!(c.matte, None);

    // a copy of a background is one too, it does not cover the film
    let ground = Clip { id: ed.edit().id(), ..MATERIAL_PRESETS[0].clip(Fps { num: 30, den: 1 }, 60) };
    ed.edit().place_under(ground.clone());
    ed.settle();
    ed.sel = ed.p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    ed.copy();
    ed.seek(0);
    ed.act(Action::Paste);
    let of =
        |under| ed.p.tracks.iter().filter(|t| t.under == under).flat_map(|t| &t.clips).map(|c| c.kind == ground.kind).collect::<Vec<_>>();
    assert_eq!((of(true), of(false)), (vec![true; 2], vec![false; 2]));
}

/// What was put on a clip from the library is seen: the transition plays, and the playhead goes to a clip that is elsewhere.
#[test]
fn a_plus_shows_what_it_did() {
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    let mut p = Project::default();
    let fps = p.fps.f64() as i64;
    for id in 1..=3 {
        let c = Clip::new(id, Kind::Text(TextStyle { text: "a".into(), ..Default::default() }), (id as i64 - 1) * 10 * fps, 10 * fps);
        p.tracks[0].clips.push(c);
    }
    p.next_id = 4;
    p.tracks[0].clips[1].trans = Some(Trans::new("to_dissolve", fps / 2));
    ed.replace_project(p, None);
    ed.show_turn(2);
    assert!(ed.rate == 1.0);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while ed.rate != 0.0 && std::time::Instant::now() < end {
        ed.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // it stopped by itself and rests before the cut, where the old picture still is alone
    let before = 10 * fps - ed.head();
    assert!(ed.rate == 0.0 && before > fps / 4 && before < fps, "{before} frames before the cut");
    // an effect on the last clip, then on one the playhead is on already
    ed.go_see(&[3].into());
    assert_eq!(ed.head(), 21 * fps);
    ed.seek(25 * fps);
    ed.go_see(&[3, 1].into());
    assert_eq!(ed.head(), 25 * fps);
    ed.go_see(&[1].into());
    assert_eq!(ed.head(), 9 * fps - 1);
}

#[test]
fn duplicate_is_about_the_selection_and_not_about_the_clipboard() {
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    let mut p = Project::default();
    p.tracks[0].clips = vec![Clip::new(1, Kind::Adjust, 0, 30), Clip::new(2, Kind::Adjust, 30, 20)];
    p.next_id = 3;
    ed.replace_project(p, None);
    ed.sel = [1].into();
    ed.act(Action::Copy);
    ed.sel.clear();
    let before = ed.p.clone();
    ed.act(Action::Duplicate);
    assert_eq!(ed.p, before, "nothing is selected, so there is nothing to duplicate");
    ed.sel = [2].into();
    ed.act(Action::Duplicate);
    let lens: Vec<_> = ed.p.tracks[0].clips.iter().map(|c| (c.start, c.len)).collect();
    assert_eq!(lens, [(0, 30), (30, 20), (50, 20)]);
}

#[test]
fn menus_only_offer_what_does_something() {
    let mut ed = Editor::new(eframe::egui::Context::default(), Renderer::new(Gpu::headless().unwrap()));
    let only_with_clips = [Action::Copy, Action::Paste, Action::Delete, Action::Group, Action::Ungroup, Action::Split, Action::Stand3D];
    assert!(only_with_clips.iter().all(|a| !ed.can(*a)));
    ed.act(Action::AddText);
    ed.act(Action::AddText);
    assert!(ed.focus_text, "what is typed now is the text and no shortcut");
    assert!(ed.can(Action::Copy) && ed.can(Action::Split) && !ed.can(Action::Group) && !ed.can(Action::Paste));
    ed.act(Action::SelectAll);
    assert!(ed.can(Action::Group) && !ed.can(Action::Ungroup) && !ed.can(Action::OpenCompound));
    ed.act(Action::Group);
    ed.act(Action::Copy);
    assert!(ed.can(Action::Ungroup) && ed.can(Action::Paste) && ed.can(Action::PasteSettings));
    ed.act(Action::Deselect);
    assert!(!ed.can(Action::Copy) && !ed.can(Action::PasteSettings) && ed.can(Action::Paste));
}
