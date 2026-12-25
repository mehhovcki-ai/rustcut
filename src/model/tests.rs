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
