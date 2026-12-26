use super::*;
use std::collections::BTreeSet;
use std::time::Instant;

fn set(ids: &[Id]) -> BTreeSet<Id> {
    ids.iter().copied().collect()
}
fn places(p: &Project) -> Vec<(i64, i64)> {
    p.tracks[0].clips.iter().map(|c| (c.start, c.len)).collect()
}

/// three clips on the main track, a text over the second, and music under the last two
fn film() -> (Project, [Id; 5]) {
    let mut p = Project::default();
    for (id, video) in [(100, true), (101, false)] {
        let sounds = vec![Sound { name: String::new(), channels: 2 }];
        p.media.push(Media { id, dur: 10.0, video, audio: true, w: 1920, h: 1080, fps: 30.0, sounds, ..Default::default() });
    }
    p.next_id = 102;
    p.add_track(TrackKind::Video);
    let mut put = |t: usize, kind: Kind, start: i64, len: i64| {
        let id = p.id();
        p.tracks[t].clips.push(Clip { src_in: 1.0, ..Clip::new(id, kind, start, len) });
        id
    };
    let main = [0, 60, 120].map(|at| put(0, Kind::Media(100), at, 60));
    let text = put(2, Kind::Text(TextStyle::default()), 70, 30);
    let music = put(1, Kind::Media(101), 60, 120);
    (p, [main[0], main[1], main[2], text, music])
}
/// what the editor does after a change
fn settle(p: &mut Project, before: &Project) {
    p.pack_main();
    p.follow_main(before);
    p.settle_lines();
}
fn line(p: &Project, clip: Id) -> Id {
    p.media_of(p.clip(clip).unwrap()).unwrap().id
}
fn compound(p: &mut Project, ids: &[Id]) -> Id {
    let before = p.clone();
    let id = p.make_compound(&set(ids)).unwrap().0;
    settle(p, &before);
    id
}

#[test]
fn a_compound_clip_and_what_was_there_before() {
    let (film, [a, b, c, text, music]) = film();
    let mut p = film.clone();
    p.clip_mut(b).unwrap().trans = Some(Trans::new("to_wipe", 10));
    p.tracks[2].volume = 0.5;
    p.tracks[1].auto.volume.keys = vec![Key { t: 60, v: 1.0, ease: Ease::Linear }, Key { t: 90, v: 0.5, ease: Ease::Linear }];
    let before = p.clone();
    let id = compound(&mut p, &[b, c, text, music]);
    assert_eq!(places(&p), [(0, 60), (60, 120)]);
    assert!(p.tracks[1].clips.is_empty() && p.tracks[2].clips.is_empty());
    let new = p.clip(id).unwrap();
    assert!(new.trans.as_ref().is_some_and(|t| t.kind().look.key == "to_wipe"), "the way in from the clip before is still there");
    let m = p.media_of(new).unwrap().clone();
    assert_eq!((m.dur, m.video, m.audio, m.w, m.fps, &m.name[..]), (4.0, true, true, 1920, 30.0, "Compound 1"));
    let q = p.inside(&m).unwrap();
    assert_eq!(places(&q), [(0, 60), (60, 60)]);
    assert_eq!((q.tracks[2].clips[0].start, q.tracks[1].clips[0].start, q.magnetic), (10, 0, true));
    assert_eq!((q.tracks[2].volume, q.tracks[1].auto.volume.keys[1].t), (0.5, 30), "faders and their lines go along");
    assert_eq!(step_words(&before, &p, &set(&[])), "Made Compound 1 of 4 clips");
    let was = p.clone();
    let back = p.take_apart(&set(&[id]));
    settle(&mut p, &was);
    assert_eq!(back, set(&[b, c, text, music]));
    assert_eq!(p.tracks.iter().map(|t| &t.clips).collect::<Vec<_>>(), before.tracks.iter().map(|t| &t.clips).collect::<Vec<_>>());
    assert_eq!((p.media.len(), p.open), (2, 0), "nothing is left of it");
    assert_eq!(step_words(&was, &p, &set(&[])), "Took Compound 1 apart");

    // when the empty tracks are gone they come back with their settings
    let mut p = before.clone();
    let id = compound(&mut p, &[b, c, text, music]);
    p.tracks.truncate(1);
    p.take_apart(&set(&[id]));
    let mut all: Vec<_> = p.tracks.iter().map(|t| (t.kind as usize, t.volume, t.clips.len())).collect();
    all.sort_by_key(|t| t.0);
    assert_eq!(all, [(0, 1.0, 3), (0, 0.5, 1), (1, 1.0, 1)]);

    // the way in from the clip before is there again, with and without a magnet
    for magnetic in [true, false] {
        let mut p = Project { magnetic, ..before.clone() };
        let id = p.make_compound(&set(&[b, text])).unwrap().0;
        p.take_apart(&set(&[id]));
        assert_eq!(p.clip(b).unwrap().trans, before.clip(b).unwrap().trans, "{magnetic}");
    }

    // a clip in the middle that is not selected can not be in the way
    let mut p = film.clone();
    assert!(p.make_compound(&set(&[a, c])).is_err() && p == film);
    assert!(p.make_compound(&set(&[])).is_err() && p == film);
}

