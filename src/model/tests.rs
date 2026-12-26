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
fn music_ends_with_the_picture() {
    let (mut p, ids) = setup();
    p.media.push(Media { id: 101, dur: 60.0, audio: true, ..Default::default() });
    p.next_id = 200;
    // three videos of 90 frames, a song from 60 on, and another sound long after the end
    for start in [60, 2000] {
        let (kind, mut c) = p.clip_from(101, start).unwrap();
        c.start = start;
        p.place(kind, c);
    }
    assert_eq!(p.ends(), (270, 3800));
    let before = p.clone();
    p.end_sound(270);
    assert_eq!((p.ends(), p.duration()), ((270, 270), 270));
    let song: Vec<_> = p.tracks.iter().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| &t.clips).collect();
    assert_eq!((song.len(), song[0].start, song[0].len, song[0].fade_out), (1, 60, 210, 30));
    // a video that is switched off or hidden shows nothing, and what is locked stays
    p = before;
    p.clip_mut(ids[2]).unwrap().off = true;
    assert_eq!(p.ends().0, 180);
    p.tracks.iter_mut().filter(|t| t.kind == TrackKind::Audio).for_each(|t| t.lock = true);
    let same = p.clone();
    p.end_sound(180);
    assert_eq!(p, same);
}

#[test]
fn the_video_ends_with_the_last_picture() {
    let (mut p, ids) = setup();
    p.media.push(Media { id: 101, dur: 60.0, audio: true, ..Default::default() });
    p.next_id = 200;
    let (kind, song) = p.clip_from(101, 60).unwrap();
    let song = Clip { start: 60, ..song };
    let id = song.id;
    p.place(kind, song);
    assert_eq!((p.duration(), p.length(), p.end()), (270, 1860, 1860));
    // hiding a track, or muting the music, does not move the end
    let mut q = p.clone();
    q.tracks[0].hide = true;
    q.tracks.iter_mut().for_each(|t| t.mute = true);
    assert_eq!(q.duration(), 270);
    // what is switched off is gone, and what nobody sees is no picture
    q = p.clone();
    q.clip_mut(ids[2]).unwrap().off = true;
    let c = Clip::new(q.id(), Kind::Adjust, 0, 900);
    q.place_on_top(c);
    let c = Clip::new(q.id(), Kind::Controller, 0, 900);
    q.place_on_top(c);
    assert_eq!(q.duration(), 180);
    // nor is a sound on a track for pictures
    let c = Clip::new(q.id(), Kind::Media(101), 200, 400);
    q.tracks[0].clips.push(c);
    assert_eq!(q.duration(), 180);
    // sound alone ends with the sound
    q.tracks.iter_mut().filter(|t| t.kind == TrackKind::Video).for_each(|t| t.clips.clear());
    assert_eq!((q.duration(), q.ended()), (1860, None));

    // for the ears the music fades out in the last second, and in the project it stays
    let was = p.clone();
    let heard = p.ended().unwrap();
    let c = heard.clip(id).unwrap();
    assert_eq!((c.end(), c.fade_out, heard.duration()), (270, 30, 270));
    assert_eq!(p, was);
    // Two frames too many are no reason to fade a second, and a fade of their own is not made shorter.
    p.clip_mut(id).unwrap().len = 212;
    assert_eq!(p.ended().unwrap().clip(id).unwrap().fade_out, 2);
    p.clip_mut(id).unwrap().fade_out = 60;
    assert_eq!(p.ended().unwrap().clip(id).unwrap().fade_out, 60);
    p.clip_mut(id).unwrap().len = 210;
    assert_eq!(p.ended(), None, "nothing is cut off");
    p = was;
    // an end that somebody marked is theirs
    for (range, fades) in [((0, 100), true), ((0, 270), true), ((0, 260), false), ((90, 400), false)] {
        p.range = Some(range);
        assert_eq!(p.ended().is_some(), fades, "{range:?}");
    }
    assert_eq!((p.part(None), p.part(p.range), p.part(Some((90, 9000)))), ((0, 270), (90, 400), (90, 1860)));
    p.sound_end = true;
    assert_eq!((p.duration(), p.ended()), (1860, None));

    // an older rustcut would forget it
    let d = crate::media::tests::dir("sound_end");
    let f = d.join("a.rustcut");
    for on in [true, false] {
        p.sound_end = on;
        p.save(&f).unwrap();
        let text = std::fs::read_to_string(&f).unwrap();
        assert_eq!((text.contains("\"version\":5"), text.contains("sound_end")), (on, on));
        assert_eq!(Project::load(&f).unwrap().sound_end, on);
    }
    crate::media::tests::clear(&d);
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
fn emptied_tracks_go() {
    let (mut p, id) = setup();
    let (audio, up) = (p.of_kind(TrackKind::Audio)[0], p.add_track(TrackKind::Video));
    let c = Clip::new(p.id(), Kind::Media(100), 0, 30);
    let top = c.id;
    p.tracks[up].clips.push(c);
    let spare = p.add_track(TrackKind::Video);
    let names = |p: &Project| p.tracks.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    let all = names(&p);
    let after = |change: &dyn Fn(&mut Project)| {
        let mut q = p.clone();
        change(&mut q);
        q.drop_emptied(&p);
        names(&q)
    };
    let without = |i: usize| all.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, n)| n.clone()).collect::<Vec<_>>();
    // the spare one was empty before, so somebody wants it
    assert_eq!(after(&|q| q.tracks[up].clips.clear()), without(up));
    assert_eq!(after(&|_| {}), all);
    // a new one is empty on purpose
    assert_eq!(after(&|q| _ = q.add_track(TrackKind::Audio)).len(), all.len() + 1);
    assert_eq!(after(&|q| (q.tracks[up].lock, q.tracks[up].clips) = (true, vec![])), all);
    assert_eq!(after(&|q| (q.tracks[up].volume, q.tracks[up].clips) = (0.5, vec![])), all);
    // the main one and one for sound are always there
    assert_eq!(after(&|q| q.tracks.iter_mut().for_each(|t| t.clips.clear())), without(up));
    assert!(p.find(id[0]).unwrap().0 != up && p.find(top).unwrap().0 == up && audio != spare);
}

#[test]
fn new_clips_land_where_they_are_dropped() {
    let (p, id) = setup();
    let at = |p: &Project, c: Id| p.find(c).map(|(t, i)| (t, p.tracks[t].clips[i].start)).unwrap();
    let new = |p: &mut Project, start| Clip::new(p.id(), Kind::Media(100), start, 30);
    // between two clips of the main track, whichever cut is closer, and the later ones make room
    let mut q = p.clone();
    q.magnetic = true;
    let (c, end) = (new(&mut q, 80), q.duration());
    let n = c.id;
    assert_eq!(q.drop_in(TrackKind::Video, c, 0, 80, Landing::Fit), Some(90));
    assert_eq!((at(&q, n), at(&q, id[1]).1, q.duration()), ((0, 90), 120, end + 30));
    // on a track that is not there yet
    let c = new(&mut q, 50);
    let n = c.id;
    assert_eq!(q.drop_in(TrackKind::Video, c, 1, 50, Landing::Fit), Some(50));
    let up = at(&q, n).0;
    assert_eq!((q.of_kind(TrackKind::Video)[1], at(&q, n).1), (up, 50));
    // no room there, and a locked one: another track
    for lock in [false, true] {
        q.tracks[up].lock = lock;
        let c = new(&mut q, 60);
        let n = c.id;
        assert_eq!(q.drop_in(TrackKind::Video, c, 1, 60, Landing::Fit), None);
        assert!(at(&q, n).0 != up && at(&q, n).1 == 60);
    }
    // on top of the others when asked
    q.tracks[up].lock = false;
    let c = new(&mut q, 60);
    assert_eq!(q.drop_in(TrackKind::Video, c, 1, 60, Landing::Overwrite), Some(60));
    assert_eq!(q.tracks[up].clips.iter().map(|c| (c.start, c.len)).collect::<Vec<_>>(), [(50, 10), (60, 30)]);
}

#[test]
fn an_adjustment_layer_lands_above_what_it_changes() {
    let mut p = Project { magnetic: false, ..Default::default() };
    let (main, captions) = (p.of_kind(TrackKind::Video)[0], p.add_track(TrackKind::Video));
    p.tracks[main].clips.push(Clip::new(1, Kind::Media(9), 0, 100));
    p.tracks[captions].captions = true;
    // There is room on the main track behind its clip, but nothing would be below it. Captions are for texts.
    p.tracks[captions].clips.push(Clip::new(2, Kind::Text(TextStyle::default()), 200, 50));
    for (id, at) in [(3, 100), (4, 180)] {
        assert_eq!(p.drop_in(TrackKind::Video, Clip::new(id, Kind::Adjust, at, 50), 1, at, Landing::Fit), None);
        let t = p.find(id).unwrap().0;
        assert!(p.of_kind(TrackKind::Video).iter().position(|x| *x == t).unwrap() > 1);
    }
    let up = p.find(3).unwrap().0;
    let row = p.of_kind(TrackKind::Video).iter().position(|x| *x == up).unwrap();
    assert_eq!(p.drop_in(TrackKind::Video, Clip::new(5, Kind::Adjust, 0, 50), row, 0, Landing::Fit), Some(0));
    assert_eq!(p.find(5).unwrap().0, up);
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
    std::fs::write(&f, format!(r#"{{"version": {}, "shape": "round"}}"#, VERSION + 1)).unwrap();
    assert!(Project::load(&f).unwrap_err().contains("newer"));
    // what an older rustcut does not know needs a newer one, and nothing else does
    let number = |p: &Project| {
        p.save(&f).unwrap();
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&f).unwrap()).unwrap()["version"].as_u64().unwrap() as u32
    };
    p.tracks[0].clips[0].speed = 1.0;
    let mut q = p.clone();
    assert!(number(&q) < STRETCHED);
    q.tracks[0].clips[0].anim(Param::Width).v = 1.5;
    assert_eq!(number(&q), STRETCHED);
    assert_eq!(Project::load(&f).unwrap().tracks[0].clips[0].ratio(0.0), [1.5, 1.0]);
    let mut q = p.clone();
    for name in ["Isolate voice", "Old recording"] {
        q.tracks[0].effects = vec![crate::model::sound_effect::Effect::new(Fx::by_name(name).unwrap())];
        assert_eq!(number(&q), VERSION);
        assert_eq!(Project::load(&f).unwrap().tracks[0].effects, q.tracks[0].effects);
    }
    let mut q = p.clone();
    q.tracks[0].clips[0].kind = Kind::Text(TextStyle { wide: Some(9.0), ..Default::default() });
    assert_eq!(number(&q), STRETCHED);
    assert!(matches!(&Project::load(&f).unwrap().tracks[0].clips[0].kind, Kind::Text(s) if s.wide == Some(LINES_TO)));
    let by = Source::Formula("height / 2".into());
    p.tracks[0].clips[0]
        .set_drive(Param::X.into(), Some(Drive { what: Address::Clip(Param::X), by, factor: 1.0, offset: 0.0, replace: false }));
    assert_eq!(number(&p), STRETCHED);
    let mut q = p.clone();
    q.tracks[0].clips[0].add_effect(EffectKind::find("people").unwrap());
    assert_eq!(number(&q), VERSION);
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
    assert_eq!(p.clip(id[1]).unwrap().trans, Some(Trans::dissolve(30)));
    // from the other side the moved clip is the one that ends early
    let (mut p, id) = setup();
    p.move_clips(&set(&[id[0]]), 20, TrackKind::Video, 0);
    assert_eq!(starts(&p), [(20, 70), (90, 90), (180, 90)]);
    assert_eq!(p.clip(id[1]).unwrap().trans.as_ref().unwrap().len, 20);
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
        (After::Start, [0.0, 0.5, 1.0, 0.0, 0.0]),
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
        c.anim_loop = vec![m]
    } else {
        (c.anim_in, c.anim_out) = (vec![m.clone()], vec![m])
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
            assert_eq!(p[0], q[1], "{kind:?} leaves as it came");
            let busy = !(40..160).contains(&t);
            assert!(busy || (p == [Pose::REST; 2] && !c.moves_letters(t as f64, 0)), "{kind:?} is over at {t}");
        }
        assert_ne!((c.poses(0.0, 0, fps)[0], c.letter(0.0, 0, fps, 3, 5)[0]), (Pose::REST, Pose::REST), "{kind:?} does something");
    }
    for kind in MotionKind::LOOP.into_iter().filter(|k| !k.whole()) {
        let c = moving_text(kind, 40);
        for t in 0..160 {
            let at = |t: i64| (c.poses(t as f64, 0, fps), c.letter(t as f64, 0, fps, 2, 5));
            assert_eq!(at(t), at(t + 40), "{kind:?} starts over");
        }
        if !matches!(
            kind,
            MotionKind::Neon | MotionKind::Static | MotionKind::Jitter | MotionKind::Beat | MotionKind::Turn | MotionKind::Carousel
        ) {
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
    let m = |k, len| vec![Motion { len, ..Motion::new(k, fps) }];
    let c = p.clip_mut(id[1]).unwrap();
    (c.anim_in, c.anim_out, c.anim_loop) = (m(MotionKind::Glitch, 20), m(MotionKind::Drop, 20), m(MotionKind::Handheld, 50));
    let whole = c.clone();
    let right = p.split(id[1], 135).unwrap();
    let (a, b) = (p.clip(id[1]).unwrap(), p.clip(right).unwrap());
    assert_eq!((&a.anim_in, &b.anim_out), (&whole.anim_in, &whole.anim_out));
    assert!(a.anim_out.is_empty() && b.anim_in.is_empty());
    for t in 0..90 {
        let now = if t < 45 { a.poses(t as f64, 0, fps) } else { b.poses((t - 45) as f64, 0, fps) };
        assert_eq!(now[0], whole.poses(t as f64, 0, fps)[0], "the cut shows at {t}");
    }

    // trimmed shorter than both together: they share what is left, trimmed back they are as before
    let mut c = Clip { len: 20, ..whole.clone() };
    assert_ne!(c.poses(9.0, 0, fps)[1], Pose::REST);
    assert_eq!((c.poses(10.0, 0, fps)[1], c.poses(9.0, 0, fps)[2]), (Pose::REST, Pose::REST));
    c.len = 90;
    assert_eq!(c, whole);

    // the next clip comes in over this one, so it has to leave during that time
    p.clip_mut(id[2]).unwrap().trans = Some(Trans::dissolve(15));
    let (t, i) = p.find(right).unwrap();
    assert_eq!(p.tracks[t].tail(i), 15);
    let b = p.clip(right).unwrap();
    assert_eq!(b.poses((b.len + 15 - 21) as f64, 15, fps)[1], Pose::REST);
    assert!(b.poses((b.len + 14) as f64, 15, fps)[1].travel > 0.95);

    p.set_speed(right, 2.0);
    assert_eq!(p.clip(right).unwrap().anim_out[0].len, 20, "speed changes the video, not the animation");
    p.set_fps(Fps { num: 60, den: 1 });
    assert_eq!(p.clip(right).unwrap().anim_out[0].len, 40);

    // files: broken numbers are pulled back, projects from before animations load
    let f = std::env::temp_dir().join(format!("rustcut-anim-{}.rustcut", std::process::id()));
    let c = p.clip_mut(id[1]).unwrap();
    c.anim_in = vec![Motion {
        len: -5,
        strength: 1e30,
        ease: Ease::Spring { stiffness: -1.0, damping: 1e9, mass: 0.0 },
        ..whole.anim_in[0].clone()
    }];
    p.save(&f).unwrap();
    let m = Project::load(&f).unwrap().clip(id[1]).unwrap().anim_in[0].clone();
    assert_eq!((m.len, m.strength), (1, 2.0));
    assert!(m.ease.at(0.5).is_finite());
    let mut old: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    for c in old["tracks"][0]["clips"].as_array_mut().unwrap() {
        for k in ["anim_in", "anim_out", "anim_loop"] {
            c.as_object_mut().unwrap().remove(k).unwrap();
        }
    }
    std::fs::write(&f, old.to_string()).unwrap();
    assert_eq!(Project::load(&f).unwrap().clip(right).unwrap().anim_out, []);
    std::fs::remove_file(f).unwrap();
}

#[test]
fn keys_and_the_length_of_a_clip() {
    let make = |timing| {
        let (mut p, id) = setup();
        p.magnetic = false;
        p.linked = false;
        let id = id[1];
        let c = p.clip_mut(id).unwrap();
        assert_eq!((c.start, c.len), (90, 90));
        c.anim(Param::X).keys = [0, 20, 45, 80, 90].map(|t| Key { t, v: t as f32 / 100.0, ease: Ease::Linear }).into();
        c.anim_mut(Param::Scale).unwrap().keys = vec![Key { t: 10, v: 1.0, ease: Ease::Linear }];
        c.timing = timing;
        (p, id)
    };
    let keys = |p: &Project, id| p.clip(id).unwrap().params[&Param::X].keys.iter().map(|k| k.t).collect::<Vec<_>>();
    let ends = Timing::Ends { intro: 20, outro: 10 };
    for (timing, end, start, twice) in [
        (Timing::Picture, [0, 20, 45, 80, 90], [-30, -10, 15, 50, 60], [0, 10, 23, 40, 45]),
        (Timing::Stretch, [0, 13, 30, 53, 60], [0, 13, 30, 53, 60], [0, 10, 23, 40, 45]),
        // the first 20 and the last 10 frames stay as they are, 60 between them become 30, or 15
        (ends, [0, 20, 33, 50, 60], [0, 20, 33, 50, 60], [0, 20, 26, 35, 45]),
    ] {
        let (mut p, id) = make(timing);
        p.trim_end(id, 150, false);
        assert_eq!(keys(&p, id), end, "{timing:?} trimmed at the end");
        let (mut p, id) = make(timing);
        p.trim_start(id, 120, false);
        assert_eq!(keys(&p, id), start, "{timing:?} trimmed at the start");
        let (mut p, id) = make(timing);
        p.set_speed(id, 2.0);
        assert_eq!(keys(&p, id), twice, "{timing:?} at double speed");

        // a cut moves nothing
        let (mut p, id) = make(timing);
        let whole = p.clip(id).unwrap().clone();
        let right = p.split(id, 90 + 15).unwrap();
        for t in 0..90 {
            let (c, k) = if t < 15 { (p.clip(id).unwrap(), t) } else { (p.clip(right).unwrap(), t - 15) };
            assert_eq!(c.get(Param::X, k as f64), whole.get(Param::X, t as f64), "{timing:?} jumps at {t}");
        }
    }
    let (mut p, id) = make(ends);
    let right = p.split(id, 90 + 15).unwrap();
    assert_eq!(p.clip(id).unwrap().timing, Timing::Ends { intro: 15, outro: 0 });
    assert_eq!(p.clip(right).unwrap().timing, Timing::Ends { intro: 5, outro: 10 });

    // found by itself: the widest gap is between 45 and 80
    let (mut p, id) = make(Timing::Picture);
    let c = p.clip_mut(id).unwrap();
    assert_eq!(c.ends(), Timing::Ends { intro: 45, outro: 10 });
    c.anim(Param::X).keys.retain(|k| k.t > 50);
    assert_eq!(c.ends(), Timing::Ends { intro: 10, outro: 10 });
    c.params.remove(&Param::Scale);
    assert_eq!(c.ends(), Timing::Ends { intro: 0, outro: 10 }, "only an outro");

    // shorter than both ends together they share it, and it stays in order
    let (mut p, id) = make(ends);
    p.trim_end(id, 105, false);
    let k = keys(&p, id);
    assert!(k.is_sorted() && k[0] == 0 && *k.last().unwrap() == 15, "{k:?}");
    assert_eq!(p.clip(id).unwrap().timing, Timing::Ends { intro: 10, outro: 5 });
}

#[test]
fn an_animation_goes_to_another_clip() {
    let (mut p, id) = setup();
    let key = |t, v| Key { t, v, ease: Ease::Out };
    let fps = p.fps;
    // comes in from the left to 0.2, turns a little, leaves small
    let c = p.clip_mut(id[1]).unwrap();
    let len = c.len;
    c.anim(Param::X).keys = vec![key(0, -0.8), key(20, 0.2)];
    c.anim(Param::Scale).keys = vec![key(len - 10, 2.0), key(len, 1.0)];
    c.anim(Param::Opacity).keys = vec![key(0, 0.0), key(10, 1.0)];
    c.anim(Param::Volume).keys = vec![key(0, 0.0), key(10, 1.0)];
    c.anim(Param::CropL).v = 0.1;
    c.add_motion(When::Loop, Motion::new(MotionKind::Wave, fps));
    c.add_motion(When::Out, Motion::new(MotionKind::Fade, fps));
    assert!(p.moves_of(id[0]).is_none());
    let saved = p.moves_of(id[1]).unwrap();
    // it is a project, so a file of it is checked like one
    let mut back: Project = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
    back.check().unwrap();
    assert_eq!(back.moving_clip(), saved.moving_clip());

    // on a clip somewhere else, in a project with more frames
    p.set_fps(Fps { num: 60, den: 1 });
    let c = p.clip_mut(id[2]).unwrap();
    c.anim(Param::X).v = 0.5;
    c.anim(Param::Scale).v = 0.5;
    let end = c.len;
    p.put_moves(id[2], &back);
    let c = p.clip(id[2]).unwrap();
    let keys = |p| c.params[&p].keys.iter().map(|k| (k.t, (k.v * 1000.0).round() / 1000.0)).collect::<Vec<_>>();
    assert_eq!(keys(Param::X), [(0, -0.5), (40, 0.5)], "ends where the clip is");
    assert_eq!(keys(Param::Scale), [(end - 20, 0.5), (end, 0.25)], "leaves at the end, from its own size");
    assert_eq!(keys(Param::Opacity), [(0, 0.0), (20, 1.0)]);
    assert!(!c.params.contains_key(&Param::Volume) && !c.params.contains_key(&Param::CropL));
    assert!(c.anim_loop.is_empty() && c.anim_out.len() == 1, "only a text has letters that move");
    assert_eq!(c.timing, Timing::Picture);
    // once more changes nothing
    let once = c.clone();
    p.put_moves(id[2], &back);
    assert_eq!(p.clip(id[2]).unwrap(), &once);
}

#[test]
fn a_recorded_movement_becomes_few_smooth_keys() {
    let mut dice = fuzz::Dice::new(5);
    // two rounds of a circle in four seconds, by a hand that trembles, in a window that leaves out frames
    let circle = |t: f32| [0.3 * (t / 60.0 * 6.2832).cos(), 0.3 * (t / 60.0 * 6.2832).sin()];
    let seen: Vec<Moment<2>> = (0..=120)
        .filter(|t| t % 7 != 3)
        .map(|t| (10 + t, circle(t as f32).map(|v| v + (dice.below(100) as f32 / 100.0 - 0.5) * 0.004)))
        .collect();
    let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 200);
    c.anim(Param::X).keys = [0, 50, 180].map(|t| Key { t, v: 0.3, ease: Ease::Linear }).into();
    c.record([Param::X, Param::Y], &seen, Fps { num: 30, den: 1 });
    let keys = |p| c.params[&p].keys.iter().map(|k| k.t).collect::<Vec<_>>();
    let (x, y) = (keys(Param::X), keys(Param::Y));
    assert_eq!((x[0], *x.last().unwrap()), (0, 180), "what was before and after stays");
    assert_eq!(x[1..x.len() - 1], y, "a point of the path is one point");
    assert!((9..=26).contains(&y.len()), "{} keys", y.len());
    let at = |t: f64| [c.get(Param::X, t), c.get(Param::Y, t)];
    let far = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let worst = (0..=120).map(|t| far(at(t as f64 + 10.0), circle(t as f32))).fold(0.0, f32::max);
    assert!(worst < 0.012, "{worst} away from the circle");
    // the same speed on both sides of every key
    for t in &y[1..y.len() - 1] {
        let (t, h) = (*t as f64, 0.05);
        let jump = far(at(t + h).map(|v| v / h as f32), at(t).map(|v| v / h as f32));
        let before = far(at(t).map(|v| v / h as f32), at(t - h).map(|v| v / h as f32));
        assert!((jump - before).abs() < 0.2 * before, "a corner at {t}: {before} then {jump}");
    }

    // both ends are exact, and one that never moves gets no keys
    let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 200);
    let line: Vec<Moment<2>> = (0..=90).map(|t| (t, [t as f32 / 90.0, 0.0])).collect();
    c.record([Param::X, Param::Y], &line, Fps { num: 30, den: 1 });
    assert!(!c.params.contains_key(&Param::Y));
    assert_eq!((c.params[&Param::X].keys.len(), c.get(Param::X, 0.0), c.get(Param::X, 90.0)), (2, 0.0, 1.0));
    c.record([Param::Rotation], &[(5, [30.0])], Fps { num: 30, den: 1 });
    assert_eq!(c.params[&Param::Rotation].keys.len(), 1);
}

