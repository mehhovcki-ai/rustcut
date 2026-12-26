//! Project files from strangers: every number and every name in a project that uses everything, one after the other with
//! something else in its place.
use super::*;
use serde_json::{Value as Json, json};

/// a project with at least one of everything
pub fn full() -> Project {
    let mut p = fuzz::start();
    let fps = p.fps;
    let media: Vec<Id> = p.media.iter().map(|m| m.id).collect();
    let song = p.media.last_mut().unwrap();
    (song.beats, song.parts) = (Beats { at: vec![0.5, 1.0, 1.5], bar: 4, first: 0 }, vec![Part { name: "p".into(), from: 1.0, to: 2.0 }]);
    let keys = |a: &mut Anim| {
        let ease = [Ease::Bezier(0.2, 0.1, 0.8, 1.0), Ease::SPRING, Ease::Steps(3)];
        a.keys = ease.into_iter().enumerate().map(|(i, ease)| Key { t: 10 * i as i64, v: 0.2 * i as f32, ease }).collect();
        a.after = After::Times(3);
    };
    let clip = |p: &mut Project, m: Id| Clip::new(p.id(), Kind::Media(m), 0, 60);
    let mut a = clip(&mut p, media[0]);
    let (e, k) = (a.add_effect(EffectKind::find("glow").unwrap()), a.add_effect(EffectKind::find("echo").unwrap()));
    a.add_mask(0, Form::Rectangle, [1.6, 1.0]);
    a.add_mask(e, Form::Path, [1.6, 1.0]);
    a.masks_mut(e).unwrap()[0].path =
        (0..3).map(|i| [0, 1, 0, 0, 0, 0].map(|v| Anim { v: (v * i) as f32, ..Default::default() })).collect();
    a.add_effect(EffectKind::find("steady").unwrap());
    let slots =
        [a.effect(e).unwrap().slots()[0], a.effect(k).unwrap().slots()[0], Param::X.into(), Param::Opacity.into(), Param::Scale.into()];
    slots.into_iter().for_each(|s| keys(a.anim_mut(s).unwrap()));
    keys(a.masks[0].anims_mut().next().unwrap());
    // a mask and an effect go with a surface in the picture
    let thing = p.id();
    let rest = [[-0.1, -0.1], [0.1, -0.1], [0.12, 0.1], [-0.1, 0.1]];
    let spots = vec![Sight { at: rest, sure: 0.9 }; 40];
    let trail = std::sync::Arc::new(Trail { fps, first: 3, spots });
    let trace = Trace { id: thing, name: "Sign".into(), flat: true, smooth: 0.3, hand: [5].into(), trail };
    p.media.iter_mut().filter(|m| m.id == media[0]).for_each(|m| m.traces.push(trace.clone()));
    let stick = Stick { to: thing, place: true, size: true, turn: true, rest };
    a.masks[0].stick = Some(stick);
    a.aim = Some(Aim { to: thing, calm: 0.5 });
    a.add_effect(EffectKind::find("hide").unwrap());
    a.effects.last_mut().unwrap().stick = Some(stick);
    let drive = |by| Drive { what: Address::Clip(Param::X), by, factor: 2.0, offset: 1.0, replace: false };
    a.set_drive(Param::X.into(), Some(drive(Source::Beat { hear: Hear::Mix, every: 2, fall: 0.3 })));
    a.set_drive(Param::Y.into(), Some(drive(Source::Sound { hear: Hear::Mix, tones: Tones::From(50.0, 200.0), smooth: 0.1 })));
    a.set_drive(Param::Rotation.into(), Some(drive(Source::Formula("value + wiggle(3, 20) + x".into()))));
    a.set_drive(slots[0], Some(drive(Source::Value(a.id, Address::Clip(Param::X)))));
    a.ramp = Some(Ramp::new(&Ramp::ready()[0].1, (0.0, 5.0), true));
    a.timing = Timing::Ends { intro: 10, outro: 5 };
    a.shutter = Some(180.0);
    (a.fade_in, a.fade_out, a.orient) = (5, 6, true);
    let moves = [(When::Loop, MotionKind::Beat), (When::In, MotionKind::Slide), (When::Out, MotionKind::Glitch)];
    moves.into_iter().for_each(|(w, k)| a.add_motion(w, Motion::new(k, fps)));
    a.add_motion(
        When::Loop,
        Motion { listen: Some(Listen { marks: Some("Kick".into()), ..Default::default() }), ..Motion::new(MotionKind::Pulse, fps) },
    );
    a.add_motion(
        When::Loop,
        Motion { listen: Some(Listen { hear: Hear::Clip(a.id), ..Default::default() }), ..Motion::new(MotionKind::Hop, fps) },
    );
    a.marks.push(Marker { t: 3, len: 2, found: true, name: "Kick".into(), ..Default::default() });
    let mut b = clip(&mut p, media[1]);
    (b.start, b.len, b.trans, b.speed, b.reverse) = (60, 6, Some(Trans::new("to_blur", 12)), 1.0, true);
    b.look_around(true);
    b.opening = Some(Opening { stand: media[3], pace: 1.5, again: true });
    let turn = b.effect(GLOBE).unwrap().slot("turn", 0).unwrap();
    keys(b.anim_mut(turn).unwrap());
    let mut n = clip(&mut p, media[2]);
    (n.start, n.freeze) = (66, true);
    let main = p.of_kind(TrackKind::Video)[0];
    let (lead, last) = (a.id, b.id);
    p.tracks[main].clips = vec![a, b, n];
    let mut t = Clip::new(p.id(), Kind::Text(TextStyle { outline: 3.0, back: Some([9; 4]), ..Default::default() }), 0, 90);
    t.follow = Some(Follow::all(lead));
    keys(t.anim(Param::TextSize));
    t.anim(Param::TextSize).keys.iter_mut().for_each(|k| k.v += 50.0);
    t.add_motion(When::In, Motion::new(MotionKind::LettersRise, fps));
    t.follow.as_mut().unwrap().deep = Some(std::array::from_fn(|i| (i % 5 == 0) as u8 as f32));
    t.stand(true);
    [Param::Z, Param::TurnX, Param::TurnY].into_iter().for_each(|v| keys(t.anim(v)));
    t.thicken(true);
    let thick = t.effect(BODY).unwrap().slot("thick", 0).unwrap();
    keys(t.anim_mut(thick).unwrap());
    let mut sharp = 0;
    for kind in &STAGES {
        let mut c = Clip { id: p.id(), ..Clip::stage(kind, 90) };
        let s = c.picture_slots()[0];
        keys(c.anim_mut(s).unwrap());
        c.space.as_mut().unwrap().focus = std::mem::replace(&mut sharp, t.id);
        p.place_on_top(c);
    }
    p.place_on_top(t);
    let v = Clip::new(p.id(), Kind::Visual(Visual::default()), 0, 90);
    p.place_on_top(v);
    let mut x = Clip::new(p.id(), Kind::Adjust, 0, 80);
    x.add_effect(EffectKind::find("blur").unwrap());
    x.follow = Some(Follow { size: false, turn: false, ..Follow::all(last) });
    p.place_on_top(x);
    let mut on = Clip::new(p.id(), Kind::Text(TextStyle::default()), 0, 80);
    on.follow = Some(Follow { trace: Some(thing), quad: Some(rest), fill: true, ..Follow::all(lead) });
    p.place_on_top(on);
    let track = p.of_kind(TrackKind::Video)[2];
    let track = p.track_id(track);
    p.tracks[main].clips[0].matte = Some(Matte { track, luma: true, invert: false });
    let ground = Clip { id: p.id(), ..MATERIAL_PRESETS[8].clip(p.fps, 90) };
    p.place_under(ground);
    let mut s = Clip::new(p.id(), Kind::Media(media[4]), 0, 90);
    s.params.insert(
        Param::Time,
        Anim {
            v: 0.0,
            keys: vec![Key { t: 0, v: 0.0, ease: Ease::Linear }, Key { t: 60, v: 3.0, ease: Ease::Linear }],
            after: After::Hold,
        },
    );
    p.place(TrackKind::Audio, s);
    // an arrow with a moving end, and a drawing in a compound clip that is there twice
    let mut arrow = Clip { id: p.id(), ..ShapePreset::find("Curved arrow").unwrap().clip(p.fps) };
    keys(&mut arrow.shape_mut().unwrap().outline_mut().unwrap().path[0][0]);
    p.place_on_top(arrow);
    let points = vec![[0.1, 0.1, 1.0], [0.3, 0.2, 0.5], [0.2, 0.4, 1.0]];
    let ink = |erase| std::sync::Arc::new(Ink { colour: [9; 4], width: 0.02, erase, flat: false, points: points.clone() });
    let drawing = Clip::new(p.id(), Kind::Shape(Figure { strokes: vec![ink(false), ink(true)], ..Figure::drawing() }), 0, 60);
    let inside = drawing.id;
    p.place_on_top(drawing);
    let (id, _) = p.make_compound(&[inside].into()).unwrap();
    let twice = Clip { id: p.id(), start: 60, speed: 2.0, len: 30, ..p.clip(id).unwrap().clone() };
    p.place_on_top(twice);
    let title = Clip::new(0, Kind::Text(TextStyle::default()), 0, 1);
    p.add_captions(
        "Captions",
        vec![Cue { start: 100, end: 900, text: "a".into(), said: vec![] }, Cue { start: 900, end: 1500, text: "b".into(), said: vec![] }],
        0,
        &title,
    );
    p.markers.push(Marker { t: 5, len: 3, ..Default::default() });
    (p.range, p.magnetic) = (Some((3, 40)), false);
    p.check().unwrap();
    p
}