#[test]
fn what_reaches_past_the_main_clips_stays_outside() {
    let (mut p, [_, b, _, text, _]) = film();
    p.clip_mut(text).unwrap().start = 50;
    p.clip_mut(text).unwrap().len = 100;
    let (id, left) = p.make_compound(&set(&[b, text])).unwrap();
    assert!(left);
    assert_eq!(places(&p), [(0, 60), (60, 60), (120, 60)], "nothing else has moved");
    let outside: Vec<_> = p.tracks[2].clips.iter().map(|c| (c.start, c.len)).collect();
    assert_eq!(outside, [(50, 10), (120, 30)]);
    let q = p.inside(p.media_of(p.clip(id).unwrap()).unwrap()).unwrap();
    assert_eq!((q.tracks[1].clips[0].start, q.tracks[1].clips[0].len), (0, 60));
    // without a magnet it gets a place where there is room for all of it
    let (mut p, [_, b, _, text, _]) = film();
    p.magnetic = false;
    p.clip_mut(text).unwrap().len = 100;
    let (id, left) = p.make_compound(&set(&[b, text])).unwrap();
    assert!(!left);
    assert_eq!((p.find(id).unwrap().0, p.clip(id).unwrap().start, p.clip(id).unwrap().len), (2, 60, 110));
}

#[test]
fn edits_inside_are_seen_outside() {
    let (mut p, [a, b, c, text, music]) = film();
    let id = compound(&mut p, &[b, text]);
    let intro = line(&p, id);
    let main = p.open;
    // the same one again at the end, only its first half, and once more backwards at twice the speed
    let add = |p: &mut Project, change: &dyn Fn(&mut Clip)| {
        let (_, mut c) = p.clip_from(intro, 0).unwrap();
        change(&mut c);
        let (id, t) = (c.id, p.add_track(TrackKind::Video));
        p.tracks[t].clips.push(c);
        id
    };
    let half = add(&mut p, &|c| c.len = 30);
    let fast = add(&mut p, &|c| (c.speed, c.len, c.reverse) = (2.0, 30, true));

    assert!(p.open_line(intro) && !p.open_line(intro) && !p.open_line(100));
    assert_eq!((places(&p), p.media(main).unwrap().dur), (vec![(0, 60)], 6.0));
    assert!(p.clip(a).is_none() && p.clip(b).is_some());
    let before = p.clone();
    p.trim_end(b, 90, true);
    settle(&mut p, &before);
    assert_eq!(p.media(intro).unwrap().dur, 3.0);
    p.open_line(main);
    assert_eq!(places(&p), [(0, 60), (60, 90), (150, 60)], "the clip after it made room");
    assert_eq!((p.clip(half).unwrap().len, p.clip(fast).unwrap().len, p.clip(music).unwrap().start), (30, 45, 60));
    assert_eq!(p.frame_inside(p.clip(fast).unwrap(), p.media(intro).unwrap(), 0), Some(88));

    // shorter than what one of them shows
    p.open_line(intro);
    let before = p.clone();
    p.trim_end(b, 20, true);
    p.trim_end(text, 20, true);
    settle(&mut p, &before);
    p.open_line(main);
    assert_eq!(places(&p), [(0, 60), (60, 20), (80, 60)]);
    assert_eq!((p.clip(half).unwrap().len, p.clip(fast).unwrap().len, p.clip(c).unwrap().start), (20, 10, 80));
}