#[test]
fn one_clip_after_the_other() {
    let mut p = Project::default();
    let fps = p.fps;
    let ids: Vec<Id> = [0.2, -0.4, 0.4, 0.0, -0.2]
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let mut c = Clip::new(i as Id + 1, Kind::Text(TextStyle::default()), 0, 100);
            c.anim(Param::X).v = *x;
            c.add_motion(When::In, Motion { len: 10, ..Motion::new(MotionKind::Slide, fps) });
            c.add_motion(When::Out, Motion { len: 10, ..Motion::new(MotionKind::Slide, fps) });
            c.add_motion(When::Loop, Motion { len: 20, ..Motion::new(MotionKind::Pulse, fps) });
            let t = if i == 0 { 0 } else { p.add_track(TrackKind::Video) };
            p.tracks[t].clips.push(c);
            i as Id + 1
        })
        .collect();
    let all = set(&ids);
    let line = |p: &Project, o| ids.iter().map(|id| p.in_line(&all, o)[id]).collect::<Vec<_>>();
    assert_eq!(line(&p, Order::Left), [3, 0, 4, 2, 1]);
    assert_eq!(line(&p, Order::Right), [1, 4, 0, 2, 3]);
    assert_eq!(line(&p, Order::Middle), [1, 2, 2, 0, 1]);
    let mut any = line(&p, Order::Random);
    assert_ne!(any, line(&p, Order::Left));
    any.sort();
    assert_eq!(any, [0, 1, 2, 3, 4]);

    for w in When::ALL {
        p.stagger(&all, w, 0, 6, Order::Left);
    }
    // the second from the left: gone for 6 frames, there after 16
    let c = p.clip(5).unwrap();
    let travel = |t: i64| c.poses(t as f64, 0, fps)[1].travel;
    assert!(travel(0) == 1.0 && travel(5) == 1.0 && travel(6) < 1.0 && travel(15) > 0.0 && travel(16) == 0.0);
    // who came first leaves first, the last one goes with the end of the clip
    let gone = |id| (50..100).find(|t| p.clip(id).unwrap().poses(*t as f64, 0, fps)[2].travel > 0.99).unwrap_or(100);
    assert!(gone(2) < gone(5) && gone(5) < gone(3), "{} {} {}", gone(2), gone(5), gone(3));
    assert_eq!((p.clip(2).unwrap().anim_out[0].wait, p.clip(3).unwrap().anim_out[0].wait), (24, 0));
    // a loop runs behind
    let pulse = |id, t: i64| p.clip(id).unwrap().poses(t as f64, 0, fps)[0].scale;
    assert_eq!(pulse(5, 26), pulse(2, 20));
    // again with nothing in between: all at once, as before
    for w in When::ALL {
        p.stagger(&all, w, 0, 0, Order::Middle);
    }
    assert!(ids.iter().all(|id| p.clip_mut(*id).unwrap().motions().all(|m| m.wait == 0)));
}

#[test]
fn who_follows_whom() {
    let (mut p, id) = setup();
    let [a, b, c] = id[..] else { panic!() };
    let behind = |p: &mut Project, id, to| {
        assert!(p.can_follow(id, to));
        p.clip_mut(id).unwrap().follow = Some(Follow::all(to));
    };
    behind(&mut p, b, a);
    behind(&mut p, c, b);
    assert!(!p.can_follow(a, a) && !p.can_follow(a, b) && !p.can_follow(a, c), "no circles, over others neither");
    assert!(p.goes_with(c, &set(&[a])) && !p.goes_with(a, &set(&[c])));

    // the one in front is cut twice: each moment has its piece, and none of them may go behind its own followers
    let a2 = p.split(a, 30).unwrap();
    let a3 = p.split(a2, 60).unwrap();
    let lead = |p: &Project, t: f64| p.lead(a, t).map(|c| c.id);
    assert_eq!([0.0, 29.9, 30.0, 75.0, 500.0].map(|t| lead(&p, t)), [Some(a), Some(a), Some(a2), Some(a3), Some(a3)]);
    assert!(!p.can_follow(a3, b));
    // without the first piece the others are still the one that is followed
    p.delete(&set(&[a]), false);
    assert_eq!([0.0, 45.0].map(|t| lead(&p, t)), [Some(a2); 2]);

    // copies belong to each other, a copy of only the one behind stays with the same leader
    let mut copies = vec![];
    for old in [a2, a3, b] {
        let new = p.id();
        let mut c = Clip { id: new, ..p.clip(old).unwrap().clone() };
        c.start += 1000;
        p.tracks[0].clips.push(c);
        copies.push((old, new));
    }
    p.rewire(&copies);
    let (n2, n3, nb) = (copies[0].1, copies[1].1, copies[2].1);
    assert_eq!((p.clip(n2).unwrap().family(), p.clip(n3).unwrap().family()), (n2, n2));
    assert_eq!((p.clip(nb).unwrap().follow.unwrap().to, p.clip(b).unwrap().follow.unwrap().to), (n2, a));
    let new = p.id();
    let copy = Clip { id: new, start: 3000, ..p.clip(b).unwrap().clone() };
    p.tracks[0].clips.push(copy);
    p.rewire(&[(b, new)]);
    assert_eq!(p.clip(new).unwrap().follow.unwrap().to, a);

    // for another project only what comes along can be followed
    let mut other = p.clone();
    other.clip_mut(b).unwrap().matte = Some(Matte { track: 1, luma: false, invert: false });
    other.cut_loose(&set(&[b, c]));
    assert_eq!(other.clip(b).unwrap().matte, None, "there it would be cut by whatever has this number");
    assert_eq!((other.clip(b).unwrap().follow, other.clip(c).unwrap().follow.map(|f| f.to)), (None, Some(b)));

    // a file with a circle and with broken numbers opens
    for f in [
        Follow { to: c, ..p.clip(b).unwrap().follow.unwrap() },
        Follow { rest: [0.5, 0.5, 0.0, 0.0], ..p.clip(b).unwrap().follow.unwrap() },
    ] {
        let mut bad = p.clone();
        bad.clip_mut(b).unwrap().follow = Some(f);
        bad.check().unwrap();
        assert!([b, c].iter().any(|id| bad.clip(*id).unwrap().follow.is_none()));
        assert!([b, c].iter().all(|id| bad.clip(*id).unwrap().follow.is_none_or(|f| bad.can_follow(*id, f.to))));
    }
}

#[test]
fn values_that_something_moves() {
    let (mut p, id) = setup();
    let [a, b, c] = id[..] else { panic!() };
    let deaf: Ears = &|_, _| None;
    let at = |v| Address::Clip(v);
    let drive = |v, by, factor, offset, replace| Some(Drive { what: at(v), by, factor, offset, replace });
    let give = |p: &mut Project, id, v: Param, d| p.clip_mut(id).unwrap().set_drive(v.into(), d);
    let get = |p: &Project, id, v: Param, t: f64| p.value(p.clip(id).unwrap(), v, t, deaf);
    let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-4, "{a} instead of {b}");

    // a degree for every percent, at the same moment of the project and not of the clips
    p.clip_mut(a).unwrap().anim(Param::X).keys = [(0, 0.0), (200, 1.0)].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into();
    p.clip_mut(b).unwrap().anim(Param::Rotation).v = 5.0;
    give(&mut p, b, Param::Rotation, drive(Param::Rotation, Source::Value(a, at(Param::X)), 2.0, 1.0, false));
    near(get(&p, b, Param::Rotation, 10.0), 5.0 + 2.0 * 50.0 + 1.0);
    give(&mut p, b, Param::Rotation, drive(Param::Rotation, Source::Value(a, at(Param::X)), 2.0, 1.0, true));
    near(get(&p, b, Param::Rotation, 10.0), 101.0);
    // the clip as it is drawn has it as a plain number, and the rest is untouched
    let live = p.live(p.clip(b).unwrap(), 10.0, deaf).into_owned();
    near(live.get(Param::Rotation, 77.0), 101.0);
    // over another one, limits of the value count, and without the source it has its own number
    give(&mut p, c, Param::Opacity, drive(Param::Opacity, Source::Value(b, at(Param::Rotation)), 1.0, -90.0, true));
    near(get(&p, c, Param::Opacity, -80.0), 0.11);
    near(get(&p, c, Param::Opacity, 60.0), 1.0);
    let mut gone = p.clone();
    gone.delete(&set(&[a]), false);
    near(get(&gone, b, Param::Rotation, 10.0), 5.0);
    let d = &gone.clip(b).unwrap().drives[0];
    assert!(gone.driven(gone.clip(b).unwrap(), d, 10.0, deaf).unwrap_err().contains("gone"));
    // values that wait for each other end, and always with the same number
    give(&mut p, a, Param::X, drive(Param::X, Source::Value(c, at(Param::Opacity)), 1.0, 0.0, false));
    let round = get(&p, c, Param::Opacity, -80.0);
    assert!(round.is_finite());
    get(&p, b, Param::Rotation, 3.0);
    assert_eq!(get(&p, c, Param::Opacity, -80.0), round);
    // so do formulas that all ask for all others
    let all = "x+y+scale+rotation+opacity+cropleft+croptop+cropright+cropbottom+x+y+scale+rotation+opacity";
    for id in [a, b, c] {
        for v in [Param::X, Param::Y, Param::Scale, Param::Rotation, Param::Opacity, Param::CropL, Param::CropT, Param::CropR] {
            give(&mut p, id, v, drive(v, Source::Formula(all.into()), 1.0, 0.0, false));
        }
    }
    let begin = std::time::Instant::now();
    p.live(p.clip(a).unwrap(), 1.0, deaf);
    assert!(begin.elapsed().as_secs_f32() < 1.0, "{:?} for one clip", begin.elapsed());
}

