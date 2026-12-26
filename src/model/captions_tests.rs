use super::*;
use std::collections::BTreeSet;

const FILM: Fps = Fps { num: 24000, den: 1001 };

fn cue(start: i64, end: i64, text: &str) -> Cue {
    Cue { start, end, text: text.into(), said: vec![] }
}
fn look() -> Clip {
    let mut c = Clip::new(0, Kind::Text(TextStyle { size: 54.0, ..Default::default() }), 0, 1);
    c.anim(Param::Y).v = 0.38;
    c
}
/// start, end and words of every caption on a track
fn on(p: &Project, t: usize) -> Vec<(i64, i64, &str)> {
    p.tracks[t].clips.iter().map(|c| (c.start, c.end(), c.words().unwrap())).collect()
}
fn with(cues: &[Cue]) -> Project {
    let mut p = Project::default();
    p.add_captions("Film", cues.to_vec(), 0, &look());
    p
}

#[test]
fn captions_get_tracks_of_their_own() {
    let mut p = Project { fps: FILM, ..Default::default() };
    let all =
        vec![cue(3000, 4000, "two"), cue(1000, 2000, "one"), cue(1500, 1800, "at the same time"), cue(1500, 1800, "at the same time")];
    let (first, lost) = p.add_captions("Film", all, 24, &look());
    // 1 s are 23.976 frames
    assert_eq!(on(&p, 2), [(48, 72, "one"), (96, 120, "two")]);
    assert_eq!(on(&p, 3), [(60, 67, "at the same time")]);
    assert_eq!((first, lost), (Some(p.tracks[2].clips[0].id), 0));
    let y = |p: &Project, t: usize| p.tracks[t].clips[0].get(Param::Y, 0.0);
    assert!((y(&p, 2) - 0.38).abs() < 1e-6 && (y(&p, 3) - 0.24).abs() < 1e-6, "the second speaker stands above the first");
    assert_eq!(p.caption_names(), [("Film".to_string(), 3, false)]);
    // the same file again is a list of its own
    p.add_captions("Film", vec![cue(0, 1000, "x")], 0, &look());
    assert_eq!(p.tracks[4].name, "Film 2");
    assert!(y(&p, 4) < 0.2, "and does not lie on the others");
    p.check().unwrap();

    // titles, pictures and layers never land between captions
    let texts = p.tracks[2].clips.len();
    let c = Clip::new(p.id(), Kind::Text(TextStyle::default()), 500, 30);
    p.place_above(c.clone());
    p.place(TrackKind::Video, Clip { id: 901, ..c.clone() });
    p.place_on_top(Clip { id: 902, start: 5000, ..c });
    assert_eq!((p.tracks[2].clips.len(), p.tracks[3].clips.len(), p.tracks[4].clips.len()), (texts, 1, 1));
    assert!(!p.only_captions());
}

#[test]
fn rolling_captions_stay_on_one_track() {
    // as YouTube writes them, each line stays for the time of two
    let all: Vec<Cue> = (0..20).map(|i| cue(i * 2000, i * 2000 + 4000, &format!("line {i}"))).collect();
    let p = with(&all);
    assert_eq!(p.tracks.len(), 3);
    assert_eq!(on(&p, 2)[3], (180, 240, "line 3"));
    assert_eq!(on(&p, 2)[19], (1140, 1260, "line 19"));
    // a little overlap is no second speaker either
    let p = with(&[cue(0, 1050, "a"), cue(1000, 2000, "b")]);
    assert_eq!(on(&p, 2), [(0, 30, "a"), (30, 60, "b")]);
    // and nobody gets hundreds of tracks
    let mut p = Project::default();
    assert_eq!(p.add_captions("x", (0..100).map(|i| cue(0, 9000, &format!("{i}"))).collect(), 0, &look()).1, 96);
    assert_eq!(p.tracks.len(), 6);
    assert_eq!(p.add_captions("x", vec![cue(0, 1000, "late")], FAR, &look()), (None, 1));
    p.check().unwrap();
}