#[test]
fn lengths_go_up_through_all_timelines() {
    let (mut p, [_, b, c, text, _]) = film();
    let inner = compound(&mut p, &[b, text]);
    let outer = compound(&mut p, &[inner, c]);
    let (inner, outer_line, main) = (
        line(
            &{
                let mut q = p.clone();
                q.open_line(line(&p, outer));
                q
            },
            inner,
        ),
        line(&p, outer),
        p.open,
    );
    assert_eq!(p.way_in(), [main]);
    p.open_line(inner);
    assert_eq!(p.way_in(), [main, outer_line, inner]);
    let before = p.clone();
    p.trim_end(b, 100, true);
    settle(&mut p, &before);
    assert!((p.media(outer_line).unwrap().dur - 160.0 / 30.0).abs() < 1e-9);
    p.open_line(main);
    assert_eq!(places(&p), [(0, 60), (60, 160)]);
}

#[test]
fn a_file_goes_from_all_timelines() {
    let (mut p, [_, b, c, _, _]) = film();
    // another file that only the inner timeline shows, and a shorter one to take its place
    for (id, dur) in [(200, 10.0), (201, 1.0)] {
        p.media.push(Media { id, dur, ..p.media(100).unwrap().clone() });
    }
    p.next_id = 202;
    p.clip_mut(c).unwrap().kind = Kind::Media(200);
    let id = compound(&mut p, &[b, c]);
    let outer = compound(&mut p, &[id]);
    assert_eq!(places(&p), [(0, 60), (60, 120)]);
    let mut q = p.clone();
    assert_eq!(q.replace_everywhere(200, 201), Ok(1));
    assert_eq!((q.uses(200), q.uses(201), places(&q)), (0, 1, vec![(0, 60), (60, 90)]));
    let before = q.clone();
    q.settle_lines();
    assert!(q == before && p.replace_everywhere(201, 200).is_err());
    p.remove_media(200);
    assert_eq!((places(&p), p.media(line(&p, outer)).unwrap().dur), (vec![(0, 60), (60, 60)], 2.0));
}

#[test]
fn no_timeline_lies_in_itself() {
    let (mut p, [_, b, c, _, _]) = film();
    let inner = compound(&mut p, &[b]);
    let outer = compound(&mut p, &[inner, c]);
    let (outer, main) = (line(&p, outer), p.open);
    p.open_line(outer);
    let inner = line(&p, inner);
    for (open, put, fine) in [
        (outer, main, false),
        (outer, outer, false),
        (outer, inner, true),
        (inner, outer, false),
        (inner, main, false),
        (main, inner, true),
    ] {
        p.open_line(open);
        assert_eq!((p.clip_from(put, 0).is_some(), p.refuses(put).is_none()), (fine, fine), "{put} into {open}");
        let id = p.tracks[0].clips[0].id;
        assert_eq!(p.clone().replace(&set(&[id]), put, false).is_ok(), fine);
    }
    let empty = p.new_line();
    assert!(p.refuses(empty).is_some());

    // a file somebody has tampered with
    let d = crate::media::tests::dir("circle");
    let f = d.join("a.rustcut");
    p.open_line(inner);
    let id = p.id();
    p.tracks[0].clips.push(Clip::new(id, Kind::Media(outer), 9000, 10));
    p.save(&f).unwrap();
    let why = Project::load(&f).unwrap_err();
    assert!(why.contains("lies in itself"), "{why}");
    crate::media::tests::clear(&d);
}

#[test]
fn a_timeline_is_no_file_whatever_the_project_says() {
    let d = crate::media::tests::dir("tampered");
    let f = d.join("a.rustcut");
    let (mut p, [_, b, _, _, _]) = film();
    compound(&mut p, &[b]);
    let good = p.clone();
    p.media.iter_mut().filter(|m| m.is_line()).for_each(|m| (m.still, m.loops, m.dur, m.path) = (true, true, 1e6, "/etc/passwd".into()));
    p.save(&f).unwrap();
    assert_eq!(Project::load(&f).unwrap(), good);
    crate::media::tests::clear(&d);
}

