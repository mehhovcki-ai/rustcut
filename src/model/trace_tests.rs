//! What goes with a thing in a video stays on it, whatever is done to the clip.
use super::plane;
use super::*;
use std::sync::Arc;

/// where the thing is in picture `n`: a tenth of the picture wide, on its way to the right and down
fn place(n: f64) -> [f32; 2] {
    [(-0.4 + n * 0.004) as f32, (-0.2 + n * 0.001) as f32]
}
fn square([x, y]: [f32; 2], w: f32, h: f32) -> Quad {
    [[x - w, y - h], [x + w, y - h], [x + w, y + h], [x - w, y + h]]
}
/// two hundred pictures of 25 in a second, it grows to twice its size
fn trail() -> Trail {
    let spot = |n: i64| {
        let k = 1.0 + n as f32 / 200.0;
        Sight { at: square(place(n as f64), 0.05 * k, 0.08 * k), sure: 1.0 }
    };
    Trail { fps: Fps { num: 25, den: 1 }, first: 0, spots: (0..200).map(spot).collect() }
}

/// a project with one video of eight seconds, whose thing has the id 90
fn film() -> (Project, Id) {
    let mut p = Project { fps: Fps { num: 25, den: 1 }, magnetic: false, next_id: 100, ..Default::default() };
    let trace = Trace { id: 90, name: "Car".into(), flat: false, smooth: 0.0, hand: [0].into(), trail: Arc::new(trail()) };
    let m = Media {
        id: 50,
        path: "film.mp4".into(),
        dur: 8.0,
        w: 1920,
        h: 1080,
        fps: 25.0,
        video: true,
        traces: vec![trace],
        ..Default::default()
    };
    p.media.push(m);
    let id = p.id();
    p.tracks[0].clips.push(Clip::new(id, Kind::Media(50), 0, 200));
    (p, id)
}

fn middle(p: &Project, c: &Clip, t: f64) -> [f32; 2] {
    about_quad(&p.traced(c, 90, t).unwrap()).0
}
fn near(a: [f32; 2], b: [f32; 2], what: &str) {
    assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-3, "{what}: {a:?} {b:?}");
}

#[test]
fn it_belongs_to_the_footage() {
    let (mut p, id) = film();
    let at = |p: &Project, id: Id, t: f64| middle(p, p.clip(id).unwrap(), t);
    near(at(&p, id, 100.0), place(100.0), "as it is");

    // cut, trimmed, slipped
    let right = p.split(id, 60).unwrap();
    near(at(&p, right, 10.0), place(70.0), "the right half");
    p.trim_start(right, 80, false);
    near(at(&p, right, 0.0), place(80.0), "a trimmed start");
    p.slip(right, 7);
    let shown = p.picture_at(p.clip(right).unwrap(), 5).unwrap();
    near(at(&p, right, 5.0), place(shown as f64), "slipped");

    // three times as fast, and backwards: always where the picture shows it
    for (speed, reverse) in [(3.0, false), (0.4, false), (1.7, true)] {
        let (mut p, id) = film();
        p.set_speed(id, speed);
        if reverse {
            p.clip_mut(id).unwrap().turn_around();
        }
        let c = p.clip(id).unwrap();
        for t in (0..c.len).step_by(9) {
            near(at(&p, id, t as f64), place(p.picture_at(c, t).unwrap() as f64), &format!("speed {speed}, frame {t}"));
        }
        // under an open shutter it moves on between two frames
        let by = middle(&p, c, 20.4)[0] - middle(&p, c, 20.0)[0];
        let way = 0.004 * speed as f32 * 0.4 * if reverse { -1.0 } else { 1.0 };
        assert!((by - way).abs() < 2e-4, "{by} {way}");
    }
    let (mut p, id) = film();
    p.clip_mut(id).unwrap().flip(false);
    near(at(&p, id, 50.0), [-place(50.0)[0], place(50.0)[1]], "mirrored");
    p.clip_mut(id).unwrap().flip(true);
    near(at(&p, id, 50.0), place(50.0).map(|v| -v), "and upside down");
    // the corners are still clockwise from the upper left
    let q = p.traced(p.clip(id).unwrap(), 90, 50.0).unwrap();
    assert!(q[0][0] < q[1][0] && q[0][1] < q[3][1]);

    // copied into another project it brings the thing along, under a number that is free there
    let (from, id) = film();
    let mut to = Project { next_id: 90, ..Default::default() };
    let mut c = from.clip(id).unwrap().clone();
    let rest = from.traced(&c, 90, 0.0).unwrap();
    c.add_mask(0, Form::Ellipse, [1.7, 1.0]);
    c.masks[0].stick = Some(Stick { to: 90, place: true, size: true, turn: true, rest });
    let mut known = Default::default();
    let c = to.bring(&from, &c, &mut known).unwrap();
    let new = c.masks[0].stick.unwrap().to;
    assert!(to.traced(&c, new, 3.0).is_some() && to.trace(90).is_none_or(|t| t.1.id == new));
    // and only once
    let again = to.bring(&from, from.clip(id).unwrap(), &mut Default::default()).unwrap();
    assert_eq!((to.media.len(), to.media_of(&again).unwrap().traces.len()), (1, 2), "another project, so nobody knows it is the same");
    let mut same = from.clone();
    same.bring(&from, from.clip(id).unwrap(), &mut Default::default()).unwrap();
    assert_eq!(same.media[0].traces.len(), 1);
}