#[test]
fn values_that_follow_sounds_and_beats() {
    let (mut p, id) = setup();
    let id = id[1];
    let song = p.id();
    let beats = Beats { at: vec![4.0, 4.5, 5.0, 5.5], ..Default::default() };
    p.media.push(Media { id: song, dur: 20.0, audio: true, beats, ..Default::default() });
    let mut c = Clip::new(p.id(), Kind::Media(song), 0, 300);
    c.src_in = 1.0; // the first beat is heard at 3 seconds, frame 90
    p.tracks[1].clips.push(c);
    // loud where the project is, so one sees which moment is asked for
    let ears: Ears = &|what, t| Some(Sounding::level(if matches!(what, Ask::Level(_, Tones::Low, _)) { 0.5 } else { t as f32 / 1000.0 }));
    let what = Address::Clip(Param::Scale);
    let of = |p: &mut Project, by, t: f64| {
        let d = Drive { what: what.clone(), by, factor: 20.0, offset: 0.0, replace: false };
        p.clip_mut(id).unwrap().set_drive(Param::Scale.into(), Some(d));
        p.value(p.clip(id).unwrap(), Param::Scale, t, ears)
    };
    let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-4, "{a} instead of {b}");
    let sound = |tones| Source::Sound { hear: Hear::Mix, tones, smooth: 0.1 };
    near(of(&mut p, sound(Tones::Low), 7.0), 1.1);
    near(of(&mut p, sound(Tones::All), 10.0), 1.02);
    // the clip starts on frame 90 too. A push of half a second, half way it has a quarter left
    let beat = |every| Source::Beat { hear: Hear::Mix, every, fall: 0.5 };
    near(of(&mut p, beat(1), 0.0), 1.2);
    near(of(&mut p, beat(1), 7.5), 1.05);
    near(of(&mut p, beat(1), 14.9), 1.0);
    near(of(&mut p, beat(1), 15.0), 1.2);
    near(of(&mut p, beat(2), 15.0), 1.0);
    // a formula knows them, the rest of the project and itself
    let say = |p: &mut Project, text: &str, t| of(p, Source::Formula(text.into()), t) * 100.0;
    near(say(&mut p, "value + bass * 10 + beat", 0.0), 106.0);
    near(say(&mut p, "time * 10 + since + start", 15.0), 38.5);
    p.clip_mut(id).unwrap().anim(Param::X).v = 0.25;
    p.clip_mut(id).unwrap().name = "my logo".into();
    near(say(&mut p, "x + \"my logo\".x", 0.0), 50.0);
    near(say(&mut p, "nonsense(", 0.0), 100.0);

    // a cut shows nowhere
    let whole = p.clone();
    for text in ["100 + since * 10", "100 + wiggle(3, 20)", "100 + time + beat * 9"] {
        let mut q = whole.clone();
        of(&mut q, Source::Formula(text.into()), 0.0);
        let want: Vec<f32> = (0..90).map(|t| q.value(q.clip(id).unwrap(), Param::Scale, t as f64, ears)).collect();
        let right = q.split(id, 130).unwrap();
        for t in 0..90 {
            let (c, k) = if t < 40 { (id, t) } else { (right, t - 40) };
            near(q.value(q.clip(c).unwrap(), Param::Scale, k as f64, ears), want[t as usize]);
        }
    }
    // a sound does not listen to others, it says so and keeps its own loudness
    let d = Drive { what: Address::Clip(Param::Volume), by: sound(Tones::All), factor: 1.0, offset: 0.0, replace: true };
    p.clip_mut(id).unwrap().set_drive(Param::Volume.into(), Some(d.clone()));
    let c = p.clip(id).unwrap();
    assert_eq!(p.value(c, Param::Volume, 5.0, ears), 1.0);
    assert!(p.driven(c, &d, 5.0, ears).unwrap_err().contains("ducking"));
    // what a material shows can follow too: a bar half full after half of its seconds
    let m = MATERIAL_PRESETS.iter().find(|m| m.kind == "mat_progress").unwrap();
    let mut c = Clip { id: 500, ..m.clip(p.fps, 0) };
    let done = c.material().unwrap().slot("done", 0).unwrap();
    c.set_drive(done, Some(Drive { what: done.address().unwrap(), by: Source::Formula("since / length * 100".into()), ..d.clone() }));
    c.tidy_drives();
    let half = c.len as f64 / 2.0;
    near(p.live(&c, half, ears).material_at(half).unwrap().get("done"), 0.5);
    // what nothing can move has no address, and what belongs to an effect goes with it
    assert!(Slot::Clip(Param::Time).address().is_none() && Slot::Clip(Param::TextR).address().is_none());
    let c = p.clip_mut(id).unwrap();
    c.drives.clear();
    let e = c.add_effect(EffectKind::find("blur").unwrap());
    let s = c.effect(e).unwrap().slot("radius", 0).unwrap();
    c.set_drive(s, Some(d));
    c.tidy_drives();
    assert_eq!(c.drives.len(), 1);
    c.effects.clear();
    c.tidy_drives();
    assert!(c.drives.is_empty());
}

#[test]
fn slow_zooms_and_loops_on_the_beat() {
    let (mut p, id) = setup();
    let fps = p.fps;
    let id = id[1]; // frames 90 to 180
    let c = p.clip_mut(id).unwrap();
    for k in [MotionKind::SlowIn, MotionKind::Pan] {
        c.add_motion(When::Loop, Motion::new(k, fps));
    }
    let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-3, "{a} instead of {b}");
    let zoom = |c: &Clip, t: i64| c.poses(t as f64, 0, fps)[0].scale[0];
    let ends = |c: &Clip| (near(zoom(c, 0), 1.0), near(zoom(c, c.len), 1.25));
    ends(c);
    // a full picture never shows its edge
    for t in 0..=c.len {
        let q = c.poses(t as f64, 0, fps)[1];
        assert!(q.shift[0].abs() <= (q.scale[0] - 1.0) / 2.0 && q.shift[1] == 0.0);
    }
    // a cut shows nowhere, a trim or another speed fits it to the clip again
    let whole = c.clone();
    let mut q = p.clone();
    let right = q.split(id, 120).unwrap();
    for t in 0..90 {
        let (c, k) = if t < 30 { (id, t) } else { (right, t - 30) };
        assert_eq!(q.clip(c).unwrap().poses(k as f64, 0, fps), whole.poses(t as f64, 0, fps), "the cut shows at {t}");
    }
    let changes: [&dyn Fn(&mut Project); 3] =
        [&|p| p.trim_end(id, 150, false), &|p| p.trim_start(id, 110, false), &|p| p.set_speed(id, 2.0)];
    for change in changes {
        let mut q = p.clone();
        change(&mut q);
        assert_ne!(q.clip(id).unwrap().len, 90);
        ends(q.clip(id).unwrap());
    }

    // on the beat: 100, 115, 145 and none after that
    let song = p.id();
    let beats = Beats { at: vec![100.0, 115.0, 145.0].into_iter().map(|f| f / 30.0).collect(), ..Default::default() };
    p.media.push(Media { id: song, dur: 20.0, audio: true, beats, ..Default::default() });
    let new = p.id();
    p.tracks[1].clips.push(Clip::new(new, Kind::Media(song), 0, 300));
    let c = p.clip_mut(id).unwrap();
    c.anim_loop.clear();
    c.add_motion(When::Loop, Motion { len: 20, ..Motion::new(MotionKind::Beat, fps) });
    let deaf: Ears = &|_, _| None;
    let size = |p: &Project, frame: i64| {
        let (c, t) = (p.clip(id).unwrap(), (frame - 90) as f64);
        p.live(c, t, deaf).poses(t, 0, fps)[0].scale[0]
    };
    for beat in [100, 115, 145] {
        near(size(&p, beat), 1.15);
        assert!(size(&p, beat - 1) < 1.001 && size(&p, beat + 3) < 1.15, "around {beat}");
    }
    near(size(&p, 130), 1.0 + 0.15 * (1.0f32 - 0.5 / 0.7).powi(2)); // half way of the longer one
    near(size(&p, 150), 1.0 + 0.15 * (1.0f32 - 0.25 / 0.7).powi(2)); // its own length after the last
    // before the first and after the last it rests
    [90, 95, 99, 165, 170, 179].iter().for_each(|f| near(size(&p, *f), 1.0));
    // no music, no beats: at its own pace
    p.tracks[1].clips.clear();
    near(size(&p, 110), size(&p, 90));
}

#[test]
fn turning_along_the_path() {
    let p = Project::default();
    let canvas = (p.w as f32, p.h as f32);
    let clip = |x: &[(i64, f32)], y: &[(i64, f32)]| {
        let mut c = Clip { orient: true, ..Clip::new(1, Kind::Text(TextStyle::default()), 0, 100) };
        let keys = |v: &[(i64, f32)]| v.iter().map(|k| Key { t: k.0, v: k.1, ease: Ease::Linear }).collect();
        (c.anim(Param::X).keys, c.anim(Param::Y).keys) = (keys(x), keys(y));
        c
    };
    let near = |a: f32, b: f32| assert!((a - b).abs() < 0.2, "{a} instead of {b}");
    let at = |c: &Clip, t: f64| c.heading(canvas, t, &|t| [Param::X, Param::Y].map(|p| c.get(p, t))).unwrap();
    let deaf: Ears = &|_, _| None;
    // right, then down, then a long rest, then back to the left
    let c = clip(&[(10, 0.0), (20, 0.5), (30, 0.5), (80, 0.5), (90, 0.0)], &[(20, 0.0), (30, 0.4)]);
    near(at(&c, 15.0), 0.0);
    near(at(&c, 25.0), 90.0);
    near(at(&c, 0.0), 0.0); // where it will go
    near(at(&c, 55.0), 90.0); // where it last went, all the way to the end of the rest
    near(at(&c, 79.0), 90.0);
    near(at(&c, 85.0).abs(), 180.0);
    near(at(&c, 99.0).abs(), 180.0);
    // the angle one sees, the canvas is wider than high
    let c = clip(&[(0, 0.0), (50, 0.5)], &[(0, 0.0), (50, 0.5)]);
    near(at(&c, 25.0), (1080f32 / 1920.0).atan().to_degrees());
    // its own rotation counts on top, and nothing else changes
    let mut c = clip(&[], &[(0, 0.0), (50, 0.5)]);
    c.anim(Param::Rotation).v = 10.0;
    near(p.live(&c, 20.0, deaf).get(Param::Rotation, 20.0), 100.0);
    assert_eq!(p.live(&c, 20.0, deaf).get(Param::Y, 20.0), c.get(Param::Y, 20.0));
    c.orient = false;
    assert!(matches!(p.live(&c, 20.0, deaf), std::borrow::Cow::Borrowed(_)));
    // a very soft stop still knows where it came from
    let mut c = clip(&[(0, 0.0), (90, 0.5)], &[]);
    c.anim(Param::X).keys[0].ease = Ease::Curve(Curve::Quint, Dir::Out);
    near(at(&c, 90.0), 0.0);
    // around a circle there is no jump
    let round = |f: fn(f32) -> f32| (0..=100).map(|t| (t, 0.2 * f(t as f32 / 100.0 * 6.2832))).collect::<Vec<_>>();
    let c = clip(&round(f32::cos), &round(f32::sin));
    for t in 1..98 {
        let d = (at(&c, t as f64 + 1.0) - at(&c, t as f64)).rem_euclid(360.0);
        assert!(d < 12.0, "turns by {d} at {t}");
    }
    // one that never moves stays upright
    near(at(&clip(&[], &[]), 5.0), 0.0);
}