#[test]
fn not_too_deep() {
    let (mut p, [_, b, _, _, _]) = film();
    let mut id = b;
    for n in 2..=NESTING {
        id = compound(&mut p, &[id]);
        assert_eq!(p.media.iter().filter(|m| m.is_line()).count(), n);
    }
    let before = p.clone();
    assert!(p.make_compound(&set(&[id])).is_err() && p == before);
    p.check().unwrap();
    assert_eq!(p, before, "a project in order is not changed by the look at it");
    // one more in the deepest is one too many for the main timeline
    let way: Vec<Id> = p.media.iter().filter(|m| m.is_line()).map(|m| m.id).collect();
    p.open_line(way[1]);
    assert!(p.make_compound(&set(&[b])).is_err());
    let other = p.new_line();
    p.open_line(other);
    let (_, c) = p.clip_from(100, 0).unwrap();
    p.tracks[0].clips.push(c);
    p.settle_lines();
    p.open_line(way[1]);
    assert_eq!(p.refuses(other), Some("Timelines can lie ten deep in each other, not more"));
    assert!(p.refuses(100).is_none());
}

#[test]
fn a_nest_from_a_stranger_costs_nothing() {
    // ten levels, each used ten times by the next: ten billion clips if anybody counted them one by one
    let (mut p, [_, b, _, _, _]) = film();
    p.magnetic = false;
    let mut id = b;
    for _ in 2..=NESTING {
        id = compound(&mut p, &[id]);
        let (_, one) = p.clip_from(line(&p, id), 0).unwrap();
        for _ in 0..9 {
            let c = Clip { id: p.id(), ..one.clone() };
            p.place(TrackKind::Video, c);
        }
        let all: Vec<Id> = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.kind == one.kind).map(|c| c.id).collect();
        id = all[0];
        // all ten lie in the next one
        if p.media.iter().filter(|m| m.is_line()).count() < NESTING {
            id = compound(&mut p, &all);
        }
        if p.media.iter().filter(|m| m.is_line()).count() >= NESTING {
            break;
        }
    }
    p.settle_lines(); // the clips since the last one
    let t = Instant::now();
    let text = serde_json::to_string(&p).unwrap();
    let mut q: Project = serde_json::from_str(&text).unwrap();
    q.check().unwrap();
    assert_eq!(q, p);
    q.settle_lines();
    assert!(text.len() < 1 << 20 && t.elapsed().as_secs() < 5, "{} bytes, {:?}", text.len(), t.elapsed());
}

#[test]
fn copies_go_their_own_way() {
    let (mut p, [_, b, _, text, _]) = film();
    let id = compound(&mut p, &[b, text]);
    let (first, main) = (line(&p, id), p.open);
    assert!(!p.make_independent(&set(&[id])), "nobody else uses it");
    let (_, c) = p.clip_from(first, 0).unwrap();
    let again = c.id;
    p.place(TrackKind::Video, c);
    assert_eq!(p.uses(first), 2);
    let before = p.clone();
    assert!(p.make_independent(&set(&[again])));
    assert_eq!(step_words(&before, &p, &set(&[])), "Gave Compound 1 a timeline of its own");
    let second = line(&p, again);
    assert_eq!((p.uses(first), &p.media(second).unwrap().name[..]), (1, "Compound 2"));
    p.open_line(second);
    let ids: Vec<Id> = p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    assert!(!ids.contains(&b) && !ids.contains(&text) && ids.len() == 2);
    assert_eq!(p.tracks[0].clips[0].seed, b, "what is random about it stays");
    p.delete(&ids.into_iter().collect(), false);
    p.settle_lines();
    p.open_line(first);
    assert!(p.clip(b).is_some());
    // taken out of the project it leaves no clip behind that shows nothing
    p.open_line(main);
    let before = p.clone();
    p.remove_media(second);
    assert_eq!((p.clip(again).is_none(), p.clip(id).is_some()), (true, true));
    assert_eq!(step_words(&before, &p, &set(&[])), "Removed Compound 2 from the project");
    p.remove_media(main);
    assert!(p.media(main).is_some(), "the open one stays");
    p.remove_media(first);
    assert_eq!((p.open, p.media.len()), (0, 2));
}