/// the places of all numbers in it
fn numbers(j: &Json, at: String, out: &mut Vec<String>) {
    match j {
        Json::Number(_) => out.push(at),
        Json::Array(a) => a.iter().enumerate().for_each(|(i, j)| numbers(j, format!("{at}/{i}"), out)),
        Json::Object(o) => o.iter().for_each(|(k, j)| numbers(j, format!("{at}/{}", k.replace('/', "~1")), out)),
        _ => {}
    }
}

/// Every one of these files, and what is wrong with it. Those that are refused are fine.
pub fn spoiled() -> impl Iterator<Item = (String, Result<Project, String>)> {
    let whole = serde_json::to_value(full()).unwrap();
    let mut all = vec![];
    numbers(&whole, String::new(), &mut all);
    let bad = || {
        [
            json!(0),
            json!(-1),
            json!(1),
            json!(1e300),
            json!(-1e300),
            json!(1e-300),
            json!(3e38),
            json!(i64::MAX),
            json!(i64::MIN),
            json!(u64::MAX),
            json!(1u64 << 39),
            json!(4_000_000_000u32),
        ]
    };
    all.into_iter().flat_map(move |at| bad().map(|b| (at.clone(), b))).filter_map(move |(at, bad)| {
        let mut j = whole.clone();
        *j.pointer_mut(&at).unwrap() = bad.clone();
        // through text, like a real file
        let mut p: Project = serde_json::from_str(&j.to_string()).ok()?;
        let p = std::panic::catch_unwind(move || p.check().is_ok().then_some(p));
        let what = format!("{at} = {bad}");
        match p {
            Ok(p) => Some((what, Ok(p?))),
            Err(e) => Some((what, Err(format!("PANIC while it is opened: {}", said(e))))),
        }
    })
}