#[test]
fn masks_and_areas_go_along() {
    let (mut p, id) = film();
    let start = p.traced(p.clip(id).unwrap(), 90, 0.0).unwrap();
    let c = p.clip_mut(id).unwrap();
    let hide = c.add_effect(EffectKind::find("hide").unwrap());
    let stick = Some(Stick { to: 90, place: true, size: true, turn: true, rest: start });
    let e = &mut c.effects[0];
    e.stick = stick;
    let set = |c: &mut Clip, key: &str, part: u8, v: f32| {
        let s = c.effect(hide).unwrap().slot(key, part).unwrap();
        c.anim_mut(s).unwrap().v = v;
    };
    // a little above it
    for (key, part, v) in [("centre", 0, -0.4), ("centre", 1, -0.3), ("width", 0, 0.2), ("height", 0, 0.1), ("soft", 0, 0.5)] {
        set(c, key, part, v);
    }
    c.add_mask(0, Form::Rectangle, [1.7, 1.0]);
    c.masks[0].stick = stick;
    let get = |p: &Project, t: f64, key: &str, part: u8| {
        let c = p.clip(id).unwrap();
        let now = p.live(c, t, &|_, _| None);
        assert!(now.effects[0].stick.is_none() && c.effects[0].stick.is_some());
        now.get(now.effect(hide).unwrap().slot(key, part).unwrap(), t)
    };
    // half way it is one and a half times as large, and so is the distance to it
    near([get(&p, 100.0, "centre", 0), get(&p, 100.0, "centre", 1)], [0.0, -0.1 - 0.1 * 1.5], "the area");
    for (key, v) in [("width", 0.3), ("height", 0.15), ("soft", 0.5)] {
        assert!((get(&p, 100.0, key, 0) - v).abs() < 1e-4, "{key}");
    }
    let mask = |p: &Project, t: f64| p.live(p.clip(id).unwrap(), t, &|_, _| None).masks[0].clone();
    let (a, b) = (mask(&p, 0.0), mask(&p, 100.0));
    assert!((b.get("width", 0, 0.0) / a.get("width", 0, 0.0) - 1.5).abs() < 1e-4);
    assert_eq!(b.shape, Form::Rectangle);

    // only its place
    p.clip_mut(id).unwrap().effects[0].stick.as_mut().unwrap().size = false;
    near([get(&p, 100.0, "centre", 0), get(&p, 100.0, "centre", 1)], [0.0, -0.2], "without its size");
    assert!((get(&p, 100.0, "width", 0) - 0.2).abs() < 1e-4);

    // Mirrored all of it is on the other side
    let c = p.clip_mut(id).unwrap();
    c.flip(false);
    let mirrored = mask(&p, 100.0);
    assert!((mirrored.get("centre", 0, 0.0) + b.get("centre", 0, 0.0)).abs() < 1e-4);

    // of a surface in perspective a mask gets the shape
    let (mut p, id) = film();
    let lean = [[-0.2, -0.2], [0.2, -0.1], [0.2, 0.1], [-0.2, 0.2]];
    let t = p.trace_mut(90).unwrap();
    t.flat = true;
    let rest = square([0.0, 0.0], 0.1, 0.1);
    let spots = [rest, lean].map(|at| Sight { at, sure: 1.0 }).to_vec();
    t.trail = Arc::new(Trail { spots, ..trail() });
    let c = p.clip_mut(id).unwrap();
    c.add_mask(0, Form::Rectangle, [1.7, 1.0]);
    let m = &mut c.masks[0];
    let wide = 16.0 / 9.0;
    m.put("width", 0, 0, 0.2 * wide);
    m.put("height", 0, 0, 0.2);
    m.stick = Some(Stick { to: 90, place: true, size: true, turn: true, rest });
    let now = p.live(p.clip(id).unwrap(), 1.0, &|_, _| None).masks[0].now(1.0);
    for (n, to) in now.nodes.iter().zip(lean) {
        near([n[0][0] / wide, n[0][1]], to, "a corner of the mask");
    }
}