#[test]
fn apart_with_only_a_part_of_it() {
    let (mut p, [a, b, c, text, music]) = film();
    let id = compound(&mut p, &[b, c, text, music]);
    // without its first 20 and its last 70 frames
    p.trim_start(id, 80, true);
    p.clip_mut(id).unwrap().start = 60;
    p.trim_end(id, 90, true);
    p.pack_main();
    assert_eq!(places(&p), [(0, 60), (60, 30)]);
    let used = line(&p, id);
    let back = p.take_apart(&set(&[id]));
    p.pack_main();
    assert_eq!(places(&p), [(0, 60), (60, 30)]);
    assert!(p.clip(a).is_some() && !back.contains(&b), "the timeline keeps its own clips");
    assert!((p.tracks[0].clips[1].src_in - (1.0 + 20.0 / 30.0)).abs() < 1e-9);
    let find = |kind: &dyn Fn(&Clip) -> bool| p.tracks.iter().flat_map(|t| &t.clips).find(|c| kind(c)).map(|c| (c.start, c.len));
    assert_eq!(find(&|c| c.kind == Kind::Media(101)), Some((60, 30)));
    assert_eq!(find(&|c| matches!(c.kind, Kind::Text(_))), Some((60, 20)));
    assert!(p.media(used).is_some(), "it has more than what came back");
    p.check().unwrap();
}

#[test]
fn projects_from_before_and_for_others() {
    let d = crate::media::tests::dir("lines");
    let f = d.join("a.rustcut");
    let (mut p, [_, b, _, _, _]) = film();
    // nobody who has only one timeline finds anything new in the file
    p.save(&f).unwrap();
    let text = std::fs::read_to_string(&f).unwrap();
    assert!(text.contains("\"version\":1") && !text.contains("\"line\"") && !text.contains("\"open\""));
    assert_eq!(Project::load(&f).unwrap(), p);
    // an arrow is new too, as long as it is there
    let mut q = p.clone();
    let id = q.id();
    q.place_on_top(Clip { id, ..SHAPE_PRESETS[0].clip(q.fps) });
    q.save(&f).unwrap();
    assert!(std::fs::read_to_string(&f).unwrap().contains("\"version\":2") && q.version == 1);
    assert_eq!(Project::load(&f).unwrap().tracks, q.tracks);
    let id = compound(&mut p, &[b]);
    p.open_line(line(&p, id));
    p.save(&f).unwrap();
    assert!(std::fs::read_to_string(&f).unwrap().contains("\"version\":2"), "older versions refuse it instead of losing half");
    assert_eq!(Project::load(&f).unwrap(), p);
    for (what, change) in [
        ("no such timeline", (|p: &mut Project| p.open = 7) as fn(&mut Project)),
        ("a file is open", |p| p.open = 100),
        ("timelines, but none is open", |p| p.open = 0),
        ("a speed of 0 in a closed one", |p| p.in_all_lines(|p| p.tracks[0].clips.iter_mut().skip(1).for_each(|c| c.speed = 0.0))),
        ("two with one number", |p| p.media.push(p.media.last().unwrap().clone())),
    ] {
        let mut q = p.clone();
        change(&mut q);
        q.save(&f).unwrap();
        assert!(Project::load(&f).is_err(), "{what}");
    }
    crate::media::tests::clear(&d);
}

fn behind(to: Id) -> Option<Follow> {
    Some(Follow { to, place: true, size: true, turn: true, rest: [0.5, 0.5, 1.0, 0.0], deep: None })
}
fn by_value(of: Id) -> Drive {
    let what = Address::Clip(Param::X);
    Drive { what: what.clone(), by: Source::Value(of, what), factor: 1.0, offset: 0.0, replace: false }
}