#[test]
fn several_animations_at_once() {
    let fps = Fps { num: 30, den: 1 };
    let mut c = Clip::new(7, Kind::Text(TextStyle::default()), 0, 100);
    let m = |k, len| Motion { len, ..Motion::new(k, fps) };
    for (when, kind, len) in [
        (When::In, MotionKind::Rise, 20),
        (When::In, MotionKind::Iris, 40),
        (When::Out, MotionKind::Fade, 10),
        (When::Loop, MotionKind::Wiggle, 30),
        (When::Loop, MotionKind::Wiggle, 30),
    ] {
        c.add_motion(when, m(kind, len));
    }
    // loops first, then in, then out, each at its own pace
    let at = |t: f64| c.poses(t, 0, fps);
    assert_eq!(at(25.0).len(), 5);
    assert_eq!(at(25.0)[2], Pose::REST);
    assert!(at(25.0)[3].iris < 1.0 && at(40.0)[3] == Pose::REST);
    assert!(at(89.0)[4] == Pose::REST && at(95.0)[4].alpha < 0.6);
    // one alone does the same as before
    let one = Clip { anim_in: vec![], anim_out: vec![], anim_loop: vec![c.anim_loop[0].clone()], ..c.clone() };
    assert_eq!(one.poses(11.0, 0, fps)[0], at(11.0)[0]);
    assert_ne!(at(11.0)[0].shift, at(11.0)[1].shift, "two random ones shake together");

    // one is saved as it was before there could be more, and what older versions wrote still opens
    let text = serde_json::to_value(&c).unwrap();
    assert!(text["anim_out"].is_object() && text["anim_in"].is_array());
    let one = serde_json::to_value(&one).unwrap();
    assert!(one["anim_in"].is_null());
    assert_eq!(serde_json::from_value::<Clip>(text).unwrap(), c);
    assert_eq!(serde_json::from_value::<Clip>(one).unwrap().anim_loop, [c.anim_loop[0].clone()]);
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
fn recorded_moves_become_a_clean_line() {
    let mut p = Project::default();
    let t = 1;
    let of = p.tracks[t].lane_value(Lane::Volume).unwrap();
    // a hand that goes up, waits and comes back, with a tremor smaller than one sees
    let hand = |f: i64| {
        let h = if f < 60 {
            f as f32 / 60.0
        } else if f < 120 {
            1.0
        } else {
            1.0 - (f - 120) as f32 / 80.0
        };
        of.from_height(0.3 + 0.4 * h + 0.004 * ((f * 7919 % 13) as f32 / 6.0 - 1.0))
    };
    let points: Vec<(i64, f32)> = (0..=200).map(|f| (f + 100, hand(f))).collect();
    p.tracks[t].record(Lane::Volume, &points, true);
    let a = p.tracks[t].lane(Lane::Volume).unwrap();
    println!("201 points became {}", a.keys.len());
    assert!(a.keys.len() < 20, "{}", a.keys.len());
    for (f, v) in &points {
        let off = of.height(a.at(*f as f64)) - of.height(*v);
        assert!(off.abs() < 0.011, "{f}: {off}");
    }
    // touch goes back to what was there, before and after nothing changed
    assert_eq!((a.at(50.0), a.at(99.0), a.at(303.0), a.at(900.0)), (1.0, 1.0, 1.0, 1.0));
    // latch leaves the last value, and a second take replaces the first only where it was
    p.tracks[t].record(Lane::Volume, &[(150, 0.5), (160, 0.5)], false);
    let a = p.tracks[t].lane(Lane::Volume).unwrap();
    assert_eq!((a.at(155.0), a.at(161.0) > 0.4, a.at(50.0)), (0.5, true, 1.0));
    assert!((of.height(a.at(120.0)) - of.height(hand(20))).abs() < 0.02);
    // lines stay in place when the frame rate changes
    let v = p.tracks[t].value(Lane::Volume, 130.0);
    p.set_fps(Fps { num: 60, den: 1 });
    assert!((p.tracks[t].value(Lane::Volume, 260.0) - v).abs() < 0.02);
}

#[test]
fn effect_tables_hold_together() {
    let mut keys = std::collections::BTreeSet::new();
    let mut groups = vec![];
    for k in EffectKind::all().chain(TransKind::all().map(|k| &k.look)) {
        assert!(keys.insert(k.key), "{} is there twice", k.key);
        if TransKind::find(k.key).is_none() && groups.last() != Some(&k.group) {
            assert!(!groups.contains(&k.group), "{} is in two places", k.group);
            groups.push(k.group);
        }
        let names: Vec<_> = k.values().map(|v| v.key).collect();
        assert_eq!(names.iter().collect::<std::collections::BTreeSet<_>>().len(), names.len(), "{}", k.key);
        let length = |key: &str| k.values.iter().any(|v| v.key == key && v.kind == ValueKind::Number);
        if let Room::Soft(of) | Room::Open(of) = k.room {
            let angle = |key: &str| k.values.iter().any(|v| v.key == key && v.kind == ValueKind::Angle);
            assert!(of.iter().all(|r| length(r.0) || angle(r.0)), "{}", k.key);
        }
        for p in k.passes {
            assert!(!matches!(p.size, PassSize::By(key) if !length(key)), "{} {}", k.key, p.run);
        }
        for v in k.values() {
            assert!(v.default[..v.parts().min(4) as usize].iter().all(|x| (v.min..=v.max).contains(x)), "{} {}", k.key, v.key);
        }
    }
}

#[test]
fn material_presets_fit_their_kinds() {
    let effects: std::collections::BTreeSet<_> = EffectKind::all().map(|k| k.key).collect();
    for k in &MATERIALS {
        assert!(!effects.contains(k.key) && MATERIALS.iter().filter(|o| o.key == k.key).count() == 1, "{} is there twice", k.key);
        assert!(k.values.iter().all(|v| v.default[..v.parts().min(4) as usize].iter().all(|x| (v.min..=v.max).contains(x))), "{}", k.key);
        assert!(MATERIAL_PRESETS.iter().any(|p| p.kind == k.key), "nobody can find {}", k.key);
    }
    for p in &MATERIAL_PRESETS {
        assert_eq!(MATERIAL_PRESETS.iter().filter(|o| o.name == p.name).count(), 1, "{}", p.name);
        assert_eq!(p.make().material_name(), p.name);
        for (key, now) in p.values {
            let v = p.kind().values.iter().find(|v| v.key == *key).unwrap_or_else(|| panic!("{} has no {key}", p.name));
            assert!(now[..v.parts() as usize].iter().all(|x| (v.min..=v.max).contains(x)), "{} {key}", p.name);
        }
    }
    let found = |w: &str| MATERIAL_PRESETS.iter().filter(|p| p.found(w)).map(|p| p.name).collect::<Vec<_>>();
    assert_eq!(found("blank"), ["White", "Black"]);
    assert_eq!(found("5 4 3"), ["Countdown"]);
    assert!(found("FON").len() > 20 && found("chroma").len() == 2);
}

fn material(name: &str, id: Id, start: i64) -> Clip {
    let p = MATERIAL_PRESETS.iter().find(|p| p.name == name).unwrap();
    Clip { id, start, ..p.clip(Fps { num: 30, den: 1 }, 0) }
}

#[test]
fn materials_are_kept_and_their_values_are_slots() {
    let d = crate::media::tests::dir("materials");
    let f = d.join("p.rustcut");
    let mut p = Project { magnetic: false, ..Default::default() };
    let mut c = material("Sunset", 1, 0);
    let s = c.effect(MATERIAL).unwrap().slot("one", 0).unwrap();
    assert_eq!(s.parts().len(), 4);
    c.anim_mut(s).unwrap().keys = [(10, 0.0), (50, 1.0)].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into();
    c.add_effect(EffectKind::find("blur").unwrap());
    p.tracks[0].clips.push(c);
    let new = VisualEffect { kind: "mat_hologram".into(), ..material("Sunset", 0, 0).material().unwrap().clone() };
    p.tracks[0].clips.push(Clip::new(2, Kind::Material(new), 200, 50));
    p.next_id = 3;
    p.save(&f).unwrap();
    let q = Project::load(&f).unwrap();
    assert_eq!(p, q);
    assert!(q.clip(2).unwrap().material_at(0.0).is_none());
    // a cut keeps the keys on their pictures, and what is out of range is limited
    let right = p.split(1, 30).unwrap();
    assert_eq!((p.clip(1).unwrap().get(s, 20.0), p.clip(right).unwrap().get(s, 0.0)), (0.25, 0.5));
    let Kind::Material(m) = &mut p.clip_mut(1).unwrap().kind else { panic!() };
    (m.id, m.values.get_mut("one").unwrap()[1].v) = (5, 1e9);
    p.check().unwrap();
    let now = p.clip(1).unwrap().material_at(0.0).unwrap();
    assert_eq!((now.id, now.values[2][1]), (MATERIAL, 1.0));
    // the mix belongs to effects, the clip has an opacity
    assert!(p.clip(1).unwrap().material().unwrap().slots().iter().all(|s| s.info().name != "Mix"));
    // from another clip of the same kind the same value is meant, from one of another kind none
    let (night, white) = (material("Night", 8, 0), material("White", 9, 0));
    assert_eq!((night.like(p.clip(1).unwrap(), s), white.like(p.clip(1).unwrap(), s)), (Some(s), None));
    crate::media::tests::clear(&d);
}

#[test]
fn backgrounds_go_under_the_video_and_move_nothing() {
    let rows = |p: &Project| p.tracks.iter().filter(|t| t.kind == TrackKind::Video).map(|t| (t.under, starts_of(t))).collect::<Vec<_>>();
    fn starts_of(t: &Track) -> Vec<(Id, i64)> {
        t.clips.iter().map(|c| (c.id, c.start)).collect()
    }
    // into an empty project: the main track
    let mut p = Project::default();
    assert!(!p.place_ground(material("White", 1, 0)));
    assert_eq!(rows(&p), [(false, vec![(1, 0)])]);
    // right behind it there is room too
    assert!(!p.place_ground(material("Black", 2, 150)));
    // where something is it goes below, on a track of its own
    assert!(p.place_ground(material("Grey", 3, 40)));
    let before = rows(&p);
    assert_eq!(before, [(true, vec![(3, 40)]), (false, vec![(1, 0), (2, 150)])]);
    p.pack_main();
    assert_eq!(rows(&p), before, "the magnet leaves it alone");
    // and past the end, where the main track would pull it to the front
    assert!(p.place_ground(material("Paper", 4, 500)));
    assert_eq!(rows(&p)[0], (true, vec![(3, 40), (4, 500)]));
    // a second one at the same place covers the first, or one would not see it
    assert!(p.place_ground(material("Night", 5, 60)));
    assert_eq!(rows(&p)[..2], [(true, vec![(3, 40), (4, 500)]), (true, vec![(5, 60)])]);
    assert_eq!(p.under(), [1, 0]);
    p.tracks[2].lock = true;
    assert!(p.place_ground(material("Night", 6, 300)), "a locked main track is left alone");
    p.tracks[2].lock = false;
    // a countdown goes on top
    p.place_above(material("Countdown", 7, 0));
    assert_eq!(rows(&p).last().unwrap(), &(false, vec![(7, 0)]));
    p.check().unwrap();

    // from track to track with the mouse: up out of the background, down again, and no further
    let mut q = p.clone();
    q.move_clips(&[7].into(), 0, TrackKind::Video, -5);
    assert_eq!(q.find(7).map(|(t, _)| q.tracks[t].under), Some(true));
    q.move_clips(&[7].into(), 0, TrackKind::Video, 2);
    assert_eq!(q.find(7).map(|(t, _)| q.of_kind(TrackKind::Video).iter().position(|x| *x == t)), Some(Some(1)));
    // words do not go below, and nothing is made for them
    let mut q = Project { magnetic: false, ..Default::default() };
    q.place_above(Clip::new(1, Kind::Text(TextStyle::default()), 0, 10));
    q.move_clips(&[1].into(), 0, TrackKind::Video, -5);
    assert_eq!((q.find(1), q.under().len()), (Some((0, 0)), 0));
    // a track for backgrounds that is empty again goes
    let base = p.clone();
    p.delete(&[3, 4].into(), false);
    p.drop_emptied(&base);
    assert_eq!(p.under().len(), 1);
}

#[test]
fn backgrounds_live_with_the_magnet_and_the_gaps() {
    // two clips of 100 frames under the magnet, with a background below the second one and its cut
    let mut p = Project { next_id: 20, ..Default::default() };
    p.media.push(Media { id: 10, dur: 100.0, video: true, w: 64, h: 36, fps: 30.0, ..Default::default() });
    p.tracks[0].clips = [(1, 0), (2, 100), (3, 200)].map(|(id, start)| Clip::new(id, Kind::Media(10), start, 100)).into();
    p.place_under(Clip { len: 60, ..material("White", 5, 120) });
    let after = |p: &Project, change: &dyn Fn(&mut Project)| {
        let mut q = p.clone();
        change(&mut q);
        // what the editor does after every change
        q.pack_main();
        q.follow_main(p);
        q.check().unwrap();
        q
    };
    let at = |p: &Project, id: Id| p.clip(id).map(|c| (c.start, c.len));
    // what sits on a main clip goes where that goes, also from below
    let q = after(&p, &|q| q.delete(&[1].into(), true));
    assert_eq!((at(&q, 2), at(&q, 5)), (Some((0, 100)), Some((20, 60))));
    let q = after(&p, &|q| q.move_clips(&[2].into(), 150, TrackKind::Video, 0));
    assert_eq!((at(&q, 2), at(&q, 5)), (Some((200, 100)), Some((220, 60))));
    // the background itself moves nothing
    let q = after(&p, &|q| q.delete(&[5].into(), true));
    assert_eq!([1, 2, 3].map(|id| at(&q, id).unwrap().0), [0, 100, 200]);
    // a split of everything at a frame, then the pieces lie as before
    let q = after(&p, &|q| [2, 5].iter().for_each(|id| _ = q.split(*id, 150)));
    let lengths = |t: usize| q.tracks[t].clips.iter().map(|c| (c.start, c.len)).collect::<Vec<_>>();
    assert_eq!((lengths(0), lengths(1).len()), (vec![(120, 30), (150, 30)], 4));
    // a range is taken out of both
    let q = after(&p, &|q| assert!(q.take_out((110, 140), true)));
    assert_eq!((q.duration(), q.tracks[0].clips[0].start, q.tracks[0].clips[0].len), (270, 110, 40));

    // without the magnet: a moment that has only a background is no gap, an empty one is closed on all tracks
    let mut p = Project { magnetic: false, ..p };
    p.tracks[1].clips[1].start = 300;
    p.tracks[1].clips[2].start = 500;
    p.clip_mut(5).unwrap().start = 100;
    let q = after(&p, &|q| assert_eq!(q.close_all_gaps(), 2));
    assert_eq!([5, 2, 3].map(|id| at(&q, id).unwrap().0), [100, 160, 260]);
    // the gaps of its own track: it keeps its beginning, only what is between two of them goes
    p.place_under(material("Night", 6, 400));
    let q = after(&p, &|q| assert_eq!(q.close_gaps(0), 1));
    assert_eq!([5, 6, 2, 3].map(|id| at(&q, id).unwrap().0), [100, 160, 300, 500]);
}

#[test]
fn a_progress_bar_is_as_long_as_the_rest_of_the_video() {
    let bar = MATERIAL_PRESETS.iter().find(|p| p.name == "Progress bar").unwrap();
    let mut p = Project { magnetic: false, ..Default::default() };
    p.next_id = 2;
    p.tracks[0].clips.push(Clip { id: 1, ..bar.clip(p.fps, 900) });
    let done = |p: &Project, id: Id, t: f64| p.clip(id).unwrap().material_at(t).unwrap().get("done");
    assert_eq!((p.clip(1).unwrap().len, done(&p, 1, 450.0), done(&p, 1, 900.0)), (900, 0.5, 1.0));
    p.trim_end(1, 300, false);
    assert_eq!((done(&p, 1, 150.0), done(&p, 1, 300.0)), (0.5, 1.0));
    let right = p.split(1, 100).unwrap();
    let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-5, "{a} instead of {b}");
    near(done(&p, 1, 50.0), 50.0 / 300.0);
    near(done(&p, right, 50.0), 0.5);
}

