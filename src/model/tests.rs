use super::*;
use std::collections::BTreeSet;

fn setup() -> (Project, Vec<Id>) {
    let mut p = Project { magnetic: false, ..Default::default() };
    p.media.push(Media { id: 100, dur: 10.0, video: true, audio: true, w: 1920, h: 1080, fps: 30.0, ..Default::default() });
    p.next_id = 101;
    let ids = (0..3)
        .map(|i| {
            let (_, mut c) = p.clip_from(100, i * 90).unwrap();
            (c.len, c.src_in) = (90, 2.0);
            let id = c.id;
            p.tracks[0].clips.push(c);
            id
        })
        .collect();
    (p, ids)
}
fn starts(p: &Project) -> Vec<(i64, i64)> {
    p.tracks[0].clips.iter().map(|c| (c.start, c.len)).collect()
}
fn set(ids: &[Id]) -> BTreeSet<Id> {
    ids.iter().copied().collect()
}

#[test]
fn trims_and_cuts() {
    let (mut p, id) = setup();
    p.trim_start(id[1], 100, false);
    assert_eq!(starts(&p), [(0, 90), (100, 80), (180, 90)]);
    assert!((p.clip(id[1]).unwrap().src_in - (2.0 + 10.0 / 30.0)).abs() < 1e-9);
    p.trim_start(id[1], 0, false);
    assert_eq!(p.clip(id[1]).unwrap().start, 90);
    p.trim_end(id[1], 9999, false);
    assert_eq!(p.clip(id[1]).unwrap().end(), 180);
    p.trim_end(id[2], 9999, false);
    assert_eq!(p.clip(id[2]).unwrap().len, 240, "stops at the end of the source");
    p.trim_end(id[0], 60, true);
    assert_eq!(starts(&p), [(0, 60), (60, 90), (150, 240)]);
    p.roll(id[0], 70);
    assert_eq!(starts(&p), [(0, 70), (70, 80), (150, 240)]);
    p.slide(id[1], -20);
    assert_eq!(starts(&p), [(0, 50), (50, 80), (130, 260)]);
    p.slip(id[1], -9999);
    assert_eq!(p.clip(id[1]).unwrap().src_in, 0.0);
    p.delete(&set(&[id[1]]), true);
    assert_eq!(starts(&p), [(0, 50), (50, 260)]);
}