#[test]
fn who_follows_a_clip_comes_along() {
    // the text follows the second clip, another one gets a value from the text, the music is heard by a third
    let (mut p, [_, b, c, text, music]) = film();
    let t = p.add_track(TrackKind::Video);
    let [driven, hears] = [70, 100].map(|at| {
        let id = p.id();
        p.tracks[t].clips.push(Clip::new(id, Kind::Text(TextStyle::default()), at, 20));
        id
    });
    p.clip_mut(text).unwrap().follow = behind(b);
    p.clip_mut(driven).unwrap().drives = vec![by_value(text)];
    let sound = Source::Sound { hear: Hear::Clip(music), tones: Tones::All, smooth: 0.1 };
    p.clip_mut(hears).unwrap().drives = vec![Drive { by: sound, ..by_value(0) }];
    let all = p.clone();

    let id = compound(&mut p, &[b]);
    assert!([text, driven].iter().all(|id| p.clip(*id).is_none()), "the leader never goes without them");
    assert!(p.clip(hears).is_some_and(|c| !c.drives.is_empty()) && p.clip(c).is_some());
    let q = p.inside(p.media_of(p.clip(id).unwrap()).unwrap()).unwrap();
    assert_eq!((q.clip(text).unwrap().follow, q.clip(driven).unwrap().drives.len()), (behind(b), 1));

    // without the sound it hears, it hears the mix of its new timeline
    let mut p = all.clone();
    let id = compound(&mut p, &[hears]);
    let q = p.inside(p.media_of(p.clip(id).unwrap()).unwrap()).unwrap();
    assert!(matches!(q.clip(hears).unwrap().drives[0].by, Source::Sound { hear: Hear::Mix, .. }));

    // the one behind goes alone: the compound clip follows in its place, and gives that back
    let mut p = all.clone();
    p.clip_mut(driven).unwrap().drives.clear();
    let id = compound(&mut p, &[text]);
    assert_eq!(p.clip(id).unwrap().follow, behind(b));
    let q = p.inside(p.media_of(p.clip(id).unwrap()).unwrap()).unwrap();
    assert!(q.clip(text).unwrap().follow.is_none());
    p.take_apart(&set(&[id]));
    assert_eq!(p.clip(text).unwrap().follow, behind(b));

    // together with one that follows nobody there is no such way
    let ids = set(&[text, hears]);
    assert_eq!(all.led_from_outside(&ids), (None, vec![text]));
    let mut p = all.clone();
    let id = compound(&mut p, &[text, hears]);
    let q = p.inside(p.media_of(p.clip(id).unwrap()).unwrap()).unwrap();
    assert!(p.clip(id).unwrap().follow.is_none() && q.clip(text).unwrap().follow.is_none());

    // a copy has its own family
    let line = line(&p, id);
    let new = p.copy_line(line).unwrap();
    p.open_line(new);
    let ids: BTreeSet<Id> = p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    let leads: Vec<Id> = p.tracks.iter().flat_map(|t| &t.clips).flat_map(|c| c.leaders()).collect();
    assert!(!leads.is_empty() && leads.iter().all(|l| ids.contains(l)), "{leads:?} of {ids:?}");
}

#[test]
fn copies_find_their_timeline_or_bring_it() {
    let (mut p, [_, b, c, text, _]) = film();
    let empty = p.clone();
    let inner = compound(&mut p, &[b, text]);
    let outer = compound(&mut p, &[inner, c]);
    let copied = p.clip(outer).unwrap().clone();
    // here it is still there, whatever happened inside
    let mut q = p.clone();
    let there = q.bring(&p, &copied, &mut Default::default()).unwrap();
    assert_eq!((there.kind, q.media.len()), (copied.kind.clone(), p.media.len()));
    // after an undo, and in another project with timelines of its own that have the same numbers
    let mut other = empty.clone();
    compound(&mut other, &[c]);
    for mut q in [empty, other] {
        let had = q.media.len();
        let mut c = q.bring(&p, &copied, &mut Default::default()).unwrap();
        c.id = q.id();
        assert_eq!(q.media.len(), if had == 2 { 5 } else { had + 2 }, "both timelines, and an item for the first");
        assert!(q.refuses(line_of(&c)).is_none());
        q.place(TrackKind::Video, c.clone());
        q.settle_lines();
        q.check().unwrap();
        q.open_line(line_of(&c));
        assert_eq!(places(&q), [(0, 60), (60, 60)]);
        let deeper = q.tracks[0].clips.iter().find(|c| q.media_of(c).unwrap().is_line()).map(line_of).unwrap();
        q.open_line(deeper);
        assert_eq!(q.tracks.iter().map(|t| t.clips.len()).sum::<usize>(), 2);
    }
}

fn line_of(c: &Clip) -> Id {
    if let Kind::Media(m) = c.kind { m } else { panic!("no file") }
}