#[test]
fn a_thing_that_is_gone_leaves_everything_where_it_was() {
    let (mut p, id) = film();
    let rest = p.traced(p.clip(id).unwrap(), 90, 0.0).unwrap();
    let c = p.clip_mut(id).unwrap();
    c.add_effect(EffectKind::find("hide").unwrap());
    c.effects[0].stick = Some(Stick { to: 90, place: true, size: true, turn: true, rest });
    let before = p.clone();
    let there = |p: &Project| p.live(p.clip(id).unwrap(), 120.0, &|_, _| None).effects_at(120.0)[0].values.clone();
    let was = there(&p);
    p.media[0].traces.clear();
    p.tidy_sticks(&before, 120);
    assert!(p.clip(id).unwrap().effects[0].stick.is_none());
    assert_eq!(there(&p), was);
}

#[test]
fn calm_and_hidden() {
    let mut t = trail();
    // it trembles by a hundredth
    t.spots.iter_mut().enumerate().for_each(|(i, s)| s.at.iter_mut().for_each(|p| p[1] += if i % 2 == 0 { 0.005 } else { -0.005 }));
    let y = |t: &Trail, n: i64, smooth: f32| about_quad(&t.at(n as f64, smooth).unwrap()).0[1] - place(n as f64)[1];
    assert!(y(&t, 100, 0.0).abs() > 0.0049);
    assert!((20..180).all(|n| y(&t, n, 0.4).abs() < 0.0005));
    // it does not stay behind, also at the ends
    for n in [0, 3, 100, 199] {
        let x = about_quad(&t.at(n as f64, 0.5).unwrap()).0[0];
        assert!((x - place(n as f64)[0]).abs() < 1e-3, "{n}");
    }
    // before and after it was seen it waits
    assert_eq!(t.at(-50.0, 0.0), t.at(0.0, 0.0));
    assert_eq!(t.at(900.0, 0.0), t.at(199.0, 0.0));
    // between two pictures
    near(about_quad(&trail().at(10.5, 0.0).unwrap()).0, place(10.5), "between");

    let mut t = trail();
    t.spots[50..60].iter_mut().for_each(|s| *s = Sight { at: square([9.0, 9.0], 1.0, 1.0), sure: 0.0 });
    t.fill_gaps();
    near(about_quad(&t.spots[54].at).0, place(54.0), "while it was hidden");
}