#[test]
fn captions_are_split_and_joined() {
    let mut p = with(&[cue(0, 4000, "one two three four"), cue(4000, 5000, "five")]);
    let c = &mut p.tracks[2].clips[0];
    (c.fade_in, c.fade_out) = (5, 6);
    let id = c.id;
    // the playhead at a quarter: the words are shared alike
    let new = p.split_caption(id, SplitAt::Frame(30)).unwrap();
    assert_eq!(on(&p, 2), [(0, 30, "one"), (30, 120, "two three four"), (120, 150, "five")]);
    // each fades like the whole did
    assert_eq!(p.tracks[2].clips[..2].iter().map(|c| (c.fade_in, c.fade_out)).collect::<Vec<_>>(), [(5, 6); 2]);
    // where the cursor is, the time goes with the letters: 9 of 14
    p.split_caption(new, SplitAt::Letter(9)).unwrap();
    assert_eq!(on(&p, 2)[1..3], [(30, 88, "two three"), (88, 120, "four")]);
    assert!(p.split_caption(new, SplitAt::Letter(0)).is_err() && p.split_caption(new, SplitAt::Letter(9)).is_err());
    let last = p.tracks[2].clips[3].id;
    assert!(p.split_caption(last, SplitAt::Frame(0)).unwrap_err().starts_with("One word"));

    let ids: Vec<Id> = p.tracks[2].clips.iter().map(|c| c.id).collect();
    let set = |i: &[usize]| i.iter().map(|&i| ids[i]).collect::<BTreeSet<Id>>();
    assert!(p.join_captions(&set(&[0, 2])).is_err() && p.join_captions(&set(&[1])).is_err() && p.join_captions(&set(&[])).is_err());
    assert_eq!(p.join_captions(&set(&[0, 1, 2])), Ok(id));
    assert_eq!(on(&p, 2), [(0, 120, "one two three four"), (120, 150, "five")]);
    // over a gap too, and without a space where a language has none
    let mut q = with(&[cue(0, 1000, "你好。"), cue(3000, 4000, "世界")]);
    let all = q.tracks[2].clips.iter().map(|c| c.id).collect();
    q.join_captions(&all).unwrap();
    assert_eq!(on(&q, 2), [(0, 120, "你好。世界")]);
    // letters of more than one byte, one frame, a locked track
    let id = q.tracks[2].clips[0].id;
    q.split_caption(id, SplitAt::Letter("你好。".len())).unwrap();
    assert_eq!(on(&q, 2), [(0, 72, "你好。"), (72, 120, "世界")]);
    q.tracks[2].clips[0].len = 1;
    assert!(q.split_caption(id, SplitAt::Letter(3)).is_err());
    q.tracks[2].lock = true;
    assert!(q.join_captions(&all).is_err() && q.shift_captions(&all, 5).is_err() && q.split_caption(id, SplitAt::Letter(3)).is_err());
}

#[test]
fn captions_are_shifted() {
    let mut p = with(&[cue(0, 1000, "a"), cue(1000, 2000, "b"), cue(3000, 4000, "c")]);
    let ids: Vec<Id> = p.tracks[2].clips.iter().map(|c| c.id).collect();
    let all: BTreeSet<Id> = ids.iter().copied().collect();
    assert_eq!(p.shift_captions(&all, 15), Ok((15, 0)));
    assert_eq!(on(&p, 2), [(15, 45, "a"), (45, 75, "b"), (105, 135, "c")]);
    // only from one on: those before it stay in the way
    assert_eq!(p.shift_captions(&[ids[2]].into(), -100), Ok((-30, 0)));
    assert_eq!(p.shift_captions(&[ids[0]].into(), 7), Ok((0, 0)));
    // in front of the video there is nothing: one is gone, one begins later
    assert_eq!(p.shift_captions(&all, -50), Ok((-50, 1)));
    assert_eq!(on(&p, 2), [(0, 25, "b"), (25, 55, "c")]);
    p.check().unwrap();
}

#[test]
fn a_new_caption_looks_like_its_neighbour() {
    let mut p = Project::default();
    let id = p.add_caption("Captions", 10, &look()).unwrap();
    assert_eq!(on(&p, 2), [(10, 70, "")]);
    assert_eq!(p.add_caption("Captions", 40, &look()), Some(id), "there is one already");
    if let Kind::Text(s) = &mut p.clip_mut(id).unwrap().kind {
        s.size = 80.0;
    }
    p.add_caption("Captions", 100, &look());
    let between = p.add_caption("Captions", 80, &look()).unwrap();
    assert_eq!(on(&p, 2), [(10, 70, ""), (80, 100, ""), (100, 160, "")]);
    assert!(matches!(&p.clip(between).unwrap().kind, Kind::Text(s) if s.size == 80.0));
    p.tracks[2].lock = true;
    assert_eq!(p.add_caption("Captions", 300, &look()), None);
}

#[test]
fn words_are_replaced_in_any_case() {
    assert_eq!(replaced("Rust cut, RUSTcut, rust", "rust", "Rost").unwrap(), "Rost cut, Rostcut, Rost");
    assert_eq!(replaced("ПРИВЕТ, привет", "Привет", "Пока").unwrap(), "Пока, Пока");
    // a letter that gets longer in small, and nothing to find
    assert_eq!(replaced("İstanbul", "stan", "x").unwrap(), "İxbul");
    assert_eq!((replaced("abc", "", "x"), replaced("abc", "abcd", "x")), (None, None));
}

#[test]
fn captions_do_not_make_the_video_longer() {
    let mut p = with(&[cue(0, 1000, "a"), cue(9000, 10000, "late")]);
    assert_eq!(p.duration(), 300, "with nothing else they are the video");
    let c = Clip::new(p.id(), Kind::Material(MATERIAL_PRESETS[0].clip(p.fps, 90).material().unwrap().clone()), 0, 90);
    p.tracks[0].clips.push(c);
    assert_eq!((p.duration(), p.end(), p.ends().0), (90, 300, 90));
}

