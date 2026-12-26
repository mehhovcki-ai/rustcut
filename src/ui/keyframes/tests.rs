use super::ops::*;
use crate::model::*;

/// one text clip from frame 100 to 300, with these keys on X
fn project(keys: &[(i64, f32)]) -> (Project, Sel) {
    let mut p = Project::default();
    let mut c = Clip::new(7, Kind::Text(TextStyle::default()), 100, 200);
    c.anim(Param::X).keys = keys.iter().map(|&(t, v)| Key { t, v, ease: Ease::Linear }).collect();
    p.tracks[0].clips.push(c);
    (p, keys.iter().map(|k| (7, Param::X.into(), k.0)).collect())
}
fn keys(p: &Project) -> Vec<(i64, f32)> {
    p.clip(7).unwrap().params[&Param::X].keys.iter().map(|k| (k.t, k.v)).collect()
}
fn pick(t: &[i64]) -> Sel {
    t.iter().map(|t| (7, Param::X.into(), *t)).collect()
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
fn keys_of_several_clips_one_after_the_other() {
    let (mut p, mut sel) = project(&[(10, 0.0), (20, 0.1)]);
    for (id, x) in [(8, -0.5), (9, 0.6)] {
        let t = p.add_track(TrackKind::Video);
        let mut c = Clip { id, ..p.clip(7).unwrap().clone() };
        c.anim(Param::X).keys.iter_mut().for_each(|k| k.v += x);
        p.tracks[t].clips.push(c);
        sel.extend([10, 20].map(|t| (id, Slot::from(Param::X), t)));
    }
    let first = |p: &Project| [8, 7, 9].map(|id| p.clip(id).unwrap().params[&Param::X].keys[0].t);
    let sel = stagger(&mut p, &sel, 4, Order::Left);
    assert_eq!((first(&p), sel.len()), ([10, 14, 18], 6));
    // another number starts over
    let sel = stagger(&mut p, &sel, 2, Order::Right);
    assert_eq!(first(&p), [14, 12, 10]);
    stagger(&mut p, &sel, 0, Order::Left);
    assert_eq!(first(&p), [10, 10, 10]);
}

#[test]
fn locked_tracks_stay() {
    let (mut p, sel) = project(&[(0, 0.0), (10, 0.1)]);
    p.tracks[0].lock = true;
    let old = p.clone();
    delete(&mut p, &sel);
    paste(&mut p, &[7], &copy(&old, &[7], &sel), 150, false);
    paste(&mut p, &[7], &copy(&old, &[7], &sel), 150, true);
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
    let new = paste(&mut p, &[8], &from, 320, false);
    assert_eq!(new, [(8, Param::X.into(), 20), (8, Param::X.into(), 30)].into());
    // two clips get the same keys on the same frames of the timeline
    paste(&mut p, &[7, 8], &from, 300, false);
    assert_eq!(keys(&p), [(5, 0.0), (15, 0.1), (200, 0.0), (210, 0.1)]);
    assert_eq!(p.clip(8).unwrap().params[&Param::X].keys.len(), 4);
}

#[test]
fn paste_adds_to_the_existing_curve_and_does_not_change_other_params() {
    let (mut p, sel) = project(&[(0, 0.25), (10, -0.125), (20, 2.0)]);
    let from = copy(&p, &[7], &sel);
    p.media.push(Media { id: 20, dur: 30.0, video: true, w: 160, h: 90, ..Default::default() });
    let mut c = Clip::new(8, Kind::Media(20), 300, 100);
    c.anim(Param::X).keys = [0, 40].map(|t| Key { t, v: t as f32 / 40.0, ease: Ease::Linear }).into();
    p.tracks[0].clips.push(c);
    let added = paste(&mut p, &[8], &from, 310, true);
    assert_eq!(added.len(), 3);
    let c = p.clip_mut(8).unwrap();
    assert_eq!([0, 10, 20, 30, 40].map(|t| c.get(Param::X, t as f64)), [0.0, 0.5, 0.375, 2.0, 1.0]);
    assert_eq!(c.params.len(), 1);
    c.turn_around();
    assert!(c.reverse);
    paste(&mut p, &[8], &from, 310, false);
    let c = p.clip_mut(8).unwrap();
    assert_eq!([10, 20, 30].map(|t| c.get(Param::X, t as f64)), [0.25, -0.125, 2.0]);
    assert_eq!(c.params.len(), 1);
}

#[test]
fn reverse_works_after_removing_the_last_source_time_key() {
    let mut c = Clip::new(1, Kind::Media(7), 0, 100);
    let s = Slot::Clip(Param::Time);
    key(&mut c, s, 0, true);
    key(&mut c, s, 0, false);
    assert!(!c.remapped());
    c.turn_around();
    assert!(c.reverse);
    c.turn_around();
    assert!(!c.reverse);
}

#[test]
fn visualiser_colours_copy_as_one_and_stay_on_visualisers() {
    let (mut p, _) = project(&[]);
    let mut c = Clip::new(8, Kind::Visual(Visual::default()), 300, 50);
    let colour = Slot::Clip(Param::VisualTopR);
    watch(&mut c, colour, 0);
    for (s, v) in colour.parts().into_iter().zip([0.0, 0.25, 0.5, 0.75]) {
        put(&mut c, s, 10, v);
    }
    p.tracks[0].clips.extend([c, Clip::new(9, Kind::Visual(Visual::default()), 350, 50)]);
    let copied = copy(&p, &[8], &[(8, colour, 0), (8, colour, 10)].into());
    assert_eq!(copied.len(), 8);
    let before = p.clip(7).unwrap().clone();
    let keys = paste(&mut p, &[7, 9], &copied, 355, false);
    assert_eq!(keys, [(9, colour, 5), (9, colour, 15)].into());
    assert_eq!(p.clip(7), Some(&before));
    let c = p.clip(9).unwrap();
    assert_eq!(Visual::default().at(c, 15.0).color2, [0, 64, 128, 191]);
    assert_eq!(c.params.len(), 4);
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

#[test]
fn effects_and_colours_are_values_like_any_other() {
    let mut p = Project::default();
    let mut c = Clip::new(7, Kind::Text(TextStyle::default()), 100, 200);
    let glow = c.add_effect(EffectKind::find("glow").unwrap());
    let shadow = c.add_effect(EffectKind::find("shadow").unwrap());
    let tint = c.effect(glow).unwrap().slot("tint", 0).unwrap();
    let mut d = Clip { id: 8, start: 300, effects: vec![], ..c.clone() };
    // the same effects in another order
    let (b, a) = (d.add_effect(EffectKind::find("shadow").unwrap()), d.add_effect(EffectKind::find("glow").unwrap()));
    assert_eq!((shadow, b, a), (2, 1, 2));
    p.tracks[0].clips = vec![c, d];
    assert!(values(&p, 7).contains(&tint) && values(&p, 7).contains(&Slot::Clip(Param::TextR)));

    let c = p.clip_mut(7).unwrap();
    watch(c, tint, 10);
    put(c, tint, 20, 0.0);
    key(c, tint, 20, true);
    let frames = |p: &Project, id: Id, s: Slot| -> Vec<Vec<i64>> {
        s.parts().iter().map(|s| p.clip(id).unwrap().anim_at(*s).map_or(vec![], |a| a.keys.iter().map(|k| k.t).collect())).collect()
    };
    assert_eq!(frames(&p, 7, tint), vec![vec![10, 20]; 4], "all four numbers of a colour");
    let sel: Sel = [(7, tint, 10), (7, tint, 20)].into();
    let sel = shift(&mut p, &sel, false, 5, 0.0);
    assert_eq!((frames(&p, 7, tint), sel.len()), (vec![vec![15, 25]; 4], 2));

    let from = copy(&p, &[7], &sel);
    let new = paste(&mut p, &[8], &from, 310, false);
    let there = p.clip(8).unwrap().effect(a).unwrap().slot("tint", 0).unwrap();
    assert_eq!(new, [(8, there, 10), (8, there, 20)].into());
    assert_eq!(frames(&p, 8, there), vec![vec![10, 20]; 4]);
    delete(&mut p, &new);
    assert_eq!(frames(&p, 8, there), vec![Vec::<i64>::new(); 4]);
}
