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
