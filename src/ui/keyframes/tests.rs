use super::ops::*;
use crate::model::*;

/// one text clip from frame 100 to 300, with these keys on X
fn project(keys: &[(i64, f32)]) -> (Project, Sel) {
    let mut p = Project::default();
    let mut c = Clip::new(7, Kind::Text(TextStyle::default()), 100, 200);
    c.anim(Param::X).keys = keys.iter().map(|&(t, v)| Key { t, v, ease: Ease::Linear }).collect();
    p.tracks[0].clips.push(c);
    (p, keys.iter().map(|k| (7, Param::X, k.0)).collect())
}
fn keys(p: &Project) -> Vec<(i64, f32)> {
    p.clip(7).unwrap().params[&Param::X].keys.iter().map(|k| (k.t, k.v)).collect()
}
fn pick(t: &[i64]) -> Sel {
    t.iter().map(|t| (7, Param::X, *t)).collect()
}

#[test]
fn moving_replaces_what_it_lands_on() {
    let (mut p, _) = project(&[(0, 0.0), (10, 0.1), (20, 0.2)]);
    let sel = shift(&mut p, &pick(&[0]), false, 20, 0.0);
    assert_eq!((keys(&p), sel.clone()), (vec![(10, 0.1), (20, 0.0)], pick(&[20])));
    let sel = shift(&mut p, &sel, true, -20, 50.0);
    assert_eq!((keys(&p), sel), (vec![(0, 0.5), (10, 0.1), (20, 0.0)], pick(&[0])));
}

#[test]
fn locked_tracks_stay() {
    let (mut p, sel) = project(&[(0, 0.0), (10, 0.1)]);
    p.tracks[0].lock = true;
    let old = p.clone();
    delete(&mut p, &sel);
    paste(&mut p, &[7], &copy(&old, &[7], &sel), 150);
    assert_eq!(p, old);
}

#[test]
fn stretching_keeps_every_key() {
    let (mut p, sel) = project(&[(0, 0.0), (10, 0.1), (20, 0.2)]);
    let sel = stretch(&mut p, &sel, false, 140);
    assert_eq!(keys(&p), [(0, 0.0), (20, 0.1), (40, 0.2)]);
    let sel = stretch(&mut p, &sel, true, 120);
    assert_eq!(keys(&p), [(20, 0.0), (30, 0.1), (40, 0.2)]);
    // past the other edge: as short as it gets
    stretch(&mut p, &sel, true, 900);
    assert_eq!(keys(&p), [(38, 0.0), (39, 0.1), (40, 0.2)]);
    let (mut p, sel) = project(&[(0, 0.0), (1, 0.1), (2, 0.2), (90, 0.3)]);
    stretch(&mut p, &sel, false, 104);
    assert_eq!(keys(&p), [(0, 0.0), (1, 0.1), (2, 0.2), (4, 0.3)]);
    let (mut p, sel) = project(&[(0, 0.0), (88, 0.1), (89, 0.2), (90, 0.3)]);
    stretch(&mut p, &sel, false, 103);
    assert_eq!(keys(&p), [(0, 0.0), (1, 0.1), (2, 0.2), (3, 0.3)]);
}

#[test]
fn reversing_plays_the_same_curve_backwards() {
    let (mut p, sel) = project(&[(0, 0.0), (30, 1.0), (40, 0.2)]);
    let a = p.clip_mut(7).unwrap().anim(Param::X);
    a.keys[0].ease = Ease::In;
    a.keys[1].ease = Ease::Bezier(0.2, 0.0, 0.4, 1.3);
    let old = a.clone();
    let sel = reverse(&mut p, &sel);
    let new = p.clip(7).unwrap().params[&Param::X].clone();
    for t in 0..=40 {
        assert!((new.at(t as f64) - old.at(40.0 - t as f64)).abs() < 1e-3, "frame {t}");
    }
    reverse(&mut p, &sel);
    assert_eq!(p.clip(7).unwrap().params[&Param::X].keys[0].ease, Ease::In);
}

