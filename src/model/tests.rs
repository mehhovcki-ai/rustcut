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
    p.move_clips(&set(&[id[0]]), 100, TrackKind::Video, 0);
    assert_eq!(p.clip(id[0]).unwrap().start, 0, "no room nearby, goes back");
    p.move_clips(&set(&[id[0]]), 200, TrackKind::Video, 0);
    assert_eq!(p.clip(id[0]).unwrap().start, 270);
    p.move_clips(&set(&[id[1]]), -500, TrackKind::Video, 1);
    let v = p.of_kind(TrackKind::Video);
    assert_eq!((v.len(), p.find(id[1])), (2, Some((v[1], 0))));
    assert_eq!(p.clip(id[1]).unwrap().start, 0);

    let (mut p, id) = setup();
    p.magnetic = true;
    p.move_clips(&set(&[id[0]]), 140, TrackKind::Video, 0);
    assert_eq!(p.tracks[0].clips.iter().map(|c| c.id).collect::<Vec<_>>(), [id[1], id[0], id[2]]);
    assert_eq!(starts(&p), [(0, 90), (90, 90), (180, 90)]);
    p.tracks[0].lock = true;
    let same = p.clone();
    p.delete(&set(&id), true);
    p.trim_end(id[0], 3, true);
    assert_eq!(p, same, "locked tracks do not change");
}

#[test]
fn a_block_of_clips_keeps_its_shape() {
    let (mut p, id) = setup();
    p.move_clips(&set(&[id[1]]), -90, TrackKind::Video, 1);
    p.move_clips(&set(&[id[0], id[1]]), 0, TrackKind::Video, -1);
    assert_eq!((p.find(id[0]).unwrap().0, p.find(id[1]).unwrap().0), (0, 2), "no track below, both stay");
    p.move_clips(&set(&[id[0], id[1]]), 0, TrackKind::Video, 1);
    let v = p.of_kind(TrackKind::Video);
    assert_eq!((v.len(), p.find(id[0]).unwrap().0, p.find(id[1]).unwrap().0), (3, v[1], v[2]));
}