#[test]
fn captions_never_become_the_main_track() {
    let mut p = with(&[cue(1000, 2000, "a"), cue(5000, 6000, "b")]);
    let was = p.tracks[2].clips.clone();
    p.tracks.remove(0);
    p.keep_a_main();
    p.pack_main();
    let t = p.tracks.iter().position(|t| t.captions).unwrap();
    assert_eq!(p.tracks[t].clips, was);
    assert!(p.of_kind(TrackKind::Video)[0] != t);
    // the track goes with its last caption
    let (before, all) = (p.clone(), was.iter().map(|c| c.id).collect());
    p.delete(&all, false);
    p.drop_emptied(&before);
    assert!(!p.tracks.iter().any(|t| t.captions));
}

#[test]
fn files_say_that_they_have_captions() {
    let d = crate::media::tests::dir("caption-project");
    let f = d.join("a.rustcut");
    let version = |p: &Project| {
        p.save(&f).unwrap();
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&f).unwrap()).unwrap()["version"].as_u64().unwrap()
    };
    let mut p = with(&[cue(1000, 2000, "a")]);
    assert_eq!(version(&p), 4, "an older rustcut would forget what the track is");
    assert_eq!(Project::load(&f).unwrap(), p);
    p.tracks[2].captions = false;
    assert_eq!(version(&p), 1);
    // nonsense from a stranger: sound, and captions as the main track
    p.tracks[1].captions = true;
    p.tracks[0].captions = true;
    p.check().unwrap();
    assert!(!p.tracks[p.of_kind(TrackKind::Video)[0]].captions && !p.tracks[p.of_kind(TrackKind::Audio)[0]].captions);
    crate::media::tests::clear(&d);
}

/// a compound clip with three captions, seen at half and double speed, trimmed, backwards, hidden and switched off
#[test]
fn captions_in_compound_clips_are_seen_outside() {
    let mut p = Project { magnetic: false, ..Default::default() };
    let look2 = look();
    let id = p.id();
    p.tracks[0].clips.push(Clip::new(id, Kind::Material(MATERIAL_PRESETS[0].clip(p.fps, 300).material().unwrap().clone()), 0, 300));
    p.add_captions("Film", vec![cue(1000, 2000, "a"), cue(3000, 4000, "b"), cue(8000, 9000, "c")], 0, &look2);
    let all: BTreeSet<Id> = p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    let (id, _) = p.make_compound(&all).unwrap();
    let was = [(1000, 2000, "a"), (3000, 4000, "b"), (8000, 9000, "c")];
    let seen = |p: &Project| p.captions("Film").iter().map(|c| (c.start, c.end, c.text.clone())).collect::<Vec<_>>();
    let is =
        |p: &Project, want: &[(i64, i64, &str)]| assert_eq!(seen(p), want.iter().map(|w| (w.0, w.1, w.2.to_string())).collect::<Vec<_>>());
    is(&p, &was);
    assert_eq!(p.caption_names(), [("Film".to_string(), 3, false)]);
    let change = |f: &dyn Fn(&mut Project)| {
        let mut p = p.clone();
        f(&mut p);
        p
    };
    is(&change(&|p| p.set_speed(id, 2.0)), &[(500, 1000, "a"), (1500, 2000, "b"), (4000, 4500, "c")]);
    // the front is cut off in the middle of the first
    is(&change(&|p| p.trim_start(id, 45, false)), &[(1500, 2000, "a"), (3000, 4000, "b"), (8000, 9000, "c")]);
    is(&change(&|p| p.trim_end(id, 105, false)), &[(1000, 2000, "a"), (3000, 3500, "b")]);
    is(&change(&|p| p.clip_mut(id).unwrap().start = 30), &[(2000, 3000, "a"), (4000, 5000, "b"), (9000, 10000, "c")]);
    is(&change(&|p| p.clip_mut(id).unwrap().reverse = true), &[(1000, 2000, "c"), (6000, 7000, "b"), (8000, 9000, "a")]);
    // one that is not seen has none, a hidden track of captions still has those somebody asks for
    is(&change(&|p| p.clip_mut(id).unwrap().off = true), &[]);
    is(&change(&|p| p.tracks[0].hide = true), &[]);
    let hidden = change(&|p| p.hide_captions(&["Film".into()]));
    is(&hidden, &was);
    assert_eq!(hidden.caption_names(), [("Film".to_string(), 3, true)]);
    // captions outside with the same name belong to them
    let mut both = p.clone();
    both.add_captions("Film", vec![cue(5000, 6000, "outside")], 0, &look2);
    assert_eq!(seen(&both).len(), 4);
    assert_eq!(seen(&both)[2].2, "outside");
    // and taken apart they are a track for captions again
    let mut apart = p.clone();
    apart.take_apart(&[id].into());
    is(&apart, &was);
    assert!(apart.tracks.iter().any(|t| t.captions && t.clips.len() == 3));
}