#[test]
fn split_keeps_the_picture() {
    for reverse in [false, true] {
        let (mut p, id) = setup();
        let c = p.clip_mut(id[0]).unwrap();
        (c.reverse, c.speed) = (reverse, 1.5);
        c.anim(Param::X).keys = vec![Key { t: 0, v: 0.0, ease: Ease::Linear }, Key { t: 90, v: 9.0, ease: Ease::Linear }];
        let shot = |p: &Project, f: i64| {
            let c = &p.tracks[0].clips[p.tracks[0].at(f).unwrap()];
            let k = f - c.start;
            let k2 = if c.reverse { c.len - 1 - k } else { k };
            (c.src_in + p.fps.secs(k2) * c.speed, c.get(Param::X, k as f64))
        };
        let before: Vec<_> = (0..90).map(|f| shot(&p, f)).collect();
        assert!(p.split(id[0], 0).is_none());
        p.split(id[0], 31).unwrap();
        for f in 0..90 {
            let (a, b) = (before[f as usize], shot(&p, f));
            assert!((a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-4, "frame {f} reverse {reverse}: {a:?} {b:?}");
        }
    }
}

#[test]
fn moving() {
    let (mut p, id) = setup();
    p.move_clips(&set(&[id[0]]), 100, 0);
    assert_eq!(p.clip(id[0]).unwrap().start, 0, "no room nearby, goes back");
    p.move_clips(&set(&[id[0]]), 200, 0);
    assert_eq!(p.clip(id[0]).unwrap().start, 270);
    p.move_clips(&set(&[id[1]]), -500, 1);
    let v = p.of_kind(TrackKind::Video);
    assert_eq!((v.len(), p.find(id[1])), (2, Some((v[1], 0))));
    assert_eq!(p.clip(id[1]).unwrap().start, 0);

    let (mut p, id) = setup();
    p.magnetic = true;
    p.move_clips(&set(&[id[0]]), 140, 0);
    assert_eq!(p.tracks[0].clips.iter().map(|c| c.id).collect::<Vec<_>>(), [id[1], id[0], id[2]]);
    assert_eq!(starts(&p), [(0, 90), (90, 90), (180, 90)]);
    p.tracks[0].lock = true;
    let same = p.clone();
    p.delete(&set(&id), true);
    p.trim_end(id[0], 3, true);
    assert_eq!(p, same, "locked tracks do not change");
}

#[test]
fn insert_overwrite_speed_fps() {
    let (mut p, id) = setup();
    let c = Clip::new(p.id(), Kind::Text(TextStyle::default()), 45, 30);
    p.insert(0, c.clone());
    assert_eq!(starts(&p), [(0, 45), (45, 30), (75, 45), (120, 90), (210, 90)]);
    let (mut p, _) = (setup().0, ());
    p.overwrite(0, Clip { start: 80, ..c });
    assert_eq!(starts(&p), [(0, 80), (80, 30), (110, 70), (180, 90)]);
    let (mut p, _) = setup();
    p.set_speed(id[0], 0.5);
    assert_eq!(starts(&p), [(0, 180), (180, 90), (270, 90)]);
    p.set_fps(Fps { num: 24000, den: 1001 });
    assert_eq!(starts(&p), [(0, 144), (144, 72), (216, 72)]);
    let f = p.fps;
    assert!((0..100_000).all(|i| f.frame_of_sample(f.sample(i)) == i));
}

#[test]
fn files() {
    let dir = std::env::temp_dir().join(format!("rustcut-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("клип.mp4"), "x").unwrap();
    let (mut p, _) = setup();
    p.media[0].path = r"D:\gone\клип.mp4".into();
    let f = dir.join("a.rustcut");
    p.save(&f).unwrap();
    let q = Project::load(&f).unwrap();
    assert_eq!(q.media[0].path, dir.join("клип.mp4"));
    assert_eq!(q.tracks, p.tracks);
    p.tracks[0].clips[0].speed = 0.0;
    p.save(&f).unwrap();
    assert!(Project::load(&f).unwrap_err().contains("damaged"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn linked_clips_follow_the_main_track() {
    let (mut p, id) = setup();
    p.magnetic = true;
    let mut text = |p: &mut Project, at| {
        let c = Clip::new(p.id(), Kind::Text(TextStyle::default()), at, 30);
        let id = c.id;
        p.insert(1, c);
        id
    };
    p.tracks.insert(1, Track { clips: vec![], ..p.tracks[0].clone() });
    let (a, b, c) = (text(&mut p, 10), text(&mut p, 100), text(&mut p, 200));
    let before = p.clone();
    let at = |p: &Project| [a, b, c].map(|id| p.clip(id).unwrap().start);
    // the first clip goes away: what sat on it stays, the rest moves up as far as there is room
    p.delete(&set(&[id[0]]), false);
    p.pack_main();
    p.follow_main(&before);
    assert_eq!(starts(&p), [(0, 90), (90, 90)]);
    assert_eq!(at(&p), [10, 40, 110]);
    // a longer first clip pushes the others right
    let mut p = before.clone();
    p.trim_end(id[0], 120, true);
    p.follow_main(&before);
    assert_eq!(at(&p), [10, 130, 230]);
    let mut p = Project { linked: false, ..before.clone() };
    p.trim_end(id[0], 120, true);
    p.follow_main(&before);
    assert_eq!(at(&p), [10, 100, 200]);
}

#[test]
fn easing() {
    for e in Ease::all().into_iter().chain([Ease::In, Ease::Out, Ease::Spring { stiffness: 100.0, damping: 20.0, mass: 1.0 }]) {
        let name = e.name();
        assert_eq!((e.at(0.0), e.at(1.0)), (0.0, 1.0), "{name}");
        assert!((0..=1000).all(|i| (-1.0..=2.0).contains(&e.at(i as f32 / 1000.0))), "{name} leaves its range");
        assert!(e.at(1e-4).abs() < 0.02, "{name} starts with a jump");
        if !matches!(e, Ease::Hold | Ease::Steps(_)) {
            assert!((e.at(1.0 - 1e-4) - 1.0).abs() < 0.02, "{name} ends with a jump");
        }
        let text = serde_json::to_string(&e).unwrap();
        assert_eq!(serde_json::from_str::<Ease>(&text).unwrap(), e);
    }
    let names: BTreeSet<String> = Ease::all().iter().map(|e| e.name()).collect();
    assert_eq!(names.len(), Ease::all().len());
    // css ease-in-out, value from the spec's own formula
    assert!((Ease::Bezier(0.42, 0.0, 0.58, 1.0).at(0.25) - 0.1292).abs() < 1e-3);
    // saved by the first version, with the shapes they had then
    for (name, half) in [("Linear", 0.25), ("Hold", 0.0), ("In", 0.015625), ("Out", 0.578125), ("InOut", 0.15625)] {
        let a: Anim =
            serde_json::from_str(&format!(r#"{{"v":0.0,"keys":[{{"t":0,"v":0.0,"ease":"{name}"}},{{"t":4,"v":1.0,"ease":"Linear"}}]}}"#))
                .unwrap();
        assert_eq!(a.at(1.0), half, "{name}");
        assert_eq!((a.at(-5.0), a.at(4.0), a.at(99.0)), (0.0, 1.0, 1.0));
    }
}

#[test]
fn after_the_last_key() {
    let key = |t, v| Key { t, v, ease: Ease::Linear };
    let a = |after| Anim { v: 0.0, keys: vec![key(10, 0.0), key(20, 1.0)], after };
    for (after, want) in [
        (After::Hold, [0.0, 0.5, 1.0, 1.0, 1.0]),
        (After::Loop, [0.0, 0.5, 0.0, 0.3, 0.5]),
        (After::PingPong, [0.0, 0.5, 1.0, 0.7, 0.5]),
        (After::Times(2), [0.0, 0.5, 0.0, 0.3, 1.0]),
        (After::Continue, [0.0, 0.5, 1.0, 1.3, 2.5]),
    ] {
        for (t, w) in [5.0, 15.0, 20.0, 23.0, 35.0].into_iter().zip(want) {
            assert!((a(after).at(t) - w).abs() < 1e-3, "{after:?} at {t}: {} instead of {w}", a(after).at(t));
        }
    }
    // keys on top of each other must not break anything
    let same = Anim { v: 0.0, keys: vec![key(3, 1.0), key(3, 2.0)], after: After::Loop };
    assert!(same.at(9.0).is_finite());
}