#[test]
fn steps_with_materials_have_words() {
    let mut p = Project { magnetic: false, ..Default::default() };
    p.next_id = 9;
    p.place_ground(material("Sunset", 1, 0));
    p.place_above(material("Progress bar", 2, 0));
    let words = |id: Id, change: &dyn Fn(&mut Project)| {
        let mut q = p.clone();
        change(&mut q);
        step_words(&p, &q, &[id].into())
    };
    let to = |name: &str, q: &mut Project, id: Id| MATERIAL_PRESETS.iter().find(|m| m.name == name).unwrap().put(q.clip_mut(id).unwrap());
    assert_eq!(words(1, &|q| to("Ocean", q, 1)), "Changed look of Ocean");
    assert_eq!(words(1, &|q| to("White", q, 1)), "Changed the material to White");
    assert_eq!(words(2, &|q| q.trim_end(2, 300, false)), "Trimmed Progress");
    assert_eq!(words(8, &|q| q.place_on_top(material("Countdown", 8, 0))), "Added Countdown");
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
    assert_eq!((red.parts().len(), c.get(e.slot("colour", 3).unwrap(), 0.0)), (4, 0.7));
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
    p.tracks[0].clips[0]
        .effects
        .insert(0, VisualEffect { kind: "from_the_future".into(), values, ..VisualEffect::new(2, EffectKind::find("blur").unwrap()) });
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
    crate::media::tests::clear(&d);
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

fn with(files: &[(f64, bool, bool, bool)]) -> Project {
    let mut p = Project { magnetic: false, ..Default::default() };
    for &(dur, video, still, audio) in files {
        let id = p.id();
        let sounds = if audio { vec![Sound { name: "1".into(), channels: 2 }] } else { vec![] };
        p.media.push(Media { id, dur, w: 64, h: 36, fps: 30.0, video, still, audio, sounds, ..Default::default() });
    }
    p
}

#[test]
fn replacing_a_file_keeps_everything_else() {
    // long, longer, short, picture, sound, silent
    let mut p = with(&[
        (10.0, true, false, true),
        (20.0, true, false, true),
        (1.0, true, false, true),
        (0.0, true, true, false),
        (30.0, false, false, true),
        (30.0, true, false, false),
    ]);
    let [long, longer, short, picture, sound, silent] = [0, 1, 2, 3, 4, 5].map(|i| p.media[i].id);
    let mut c = Clip { src_in: 4.0, speed: 2.0, fade_out: 20, ..Clip::new(50, Kind::Media(long), 30, 60) };
    c.anim(Param::X).key(10, 0.5);
    c.trans = Some(Trans::new("to_zoom", 40));
    c.anim_in = vec![Motion::new(MotionKind::Pop, p.fps)];
    c.add_effect(EffectKind::all().next().unwrap());
    c.marks.push(Marker { t: 5, ..Default::default() });
    p.tracks[0].clips = vec![Clip::new(49, Kind::Media(long), 0, 30), c.clone(), Clip::new(51, Kind::Media(long), 90, 30)];
    p.next_id = 60;
    let one = BTreeSet::from([50]);
    let same = |p: &Project, now: Clip| {
        let mut got = p.clip(50).unwrap().clone();
        (got.kind, got.src_in, got.speed) = (c.kind.clone(), c.src_in, c.speed);
        assert_eq!(got, now);
    };
    let mut a = p.clone();
    assert!(a.replace(&one, longer, false).unwrap().is_empty());
    same(&a, c.clone());
    let got = a.clip(50).unwrap();
    assert_eq!((&got.kind, got.src_in, got.speed), (&Kind::Media(longer), 0.0, 2.0));
    assert_eq!(a.clip(49), p.clip(49), "others stay");
    // everywhere, each clip goes on showing its part
    a = p.clone();
    let all = a.users(long);
    assert_eq!(all.len(), 3);
    a.replace(&all, longer, true).unwrap();
    assert_eq!((a.users(long).len(), a.clip(50).unwrap().src_in), (0, 4.0));
    // half a second at double speed is all there is
    a = p.clone();
    assert_eq!(a.replace(&one, short, true).unwrap(), one);
    let got = a.clip(50).unwrap();
    assert_eq!((got.start, got.len, got.src_in, got.fade_out, got.trans.as_ref().unwrap().len), (30, 15, 0.0, 15, 15));
    // a picture lasts as long as one likes
    a = p.clone();
    assert!(a.replace(&one, picture, true).unwrap().is_empty());
    same(&a, c.clone());
    assert_eq!(a.clip(50).unwrap().speed, 1.0);
    // no picture, no text, not on a locked track
    assert!(p.clone().replace(&one, sound, false).unwrap_err().contains("sound"));
    a = p.clone();
    a.tracks[0].lock = true;
    assert!(a.replace(&one, longer, false).unwrap_err().contains("locked"));
    a = p.clone();
    a.clip_mut(50).unwrap().kind = Kind::Text(TextStyle::default());
    assert!(a.replace(&one, longer, false).is_err());
    // separated sound goes along when there is a new one, and stays when not
    a = p.clone();
    a.detach_audio(50);
    let heard = |p: &Project| p.tracks[1].clips[0].kind.clone();
    let mut b = a.clone();
    b.replace(&one, longer, false).unwrap();
    assert_eq!(heard(&b), Kind::Media(longer));
    b = a.clone();
    b.replace(&one, silent, false).unwrap();
    assert_eq!((heard(&b), b.users(silent).len()), (Kind::Media(long), 1));
}

#[test]
fn markers_move_with_their_clip() {
    let mut p = with(&[(10.0, true, false, false)]);
    let mark = |t, name: &str| Marker { t, name: name.into(), ..Default::default() };
    p.tracks[0].clips = vec![Clip { marks: vec![mark(20, "a"), mark(60, "b")], ..Clip::new(5, Kind::Media(1), 100, 90) }];
    p.markers = vec![mark(150, "line")];
    p.next_id = 9;
    let seen = |p: &Project| p.marks().iter().map(|m| (m.0, m.2.name.clone())).collect::<Vec<_>>();
    let want = |all: &[(i64, &str)]| all.iter().map(|(t, n)| (*t, n.to_string())).collect::<Vec<_>>();
    assert_eq!(seen(&p), want(&[(120, "a"), (150, "line"), (160, "b")]));
    p.move_clips(&[5].into(), 100, TrackKind::Video, 0);
    assert_eq!(seen(&p), want(&[(150, "line"), (220, "a"), (260, "b")]));
    // cut off with the front, and back again when that is pulled out
    p.trim_start(5, 230, false);
    assert_eq!(seen(&p), want(&[(150, "line"), (260, "b")]));
    p.trim_start(5, 200, false);
    assert_eq!(seen(&p).len(), 3);
    let new = p.split(5, 240).unwrap();
    assert_eq!(seen(&p), want(&[(150, "line"), (220, "a"), (260, "b")]), "each shows on one half");
    p.set_speed(new, 2.0);
    assert_eq!(seen(&p)[2].0, 250);
    p.set_fps(Fps { num: 60, den: 1 });
    assert_eq!(seen(&p), want(&[(300, "line"), (440, "a"), (500, "b")]));
    let at = p.marks()[1].1;
    p.mark_mut(at).unwrap().len = 7;
    p.remove_mark(p.marks()[2].1);
    assert_eq!((p.marks().len(), p.mark(at).unwrap().len), (2, 7));
}

#[test]
fn markers_become_chapters() {
    let mut p = with(&[]);
    let mark = |t, name: &str| Marker { t, name: name.into(), ..Default::default() };
    p.markers = vec![mark(0, ""), mark(300, " Start of\nit all "), mark(900, "Ферма"), mark(901, ""), mark(110_000, "End")];
    let all = p.chapters(0, 120_000);
    assert_eq!(all, [(0, "Start".into()), (300, "Start of it all".into()), (900, "Ферма".into()), (110_000, "End".into())]);
    let (text, trouble) = youtube(&all, 120_000, p.fps);
    assert_eq!((text.as_str(), trouble), ("0:00:00 Start\n0:00:10 Start of it all\n0:00:30 Ферма\n1:01:07 End\n", None));
    // a part in the middle starts again at 0
    assert_eq!(p.chapters(900, 1000), [(0, "Ферма".into())]);
    assert!(youtube(&p.chapters(900, 1000), 100, p.fps).1.is_some());
    p.markers.iter_mut().for_each(|m| m.name.clear());
    assert_eq!(p.chapters(0, 950).last().unwrap(), &(901, "Chapter 4".into()));
    assert!(youtube(&p.chapters(0, 950), 950, p.fps).1.unwrap().contains("10 seconds"));
}

#[test]
fn fader_scale_goes_both_ways() {
    for db in [-72.0, -45.0, -10.0, 0.0, 3.3, 12.0] {
        assert!((fader_level(fader_place(db)) - db).abs() < 1e-3, "{db}");
    }
    assert_eq!((fader_gain(fader_level(-0.5)), fader_gain(fader_level(2.0))), (0.0, LOUDEST));
}

#[test]
fn every_sound_effect_is_in_the_menu_and_describes_itself() {
    for mut fx in Fx::all() {
        assert_eq!(GROUPS.iter().flat_map(|g| g.1).filter(|n| **n == fx.name()).count(), 1, "{}", fx.name());
        let keys: std::collections::BTreeSet<_> = fx.knobs().iter().map(|k| k.key).collect();
        assert_eq!(keys.len(), fx.knobs().len(), "{}", fx.name());
        assert!(fx.knobs().iter().all(|k| (k.min..=k.max).contains(k.v) && k.default[0] == *k.v), "{}", fx.name());
        for (name, preset) in fx.presets() {
            let mut e = Effect::new(preset);
            e.limit();
            assert_eq!((e.fx, e.fx.name()), (preset, fx.name()), "{name}");
        }
    }
    for name in PRESETS.iter().flat_map(|g| g.1) {
        assert!(!preset(name).is_empty(), "{name}");
    }
}

#[test]
fn a_clip_wears_one_voice() {
    let (mut p, id) = setup();
    let c = p.clip_mut(id[0]).unwrap();
    c.add_sound_effect(Effect::new(Fx::by_name("Remove noise").unwrap()));
    for v in ["Robot", "Cave", "Monster"] {
        c.put_voice(Some(v));
        assert_eq!(c.worn_voice(), Some(v));
        assert_eq!(c.sound_effects.len(), 1 + preset(v).len());
        assert_eq!(c.sound_effects[0].fx.name(), "Remove noise");
    }
    let ids: std::collections::BTreeSet<_> = c.sound_effects.iter().map(|e| e.id).collect();
    assert_eq!(ids.len(), c.sound_effects.len());
    // it is known again after saving
    let again: Clip = serde_json::from_str(&serde_json::to_string(&*c).unwrap()).unwrap();
    assert_eq!(again.worn_voice(), Some("Monster"));
    c.put_voice(None);
    assert_eq!((c.worn_voice(), c.sound_effects.len()), (None, 1));
}

#[test]
fn repairs_from_a_stranger() {
    let (mut p, id) = setup();
    let c = p.clip_mut(id[0]).unwrap();
    assert_eq!(c.repairs_key(), 0);
    let good = Repair { area: Area::Box([1.0, 100.0], [0.5, 900.0]), cure: Cure::Lower(-500.0) };
    let bad = [
        Area::Box([f64::NAN, 0.0], [1.0, 1.0]),
        Area::Lasso(vec![[0.0, 1.0]]),
        Area::Brush(vec![], [0.1, 0.1]),
        Area::Brush(vec![[1.0, 100.0]], [1e9, 0.1]),
    ];
    c.repairs = bad.into_iter().map(|area| Repair { area, cure: Cure::Fill }).chain([good]).collect();
    let key = c.repairs_key();
    p.check().unwrap();
    let c = p.clip(id[0]).unwrap();
    assert!(matches!(c.repairs[..], [Repair { cure: Cure::Lower(-60.0), .. }]) && c.repairs_key() != key);
    assert_eq!((c.repairs[0].area.time(), c.repairs[0].area.at(0.7, 500.0)), ((0.5, 1.0), 1.0));
    // the halves of a cut clip both keep them, they are in seconds of the file
    let new = p.split(id[0], 30).unwrap();
    assert_eq!(p.clip(new).unwrap().repairs, p.clip(id[0]).unwrap().repairs);
}

/// music on the sound track with a beat every half second from 0.25 s on, bars of four from the second one on
fn music(p: &mut Project) -> Id {
    let beats = Beats { at: (0..60).map(|i| 0.25 + i as f64 * 0.5).collect(), bar: 4, first: 1 };
    p.media.push(Media { id: 200, dur: 30.0, audio: true, beats, ..Default::default() });
    p.next_id = p.next_id.max(201);
    let (_, c) = p.clip_from(200, 0).unwrap();
    let id = c.id;
    p.tracks[1].clips.push(c);
    id
}

#[test]
fn beats_follow_the_clip() {
    let (mut p, _) = setup();
    let id = music(&mut p);
    let at = |p: &Project| p.beats(p.clip(id).unwrap()).take(3).collect::<Vec<_>>();
    assert_eq!(at(&p), [(8, false), (23, true), (38, false)]); // 7.5 and 22.5 frames
    p.trim_start(id, 30, false);
    assert_eq!(at(&p), [(38, false), (53, false), (68, false)]);
    p.clip_mut(id).unwrap().speed = 2.0;
    // 1.25 s of the file is 0.125 s after the start
    assert_eq!(at(&p)[0].0, 34);
    let c = p.clip_mut(id).unwrap();
    (c.speed, c.reverse, c.src_in, c.start, c.len) = (1.0, true, 0.0, 0, 300);
    // backwards the last beat before 10 s, 9.75, comes first
    assert_eq!(p.beats(p.clip(id).unwrap()).map(|b| b.0).min(), Some(8));
    // edges snap to them
    assert_eq!(p.snap(&[25], &BTreeSet::new(), None, 4), Some((-2, 23)));
    assert_eq!(p.snap(&[25], &set(&[id]), None, 4), None);

    let mut b = Beats { at: (0..9).map(|i| i as f64).collect(), bar: 4, first: 1 };
    let old = b.clone();
    b.halve();
    assert_eq!((b.at.as_slice(), b.bar, b.first), (&[1.0, 3.0, 5.0, 7.0][..], 2, 0));
    b.double();
    assert_eq!((b.at.len(), b.at[1], b.bar, b.first), (7, 2.0, 4, 0));
    b.shift();
    assert_eq!(b.at[0], 1.5);
    assert_eq!(old.bpm(), Some(60.0));
    let mut b = Beats { at: vec![3.0, f64::NAN, 1.0, -4.0, 1.01], bar: 3, first: 7 };
    b.tidy();
    assert_eq!((b.at, b.bar), (vec![1.0, 3.0], 0));
}

#[test]
fn cuts_on_the_beat() {
    let (mut p, id) = setup();
    let song = music(&mut p);
    let mut q = p.clone();
    // with only the music selected the main track is cut, a bar starts at 0.75 s
    assert_eq!(q.cut_at_beats(&set(&[song]), 4), 5);
    assert_eq!(starts(&q).iter().map(|c| c.0).collect::<Vec<_>>(), [0, 23, 83, 90, 143, 180, 203, 263]);
    assert_eq!(q.tracks[1].clips.len(), 1, "the music stays whole");
    let mut q = p.clone();
    assert_eq!(q.cut_at_beats(&set(&[id[1]]), 2), 3);
    assert_eq!(starts(&q).iter().map(|c| c.0).collect::<Vec<_>>(), [0, 90, 113, 143, 173, 180]);

    // three clips on every fourth beat: the first bar starts at 23, closer than half a bar
    let mut q = p.clone();
    assert_eq!(q.place_on_beats(&set(&id), 4), 3);
    assert_eq!(starts(&q), [(0, 83), (83, 60), (143, 60)]);
    // one that is too short for the gap ends on an earlier beat
    let mut q = p.clone();
    q.clip_mut(id[1]).unwrap().src_in = 8.5; // 45 frames left
    q.clip_mut(id[1]).unwrap().len = 45;
    q.place_on_beats(&set(&id), 4);
    assert_eq!(starts(&q), [(0, 83), (83, 45), (128, 75)]);
    // a picture and its detached sound stay together
    p.detach_audio(id[0]);
    p.place_on_beats(&set(&id), 1);
    assert_eq!(starts(&p), [(0, 8), (8, 15), (23, 15)]);
    let sound = p.tracks.iter().skip(1).flat_map(|t| &t.clips).find(|c| c.group.is_some()).unwrap();
    assert_eq!((sound.start, sound.len), (0, 8));
}

#[test]
fn a_remix_is_made_of_clips() {
    let (mut p, _) = setup();
    let id = music(&mut p);
    p.clip_mut(id).unwrap().len = 300;
    let (_, mut c) = p.clip_from(200, 300).unwrap();
    c.len = 30;
    let after = c.id;
    p.tracks[1].clips.push(c);
    let new = p.refit(id, &[[0.0, 4.25], [12.25, 20.0]], None);
    let at: Vec<_> = p.tracks[1].clips.iter().map(|c| (c.start, c.len)).collect();
    assert_eq!(at, [(0, 128), (128, 232), (360, 30)]); // 4.25 s are 127.5 frames
    assert_eq!((new.len(), p.clip(after).unwrap().start), (2, 360));
    // sound goes on without a gap: the second piece starts as much late as its frame does
    let b = p.clip(new[1]).unwrap();
    assert!((b.src_in - (12.25 + 0.5 / 30.0)).abs() < 1e-9 && b.trans.is_some());
    // exactly 10 s by playing 20% faster
    let new = p.refit(new[0], &[[0.0, 12.0]], Some(10.0));
    let c = p.clip(new[0]).unwrap();
    assert_eq!((c.len, c.speed), (300, 1.2));
}

#[test]
fn takes_stay_stacked() {
    let mut p = Project { magnetic: false, ..Default::default() };
    for id in [100, 101, 102] {
        p.media.push(Media { id, dur: 20.0, audio: true, ..Default::default() });
    }
    p.next_id = 103;
    // two seconds of countdown before frame 30
    let (a, t) = p.add_take(None, 100, 2.0, (30, 300), false).unwrap();
    let shown =
        |p: &Project| -> Vec<_> { p.tracks[t].clips.iter().map(|c| (c.start, c.len, c.src_in, c.kind.clone(), c.takes.len())).collect() };
    assert_eq!(shown(&p), [(30, 300, 2.0, Kind::Media(100), 1)]);
    // again, a little longer, with another countdown
    let (b, _) = p.add_take(Some(t), 101, 3.0, (30, 330), false).unwrap();
    assert_eq!(b, a);
    assert_eq!(shown(&p), [(30, 330, 3.0, Kind::Media(101), 2)]);
    // punch in: only four seconds in the middle are new
    let (c, _) = p.add_take(Some(t), 102, 1.0, (90, 120), true).unwrap();
    assert_eq!(shown(&p), [(30, 60, 3.0, Kind::Media(101), 2), (90, 120, 1.0, Kind::Media(102), 3), (210, 150, 9.0, Kind::Media(101), 2),]);
    // every take shows the same moment
    p.choose_take(c, 0);
    assert_eq!(shown(&p)[1], (90, 120, 4.0, Kind::Media(100), 3));
    p.trim_start(c, 120, false);
    p.choose_take(c, 2);
    assert_eq!(shown(&p)[1], (120, 90, 2.0, Kind::Media(102), 3));
    p.choose_take(c, 99);
    p.drop_take(c, 2);
    assert_eq!(shown(&p)[1], (120, 90, 6.0, Kind::Media(101), 2));
    p.drop_take(c, 0);
    p.drop_take(c, 0);
    assert_eq!(p.clip(c).unwrap().takes.len(), 1, "one always stays");
    // something else in the way: it goes on another track and nothing is lost
    p.tracks[t].clips[0].takes.clear();
    let (_, other) = p.add_take(Some(t), 100, 0.0, (40, 30), false).unwrap();
    assert!(other != t && p.tracks[other].clips.len() == 1);
    p.media.retain(|m| m.id != 101);
    p.tracks.iter_mut().for_each(|t| t.clips.retain(|c| c.kind != Kind::Media(101)));
    p.check().unwrap();
    assert!(p.tracks.iter().flat_map(|t| &t.clips).all(|c| c.takes.iter().all(|t| t.media != 101)));
}

#[test]
fn recordings_line_up() {
    let mut p = Project::default();
    for (id, video, dur) in [(100, true, 60.0), (101, false, 100.0), (102, true, 30.0)] {
        p.media.push(Media { id, dur, video, audio: true, w: 640, h: 360, fps: 30.0, ..Default::default() });
    }
    p.next_id = 103;
    let ids: Vec<Id> = [(100, 0), (102, 1800)]
        .map(|(m, at)| {
            let (_, c) = p.clip_from(m, at).unwrap();
            let id = c.id;
            p.tracks[0].clips.push(c);
            id
        })
        .into();
    let (_, c) = p.clip_from(101, 500).unwrap();
    let voice = c.id;
    p.tracks[1].clips.push(c);
    // the camera was cut at two seconds
    p.trim_start(ids[0], 60, true);
    // the recorder ran 5.01 s before the camera, the second camera came 20.017 s after it
    let found = [Aligned { clip: voice, offset: -5.01, drift: 0.0 }, Aligned { clip: ids[1], offset: 20.017, drift: 100.0 }];
    let how = Together { mute: true, group: true, clock: true };
    p.align(ids[0], &found, how);
    // the same moment is heard at the same time, everywhere
    let second = |p: &Project, id: Id, frame: i64| {
        let c = p.clip(id).unwrap();
        c.src_in + p.fps.secs(frame - c.start) * c.speed
    };
    for frame in [0, 100, 700] {
        assert!((second(&p, voice, frame) - (second(&p, ids[0], frame) + 5.01)).abs() < 1e-6);
    }
    for frame in [560, 1200] {
        let want = (second(&p, ids[0], frame) - 20.017) * 1.0001;
        assert!((second(&p, ids[1], frame) - want).abs() < 1e-6);
    }
    let c = p.clip(voice).unwrap();
    assert_eq!((c.start, c.muted, c.group.is_some()), (0, false, true));
    let video = p.of_kind(TrackKind::Video);
    assert_eq!((p.find(ids[0]).unwrap().0, p.find(ids[1]).unwrap().0), (video[0], video[1]), "the second camera is above the first");
    assert!(p.clip(ids[0]).unwrap().muted && p.clip(ids[1]).unwrap().muted);
    assert_eq!(p.clip(ids[1]).unwrap().speed, 1.0001);
    // packing the main track changes nothing any more
    let before = p.clone();
    p.pack_main();
    assert_eq!(p, before);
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
fn beats_and_recordings_follow_a_ramp() {
    for (name, mut p, id) in paces() {
        p.media[0].beats = Beats { at: (0..120).map(|i| i as f64 / 2.0).collect(), bar: 4, first: 0 };
        let c = p.clip(id).unwrap().clone();
        let beats: Vec<(i64, bool)> = p.beats(&c).collect();
        // every frame that is closest to a beat, by looking at all of them
        let near = |f: i64| {
            let (a, b) = (c.moment(f as f64 - 0.5, p.fps) * 2.0, c.moment(f as f64 + 0.5, p.fps) * 2.0);
            a.min(b).ceil() <= a.max(b).floor()
        };
        assert!(beats.len() >= 10 && beats.iter().all(|b| near(b.0)), "{name}: {beats:?}");
        let found = (1..c.len - 1).filter(|f| near(*f)).filter(|f| !beats.iter().any(|b| (b.0 - f).abs() <= 1)).count();
        // while keyframes hold a picture on a beat it does not beat all the time
        assert!(found == 0 || name == "remap", "{name} misses {found}");
        // cut on the beats nothing else changes
        let before: Vec<f64> = (0..c.len).map(|f| seen(&p, f)).collect();
        assert!(p.cut_at_beats(&set(&[id]), 1) > 5, "{name}");
        assert!((0..c.len).all(|f| (seen(&p, f) - before[f as usize]).abs() < 1e-5), "{name} cut at its beats");
    }

    // a second recording next to a clip with a curve plays the same moments
    let (_, mut p, id) = paces().remove(3);
    p.media.push(Media { id: 101, dur: 60.0, audio: true, ..Default::default() });
    let (_, c) = p.clip_from(101, 500).unwrap();
    let voice = c.id;
    p.tracks[1].clips.push(c);
    let how = Together { mute: false, group: false, clock: true };
    p.align(id, &[Aligned { clip: voice, offset: 2.5, drift: 80.0 }], how);
    let (a, b) = (p.clip(id).unwrap(), p.clip(voice).unwrap());
    for f in (0..a.len).step_by(7) {
        let want = (a.moment(f as f64, p.fps) - 2.5) * 1.00008;
        assert!((b.moment((f - b.start) as f64, p.fps) - want).abs() < 1e-6, "frame {f}");
    }

    // another take of a clip with a curve: the curve stays on its place in time
    let (_, mut p, id) = paces().remove(3);
    p.media.push(Media { id: 101, dur: 60.0, audio: true, video: true, w: 10, h: 10, ..Default::default() });
    p.clip_mut(id).unwrap().takes = vec![Recorded { media: 100, at: 0.0 }, Recorded { media: 101, at: 3.0 }];
    let old = p.clip(id).unwrap().clone();
    p.choose_take(id, 1);
    let new = p.clip(id).unwrap();
    assert_eq!(new.kind, Kind::Media(101));
    assert!((0..old.len).all(|k| (new.moment(k as f64, p.fps) - old.moment(k as f64, p.fps) - 3.0).abs() < 1e-6));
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

#[test]
fn slipping_a_clip_with_time_keys_leaves_a_project_that_opens() {
    let (mut p, id) = setup();
    p.clip_mut(id[1]).unwrap().src_in = 2.0;
    p.remap(id[1]);
    // backwards from later in the file, so the base is after everything that is shown
    p.clip_mut(id[1]).unwrap().params.get_mut(&Param::Time).unwrap().keys.iter_mut().for_each(|k| k.v += 1.0);
    let shows = |p: &Project| p.clip(id[1]).unwrap().source_at(0.0, p.fps);
    let was = shows(&p);
    p.slip(id[1], -80);
    assert!((was - shows(&p) - 80.0 / 30.0).abs() < 1e-5, "{was} {}", shows(&p));
    assert!(p.clip(id[1]).unwrap().src_in >= 0.0 && p.check().is_ok());
    // a file that was written before this was found
    let c = p.clip_mut(id[1]).unwrap();
    c.src_in = -0.5;
    let was = shows(&p);
    p.check().unwrap();
    assert!((shows(&p) - was).abs() < 1e-5);
}

#[test]
fn transitions_fit_around_the_cut() {
    let mut p = Project::default();
    let clips = [(1, 0, 40), (2, 40, 10), (3, 50, 40), (4, 100, 20)];
    p.tracks[0].clips = clips.map(|(id, at, len)| Clip::new(id, Kind::Text(TextStyle::default()), at, len)).into();
    let set = |p: &mut Project, i: usize, sits, len| p.tracks[0].clips[i].trans = Some(Trans { sits, ..Trans::new("to_push", len) });
    let turn = |p: &Project, f| p.tracks[0].showing(f).map(|s| (s.leaving, s.clip, s.turn.map(|t| t.1)));
    set(&mut p, 2, Sits::Middle, 9);
    assert_eq!((p.tracks[0].around(2), p.tracks[0].lead(2), p.tracks[0].tail(1)), ((4, 5), 4, 5));
    assert_eq!(
        [45, 46, 50, 54, 55].map(|f| turn(&p, f).unwrap()),
        [(None, 1, None), (Some(1), 2, Some(0)), (Some(1), 2, Some(4)), (Some(1), 2, Some(8)), (None, 2, None)]
    );
    assert!((p.tracks[0].showing(50).unwrap().turn.unwrap().0 - 0.5).abs() < 1e-6, "half way in the middle of its middle frame");
    set(&mut p, 2, Sits::Before, 6);
    assert_eq!((p.tracks[0].around(2), turn(&p, 49), turn(&p, 50)), ((6, 0), Some((Some(1), 2, Some(5))), Some((None, 2, None))));
    // two that want the same frames of the short clip share them, the first one gets what it asked for
    set(&mut p, 1, Sits::Middle, 14);
    set(&mut p, 2, Sits::Middle, 30);
    assert_eq!((p.tracks[0].around(1), p.tracks[0].around(2)), ((7, 7), (3, 15)));
    assert_eq!([46, 47].map(|f| turn(&p, f).unwrap()), [(Some(0), 1, Some(13)), (Some(1), 2, Some(0))]);
    // nothing touches the last one, so there is only one side
    set(&mut p, 3, Sits::Before, 50);
    assert_eq!((p.tracks[0].around(3), p.tracks[0].tail(2)), ((0, 20), 0));
    assert_eq!((turn(&p, 99), turn(&p, 100)), (None, Some((None, 3, Some(0)))));
}

#[test]
fn footage_that_is_missing_for_a_transition() {
    let (mut p, id) = setup();
    let (t, i) = p.find(id[1]).unwrap();
    let file = p.media_of(&p.tracks[t].clips[i]).unwrap().dur;
    let set = |p: &mut Project, before: f64, after: f64| {
        let c = &mut p.tracks[t].clips;
        // seconds left in the files
        c[i].src_in = before;
        c[i - 1].src_in = file - 3.0 - after;
        c[i].trans = Some(Trans::new("to_push", 20));
    };
    set(&mut p, 5.0, 5.0);
    assert_eq!(p.missing(&p.tracks[t], i), (0, 0));
    set(&mut p, 0.1, 0.0);
    assert_eq!(p.missing(&p.tracks[t], i), (7, 10));
}

#[test]
fn old_transitions_open_as_what_they_were() {
    let mut p = Project::default();
    p.tracks[0].clips.push(Clip::new(5, Kind::Text(TextStyle::default()), 0, 30));
    let mut file = serde_json::to_value(&p).unwrap();
    for (old, new, way) in [("Dissolve", "to_dissolve", None), ("WipeLeft", "to_wipe", None), ("PushDown", "to_push", Some(3.0))] {
        file["tracks"][0]["clips"][0]["trans"] = serde_json::json!({"kind": old, "len": 12});
        let mut p: Project = serde_json::from_value(file.clone()).unwrap();
        p.check().unwrap();
        let t = p.tracks[0].clips[0].trans.clone().unwrap();
        assert_eq!((t.len, t.sits, t.kind().look.key), (12, Sits::After, new));
        assert_eq!(t.look.values.get("way").map(|v| v[0].v), way);
        assert_eq!(p.tracks[0].clips[0].trans_now().unwrap().get("stay"), if new == "to_push" { 0.0 } else { 1.0 });
        let way = p.tracks[0].clips[0].trans_now().unwrap().get("way");
        assert_eq!(way, t.look.values.get("way").map_or(0.0, |v| v[0].v));
        // and once more, with what it says now
        let mut again: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        again.check().unwrap();
        assert_eq!(again, p);
    }
    // one from the future stays, and dissolves until then
    file["tracks"][0]["clips"][0]["trans"] =
        serde_json::json!({"kind": "to_mars", "len": 12, "values": {"dust": [{"v": 2.0, "keys": []}]}});
    let mut p: Project = serde_json::from_value(file).unwrap();
    p.check().unwrap();
    let t = p.tracks[0].clips[0].trans.clone().unwrap();
    assert_eq!((t.kind().look.key, t.look.kind.as_str(), t.look.values["dust"][0].v), ("to_dissolve", "to_mars", 2.0));
    let all: Vec<_> = EffectKind::all().map(|k| k.key).chain(TransKind::all().map(|k| k.look.key)).collect();
    assert_eq!(all.len(), all.iter().collect::<BTreeSet<_>>().len(), "every key once, also between effects and transitions");
}

#[test]
fn clips_that_are_switched_off() {
    let (mut p, id) = setup();
    let c = p.clip_mut(id[2]).unwrap();
    (c.name, c.color, c.off) = ("Outro".into(), Some([1, 2, 3]), true);
    // it stays where it is, but the video ends before it
    assert_eq!((p.duration(), p.end()), (180, 270));
    assert!(!p.sounds(p.clip(id[2]).unwrap()) && p.sounds(p.clip(id[1]).unwrap()));
    // the clip before it does not play on under its transition
    p.clip_mut(id[2]).unwrap().trans = Some(Trans::dissolve(20));
    assert_eq!(p.tracks[0].tail(1), 0);
    let right = p.split(id[2], 200).unwrap();
    for x in [id[2], right] {
        let c = p.clip(x).unwrap();
        assert_eq!((p.called(c), c.color, c.off), ("Outro", Some([1, 2, 3]), true));
    }
    p.clip_mut(id[2]).unwrap().marks = vec![Marker { t: 5, name: "gone".into(), ..Default::default() }];
    assert!(p.chapters(0, 270).is_empty());
    // older files know nothing of all this
    let mut v = serde_json::to_value(&p).unwrap();
    for k in ["name", "color", "off"] {
        v["tracks"][0]["clips"][2].as_object_mut().unwrap().remove(k);
    }
    let old: Project = serde_json::from_value(v).unwrap();
    assert!(!old.tracks[0].clips[2].off && old.tracks[0].clips[2].name.is_empty());
}

/// a main track with two gaps, a title over the second clip, music under everything, a locked track
fn gappy() -> Project {
    let mut p = Project { magnetic: false, ..Default::default() };
    p.media.push(Media { id: 100, dur: 100.0, video: true, audio: true, w: 64, h: 36, fps: 30.0, ..Default::default() });
    p.next_id = 101;
    p.add_track(TrackKind::Video);
    p.add_track(TrackKind::Audio);
    p.tracks[3].lock = true;
    for (t, id, start, len) in [(0, 1, 10, 50), (0, 2, 100, 50), (0, 3, 200, 50), (2, 4, 120, 20), (1, 5, 300, 20), (3, 6, 90, 60)] {
        p.tracks[t].clips.push(Clip::new(id, Kind::Media(100), start, len));
    }
    p
}
fn places(p: &Project, ids: &[Id]) -> Vec<i64> {
    ids.iter().map(|id| p.clip(*id).map_or(-1, |c| c.start)).collect()
}
/// what the editor does after every change
fn settled(p: &mut Project, before: &Project) {
    p.pack_main();
    p.follow_main(before);
    p.drop_emptied(before);
}

#[test]
fn one_side_of_the_playhead() {
    let p = gappy();
    // a clip under the playhead is on both sides, one that ends there is not after it
    assert_eq!(p.beside(120, true, None), set(&[2, 3, 4, 5]));
    assert_eq!(p.beside(120, false, None), set(&[1, 2]));
    assert_eq!(p.beside(150, true, None), set(&[3, 5]));
    assert_eq!(p.beside(120, true, Some(&p.tracks_of(&set(&[4])))), set(&[4]));
    assert_eq!(p.beside(0, true, Some(&p.tracks_of(&set(&[])))), set(&[1, 2, 3]));
    assert!(p.beside(0, false, None).is_empty() && p.beside(9999, true, None).is_empty());
}

#[test]
fn gaps_close() {
    let before = gappy();
    let mut p = before.clone();
    assert_eq!((p.gaps(0), p.gaps(2)), (vec![(0, 10), (60, 100), (150, 200)], vec![(0, 120)]));
    // on the main track, and what sits on it comes along
    assert_eq!(p.close_gaps(0), 3);
    settled(&mut p, &before);
    assert_eq!(places(&p, &[1, 2, 3, 4, 5, 6]), [0, 50, 100, 70, 300, 90]);
    assert_eq!((p.close_gaps(0), p.close_gaps(2), p.close_gaps(3)), (0, 0, 0));
    // the time in which nothing is anywhere, a locked track counts for nothing and stays
    let mut p = before.clone();
    assert_eq!(p.close_all_gaps(), 4);
    let after = p.clone();
    settled(&mut p, &before);
    assert!(p == after, "nothing is moved twice");
    assert_eq!(places(&p, &[1, 2, 3, 4, 5, 6]), [0, 50, 100, 70, 150, 90]);
    // music under it: there is no empty moment
    p = before.clone();
    p.tracks[1].clips[0] = Clip::new(5, Kind::Media(100), 0, 400);
    assert_eq!((p.close_all_gaps(), places(&p, &[2])), (0, vec![100]));
    // one gap
    p.close_gap(0, (60, 100));
    assert_eq!(places(&p, &[1, 2, 3]), [10, 60, 160]);
    assert_eq!(Project::default().close_all_gaps() + Project::default().close_gaps(0), 0);
}

#[test]
fn a_range_is_taken_out() {
    let before = gappy();
    // frames 30 to 130: the end of 1, the start of 2 and of the title 4 over it
    let mut p = before.clone();
    assert!(!p.take_out((30, 130), false));
    settled(&mut p, &before);
    let all =
        |p: &Project, t: usize| p.tracks[t].clips.iter().map(|c| (c.start, c.len, (c.src_in * 30.0).round() as i64)).collect::<Vec<_>>();
    assert_eq!((all(&p, 0), all(&p, 2)), (vec![(10, 20, 0), (130, 20, 30), (200, 50, 0)], vec![(130, 10, 10)]));
    assert_eq!((all(&p, 3), all(&p, 1)), (vec![(90, 60, 0)], vec![(300, 20, 0)]));
    // closed, with and without the magnet, which would close it anyway
    for (magnet, close) in [(false, true), (true, true), (true, false)] {
        let mut before = before.clone();
        if magnet {
            before.magnetic = true;
            let old = before.clone();
            before.pack_main(); // 0, 50, 100 and the title at 70
            before.follow_main(&old);
        }
        let mut p = before.clone();
        assert!(p.take_out((30, 80), close));
        settled(&mut p, &before);
        let want = if magnet { vec![(0, 30, 0), (30, 20, 30), (50, 50, 0)] } else { vec![(10, 20, 0), (50, 50, 0), (150, 50, 0)] };
        assert_eq!(all(&p, 0), want, "{magnet} {close}");
        assert_eq!(all(&p, 2), if magnet { vec![(30, 10, 10)] } else { vec![(70, 20, 0)] });
        assert_eq!((all(&p, 1), all(&p, 3)), (vec![(250, 20, 0)], vec![(90, 60, 0)]));
    }
    // both ends in one clip that is grouped with its sound, the halves do not hang together afterwards
    let mut p = before.clone();
    p.tracks[1].clips[0] = Clip::new(5, Kind::Media(100), 100, 50);
    [2, 5].into_iter().for_each(|id| p.clip_mut(id).unwrap().group = Some(9));
    p.take_out((110, 120), true);
    assert_eq!((all(&p, 0)[1..3].to_vec(), all(&p, 1)), (vec![(100, 10, 0), (110, 30, 20)], vec![(100, 10, 0), (110, 30, 20)]));
    let right = p.tracks[0].clips[2].id;
    assert_eq!((p.with_groups(&set(&[2])), p.with_groups(&set(&[right])).len()), (set(&[2, 5]), 2));
    // a track that is empty then goes, the main one stays
    let mut p = before.clone();
    p.take_out((0, 1000), false);
    settled(&mut p, &before);
    assert_eq!(p.tracks.iter().map(|t| t.clips.len()).collect::<Vec<_>>(), [0, 0, 1]);
    // where nothing is, only what comes later moves
    let mut p = before.clone();
    assert!(p.take_out((250, 290), true) && places(&p, &[3, 5]) == [200, 260]);
    assert!(fuzz::sound(&p).is_ok());
}

#[test]
fn a_frame_is_found_in_its_file_and_back() {
    let rates = [(30, 1), (60, 1), (24000, 1001), (25, 1), (120, 1)].map(|(num, den)| Fps { num, den });
    let ready = Ramp::ready();
    for (own, fps) in rates.iter().flat_map(|a| rates.iter().map(move |b| (*a, *b))) {
        let mut p = Project { fps, magnetic: false, ..Default::default() };
        p.media.push(Media { id: 100, dur: 20.0, video: true, w: 64, h: 36, fps: own.f64(), ..Default::default() });
        p.next_id = 101;
        for how in 0..8 {
            p.tracks[0].clips = vec![Clip { src_in: 4.0, ..Clip::new(1, Kind::Media(100), 50, (fps.f64() * 3.0) as i64) }];
            let part = p.clip(1).unwrap().part(fps);
            match how {
                0 => {}
                1 => p.set_speed(1, 0.4),
                2 => p.set_speed(1, 2.5),
                3 => p.clip_mut(1).unwrap().reverse = true,
                4 => p.set_ramp(1, Some(Ramp::new(&ready[0].1, part, false))),
                5 | 6 => {
                    // there, a rest, and back again
                    p.remap(1);
                    let key = |t, v, ease| Key { t, v, ease };
                    let ways =
                        [key(0, 0.0, Ease::Linear), key(40, 1.0, Ease::Hold), key(60, 1.0, Ease::Linear), key(100, 0.2, Ease::Linear)];
                    p.clip_mut(1).unwrap().params.get_mut(&Param::Time).unwrap().keys = ways.into();
                    if how == 6 {
                        p.clip_mut(1).unwrap().turn_around();
                    }
                }
                _ => _ = p.clip_mut(1).map(|c| (c.freeze, c.src_in) = (true, 7.3)),
            }
            let c = p.clip(1).unwrap().clone();
            for k in 0..c.len {
                let what = format!("way {how}, {own:?} in {fps:?}, frame {k}");
                let (id, n) = p.match_frame(50 + k, &set(&[])).unwrap();
                // the picture is on screen at that moment of the file, by the clock of the file
                let secs = c.source_at(k as f64, fps);
                assert!(id == 1 && own.secs(n) <= secs + 0.0011 && secs < own.secs(n + 1), "{what}: {n} at {secs}");
                // and back to where it is seen, here or an earlier time it comes up
                let all = p.uses_of(100, n);
                assert!(all.iter().any(|u| u.0 <= 50 + k), "{what}: {n} is at {all:?}");
                assert!(all.iter().all(|u| p.match_frame(u.0, &set(&[])) == Some((1, n))), "{what}: {n} is not at {all:?}");
            }
        }
    }
}

#[test]
fn which_clip_a_frame_is_matched_from() {
    let mut p = gappy();
    let text = Clip::new(7, Kind::Text(TextStyle::default()), 0, 500);
    p.add_track(TrackKind::Video);
    p.tracks[4].clips = vec![text];
    // under the title is the clip on top, below that the main one, then the sound
    assert_eq!(p.match_frame(125, &set(&[])), Some((4, 5)));
    p.clip_mut(4).unwrap().off = true;
    assert_eq!(p.match_frame(125, &set(&[])), Some((2, 25)));
    assert_eq!(p.match_frame(125, &set(&[4])), Some((4, 5)), "chosen by hand");
    assert_eq!((p.match_frame(310, &set(&[])), p.match_frame(270, &set(&[]))), (Some((5, 10)), None));
    // a chosen clip that is somewhere else gives its closest frame
    assert_eq!((p.match_frame(270, &set(&[2])), p.match_frame(0, &set(&[2]))), (Some((2, 49)), Some((2, 0))));
    // clips 1, 2, 3, 5, 6 all begin at the same picture, 4 too
    assert_eq!(p.uses_of(100, 0).iter().map(|u| u.0).collect::<Vec<_>>(), [10, 90, 100, 120, 200, 300]);
    assert!(p.uses_of(100, 70).is_empty() && p.uses_of(5, 0).is_empty());
    // faster than its pictures: the one on screen at that moment
    p.tracks.truncate(1);
    p.tracks[0].clips = vec![Clip { speed: 4.0, ..Clip::new(1, Kind::Media(100), 0, 50) }];
    assert_eq!((p.uses_of(100, 40), p.uses_of(100, 42)), (vec![(10, 1)], vec![(10, 1)]));
}

#[test]
fn steps_have_words() {
    let first = {
        let mut p = gappy();
        p.media[0].name = "Beach.mp4".into();
        p.media.push(Media { id: 99, name: "Song.mp3".into(), dur: 9.0, audio: true, ..Default::default() });
        p.next_id = 200;
        p
    };
    // what the editor does after a change, with these clips selected
    let words = |mine: &[Id], change: &dyn Fn(&mut Project)| {
        let mut p = first.clone();
        change(&mut p);
        settled(&mut p, &first);
        step_words(&first, &p, &set(mine))
    };
    let clip = |change: &dyn Fn(&mut Clip)| words(&[2], &|p| change(p.clip_mut(2).unwrap()));
    let wrong = std::cell::RefCell::new(vec![]);
    let say = |a: String, b: &str| {
        if a != b {
            wrong.borrow_mut().push(format!("{a} instead of {b}"));
        }
    };
    // the title sits on the second and comes along, so without a selection it counts
    say(words(&[1, 2], &|p| p.move_clips(&set(&[1, 2]), 5, TrackKind::Video, 0)), "Moved 2 clips");
    say(words(&[], &|p| p.move_clips(&set(&[1, 2]), 5, TrackKind::Video, 0)), "Moved 3 clips");
    say(words(&[], &|p| p.move_clips(&set(&[4]), 5, TrackKind::Video, 0)), "Moved Beach.mp4");
    say(words(&[], &|p| p.move_clips(&set(&[3]), 0, TrackKind::Video, 1)), "Moved Beach.mp4");
    // others that only make room are not counted
    say(words(&[3], &|p| p.tracks[0].clips.iter_mut().for_each(|c| c.start += 7)), "Moved Beach.mp4");
    say(words(&[], &|p| p.trim_end(1, 40, true)), "Trimmed Beach.mp4");
    say(words(&[], &|p| p.trim_start(1, 40, false)), "Trimmed Beach.mp4");
    say(words(&[], &|p| p.slip(1, 9)), "Slipped Beach.mp4");
    let behind = |to| Some(Follow::all(to));
    say(clip(&|c| c.follow = behind(1)), "Let Beach.mp4 follow another clip");
    say(clip(&|c| c.orient = true), "Let Beach.mp4 turn along its path");
    let d = Drive { what: Address::Clip(Param::X), by: Source::Formula("1".into()), factor: 1.0, offset: 0.0, replace: true };
    say(clip(&|c| c.set_drive(Param::X.into(), Some(d.clone()))), "Let something move a value of Beach.mp4");
    say(words(&[], &|p| _ = p.split(1, 40)), "Split Beach.mp4");
    say(words(&[], &|p| [(1, 20), (1, 15), (2, 120)].into_iter().for_each(|(id, at)| _ = p.split(id, at))), "Split 2 clips");
    say(words(&[], &|p| p.delete(&set(&[1, 2]), true)), "Deleted 2 clips");
    say(words(&[], &|p| _ = p.freeze(2, 110, 60)), "Froze a frame of Beach.mp4");
    say(words(&[], &|p| p.detach_audio(2)), "Separated the sound of Beach.mp4");
    say(words(&[], &|p| p.set_speed(2, 2.0)), "Changed the speed of Beach.mp4");
    say(words(&[], &|p| p.start_ramp(2)), "Changed the speed of Beach.mp4");
    say(words(&[], &|p| p.remap(2)), "Changed the speed of Beach.mp4");
    let title = |p: &mut Project, s: &str| {
        let (id, text) = (p.id(), TextStyle { text: s.into(), ..Default::default() });
        p.place_above(Clip::new(id, Kind::Text(text), 0, 30));
    };
    say(words(&[], &|p| title(p, "Hello\nyou")), "Added “Hello”");
    say(words(&[], &|p| title(p, "A sentence that is much too long for a list of steps")), "Added “A sentence that is much too lon…”");
    say(words(&[], &|p| p.overwrite(0, Clip::new(150, Kind::Media(100), 90, 100))), "Added Beach.mp4, removed Beach.mp4");
    // settings
    say(clip(&|c| c.anim(Param::Opacity).v = 0.5), "Changed opacity of Beach.mp4");
    say(
        clip(&|c| [Param::X, Param::Y, Param::Scale].into_iter().for_each(|p| c.anim(p).v = 0.5)),
        "Changed position and size of Beach.mp4",
    );
    say(clip(&|c| (c.fade_in, c.blend, c.shutter) = (5, Blend::Screen, Some(9.0))), "Changed 3 settings of Beach.mp4");
    say(clip(&|c| _ = c.add_effect(EffectKind::find("blur").unwrap())), "Added Gaussian blur to Beach.mp4");
    say(clip(&|c| c.trans = Some(Trans::new("to_zoom", 5))), "Added Zoom to Beach.mp4");
    say(clip(&|c| c.matte = Some(Matte { track: 1, luma: false, invert: false })), "Changed track matte of Beach.mp4");
    say(clip(&|c| c.turn_around()), "Turned Beach.mp4 around");
    say(clip(&|c| c.off = true), "Switched off Beach.mp4");
    say(clip(&|c| c.name = "Sunset".into()), "Renamed a clip to Sunset");
    say(words(&[], &|p| [1, 2].into_iter().for_each(|id| p.clip_mut(id).unwrap().name = "Day 1".into())), "Renamed 2 clips");
    let dog = Media { id: 98, name: "Dog.mp4".into(), dur: 100.0, video: true, w: 64, h: 36, fps: 30.0, ..Default::default() };
    let swap = |ids: &[Id]| {
        words(&[], &|p| {
            p.media.push(dog.clone());
            p.replace(&set(ids), 98, true).unwrap();
        })
    };
    assert_eq!([swap(&[2]), swap(&[1, 2])], ["Replaced a file with Dog.mp4", "Replaced the file of 2 clips"]);
    say(clip(&|c| c.marks.push(Marker::default())), "Added a marker to Beach.mp4");
    // commands for many at once
    say(words(&[], &|p| _ = p.close_all_gaps()), "Closed the gaps in all tracks");
    say(words(&[], &|p| _ = p.close_gaps(0)), "Closed the gaps on Video 1");
    let marked = Project { range: Some((30, 120)), ..first.clone() };
    for (close, want) in [(true, "Took out a range of 3 s"), (false, "Took out a range of 3 s, left a gap")] {
        let mut p = marked.clone();
        p.take_out((30, 120), close);
        p.range = None;
        settled(&mut p, &marked);
        say(step_words(&marked, &p, &set(&[])), want);
    }
    say(step_words(&marked, &first, &set(&[])), "Cleared the range");
    say(step_words(&first, &marked, &set(&[])), "Marked a range");
    // tracks, files and the project
    say(words(&[], &|p| _ = p.add_track(TrackKind::Video)), "Added Video 3");
    say(words(&[], &|p| p.tracks[1].mute = true), "Muted Audio 1");
    say(words(&[], &|p| p.tracks[2].name = "Titles".into()), "Renamed Video 2 to Titles");
    say(words(&[], &|p| p.tracks.swap(0, 2)), "Moved a track");
    say(words(&[], &|p| p.media.push(Media { id: 98, name: "Dog.png".into(), ..Default::default() })), "Imported Dog.png");
    say(words(&[], &|p| p.media.retain(|m| m.id != 99)), "Removed Song.mp3 from the project");
    say(words(&[], &|p| p.set_fps(Fps { num: 60, den: 1 })), "Frame rate from 30 to 60");
    say(words(&[], &|p| (p.w, p.h) = (1080, 1920)), "Size of the video 1080 x 1920");
    say(words(&[], &|p| p.magnetic = true), "Magnet on");
    say(words(&[], &|p| p.master.volume = 0.5), "Changed the mix");
    assert!(wrong.borrow().is_empty(), "{:#?}", wrong.borrow());
}

/// a text over 100 frames with a path of four points on it, and one on its blur
fn masked() -> (Project, MaskAt, MaskAt) {
    let (mut p, _) = blurred();
    let c = &mut p.tracks[0].clips[0];
    let of = c.effects[0].id;
    let (a, b) = (c.add_mask(0, Form::Path, [1.6, 1.0]).unwrap(), c.add_mask(of, Form::Path, [1.6, 1.0]).unwrap());
    for at in [a, b] {
        let m = c.mask_mut(at).unwrap();
        for [x, y] in [[-0.2, -0.2], [0.4, -0.2], [0.4, 0.2], [-0.2, 0.2]] {
            m.reshape(0, |all| all.push([x, y, 0.0, 0.0, 0.0, 0.0]));
        }
        m.close([1.6, 1.0]);
    }
    (p, a, b)
}

#[test]
fn a_closed_path_sits_in_its_box() {
    let (p, a, _) = masked();
    let m = p.clip(7).unwrap().mask(a).unwrap();
    // 0.6 x 0.4 canvas heights around a point 0.1 to the right of the middle of a picture that is 1.6 wide
    let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-3, "{a} is not {b}");
    near(m.get("width", 0, 0.0), 0.6);
    near(m.get("height", 0, 0.0), 0.4);
    near(m.get("centre", 0, 0.0), 0.0625);
    assert!(m.bounds(0.0).iter().zip([-0.5, -0.5, 0.5, 0.5]).all(|(a, b)| (a - b).abs() < 1e-3));
    let q = m.outside([0.5, 0.5], [1.6, 1.0], 0.0);
    near(q[0], 0.4);
    near(q[1], 0.2);
    near(m.inside(q, [1.6, 1.0], 0.0)[0], 0.5);
}

#[test]
fn a_first_shape_fits_what_it_is_on() {
    let share = |shape, size: [f32; 2]| {
        let m = Mask::new(1, shape, size);
        ["width", "height"].map(|k| m.get(k, 0, 0.0) / size[k.starts_with('h') as usize])
    };
    let near = |a: [f32; 2], b: [f32; 2]| assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3), "{a:?} is not {b:?}");
    near(share(Form::Ellipse, [16.0 / 9.0, 1.0]), [0.3375, 0.6]);
    near(share(Form::Ellipse, [1.0, 1.0]), [0.6, 0.6]);
    near(share(Form::Ellipse, [9.0 / 16.0, 1.0]), [0.6, 0.3375]);
    // a line of text, and a tower
    near(share(Form::Heart, [1.5, 0.12]), [0.3375, 0.6]);
    near(share(Form::Star, [0.1, 1.0]), [0.6, 0.3375]);
}