#[test]
fn paste_goes_to_the_playhead_of_another_clip() {
    let (mut p, sel) = project(&[(5, 0.0), (15, 0.1)]);
    let from = copy(&p, &[7], &sel);
    p.tracks[0].clips.push(Clip::new(8, Kind::Text(TextStyle::default()), 300, 50));
    let new = paste(&mut p, &[8], &from, 320);
    assert_eq!(new, [(8, Param::X, 20), (8, Param::X, 30)].into());
    // two clips get the same keys on the same frames of the timeline
    paste(&mut p, &[7, 8], &from, 300);
    assert_eq!(keys(&p), [(5, 0.0), (15, 0.1), (200, 0.0), (210, 0.1)]);
    assert_eq!(p.clip(8).unwrap().params[&Param::X].keys.len(), 4);
}

#[test]
fn align_and_delete() {
    let (mut p, sel) = project(&[(5, 0.3), (15, 0.1)]);
    let sel = align(&mut p, &sel, 100);
    assert_eq!(keys(&p), [(0, 0.3), (10, 0.1)]);
    delete(&mut p, &sel);
    let a = &p.clip(7).unwrap().params[&Param::X];
    assert_eq!((a.keys.len(), a.v), (0, 0.1));
}

#[test]
fn snapping_takes_the_closest() {
    assert_eq!(snap(10.4, [3, 12, 9].into_iter(), 2.0), Some(9));
    assert_eq!(snap(10.4, [3, 14].into_iter(), 2.0), None);
}

#[test]
fn bezier_stands_in_for_plain_eases() {
    for e in [Ease::Linear, Ease::In, Ease::Out, Ease::InOut, Ease::Curve(Curve::Quad, Dir::In)] {
        let [a, b, c, d] = as_bezier(e);
        for i in 0..=20 {
            let x = i as f32 / 20.0;
            assert!((Ease::Bezier(a, b, c, d).at(x) - e.at(x)).abs() < 2e-3, "{e:?} at {x}");
        }
    }
}

#[test]
fn handles_in_line_stay_in_line() {
    let (mut p, _) = project(&[(0, 0.0), (10, 1.0), (30, 3.0)]);
    let a = p.clip_mut(7).unwrap().anim(Param::X);
    // the first drag turns the ease into a Bezier and leaves the other side alone
    bend(a, 1, true, 15.0, 1.5, false);
    assert!(matches!(a.keys[1].ease, Ease::Bezier(..)));
    assert_eq!(a.keys[0].ease, Ease::Linear);
    bend(a, 1, false, 5.0, 0.5, false);
    bend(a, 1, true, 20.0, 1.0, false);
    let (t, v) = handle(a, 1, false).unwrap();
    assert!((t - 5.0).abs() < 1e-3 && (v - 1.0).abs() < 1e-3, "{t} {v}");
    bend(a, 1, true, 20.0, 3.0, true);
    assert!((handle(a, 1, false).unwrap().1 - 1.0).abs() < 1e-3);
}

#[test]
fn echoes_are_where_the_keys_come_around() {
    let mut a = Anim { keys: [0, 3, 10].map(|t| Key { t, v: t as f32, ease: Ease::Linear }).to_vec(), ..Default::default() };
    assert!(echoes(&a, 0, 100).is_empty());
    a.after = After::Times(2);
    assert_eq!(echoes(&a, 0, 100), [13, 20]);
    a.after = After::PingPong;
    assert_eq!(echoes(&a, 0, 30), [17, 20, 23, 30]);
}

#[test]
fn numbers_on_the_ruler() {
    assert_eq!(ruler_step(4.0, 30, 54.0), 15);
    assert_eq!(ruler_step(0.5, 30, 54.0), 150);
    assert_eq!(value_step(3.0), 5.0);
    assert_eq!([frame_name(-5, 30), frame_name(60, 30)], ["-5f", "2s"]);
}

#[test]
fn the_view_follows_the_playhead() {
    assert_eq!(page(100.0, 50.0, 120.0, 400.0), 100.0, "in view");
    assert_eq!(page(100.0, 50.0, 151.0, 400.0), 146.0, "ran out on the right");
    assert_eq!(page(100.0, 50.0, 90.0, 400.0), 45.0, "and on the left");
    assert_eq!(page(100.0, 50.0, 500.0, 400.0), 100.0, "not on this clip");
}