#[test]
fn it_is_saved_and_damaged_files_do_no_harm() {
    let (mut p, id) = film();
    let rest = p.traced(p.clip(id).unwrap(), 90, 0.0).unwrap();
    p.clip_mut(id).unwrap().add_effect(EffectKind::find("hide").unwrap());
    p.clip_mut(id).unwrap().effects[0].stick = Some(Stick { to: 90, place: true, size: true, turn: false, rest });
    let d = std::env::temp_dir().join(format!("rustcut-trace-file-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("a.rustcut");
    p.save(&f).unwrap();
    let text = std::fs::read_to_string(&f).unwrap();
    assert!(text.contains("\"version\":6"));
    // nine numbers of four bytes for each picture
    assert!(text.len() < 200 * 48 + 8000, "{}", text.len());
    let q = Project::load(&f).unwrap();
    assert_eq!((&q.media[0].traces, &q.tracks[0].clips), (&p.media[0].traces, &p.tracks[0].clips));

    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let spots = "/media/0/traces/0/trail/spots";
    for (at, bad) in [
        (spots, serde_json::json!("AAA*")),
        (spots, serde_json::json!("/////////////////////////////////////////////////")),
        ("/media/0/traces/0/trail/fps", serde_json::json!({"num": 0, "den": 0})),
        ("/media/0/traces/0/trail", serde_json::json!(7)),
    ] {
        let mut v = v.clone();
        *v.pointer_mut(at).unwrap() = bad;
        std::fs::write(&f, v.to_string()).unwrap();
        let q = Project::load(&f).unwrap();
        assert!(q.media[0].traces.is_empty(), "{at}");
        // what went with it stands still
        assert_eq!(q.live(q.clip(id).unwrap(), 50.0, &|_, _| None).effects.len(), 1);
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn planes() {
    let to = [[10.0, 5.0], [90.0, 20.0], [80.0, 70.0], [5.0, 60.0]];
    let m = plane::onto(&to).unwrap();
    for (a, b) in plane::corners(&m).into_iter().zip(to) {
        assert!((a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-9);
    }
    let back = plane::mul(&m, &plane::undo(&m).unwrap());
    assert!((0..9).all(|i| (back[i / 3][i % 3] - if i / 3 == i % 3 { 1.0 } else { 0.0 }).abs() < 1e-9));
    assert!(plane::onto(&[[1.0, 1.0]; 4]).is_none(), "a point is no surface");
}

#[test]
fn an_upright_picture_keeps_it_in_view() {
    let (mut p, id) = film();
    (p.w, p.h) = (1080, 1920);
    // it walks through the picture with a sway, stands for two seconds, and jumps back a little
    let walk = |n: usize| match n {
        0..75 => -0.35 + n as f32 * 0.007,
        75..125 => 0.175,
        _ => 0.1,
    };
    let sway = |n: usize| (n as f32 * 0.9).sin() * 0.012;
    let spots = (0..200).map(|n| Sight { at: square([walk(n) + sway(n), 0.1], 0.04, 0.1), sure: 1.0 }).collect();
    p.trace_mut(90).unwrap().trail = Arc::new(Trail { spots, ..trail() });
    let c = p.clip_mut(id).unwrap();
    // covers the canvas: 16:9 as high as 9:16
    let k = (16.0f32 / 9.0).powi(2);
    c.anim(Param::Scale).v = k;
    c.aim = Some(Aim { to: 90, calm: 0.5 });
    let view = 1.0 / k;
    let at = |p: &Project, t: i64| {
        let c = p.clip(id).unwrap();
        let now = p.live(c, t as f64, &|_, _| None);
        (now.get(Param::X, t as f64), now.get(Param::Y, t as f64))
    };
    let mid = |p: &Project, t: i64| -at(p, t).0 * view;
    for t in 0..200 {
        // no edge of the picture is seen, and the thing is well inside
        assert!(mid(&p, t).abs() <= 0.5 - view / 2.0 + 1e-5, "frame {t}: {}", mid(&p, t));
        assert_eq!(at(&p, t).1, 0.0);
        let inside = (walk(t as usize) + sway(t as usize) - mid(&p, t)).abs() / view;
        assert!(inside < 0.4, "frame {t}: {inside}");
    }
    // the sway is not in it: no step is far from the one before
    let step = |t: i64| mid(&p, t + 1) - mid(&p, t);
    let jerk = (0..198).map(|t| (step(t + 1) - step(t)).abs()).fold(0.0, f32::max);
    let own = (0..198).map(|t| (sway(t + 2) - 2.0 * sway(t + 1) + sway(t)).abs()).fold(0.0, f32::max);
    assert!(jerk < own / 20.0, "{jerk} {own}");
    // it stands still with it
    assert!((90..110).all(|t| step(t).abs() < 5e-4), "{:?}", (90..110).map(step).collect::<Vec<_>>());

    // the place of the clip is where the thing goes: a quarter to the left
    let was = mid(&p, 60);
    p.clip_mut(id).unwrap().anim(Param::X).v = -0.25;
    assert!((mid(&p, 60) - was - 0.25 * view).abs() < 1e-4);
    p.clip_mut(id).unwrap().anim(Param::X).v = 0.0;
    p.clip_mut(id).unwrap().flip(false);
    assert!((mid(&p, 60) + was).abs() < 1e-5, "mirrored");
    p.clip_mut(id).unwrap().flip(false);

    // stretched it shows less of its width, and still no edge
    p.clip_mut(id).unwrap().anim(Param::Width).v = 1.5;
    let slim = view / 1.5;
    let mid = |p: &Project, t: i64| -at(p, t).0 * slim;
    for t in 0..200 {
        assert!(mid(&p, t).abs() <= 0.5 - slim / 2.0 + 1e-5, "frame {t}: {}", mid(&p, t));
        let inside = (walk(t as usize) + sway(t as usize) - mid(&p, t)).abs() / slim;
        assert!(inside < 0.45, "frame {t}: {inside}");
    }
    p.clip_mut(id).unwrap().params.remove(&Param::Width);
    let mid = |p: &Project, t: i64| -at(p, t).0 * view;

    // smaller than the canvas there is nothing to choose
    p.clip_mut(id).unwrap().anim(Param::Scale).v = 1.0;
    assert_eq!(at(&p, 60), (0.0, 0.0));
    p.clip_mut(id).unwrap().anim(Param::Scale).v = k;
    let before = p.clone();
    p.media[0].traces.clear();
    p.tidy_sticks(&before, 60);
    assert!(p.clip(id).unwrap().aim.is_none() && (mid(&p, 60) - was).abs() < 1e-5, "it stays where it was");
}

#[test]
fn another_canvas_leaves_masks_on_the_picture_as_they_are() {
    let (mut p, id) = film();
    let c = p.clip_mut(id).unwrap();
    c.add_effect(EffectKind::find("hide").unwrap());
    c.add_mask(0, Form::Ellipse, [1.7, 1.0]);
    let first = p.clone();
    let part = |p: &Project| {
        let c = p.clip(id).unwrap();
        let high = p.picture_size(c)[1];
        let of = |key: &str| c.get(c.effects[0].slot(key, 0).unwrap(), 0.0) / high;
        [of("width"), of("strength"), of("soft") * high, c.masks[0].get("width", 0, 0.0) / high, c.masks[0].get("centre", 0, 0.0)]
    };
    let was = part(&p);
    p.set_canvas((1080, 1920));
    assert!((p.picture_size(p.clip(id).unwrap())[1] - 81.0 / 256.0).abs() < 1e-5);
    part(&p).into_iter().zip(was).for_each(|(a, b)| assert!((a - b).abs() < 1e-5, "{a} {b}"));
    // twice as sharp is no other shape
    let same = p.clone();
    p.set_canvas((2160, 3840));
    assert_eq!(p.tracks, same.tracks);
    p.set_canvas((1920, 1080));
    part(&p).into_iter().zip(part(&first)).for_each(|(a, b)| assert!((a - b).abs() < 1e-5));
}