#[test]
fn a_shape_moves_as_a_whole() {
    let (mut p, a, b) = masked();
    let slot = p.clip(7).unwrap().mask(a).unwrap().shape_slot(0).unwrap();
    assert_eq!((slot.parts().len(), slot.kind(), slot.name().as_str()), (24, ValueKind::Path, "Shape"));
    let c = p.clip_mut(7).unwrap();
    // without keys it is the same at all times
    c.mask_mut(a).unwrap().reshape(30, |all| all[1][0] += 0.1);
    assert!((c.mask(a).unwrap().point(1, 0.0)[0] - 0.6).abs() < 1e-3);
    // with one, a change of one point is a key for all of them, and straight ahead from one to the next
    for s in slot.parts() {
        let v = c.get(s, 10.0);
        c.anim_mut(s).unwrap().keys = vec![Key { t: 10, v, ease: Ease::Linear }];
    }
    c.mask_mut(a).unwrap().reshape(30, |all| all[2][1] += 1.0);
    assert!(slot.parts().iter().all(|s| c.anim_at(*s).unwrap().keys.iter().map(|k| k.t).eq([10, 30])));
    assert!((c.mask(a).unwrap().point(2, 20.0)[1] - 1.0).abs() < 1e-3);
    // keys and shapes go along with cuts, and with the blur the other one sits on
    let was = |t: f64| p.clip(7).unwrap().mask(a).unwrap().point(2, t);
    let (at20, at15) = (was(20.0), was(15.0));
    let mut q = p.clone();
    let right = q.split(7, 15).unwrap();
    assert_eq!(q.clip(right).unwrap().mask(a).unwrap().point(2, 5.0), at20);
    assert_eq!(q.clip(7).unwrap().mask(a).unwrap().point(2, 14.0), was(14.0));
    // the same mask on another clip has another address
    let (c, mut other) = (p.clip(7).unwrap().clone(), p.clip(7).unwrap().clone());
    other.id = 9;
    other.effects[0].id = 5;
    assert_eq!((other.twin_mask(&c, b), other.twin_mask(&c, a)), (Some((5, b.1)), Some(a)));
    assert_eq!(other.like(&c, slot), Some(slot));
    other.mask_mut(a).unwrap().split_at(0, 0.5);
    assert_eq!(other.like(&c, slot), None, "five points are not four");
    // a frozen frame keeps the shape it had
    p.clip_mut(7).unwrap().kind = Kind::Media(1);
    let still = p.freeze(7, 15, 40).unwrap();
    assert!(p.clip(still).unwrap().mask(a).unwrap().path.iter().flatten().all(|a| a.keys.is_empty()));
    assert_eq!(p.clip(still).unwrap().mask(a).unwrap().point(2, 0.0), at15);
}