fn said(e: Box<dyn std::any::Any + Send>) -> String {
    e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()
}

#[test]
fn numbers_nobody_wrote() {
    let mut wrong = vec![];
    let mut n = 0;
    let all = spoiled();
    // quiet only for this thread, others run at the same time and have something to say
    let (before, me) = (std::panic::take_hook(), std::thread::current().id());
    std::panic::set_hook(Box::new(move |p| {
        if std::thread::current().id() != me {
            before(p)
        }
    }));
    for (what, p) in all {
        n += 1;
        if std::env::var_os("SLOW").is_some() {
            println!("{what}");
        }
        let p = match p {
            Ok(p) => p,
            Err(e) => {
                wrong.push(format!("{what}: {e}"));
                continue;
            }
        };
        let begin = std::time::Instant::now();
        let tried = std::panic::catch_unwind(|| -> Result<(), String> {
            let text = serde_json::to_string(&p).unwrap();
            let mut q: Project = serde_json::from_str(&text).map_err(|e| format!("saved it can not be opened: {e}"))?;
            q.check().map_err(|e| format!("saved it {e}"))?;
            if q != p {
                return Err("comes back different".into());
            }
            for t in [0, 30, 59, 63, 85] {
                for (tr, track) in q.tracks.iter().enumerate() {
                    let Some(s) = track.showing(t) else { continue };
                    let c = &track.clips[s.clip];
                    let c = q.live(c, (t - c.start) as f64, &|_, _| Some(Sounding { since: 0.1, strength: 0.7, ..Sounding::level(0.5) }));
                    c.poses((t - c.start) as f64, track.tail(s.clip), q.fps);
                    c.effects_at((t - c.start) as f64);
                    c.masks_at((t - c.start) as f64);
                    q.cuts(tr, s.clip);
                }
            }
            let ids: Vec<Id> = q.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
            for id in ids {
                let mut q = q.clone();
                let c = q.clip(id).unwrap().clone();
                q.split(id, c.start + c.len / 2);
                q.trim_start(id, c.start + 1, false);
                q.trim_end(id, c.end() - 1, false);
                q.set_speed(id, 2.0);
                step_words(&p, &q, &[id].into());
            }
            let mut q = q.clone();
            q.set_fps(Fps { num: 24, den: 1 });
            q.duration();
            q.chapters(0, 100);
            Ok(())
        });
        let long = begin.elapsed();
        let why = match tried {
            Err(e) => Some(format!("PANIC {}", said(e))),
            Ok(Err(e)) => Some(e),
            Ok(Ok(())) if long.as_secs() > 20 => Some(format!("took {long:?}")),
            _ => None,
        };
        wrong.extend(why.map(|w| format!("{what}: {w}")));
    }
    let _ = std::panic::take_hook();
    println!("{n} files, {} wrong", wrong.len());
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