#[test]
fn a_copy_that_gets_the_same_numbers_has_the_files_of_its_project() {
    let file = |id: Id, name: &str| Media { id, path: name.into(), dur: 5.0, video: true, w: 16, h: 16, fps: 30.0, ..Default::default() };
    let mut p = Project::default();
    p.media.push(file(3, "there.mp4"));
    p.next_id = 20;
    p.tracks[0].clips.push(Clip { seed: 1, ..Clip::new(20, Kind::Media(3), 0, 30) });
    let clip = p.make_compound(&set(&[20])).unwrap().0;
    // whichever number comes up for the clip inside, once it is the one it had
    for next in 10..25 {
        let mut q = Project::default();
        q.media.push(file(1, "here.mp4"));
        q.next_id = next;
        let c = q.bring(&p, p.clip(clip).unwrap(), &mut Default::default()).unwrap();
        q.place(TrackKind::Video, Clip { id: 900, ..c.clone() });
        q.check().unwrap();
        q.open_line(line_of(&c));
        assert_eq!(q.media_of(&q.tracks[0].clips[0]).unwrap().path, std::path::Path::new("there.mp4"), "{next}");
    }
}

#[test]
fn beats_and_markers_are_known_outside() {
    let (mut p, [_, b, c, text, music]) = film();
    p.media[1].beats = Beats { at: (0..20).map(|i| i as f64 / 2.0).collect(), bar: 4, first: 0 };
    let drive = Drive { by: Source::Beat { hear: Hear::Mix, every: 2, fall: 0.3 }, ..by_value(0) };
    p.clip_mut(text).unwrap().drives = vec![drive];
    let song = |p: &Project| p.beat_frames(&BTreeSet::new(), 2);
    // it begins at frame 60 with second 1
    let want: BTreeSet<i64> = [60, 90, 120, 150].into();
    assert_eq!(song(&p), want);
    let look = |p: &Project, id: Id, at: i64| {
        let c = p.clip(id).unwrap();
        p.value(c, Param::X, (at - c.start) as f64, &|_, _, _, _| None)
    };
    let before: Vec<f32> = (70..100).map(|f| look(&p, text, f)).collect();
    assert!(before[20] > before[25] && before[25] > before[10]);

    // the music goes in, two deep and at another rate, the title stays
    let mut q = p.clone();
    let id = compound(&mut q, &[music]);
    assert_eq!((song(&q), p.changed_by_compound(&q, id).len()), (want.clone(), 0));
    let deep = compound(&mut q, &[id]);
    let (main, inner) = (q.open, line(&q, deep));
    q.open_line(inner);
    q.set_fps(Fps { num: 60, den: 1 });
    q.open_line(main);
    assert_eq!((song(&q), (70..100).map(|f| look(&q, text, f)).collect::<Vec<_>>()), (want.clone(), before));
    // twice as fast they come twice as fast, muted not at all
    q.set_speed(deep, 2.0);
    assert_eq!(song(&q), [60, 75, 90, 105].into());
    q.clip_mut(deep).unwrap().muted = true;
    assert_eq!(song(&q), BTreeSet::new());

    // who listened to this clip listens to the compound clip, and to everything once that is gone
    let mut q = p.clone();
    q.clip_mut(b).unwrap().drives = vec![Drive { by: Source::Beat { hear: Hear::Clip(music), every: 2, fall: 0.3 }, ..by_value(0) }];
    let id = compound(&mut q, &[music]);
    let hear = |p: &Project| if let Source::Beat { hear, .. } = p.clip(b).unwrap().drives[0].by { hear } else { panic!() };
    assert_eq!((hear(&q), look(&q, b, 90) > 0.0), (Hear::Clip(id), true));
    q.take_apart(&set(&[id]));
    assert_eq!(hear(&q), Hear::Mix);

    // the title alone can not hear it any more, and that is said. With the music it does
    let mut q = p.clone();
    let id = compound(&mut q, &[text]);
    let said = p.changed_by_compound(&q, id);
    assert!(said.len() == 1 && said[0].contains("stayed outside"), "{said:?}");
    let mut q = p.clone();
    let id = compound(&mut q, &[text, music]);
    assert_eq!(p.changed_by_compound(&q, id).len(), 0);

    // markers with a name are chapters, where that part is seen
    for (t, name) in [(10, "Two"), (20, ""), (50, "Late")] {
        p.clip_mut(c).unwrap().marks.push(Marker { t, name: name.into(), ..Default::default() });
    }
    let all = [(0, "Start"), (130, "Two"), (170, "Late")].map(|(t, n)| (t, n.to_string()));
    assert_eq!(p.chapters(0, 180), all);
    let id = compound(&mut p, &[b, c]);
    assert_eq!(p.chapters(0, 180), all);
    let deep = compound(&mut p, &[id]);
    assert_eq!(p.chapters(0, 180), all);
    p.trim_end(deep, 150, true);
    assert_eq!(p.chapters(0, 180), all[..2]);
    p.clip_mut(deep).unwrap().off = true;
    assert_eq!(p.chapters(0, 180), []);
}