#[test]
fn shapes_are_carried_from_key_to_key() {
    let (mut p, a, _) = masked();
    let m = p.clip_mut(7).unwrap().mask_mut(a).unwrap();
    m.path.iter_mut().flatten().for_each(|a| a.keys = [10, 20, 30].map(|t| Key { t, v: a.v, ease: Ease::Linear }).into());
    let x = |m: &Mask, t: f64| m.point(0, t)[0];
    let rest = x(m, 0.0);
    let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-4, "{a} is not {b}");
    m.reshape(10, |all| all[0][0] += 0.2);
    near(x(m, 20.0), rest);
    // to the next one only, then to all that come later
    let mut next = m.clone();
    next.carry_on(10, false);
    (near(x(&next, 20.0), rest + 0.2), near(x(&next, 30.0), rest)).0;
    m.carry_on(10, true);
    (near(x(m, 20.0), rest + 0.2), near(x(m, 30.0), rest + 0.2)).0;
    // all keys by as much, from a frame that has none and gets none
    m.reshape(30, |all| all[0][0] += 0.5);
    m.reshape_keys(25, true, |all| all[0][0] -= 0.1);
    assert_eq!(m.shape_keys(), [10, 20, 30]);
    [(10, 0.1), (20, 0.1), (25, 0.35), (30, 0.6)].into_iter().for_each(|(t, d)| near(x(m, t as f64), rest + d));
    m.reshape_keys(25, false, |all| all[0][0] += 0.1);
    assert_eq!(m.shape_keys(), [10, 20, 25, 30]);
}

