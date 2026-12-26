use super::*;
use crate::media::tests::{clear, dir, make};
use crate::render::{Gpu, Renderer};
use crate::ui::{Action, Drop};
use std::time::Instant;

fn wait(ed: &mut Editor, done: impl Fn(&Editor) -> bool) {
    let start = Instant::now();
    while !done(ed) {
        assert!(start.elapsed().as_secs() < 60, "{:?}", ed.toasts);
        std::thread::sleep(Duration::from_millis(5));
        ed.tick();
        ed.settle();
    }
}

fn scan(ed: &mut Editor) -> Review {
    ed.act(Action::FindScenes);
    wait(ed, |e| e.scenes.as_ref().is_none_or(|s| s.found.is_some()));
    let review = ed.scenes.take().unwrap();
    assert!(review.current(&ed.p));
    review
}

#[test]
fn review_marks_or_splits_in_one_undo_step() {
    let d = dir("scene-action");
    let file = d.join("shots.mp4");
    let input = "color=black:s=128x72:r=30:d=3,format=yuv420p,geq=lum='16+200*between(N,30,59)':cb=128:cr=128";
    make(&["-f", "lavfi", "-i", input, "-c:v", "libx264"], &file);
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.import(vec![file], Some(Drop { row: None, frame: 0 }));
    wait(&mut ed, |e| e.importing == 0);
    let id = *ed.sel.first().unwrap();
    ed.edit().magnetic = false;
    let c = ed.edit().clip_mut(id).unwrap();
    c.start = 47;
    c.marks.push(Marker { t: 30, name: "Keep me".into(), ..Default::default() });
    ed.settle();
    let before = ed.p.clone();

    // Let a scan finish without dispatching the answer. It must not fill a successor's window.
    ed.edit().clip_mut(id).unwrap().len = 20;
    ed.settle();
    ed.act(Action::FindScenes);
    let start = Instant::now();
    while ed.scenes.as_ref().unwrap().progress.load(Ordering::Relaxed) < 19 {
        assert!(start.elapsed().as_secs() < 60);
        std::thread::sleep(Duration::from_millis(5));
    }
    ed.act(Action::Deselect);
    assert!(ed.scenes.is_none());
    ed.undo();
    let review = scan(&mut ed);
    assert_eq!(*ed.p, *before);
    review.finish(&mut ed, Choice::Mark);
    ed.settle();
    let marks = &ed.p.clip(id).unwrap().marks;
    assert_eq!(marks.len(), 2);
    assert_eq!(marks[0].name, "Keep me");
    assert_eq!((marks[1].t, marks[1].note.as_str()), (60, "Scene change"));
    let marked = ed.p.clone();
    scan(&mut ed).finish(&mut ed, Choice::Mark);
    ed.settle();
    assert_eq!(*ed.p, *marked);
    scan(&mut ed).finish(&mut ed, Choice::Split);
    ed.settle();
    assert_eq!(ed.p.tracks[0].clips.iter().map(|c| c.marks.len()).sum::<usize>(), 2);
    assert_eq!(ed.p.marks().iter().map(|m| m.0).collect::<Vec<_>>(), [77, 107]);
    ed.undo();
    assert_eq!(*ed.p, *marked);
    ed.undo();
    assert_eq!(*ed.p, *before);

    scan(&mut ed).finish(&mut ed, Choice::Split);
    ed.settle();
    let pieces = |e: &Editor| e.p.tracks[0].clips.iter().map(|c| (c.start, c.len, c.src_in)).collect::<Vec<_>>();
    assert_eq!(pieces(&ed), [(47, 30, 0.0), (77, 30, 1.0), (107, 30, 2.0)]);
    let saved = d.join("cut.rustcut");
    ed.p.save(&saved).unwrap();
    assert_eq!(Project::load(&saved).unwrap(), *ed.p);
    ed.undo();
    assert_eq!(*ed.p, *before);

    let mut review = scan(&mut ed);
    review.skipped.insert(30);
    review.finish(&mut ed, Choice::Split);
    ed.settle();
    assert_eq!(pieces(&ed), [(47, 60, 0.0), (107, 30, 2.0)]);
    ed.undo();
    ed.act(Action::FindScenes);
    ed.edit().clip_mut(id).unwrap().len -= 1;
    show(&mut ed, &egui::Context::default());
    assert!(ed.scenes.is_none());
    ed.act(Action::FindScenes);
    ed.replace_project((*before).clone(), None);
    assert!(ed.scenes.is_none());
    drop(ed);
    clear(&d);
}

#[test]
fn only_single_ordinary_videos_can_be_analysed() {
    let mut p = crate::model::fuzz::start();
    let (_, c) = p.clip_from(p.media[0].id, 0).unwrap();
    let id = c.id;
    p.tracks[0].clips.push(c);
    assert!(target(&p, id).is_ok());
    p.tracks[0].lock = true;
    assert!(target(&p, id).is_err());
    p.tracks[0].lock = false;
    p.clip_mut(id).unwrap().group = Some(22);
    assert!(target(&p, id).is_err());
    p.clip_mut(id).unwrap().group = None;
    p.clip_mut(id).unwrap().freeze = true;
    assert!(target(&p, id).is_err());
    p.clip_mut(id).unwrap().freeze = false;
    p.start_ramp(id);
    assert!(target(&p, id).is_err());
    for idx in [3, 4] {
        let (_, other) = p.clip_from(p.media[idx].id, 0).unwrap();
        let other_id = other.id;
        p.tracks[0].clips.push(other);
        assert!(target(&p, other_id).is_err());
    }
}