#[test]
fn split_takes_the_group_along() {
    let (mut p, id) = setup();
    p.detach_audio(id[0]);
    let right = p.split(id[0], 40).unwrap();
    assert_eq!(p.tracks[1].clips.iter().map(|c| (c.start, c.len)).collect::<Vec<_>>(), [(0, 40), (40, 50)]);
    assert_eq!(p.with_groups(&set(&[id[0]])).len(), 2);
    assert_eq!(p.with_groups(&set(&[right])), set(&[right, p.tracks[1].clips[1].id]));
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
    // moved together with the folder the media was in
    std::fs::create_dir_all(dir.join("shots")).unwrap();
    std::fs::rename(dir.join("клип.mp4"), dir.join("shots/клип.mp4")).unwrap();
    p.media[0].path = "/old/film/shots/клип.mp4".into();
    assert_eq!((p.relink(&dir), p.media[0].path.clone()), (1, dir.join("shots/клип.mp4")));
    p.tracks[0].clips[0].speed = 0.0;
    p.save(&f).unwrap();
    assert!(Project::load(&f).unwrap_err().contains("damaged"));
    std::fs::write(&f, r#"{"version": 2, "shape": "round"}"#).unwrap();
    assert!(Project::load(&f).unwrap_err().contains("newer"));
    // a save that fails keeps the old file and leaves nothing behind
    let taken = dir.join("folder.rustcut");
    std::fs::create_dir_all(taken.join("full")).unwrap();
    assert!(p.save(&taken).is_err() && taken.join("full").is_dir());
    assert!(std::fs::read_dir(&dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with("tmp")));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn linked_clips_follow_the_main_track() {
    let (mut p, id) = setup();
    p.magnetic = true;
    let text = |p: &mut Project, at| {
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
fn three_point_editing() {
    let (p, id) = setup();
    let put = |marks, how, range, head| {
        let mut p = Project { range, ..p.clone() };
        let c = p.put(100, marks, Take::Both, how, head).and_then(|c| p.clip(c)).unwrap().clone();
        assert!(how == Put::End || p.range.is_none(), "a filled range is used up");
        assert!(p.tracks[0].clips.windows(2).all(|w| w[0].end() <= w[1].start));
        (c.start, c.len, (c.src_in * 30.0).round() as i64, starts(&p))
    };
    let (a, b) = (Some(1.0), Some(3.0));
    // no range: the marked part at the playhead
    assert_eq!(put((a, b), Put::Insert, None, 90), (90, 60, 30, vec![(0, 90), (90, 60), (150, 90), (240, 90)]));
    assert_eq!(put((a, b), Put::Overwrite, None, 90), (90, 60, 30, vec![(0, 90), (90, 60), (150, 30), (180, 90)]));
    assert_eq!(put((a, b), Put::End, Some((0, 9)), 90), (270, 60, 30, vec![(0, 90), (90, 90), (180, 90), (270, 60)]));
    // a range on the timeline decides the length: from the in point, or back from the out point
    let first = |marks, range| {
        let (start, len, src, _) = put(marks, Put::Overwrite, Some(range), 5);
        (start, len, src)
    };
    assert_eq!(first((a, b), (90, 180)), (90, 90, 30));
    assert_eq!(first((None, None), (90, 120)), (90, 30, 0));
    assert_eq!(first((None, b), (90, 120)), (90, 30, 60));
    // too little source: as much as there is, at the end that was marked
    assert_eq!(first((None, b), (0, 180)), (90, 90, 0));
    assert_eq!(first((Some(9.0), None), (90, 180)), (90, 30, 270));
    // marks from an older version of the file
    assert_eq!(first((Some(50.0), Some(60.0)), (90, 180)), (90, 1, 299));

    // sound only goes on a sound track, picture only is silent
    let mut q = p.clone();
    let s = q.put(100, (a, b), Take::Sound, Put::Insert, 10).unwrap();
    assert_eq!((q.find(s), starts(&q)), (Some((1, 0)), starts(&p)));
    let s = q.put(100, (a, b), Take::Picture, Put::End, 10).unwrap();
    assert!(q.clip(s).unwrap().muted);

    // text on the part of a clip behind the insert moves along
    let mut q = Project { magnetic: true, ..p.clone() };
    let t = q.add_track(TrackKind::Video);
    let text = Clip::new(q.id(), Kind::Text(TextStyle::default()), 60, 10);
    let text_id = text.id;
    q.tracks[t].clips.push(text);
    q.put(100, (a, b), Take::Both, Put::Insert, 30);
    assert_eq!(starts(&q), [(0, 30), (30, 60), (90, 60), (150, 90), (240, 90)]);
    assert_eq!((q.clip(text_id).unwrap().start, q.clip(id[0]).unwrap().len), (120, 30));
}

#[test]
fn detached_sound_stays_with_its_picture() {
    let (mut p, id) = setup();
    p.magnetic = true;
    id.iter().for_each(|&i| p.detach_audio(i));
    let before = p.clone();
    // the first clip goes behind the second, both sounds have to trade places
    let group = p.with_groups(&set(&[id[0]]));
    p.move_clips(&group, 140, TrackKind::Video, 0);
    p.follow_main(&before);
    assert_eq!(p.tracks[0].clips.iter().map(|c| c.id).collect::<Vec<_>>(), [id[1], id[0], id[2]]);
    for c in &p.tracks[0].clips {
        let a = p.tracks[1].clips.iter().find(|a| a.group == c.group).unwrap();
        assert_eq!((a.start, a.len), (c.start, c.len));
    }
    // up to a new track: the sound keeps its track
    p.move_clips(&group, 0, TrackKind::Video, 1);
    assert_eq!((p.of_kind(TrackKind::Video).len(), p.of_kind(TrackKind::Audio).len()), (2, 1));
}

#[test]
fn stretching_keeps_the_source_part() {
    let (mut p, id) = setup();
    p.clip_mut(id[1]).unwrap().anim(Param::X).key(45, 1.0);
    p.stretch(id[1], false, 135, false);
    let c = p.clip(id[1]).unwrap();
    assert_eq!((c.start, c.len, c.speed, c.src_in, c.params[&Param::X].keys[0].t), (90, 45, 2.0, 2.0, 23));
    p.stretch(id[1], true, 0, false);
    assert_eq!((starts(&p)[1], p.clip(id[1]).unwrap().speed), ((90, 45), 2.0), "the clip before is in the way");
    p.stretch(id[1], false, 9999, true);
    assert_eq!(starts(&p), [(0, 90), (90, 900), (1035, 90)]);
    assert!((p.clip(id[1]).unwrap().speed - 0.1).abs() < 1e-9);
}

#[test]
fn overlap_becomes_a_dissolve() {
    let (mut p, id) = setup();
    p.move_clips(&set(&[id[1]]), -30, TrackKind::Video, 0);
    assert_eq!(starts(&p), [(0, 60), (60, 90), (180, 90)]);
    assert_eq!(p.clip(id[1]).unwrap().trans, Some(Trans { kind: TransKind::Dissolve, len: 30 }));
    // from the other side the moved clip is the one that ends early
    let (mut p, id) = setup();
    p.move_clips(&set(&[id[0]]), 20, TrackKind::Video, 0);
    assert_eq!(starts(&p), [(20, 70), (90, 90), (180, 90)]);
    assert_eq!(p.clip(id[1]).unwrap().trans.unwrap().len, 20);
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

fn moving_text(kind: MotionKind, len: i64) -> Clip {
    let mut c = Clip::new(7, Kind::Text(TextStyle::default()), 0, 200);
    let m = Motion { len, ..Motion::new(kind, Fps { num: 30, den: 1 }) };
    if MotionKind::LOOP.contains(&kind) {
        c.anim_loop = Some(m)
    } else {
        (c.anim_in, c.anim_out) = (Some(m), Some(m))
    }
    c
}

#[test]
fn ready_made_animations() {
    let fps = Fps { num: 30, den: 1 };
    for kind in MotionKind::IN {
        let c = moving_text(kind, 40);
        for t in 0..200 {
            let (p, q) = (c.poses(t as f64, 0, fps), c.poses((199 - t) as f64, 0, fps));
            assert_eq!(p[1], q[2], "{kind:?} leaves as it came");
            let busy = !(40..160).contains(&t);
            assert!(busy || (p == [Pose::REST; 3] && !c.moves_letters(t as f64, 0)), "{kind:?} is over at {t}");
        }
        assert_ne!((c.poses(0.0, 0, fps)[1], c.letter(0.0, 0, fps, 3, 5)[1]), (Pose::REST, Pose::REST), "{kind:?} does something");
    }
    for kind in MotionKind::LOOP {
        let c = moving_text(kind, 40);
        for t in 0..160 {
            let at = |t: i64| (c.poses(t as f64, 0, fps), c.letter(t as f64, 0, fps, 2, 5));
            assert_eq!(at(t), at(t + 40), "{kind:?} starts over");
        }
        if !matches!(kind, MotionKind::Neon | MotionKind::Static | MotionKind::Jitter | MotionKind::Turn | MotionKind::Carousel) {
            let (a, b) = (c.poses(39.999, 0, fps)[0], c.poses(40.0, 0, fps)[0]);
            let far = |x: [f32; 2], y: [f32; 2]| (x[0] - y[0]).abs().max((x[1] - y[1]).abs());
            assert!(far(a.shift, b.shift).max(far(a.scale, b.scale)) < 1e-3 && (a.turn - b.turn).abs() < 0.05, "{kind:?} has a seam");
        }
    }
}

#[test]
fn animations_and_edits() {
    let (mut p, id) = setup();
    let fps = p.fps;
    let m = |k, len| Some(Motion { len, ..Motion::new(k, fps) });
    let c = p.clip_mut(id[1]).unwrap();
    (c.anim_in, c.anim_out, c.anim_loop) = (m(MotionKind::Glitch, 20), m(MotionKind::Drop, 20), m(MotionKind::Handheld, 50));
    let whole = c.clone();
    let right = p.split(id[1], 135).unwrap();
    let (a, b) = (p.clip(id[1]).unwrap(), p.clip(right).unwrap());
    assert_eq!((a.anim_in, a.anim_out, b.anim_in, b.anim_out), (whole.anim_in, None, None, whole.anim_out));
    for t in 0..90 {
        let now = if t < 45 { a.poses(t as f64, 0, fps) } else { b.poses((t - 45) as f64, 0, fps) };
        assert_eq!(now[..2], whole.poses(t as f64, 0, fps)[..2], "the cut shows at {t}");
    }

    // trimmed shorter than both together: they share what is left, trimmed back they are as before
    let mut c = Clip { len: 20, ..whole.clone() };
    assert_ne!(c.poses(9.0, 0, fps)[1], Pose::REST);
    assert_eq!((c.poses(10.0, 0, fps)[1], c.poses(9.0, 0, fps)[2]), (Pose::REST, Pose::REST));
    c.len = 90;
    assert_eq!(c, whole);

    // the next clip comes in over this one, so it has to leave during that time
    p.clip_mut(id[2]).unwrap().trans = Some(Trans { kind: TransKind::Dissolve, len: 15 });
    let (t, i) = p.find(right).unwrap();
    assert_eq!(p.tracks[t].tail(i), 15);
    let b = p.clip(right).unwrap();
    assert_eq!(b.poses((b.len + 15 - 21) as f64, 15, fps)[2], Pose::REST);
    assert!(b.poses((b.len + 14) as f64, 15, fps)[2].travel > 0.95);

    p.set_speed(right, 2.0);
    assert_eq!(p.clip(right).unwrap().anim_out.unwrap().len, 20, "speed changes the video, not the animation");
    p.set_fps(Fps { num: 60, den: 1 });
    assert_eq!(p.clip(right).unwrap().anim_out.unwrap().len, 40);

    // files: broken numbers are pulled back, projects from before animations load
    let f = std::env::temp_dir().join(format!("rustcut-anim-{}.rustcut", std::process::id()));
    let c = p.clip_mut(id[1]).unwrap();
    c.anim_in =
        Some(Motion { len: -5, strength: 1e30, ease: Ease::Spring { stiffness: -1.0, damping: 1e9, mass: 0.0 }, ..whole.anim_in.unwrap() });
    p.save(&f).unwrap();
    let m = Project::load(&f).unwrap().clip(id[1]).unwrap().anim_in.unwrap();
    assert_eq!((m.len, m.strength), (1, 2.0));
    assert!(m.ease.at(0.5).is_finite());
    let mut old: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    for c in old["tracks"][0]["clips"].as_array_mut().unwrap() {
        for k in ["anim_in", "anim_out", "anim_loop"] {
            c.as_object_mut().unwrap().remove(k).unwrap();
        }
    }
    std::fs::write(&f, old.to_string()).unwrap();
    assert_eq!(Project::load(&f).unwrap().clip(right).unwrap().anim_out, None);
    std::fs::remove_file(f).unwrap();
}

#[test]
fn cutting_the_front_keeps_what_sits_on_it() {
    for magnetic in [true, false] {
        let (mut p, id) = setup();
        p.magnetic = magnetic;
        p.detach_audio(id[1]);
        let sound = p.tracks[1].clips[0].id;
        let mut title = Clip::new(p.id(), Kind::Text(TextStyle::default()), 150, 20);
        title.group = None;
        let title_id = title.id;
        p.add_track(TrackKind::Video);
        p.tracks[2].clips.push(title);
        let before = p.clone();
        // Q: cut everything before frame 110 off the second clip and its sound
        for c in [id[1], sound] {
            p.trim_start(c, 110, false);
        }
        p.pack_main();
        p.follow_main(&before);
        p.follow_main(&before);
        let (v, a) = (p.clip(id[1]).unwrap(), p.clip(sound).unwrap());
        assert_eq!((v.start, v.len, v.src_in), (a.start, a.len, a.src_in), "magnetic {magnetic}");
        assert_eq!(v.start, if magnetic { 90 } else { 110 });
        // the title was 60 frames into the picture of that clip and still is
        assert_eq!(p.clip(title_id).unwrap().start, if magnetic { 130 } else { 150 });
    }
}

#[test]
fn effect_tables_hold_together() {
    let mut keys = std::collections::BTreeSet::new();
    let mut groups = vec![];
    for k in EffectKind::all() {
        assert!(keys.insert(k.key), "{} is there twice", k.key);
        if groups.last() != Some(&k.group) {
            assert!(!groups.contains(&k.group), "{} is in two places", k.group);
            groups.push(k.group);
        }
        let names: Vec<_> = k.values().map(|v| v.key).collect();
        assert_eq!(names.iter().collect::<std::collections::BTreeSet<_>>().len(), names.len(), "{}", k.key);
        let length = |key: &str| k.values.iter().any(|v| v.key == key && v.kind == ValueKind::Number);
        if let Room::Soft(of) | Room::Open(of) = k.room {
            assert!(of.iter().all(|r| length(r.0)), "{}", k.key);
        }
        for p in k.passes {
            assert!(!matches!(p.size, PassSize::By(key) if !length(key)), "{} {}", k.key, p.run);
        }
        for v in k.values() {
            assert!(v.default[..v.parts() as usize].iter().all(|x| (v.min..=v.max).contains(x)), "{} {}", k.key, v.key);
        }
    }
}

/// a text over 100 frames with a blur, and keys on it at 10 and 50
fn blurred() -> (Project, Slot) {
    let mut p = Project { magnetic: false, ..Default::default() };
    let mut c = Clip::new(7, Kind::Text(TextStyle::default()), 0, 100);
    let id = c.add_effect(EffectKind::find("blur").unwrap());
    let s = c.effect(id).unwrap().slot("radius", 0).unwrap();
    c.anim_mut(s).unwrap().keys = [(10, 0.1), (50, 0.3)].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into();
    p.tracks[0].clips.push(c);
    p.next_id = 8;
    (p, s)
}

#[test]
fn effect_keys_stay_where_they_were() {
    let (p, s) = blurred();
    let was = |t: i64| p.clip(7).unwrap().get(s, t as f64);
    let mut q = p.clone();
    let right = q.split(7, 30).unwrap();
    for t in 0..100 {
        let c = q.clip(if t < 30 { 7 } else { right }).unwrap();
        assert!((c.get(s, (t - c.start) as f64) - was(t)).abs() < 1e-6, "split, frame {t}");
        assert_eq!(c.done + t - c.start, t, "what moves on its own goes on");
    }
    assert_eq!(q.clip(right).unwrap().seed, 7);
    let mut q = p.clone();
    q.trim_start(7, 20, false);
    let c = q.clip(7).unwrap();
    assert!((20..100).all(|t| (c.get(s, (t - 20) as f64) - was(t)).abs() < 1e-6));
    let keys = |p: &Project| p.clip(7).unwrap().anim_at(s).unwrap().keys.iter().map(|k| k.t).collect::<Vec<_>>();
    let mut q = p.clone();
    q.stretch(7, false, 50, false);
    assert_eq!(keys(&q), [5, 25]);
    let mut q = p.clone();
    q.set_fps(Fps { num: 60, den: 1 });
    assert_eq!(keys(&q), [20, 100]);
}

#[test]
fn switches_jump_and_untouched_values_cost_nothing() {
    let mut c = Clip::new(7, Kind::Text(TextStyle::default()), 0, 100);
    let id = c.add_effect(EffectKind::find("shadow").unwrap());
    let e = c.effect(id).unwrap();
    let (alone, red) = (e.slot("alone", 0).unwrap(), e.slot("colour", 0).unwrap());
    assert!(e.slot("colour", 4).is_none() && e.slot("radius", 0).is_none());
    assert_eq!((red.parts().len(), c.get(e.slot("colour", 3).unwrap(), 0.0)), (4, 0.6));
    assert!(e.values.is_empty());
    for (t, v) in [(10, 0.0), (20, 1.0)] {
        c.anim_mut(alone).unwrap().key(t, v);
    }
    assert_eq!([15.0, 19.0, 20.0, 40.0].map(|t| c.get(alone, t)), [0.0, 0.0, 1.0, 1.0]);
    // mixed to nothing and switched off is the same as not there
    let mix = c.effect(id).unwrap().slot("mix", 0).unwrap();
    assert_eq!(c.effects_at(0.0).len(), 1);
    c.anim_mut(mix).unwrap().v = 0.0;
    assert!(c.effects_at(0.0).is_empty());
    c.anim_mut(mix).unwrap().v = 1.0;
    c.effects[0].off = true;
    assert!(c.effects_at(0.0).is_empty());
}

#[test]
fn unknown_effects_survive() {
    let d = crate::media::tests::dir("unknown");
    let f = d.join("p.rustcut");
    let (mut p, _) = blurred();
    let values = [("size".to_string(), vec![Anim { v: 3.0, ..Default::default() }])].into();
    p.tracks[0].clips[0].effects.insert(0, VisualEffect { id: 2, kind: "from_the_future".into(), off: false, values });
    p.save(&f).unwrap();
    let q = Project::load(&f).unwrap();
    assert_eq!(p, q);
    assert_eq!(q.tracks[0].clips[0].effects_at(0.0).len(), 1);
    // a file from before there were effects
    let mut old = serde_json::to_value(Project { tracks: vec![], ..p.clone() }).unwrap();
    let mut c = serde_json::to_value(Clip::new(7, Kind::Text(TextStyle::default()), 0, 100)).unwrap();
    for k in ["effects", "blend", "done", "seed"] {
        c.as_object_mut().unwrap().remove(k).unwrap();
    }
    let mut t = serde_json::to_value(Track::new(TrackKind::Video, "Video 1".into())).unwrap();
    t["clips"] = vec![c].into();
    old["tracks"] = vec![t].into();
    std::fs::write(&f, old.to_string()).unwrap();
    assert_eq!(Project::load(&f).unwrap().tracks[0].clips[0], Clip::new(7, Kind::Text(TextStyle::default()), 0, 100));
    // the same number twice would make one of them unreachable
    p.tracks[0].clips[0].effects[0].id = 1;
    p.check().unwrap();
    let e = &p.tracks[0].clips[0].effects;
    assert_ne!(e[0].id, e[1].id);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn text_values_are_slots() {
    let style = TextStyle { size: 50.0, color: [255, 0, 0, 255], ..Default::default() };
    let mut c = Clip::new(7, Kind::Text(style.clone()), 0, 100);
    assert_eq!((c.get(Param::TextSize, 0.0), c.get(Param::TextG, 0.0)), (50.0, 0.0));
    assert_eq!(*c.style(0.0).unwrap(), style);
    c.anim(Param::TextSize).keys = vec![Key { t: 0, v: 50.0, ease: Ease::Linear }, Key { t: 10, v: 100.0, ease: Ease::Linear }];
    c.anim(Param::TextG).v = 1.0;
    let now = c.style(5.0).unwrap().into_owned();
    assert_eq!((now.size, now.color), (75.0, [255, 255, 0, 255]));
    assert_eq!(Slot::Clip(Param::BackR).parts(), Param::COLOURS[2].map(Slot::Clip));
    assert_eq!(Slot::Clip(Param::X).parts().len(), 1);
}

/// clips that play in every way there is
pub fn paces() -> Vec<(&'static str, Project, Id)> {
    let base = || {
        let mut p = Project { magnetic: false, ..Default::default() };
        p.media.push(Media { id: 100, dur: 60.0, video: true, audio: true, w: 1920, h: 1080, fps: 30.0, ..Default::default() });
        p.next_id = 101;
        let (_, mut c) = p.clip_from(100, 0).unwrap();
        (c.len, c.src_in) = (300, 20.0);
        let id = c.id;
        p.tracks[0].clips.push(c);
        (p, id)
    };
    let mut all = vec![];
    let (mut p, id) = base();
    p.set_speed(id, 0.7);
    all.push(("steady", p, id));
    for (name, shape) in Ramp::ready() {
        for reverse in [false, true] {
            let (mut p, id) = base();
            let part = p.clip(id).unwrap().part(p.fps);
            p.set_ramp(id, Some(Ramp::new(&shape, part, false)));
            p.clip_mut(id).unwrap().reverse = reverse;
            all.push((name, p, id));
        }
    }
    let (mut p, id) = base();
    p.remap(id);
    let a = p.clip_mut(id).unwrap().anim(Param::Time);
    // forwards, held, backwards
    a.keys = [(0, 0.0, Ease::InOut), (100, 5.0, Ease::Hold), (150, 5.0, Ease::Linear), (300, 1.0, Ease::Linear)]
        .map(|(t, v, ease)| Key { t, v, ease })
        .to_vec();
    all.push(("remap", p, id));
    all
}
/// which moment of the source a frame of the timeline shows
fn seen(p: &Project, f: i64) -> f64 {
    let c = &p.tracks[0].clips[p.tracks[0].at(f).unwrap()];
    c.source_at((f - c.start) as f64, p.fps)
}

#[test]
fn a_ramp_adds_up() {
    let r = |ease| Ramp { points: vec![Point { at: 10.0, v: 1.0, ease }, Point { at: 14.0, v: 3.0, ease: Ease::InOut }], keep: false };
    // four seconds at two on average, and the exact place after a quarter of the way
    for (ease, quarter) in [(Ease::Linear, 0.625), (Ease::InOut, 0.5 + 4.0 * (1.0 / 64.0 - 1.0 / 512.0))] {
        let c = Clip { src_in: 10.0, ramp: Some(r(ease)), ..Clip::new(1, Kind::Media(1), 0, 60) };
        assert!((c.run_to(14.0) - 2.0).abs() < 1e-9 && (c.run(0.5) - 10.0 - quarter).abs() < 1e-9, "{ease:?}: {}", c.run(0.5));
        assert!((c.run(3.0) - 17.0).abs() < 1e-9 && (c.run(-1.0) - 9.0).abs() < 1e-9, "goes on at the speed of its ends");
        assert!((r(ease).speed(14.0) - 3.0).abs() < 1e-6 && (r(ease).speed(2.0) - 1.0).abs() < 1e-9);
    }
    let c = Clip { src_in: 10.0, ramp: Some(r(Ease::Hold)), ..Clip::new(1, Kind::Media(1), 0, 60) };
    assert!((c.run_to(14.0) - 4.0).abs() < 1e-9 && (c.run(5.0) - 17.0).abs() < 1e-9);
}

#[test]
fn both_ways_through_a_ramp() {
    for (name, p, id) in paces() {
        let c = p.clip(id).unwrap();
        for k in 0..c.len {
            let s = c.source_at(k as f64, p.fps);
            // the sum of the speeds on the way, in tiny steps
            let step = c.moment(k as f64 + 0.001, p.fps) - c.moment(k as f64, p.fps);
            let corner = c.remapped() && c.params[&Param::Time].keys.iter().any(|x| x.t == k);
            assert!(corner || (step * 1000.0 * 30.0 - c.rate(k as f64, p.fps)).abs() < 0.2, "{name} at {k}");
            let Some(back) = c.frame_at(c.moment(k as f64, p.fps), p.fps) else { continue };
            assert!((back - k as f64).abs() < 1e-6, "{name} at {k}: {back}, shows {s}");
        }
        // forwards the part it uses is what the ramp was laid over
        if !c.remapped() {
            let (a, b) = c.part(p.fps);
            let last = c.ramp.as_ref().map_or(c.speed, |r| r.points.last().unwrap().v);
            assert!((a - 20.0).abs() < 1e-9 && (b - 30.0).abs() <= last / 60.0 + 1e-6, "{name} uses {a} to {b}");
        }
    }
}

#[test]
fn cuts_do_not_show_in_a_ramp() {
    for (name, p, id) in paces() {
        let len = p.clip(id).unwrap().len;
        let before: Vec<f64> = (0..len).map(|f| seen(&p, f)).collect();
        let same = |p: &Project, from: i64, to: i64, what: &str| {
            for f in from..to {
                assert!((before[f as usize] - seen(p, f)).abs() < 1e-5, "{name} {what}, frame {f}: {} {}", before[f as usize], seen(p, f));
            }
        };
        let mut q = p.clone();
        q.split(id, len / 3).unwrap();
        let right = q.split(id, len / 7).unwrap();
        same(&q, 0, len, "split");
        q.trim_start(right, len / 7 + 9, false);
        q.trim_start(right, len / 7, false);
        same(&q, 0, len, "trimmed and back");
        let mut q = p.clone();
        q.trim_start(id, 20, false);
        q.trim_end(id, len - 20, false);
        same(&q, 20, len - 20, "trimmed");
        let mut q = p.clone();
        q.trim_start(id, 20, true);
        let c = q.clip(id).unwrap();
        assert_eq!((c.start, c.len), (0, len - 20));
        assert!((seen(&q, 5) - before[25]).abs() < 1e-5, "{name} ripple");
        // the title on the second half stays on its picture
        assert_eq!(c.cut_since(p.clip(id).unwrap(), p.fps), if c.reverse { 0 } else { 20 }, "{name}");
        let mut q = p.clone();
        let still = q.freeze(id, 40, 10).unwrap();
        assert!((q.clip(still).unwrap().src_in - before[40]).abs() < 1e-5 && (seen(&q, 45) - before[40]).abs() < 1e-5);

        // another frame rate: the same picture at the same second
        let mut q = p.clone();
        q.set_fps(Fps { num: 60, den: 1 });
        // backwards a frame is seen from its start, which is half as far away now
        let early = if q.clip(id).unwrap().reverse { 1 } else { 0 };
        for f in 0..q.clip(id).unwrap().len / 2 - early {
            let c = q.clip(id).unwrap();
            assert!(
                (c.moment(f as f64 * 2.0, q.fps) - p.clip(id).unwrap().moment(f as f64, p.fps)).abs() < 0.06,
                "{name} at 60 fps, frame {f}"
            );
        }
        let text = serde_json::to_string(&p).unwrap();
        let mut old: Project = serde_json::from_str(&text).unwrap();
        old.check().unwrap();
        assert!(old == p, "{name} is saved");
    }
}

#[test]
fn changing_a_ramp() {
    let (_, mut p, id) = paces().remove(1);
    let part = p.clip(id).unwrap().part(p.fps);
    // back to normal, the same ten seconds
    p.set_ramp(id, None);
    let c = p.clip(id).unwrap();
    assert!((c.len - 300).abs() <= 1 && !c.bent() && (c.part(p.fps).1 - part.1).abs() < 0.04, "{} {:?}", c.len, c.part(p.fps));
    // keep the length: twice as fast shows twice as much
    let twice = vec![(0.0, 2.0, Ease::Linear), (1.0, 2.0, Ease::Linear)];
    let len = p.clip(id).unwrap().len;
    p.set_ramp(id, Some(Ramp::new(&twice, part, true)));
    let c = p.clip(id).unwrap();
    assert_eq!(c.len, len);
    assert!((c.part(p.fps).1 - 40.0).abs() < 0.1);
    // stretched with the edge, the shape stays and all of it is slower
    p.set_ramp(id, Some(Ramp::new(&Ramp::ready()[1].1, part, false)));
    let (len, mid) = (p.clip(id).unwrap().len, p.clip(id).unwrap().source_at(50.0, p.fps));
    p.stretch(id, false, len * 2, true);
    let c = p.clip(id).unwrap();
    assert_eq!(c.len, len * 2);
    assert!((c.source_at(100.0, p.fps) - mid).abs() < 1e-6);
    // never slower than a tenth
    p.stretch(id, false, 1 << 30, true);
    let c = p.clip(id).unwrap();
    assert!((c.speed * c.ramp.as_ref().unwrap().range().0 - SLOWEST).abs() < 1e-3);
    // slipping moves the footage under the curve
    let (_, mut p, id) = paces().remove(1);
    let (a, rate) = (seen(&p, 30), p.clip(id).unwrap().rate(30.0, p.fps));
    p.slip(id, 15);
    assert!((seen(&p, 30) - a - 0.5).abs() < 1e-6 && (p.clip(id).unwrap().rate(30.0, p.fps) - rate).abs() < 1e-6);

    // keyframes take over what a ramp did, and can be turned around
    for (name, mut p, id) in paces() {
        let c = p.clip(id).unwrap().clone();
        p.remap(id);
        let d = p.clip(id).unwrap().clone();
        assert!(d.remapped() && d.ramp.is_none());
        let n = d.params[&Param::Time].keys.len();
        assert!(n <= 16, "{name} needs {n} keys");
        for k in 0..c.len {
            let (a, b) = (c.source_at(k as f64, p.fps), d.source_at(k as f64, p.fps));
            assert!((a - b).abs() < 0.009, "{name} as keys at {k}: {a} {b}");
        }
        let mut e = d.clone();
        e.turn_around();
        for k in 0..=c.len {
            let (a, b) = (d.moment(k as f64, p.fps), e.moment((c.len - k) as f64, p.fps));
            let held = d.rate(k as f64, p.fps) == 0.0 || name == "remap";
            assert!(held || (a - b).abs() < 1e-4, "{name} turned at {k}: {a} {b}");
        }
    }

    // numbers from strangers
    let mut r = Ramp { points: vec![], keep: false };
    r.tidy();
    assert_eq!(r.speed(3.0), 1.0);
    let odd = |at, v| Point { at, v, ease: Ease::Steps(3) };
    let mut r = Ramp { points: vec![odd(5.0, 1e9), odd(1.0, -4.0), odd(5.0, 1.0), odd(f64::NAN, 1.0)], keep: false };
    r.tidy();
    assert_eq!(r.points.iter().map(|p| (p.at, p.v)).collect::<Vec<_>>(), [(1.0, SLOWEST), (5.0, FASTEST)]);
}