#[test]
fn masks_of_strangers_are_repaired() {
    let (mut p, ..) = masked();
    let c = p.clip_mut(7).unwrap();
    let m = c.masks[0].clone();
    c.masks = vec![Mask { id: 0, ..m.clone() }, m.clone(), m.clone()];
    c.masks[1].path[0][0].keys = [9, 2].map(|t| Key { t, v: 1.0, ease: Ease::Linear }).into();
    c.effects[0].masks = vec![m; 100];
    p.check().unwrap();
    let c = p.clip(7).unwrap();
    let ids: std::collections::BTreeSet<Id> = c.masks.iter().map(|m| m.id).collect();
    assert_eq!((ids.len(), c.effects[0].masks.len()), (3, 32));
    assert_eq!(c.masks[1].path[0][0].keys[0].t, 2);
}

#[test]
fn backgrounds_of_two_tracks_do_not_land_on_each_other() {
    let mut p = Project { next_id: 20, magnetic: false, ..Default::default() };
    p.place_under(material("White", 1, 0));
    p.place_under(material("Black", 2, 10));
    let tracks = [1, 2].map(|id| p.find(id).unwrap().0);
    assert!(tracks[0] != tracks[1] && p.under().len() == 2);
    for up in [1, 2, -1] {
        let mut q = p.clone();
        q.move_clips(&[1, 2].into(), 30, TrackKind::Video, up);
        assert!(q.tracks.iter().all(|t| t.clips.windows(2).all(|w| w[0].end() <= w[1].start)), "{up} tracks up");
        assert_eq!([1, 2].map(|id| q.clip(id).unwrap().start), [30, 40]);
    }
}

#[test]
fn recordings_on_locked_tracks_stay_as_they_are() {
    let mut p = Project { magnetic: false, ..Default::default() };
    for (id, video) in [(100, true), (101, false), (102, true)] {
        p.media.push(Media { id, dur: 20.0, video, audio: true, w: 640, h: 360, fps: 30.0, ..Default::default() });
    }
    p.next_id = 103;
    p.add_track(TrackKind::Video);
    let [a, voice, b] = [(0, 100, 0), (1, 101, 500), (2, 102, 900)].map(|(t, m, at)| {
        let (_, c) = p.clip_from(m, at).unwrap();
        p.tracks[t].clips.push(c);
        p.tracks[t].clips[0].id
    });
    let found = [Aligned { clip: voice, offset: 1.0, drift: 0.0 }, Aligned { clip: b, offset: 2.0, drift: 0.0 }];
    let how = Together { mute: true, group: true, clock: true };
    let locked = |t: &[usize]| {
        let mut p = p.clone();
        t.iter().for_each(|t| p.tracks[*t].lock = true);
        let before = p.clone();
        p.align(a, &found, how);
        t.iter().for_each(|t| assert_eq!(p.tracks[*t], before.tracks[*t], "locked track {t}"));
        (p, before)
    };
    let about = |p: &Project, id| p.clip(id).map(|c| (c.start, c.muted, c.group.is_some())).unwrap();
    // the second camera is locked: the others do without it
    let (q, _) = locked(&[2]);
    assert_eq!((about(&q, a), about(&q, voice)), ((0, true, true), (30, false, true)));
    // the recorder is locked and stays somewhere else, so the first camera is still the one to hear
    let (q, _) = locked(&[1]);
    assert_eq!((about(&q, a), about(&q, b)), ((0, false, true), (60, true, true)));
    // the one that the others go to can be locked too
    let (q, _) = locked(&[0]);
    assert_eq!((about(&q, voice), about(&q, b)), ((30, false, true), (60, true, true)));
    let (q, before) = locked(&[1, 2]);
    assert_eq!(q, before, "nothing can come, so nothing happens");
}

#[test]
fn a_clip_whose_time_keys_are_gone_can_be_turned_around() {
    let (mut p, ids) = setup();
    p.remap(ids[0]);
    let c = p.clip_mut(ids[0]).unwrap();
    assert!(c.remapped());
    c.params.get_mut(&Param::Time).unwrap().keys.clear();
    c.turn_around();
    assert!(c.reverse, "it still plays forwards");
    let c = c.clone();
    assert!(c.moment(0.0, p.fps) > c.moment(80.0, p.fps));
}

/// kicks at 0.5, 1.5 .. of a song, and snares at the full seconds
fn searched(p: &mut Project) -> Id {
    let song = music(p);
    let at = |from: f64| (0..30).map(|i| from + i as f64).collect::<Vec<_>>();
    assert_eq!(p.put_found(song, "Kick", [1; 3], &at(0.5)), 30);
    assert_eq!(p.put_found(song, "Snare", [2; 3], &at(1.0)), 29, "the last one is where the song is over");
    song
}

#[test]
fn a_search_replaces_only_its_own_markers() {
    let (mut p, _) = setup();
    let song = searched(&mut p);
    p.clip_mut(song).unwrap().marks.push(Marker { t: 7, name: "Kick".into(), ..Default::default() });
    p.clip_mut(song).unwrap().marks.push(Marker { t: 8, name: "Chorus".into(), ..Default::default() });
    assert_eq!(p.put_found(song, "Kick", [3; 3], &[2.0, 2.001, 90.0]), 1, "two on one frame are one, behind the end is none");
    let mine = |name: &str| p.clip(song).unwrap().marks.iter().filter(|m| m.name == name).map(|m| m.t).collect::<Vec<_>>();
    assert_eq!((mine("Kick"), mine("Snare").len(), mine("Chorus")), (vec![7, 60], 29, vec![8]));
    assert_eq!(p.found_marks(), [("Snare".to_string(), [2; 3], 29), ("Kick".to_string(), [3; 3], 1)]);
    // those of a search are no chapters
    assert_eq!(p.chapters(0, 900).iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), ["Start", "Kick", "Chorus"]);
    p.remove_found("Snare");
    assert_eq!(p.clip(song).unwrap().marks.len(), 3);
}

/// 30 frames a second, the kick at 1.5 s is on frame 45
#[test]
fn found_markers_stay_on_their_sound() {
    let (mut p, _) = setup();
    let song = searched(&mut p);
    let kicks = |p: &Project| -> Vec<i64> { p.mark_frames(Some("Kick")).into_iter().collect() };
    // moved and cut off in front
    let mut q = p.clone();
    q.move_clips(&set(&[song]), 100, TrackKind::Audio, 0);
    q.trim_start(song, 140, false);
    assert_eq!(kicks(&q)[..2], [145, 175]);
    // and they come back when it is pulled out again
    q.trim_start(song, 100, false);
    assert_eq!(kicks(&q)[..2], [115, 145]);
    // cut in two, twice as fast, backwards
    let mut q = p.clone();
    q.split(song, 40).unwrap();
    assert_eq!((kicks(&q).len(), kicks(&q)[..2].to_vec()), (30, vec![15, 45]));
    let mut q = p.clone();
    q.set_speed(song, 2.0);
    assert_eq!(kicks(&q)[..2], [8, 23]);
    let mut q = p.clone();
    q.clip_mut(song).unwrap().turn_around();
    assert_eq!(kicks(&q)[..2], [15, 45], "30 seconds, the last kick is at 29.5");
    assert_eq!(kicks(&q), kicks(&p));
    // whether somebody slips the clip or bends its speed before the search or after it is the same
    let at: Vec<f64> = (0..30).map(|i| i as f64 + 0.5).collect();
    for change in 0..4 {
        let edit = |p: &mut Project| match change {
            0 => p.slip(song, 20),
            1 => p.clip_mut(song).unwrap().turn_around(),
            2 => p.set_speed(song, 0.5),
            _ => {
                let part = p.clip(song).unwrap().part(p.fps);
                p.set_ramp(song, Some(Ramp::new(&vec![(0.0, 1.0, Ease::InOut), (1.0, 3.0, Ease::InOut)], part, false)));
            }
        };
        let mut before = p.clone();
        before.trim_start(song, 95, false);
        let mut after = before.clone();
        before.put_found(song, "Kick", [1; 3], &at);
        edit(&mut before);
        edit(&mut after);
        after.put_found(song, "Kick", [1; 3], &at);
        // at the edges one more can come into view
        let (a, b) = (kicks(&before), kicks(&after));
        let near = a.iter().filter(|a| b.iter().any(|b| (*a - b).abs() <= 1)).count();
        assert!(a.len() > 20 && near == a.len() && b.len() <= a.len() + 1, "change {change}: {a:?} {b:?}");
    }
}

#[test]
fn cuts_at_markers() {
    let (mut p, id) = setup();
    let song = searched(&mut p);
    // 270 frames of video: snares at 30, 60 .., of which 90 and 180 are cuts already
    let mut q = p.clone();
    assert_eq!(q.cut_at_marks(&set(&[song]), Some("Snare")), 6);
    assert_eq!(starts(&q).iter().map(|c| c.0).collect::<Vec<_>>(), (0..9).map(|i| i * 30).collect::<Vec<_>>());
    assert_eq!(q.tracks[1].clips.len(), 1, "the music stays whole");
    // with nothing selected the same, and only one clip when that is selected
    let mut q = p.clone();
    assert_eq!(q.cut_at_marks(&set(&[]), Some("Kick")), 9);
    let mut q = p.clone();
    assert_eq!(q.cut_at_marks(&set(&[id[1]]), None), 5);
    // markers of the timeline count as well, those of a clip that is off do not
    let mut q = p.clone();
    q.clip_mut(song).unwrap().off = true;
    q.markers.push(Marker { t: 100, ..Default::default() });
    assert_eq!((q.cut_at_marks(&set(&[]), Some("Kick")), q.cut_at_marks(&set(&[]), None)), (0, 1));
    // a marker on the video itself
    let mut q = p.clone();
    q.clip_mut(id[0]).unwrap().marks.push(Marker { t: 20, name: "Jump".into(), ..Default::default() });
    assert_eq!(q.cut_at_marks(&set(&[id[0]]), Some("Jump")), 1);

    let mut q = p.clone();
    assert_eq!(q.place_on_marks(&set(&id), Some("Kick")), 3);
    assert_eq!(starts(&q), [(0, 15), (15, 30), (45, 30)]);
}

#[test]
fn a_value_follows_markers() {
    let (mut p, id) = setup();
    searched(&mut p);
    let by = Source::Marks { name: "Kick".into(), fall: 0.5 };
    let d = Drive { what: Address::Clip(Param::X), by, factor: 10.0, offset: 0.0, replace: false };
    p.clip_mut(id[0]).unwrap().set_drive(Param::X.into(), Some(d));
    let x = |p: &Project, t: f64| p.value(p.clip(id[0]).unwrap(), Param::X, t, &|_, _| None) * Slot::Clip(Param::X).info().show;
    for (t, to) in [(0.0, 0.0), (14.0, 0.0), (15.0, 10.0), (22.5, 2.5), (31.0, 0.0), (45.0, 10.0)] {
        assert!((x(&p, t) - to).abs() < 0.01, "{t}: {}", x(&p, t));
    }
    // an older rustcut can not read that, and says so. Markers alone keep the file as it was
    let d = crate::media::tests::dir("marksaved");
    let f = d.join("p.rustcut");
    let version = |p: &Project| {
        p.save(&f).unwrap();
        let back = Project::load(&f).unwrap();
        assert!(back.clip(id[0]).unwrap().drives == p.clip(id[0]).unwrap().drives && back.found_marks() == p.found_marks());
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&f).unwrap()).unwrap()["version"].as_u64().unwrap()
    };
    assert_eq!(version(&p), 5);
    p.clip_mut(id[0]).unwrap().drives.clear();
    assert_eq!(version(&p), 1);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_number_that_is_none_does_not_lock_the_project() {
    let d = crate::media::tests::dir("nan");
    let file = d.join("p.rustcut");
    let (mut p, ids) = setup();
    let id = ids[0];
    p.clip_mut(id).unwrap().params.insert(Param::X, Anim { v: f32::NAN, ..Default::default() });
    p.media[0].fps = f64::INFINITY;
    p.markers.push(Marker { t: 5, name: "Привет\nnull".into(), ..Default::default() });
    p.save(&file).unwrap();
    let q = Project::load(&file).unwrap();
    assert_eq!((q.clip(id).unwrap().params[&Param::X].v, q.media[0].fps, q.markers.len()), (0.0, 0.0, 1));
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("},", "},\n")).unwrap();
    assert!(Project::load(&file).is_ok());
    crate::media::tests::clear(&d);
}

#[test]
fn colours_of_a_file_are_ones_we_know() {
    let mut p = Project::default();
    for (said, is) in [("bt709", "bt709"), ("bt601", "bt601"), ("bt2020", "bt2020"), ("", ""), ("ycgco", "bt709")] {
        p.media = vec![Media { id: 1, dur: 1.0, matrix: said.into(), ..Default::default() }];
        p.check().unwrap();
        assert_eq!(p.media[0].matrix, is, "{said}");
    }
}