#[test]
fn two_clips_with_one_number_are_told_apart() {
    let (mut p, [a, b, c, text, _]) = film();
    p.clip_mut(text).unwrap().follow =
        Some(Follow { to: a, place: true, size: false, turn: false, rest: [0.5, 0.5, 1.0, 0.0], deep: None });
    let there =
        |p: &Project| p.tracks.iter().map(|t| t.clips.iter().map(|c| (c.start, c.len, c.kind.clone())).collect()).collect::<Vec<Vec<_>>>();
    let unique = |p: &Project| {
        let mut seen = BTreeSet::new();
        p.tracks.iter().flat_map(|t| &t.clips).all(|c| seen.insert(c.id) && c.id < p.next_id)
    };
    let mut q = p.clone();
    q.tracks[0].clips[1].id = a;
    q.tracks[1].clips[0].id = a;
    let before = there(&q);
    q.check().unwrap();
    assert!(unique(&q));
    assert_eq!(there(&q), before, "all of them are still there");
    assert_eq!((q.tracks[0].clips[0].id, q.clip(text).unwrap().follow.unwrap().to), (a, a), "the first keeps its number");
    // the same in a timeline that is not open
    let id = compound(&mut p, &[b, c]);
    let inner = line(&p, id);
    assert!(p.open_line(inner));
    p.tracks[0].clips[1].id = b;
    let main = p.main_line();
    assert!(p.open_line(main));
    p.check().unwrap();
    assert!(p.open_line(inner) && unique(&p));
    let again = p.clone();
    p.check().unwrap();
    assert_eq!(p, again, "once is enough");
}

#[test]
fn two_files_with_one_number_do_not_make_a_project_unreadable() {
    let (mut p, [_, b, c, _, _]) = film();
    compound(&mut p, &[b, c]);
    p.media.push(Media { id: 100, dur: 3.0, audio: true, name: "second".into(), ..Default::default() });
    p.check().unwrap();
    let files: Vec<_> = p.media.iter().map(|m| m.id).collect();
    assert_eq!(files.iter().collect::<BTreeSet<_>>().len(), 5);
    assert!(p.media(100).unwrap().name.is_empty() && p.media.iter().any(|m| m.name == "second"));
}

#[test]
fn the_picture_a_transition_goes_by_is_needed() {
    let (mut p, [_, b, c, _, _]) = film();
    let guide = p.id();
    p.media.push(Media { id: guide, video: true, still: true, w: 80, h: 60, ..Default::default() });
    let needed = |p: &Project| p.needs().iter().any(|m| m.id == guide);
    let turn = |p: &mut Project, key: &str| p.clip_mut(c).unwrap().trans = Some(Trans { picture: Some(guide), ..Trans::new(key, 8) });
    assert!(!needed(&p));
    turn(&mut p, "to_wipe");
    assert!(!needed(&p), "this one does not look at a picture");
    turn(&mut p, "to_luma");
    assert!(needed(&p));
    compound(&mut p, &[b, c]);
    assert!(needed(&p), "also deep inside");
}

#[test]
fn a_compound_clip_is_as_long_as_its_sound() {
    let (mut p, [a, b, c, text, _]) = film();
    p.magnetic = false;
    let song = p.id();
    p.tracks[1].clips = vec![Clip::new(song, Kind::Media(101), 60, 240)];
    assert_eq!((p.duration(), p.length()), (180, 300));
    let id = compound(&mut p, &[a, b, c, text, song]);
    // the clip is a picture to its end, and the video too
    assert_eq!((p.clip(id).unwrap().len, p.duration()), (300, 300));
    // inside of it one plays all that the clip shows
    let inner = line(&p, id);
    let main = p.main_line();
    assert!(p.open_line(inner) && p.lies_inside());
    assert_eq!((p.duration(), p.ends().0), (300, 180));
    assert!((p.main_secs() - 10.0).abs() < 1e-9);
    // a timeline that lies nowhere is a video of its own
    p.open_line(main);
    p.tracks[0].clips.clear();
    p.settle_lines();
    p.open_line(inner);
    assert_eq!((p.lies_inside(), p.duration()), (false, 180));
}
