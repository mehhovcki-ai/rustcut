use super::*;
use crate::export::tests::put;
use crate::media::tests::{dir, make};
use crate::model::*;

#[test]
fn one_track_cuts_another() {
    let d = dir("matte");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let picture = |name: &str, source: &str| {
        let f = d.join(name);
        make(&["-f", "lavfi", "-i", source, "-frames:v", "1", "-pix_fmt", "rgb24"], &f);
        f
    };
    let red = picture("red.png", "color=red:s=512x288");
    let blue = picture("blue.png", "color=blue:s=512x288");
    // from black on the left to white on the right, one step every two pixels
    let ramp = picture("ramp.png", "color=black:s=512x288,format=rgb24,geq=r='trunc(X/2)':g='trunc(X/2)':b='trunc(X/2)'");
    // blue below, the red one that is cut, and the one that cuts it on top
    let mut p = Project { w: 512, h: 288, magnetic: false, ..Default::default() };
    p.tracks.clear();
    (0..3).for_each(|_| _ = p.add_track(TrackKind::Video));
    put(&mut p, 0, &blue, 0, 60, 0);
    let cut = put(&mut p, 1, &red, 0, 60, 0);
    let by = put(&mut p, 2, &ramp, 10, 30, 0);
    p.clip_mut(by).unwrap().anim(Param::Scale).v = 0.5;
    let track = p.track_id(2);
    let set = |p: &Project, luma: bool, invert: bool| {
        let mut p = p.clone();
        p.clip_mut(cut).unwrap().matte = Some(Matte { track, luma, invert });
        p
    };
    let mut shot = |p: &Project, f: i64| {
        assert!(r.draw(p, f, (512, 288), true));
        let px = r.grab(false).read(&gpu).unwrap();
        move |x: usize, y: usize| [0, 1, 2].map(|i| px[(y * 512 + x) * 4 + i])
    };
    let near = |a: [u8; 3], red: i32, what: &str| {
        // never the grey of the one that cuts
        let want = [red, 0, 255 - red];
        assert!(a.iter().zip(want).all(|(a, b)| (*a as i32 - b).abs() <= 2), "{what}: {a:?} is not {want:?}");
    };
    // the one that cuts is half as large, so it covers 128 to 384 and 72 to 216
    let s = shot(&set(&p, false, false), 20);
    for (x, y, red) in [(126, 144, 0), (130, 144, 255), (381, 74, 255), (386, 144, 0), (256, 70, 0)] {
        near(s(x, y), red, "shape");
    }
    let s = shot(&set(&p, false, true), 20);
    near(s(126, 144), 255, "shape inside out");
    near(s(256, 144), 0, "shape inside out");
    let s = shot(&set(&p, true, false), 20);
    for x in [140, 200, 256, 300, 370] {
        near(s(x, 144), x as i32 - 128, "brightness");
    }
    near(s(60, 144), 0, "nothing is as dark as black");

    // where nothing cuts nothing is seen, and a track that is gone is no reason to vanish
    near(shot(&set(&p, false, false), 5)(256, 144), 0, "before it begins");
    near(shot(&set(&p, false, true), 5)(256, 144), 255, "before it begins, inside out");
    let mut q = set(&p, false, false);
    q.tracks.remove(2);
    near(shot(&q, 20)(10, 10), 255, "without the track");
    // it works from a hidden track, and after a cut and another order of the tracks
    let mut q = set(&p, true, false);
    q.tracks[2].hide = true;
    q.split(by, 20).unwrap();
    q.split(cut, 25).unwrap();
    let last = q.tracks.remove(2);
    q.tracks.insert(0, last);
    let s = shot(&q, 30);
    [140, 256, 370].iter().for_each(|x| near(s(*x, 144), *x as i32 - 128, "hidden, cut and moved"));
    // half as much is half seen
    let mut q = set(&p, false, false);
    q.clip_mut(cut).unwrap().anim(Param::Opacity).v = 0.5;
    near(shot(&q, 20)(256, 144), 128, "half");

    // a mask on the one that cuts, and that one cut by a third: only the upper left quarter is left
    let mut q = set(&p, false, false);
    q.clip_mut(by).unwrap().add_mask(0, Form::Half, [16.0 / 9.0, 1.0]);
    q.add_track(TrackKind::Video);
    let third = put(&mut q, 3, &blue, 0, 60, 0);
    q.clip_mut(third).unwrap().anim(Param::CropB).v = 0.5;
    let upper = q.track_id(3);
    q.clip_mut(by).unwrap().matte = Some(Matte { track: upper, luma: false, invert: false });
    let s = shot(&q, 20);
    for (x, y, red) in [(200, 100, 255), (300, 100, 0), (200, 180, 0), (300, 180, 0)] {
        near(s(x, y), red, "one after the other");
    }
    // two that cut each other do not take the picture away and do not go around forever
    let own = q.track_id(1);
    q.clip_mut(third).unwrap().matte = Some(Matte { track: own, luma: false, invert: false });
    near(shot(&q, 20)(200, 100), 255, "in a circle");
    // an adjustment layer that is cut works only there
    let mut q = p.clone();
    q.tracks[1].clips.clear();
    let id = q.id();
    let mut c = Clip::new(id, Kind::Adjust, 0, 60);
    let e = c.add_effect(EffectKind::find("vignette").unwrap());
    for (key, v) in [("amount", 1.0), ("size", 0.0), ("soft", 0.0)] {
        let slot = c.effect(e).unwrap().slot(key, 0).unwrap();
        c.anim_mut(slot).unwrap().v = v;
    }
    let slot = c.effect(e).unwrap().slot("colour", 0).unwrap();
    c.anim_mut(slot).unwrap().v = 1.0;
    c.matte = Some(Matte { track, luma: false, invert: false });
    q.tracks[1].clips.push(c);
    let s = shot(&q, 20);
    assert!(s(140, 80)[0] > 200 && s(100, 60)[0] < 3, "{:?} {:?}", s(140, 80), s(100, 60));
    crate::media::tests::clear(&d);
}

#[test]
fn a_matte_cuts_before_the_transition() {
    let d = dir("matteturn");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let picture = |name: &str| {
        let f = d.join(format!("{name}.png"));
        make(&["-f", "lavfi", "-i", &format!("color={name}:s=512x288"), "-frames:v", "1", "-pix_fmt", "rgb24"], &f);
        f
    };
    let [red, lime, blue, white] = ["red", "lime", "blue", "white"].map(picture);
    let mut p = Project { w: 512, h: 288, magnetic: false, ..Default::default() };
    p.tracks.clear();
    (0..4).for_each(|_| _ = p.add_track(TrackKind::Video));
    put(&mut p, 0, &blue, 0, 60, 0);
    let (a, b) = (put(&mut p, 1, &red, 0, 30, 0), put(&mut p, 1, &lime, 30, 30, 0));
    // one track covers the left quarter in the middle, another one the right
    let sides = [(2, -0.25), (3, 0.25)].map(|(t, x)| {
        let id = put(&mut p, t, &white, 0, 60, 0);
        let c = p.clip_mut(id).unwrap();
        (c.anim(Param::Scale).v, c.anim(Param::X).v) = (0.5, x);
        Some(Matte { track: p.track_id(t), luma: false, invert: false })
    });
    let mut shot = |p: &Project, f: i64| {
        assert!(r.draw(p, f, (512, 288), true));
        let px = r.grab(false).read(&gpu).unwrap();
        // left, right, and above both
        [(128, 144), (384, 144), (256, 20)].map(|(x, y)| [0, 1, 2].map(|i| px[(y * 512 + x) * 4 + i]))
    };
    let near = |got: [[u8; 3]; 3], want: [[i32; 3]; 3], what: &str| {
        let off = got.iter().flatten().zip(want.iter().flatten()).map(|(a, b)| (*a as i32 - b).abs()).max().unwrap();
        assert!(off <= 3, "{what}: {got:?} is not {want:?}");
    };
    const BLUE: [i32; 3] = [0, 0, 255];
    p.clip_mut(a).unwrap().matte = sides[0];
    p.clip_mut(b).unwrap().matte = sides[1];
    // half way through, each clip is still only on its own side
    let dissolve = Some(Trans { sits: Sits::After, ..Trans::new("to_dissolve", 11) });
    p.clip_mut(b).unwrap().trans = dissolve.clone();
    near(shot(&p, 20), [[255, 0, 0], BLUE, BLUE], "before it");
    near(shot(&p, 35), [[127, 0, 128], [0, 127, 128], BLUE], "half way");
    near(shot(&p, 45), [BLUE, [0, 255, 0], BLUE], "after it");
    // Pushed to the right by half a canvas, what was cut out moves along instead of staying where the matte is.
    let mut push = Trans { sits: Sits::After, ..Trans::new("to_push", 11) };
    push.look.values.insert("way".into(), vec![Anim { v: 1.0, ..Default::default() }]);
    p.clip_mut(b).unwrap().trans = Some(push);
    near(shot(&p, 35), [[0, 255, 0], [255, 0, 0], BLUE], "pushed half way");

    // The track that cuts goes from the left to the right by itself, and cuts two clips at once.
    p.tracks[3].clips.clear();
    p.tracks[1].clips.truncate(1);
    let c = p.clip_mut(a).unwrap();
    (c.len, c.trans) = (60, None);
    let mut second = Clip { id: 999, blend: Blend::Add, ..p.clip(a).unwrap().clone() };
    second.kind = p.tracks[0].clips[0].kind.clone();
    p.tracks[3].clips = vec![second];
    p.tracks[2].clips[0].len = 30;
    p.clip_mut(a).unwrap().matte = sides[0];
    let mut right = Clip { id: 998, start: 30, trans: dissolve, ..p.tracks[2].clips[0].clone() };
    right.anim(Param::X).v = 0.25;
    p.tracks[2].clips.push(right);
    p.tracks[0].clips.clear();
    near(shot(&p, 20), [[255, 0, 255], [0; 3], [0; 3]], "the left one cuts");
    near(shot(&p, 35), [[127, 0, 127], [127, 0, 127], [0; 3]], "both cut half");
    near(shot(&p, 50), [[0; 3], [255, 0, 255], [0; 3]], "the right one cuts");
    crate::media::tests::clear(&d);
}

/// Letters with a video in them: they are longer than the video, and must not be seen as letters before and after it.
#[test]
fn what_cuts_is_never_seen_itself() {
    let d = dir("mattehide");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let [red, white, lime] = ["red", "white", "lime"].map(|name| {
        let f = d.join(format!("{name}.png"));
        make(&["-f", "lavfi", "-i", &format!("color={name}:s=512x288"), "-frames:v", "1", "-pix_fmt", "rgb24"], &f);
        f
    });
    let mut p = Project { w: 512, h: 288, magnetic: false, ..Default::default() };
    p.tracks.clear();
    (0..2).for_each(|_| _ = p.add_track(TrackKind::Video));
    let cut = put(&mut p, 0, &red, 20, 20, 0);
    put(&mut p, 1, &white, 0, 60, 0);
    let other = put(&mut p, 1, &lime, 60, 30, 0);
    let track = p.track_id(1);
    p.clip_mut(cut).unwrap().matte = Some(Matte { track, luma: false, invert: false });
    let mut shot = |p: &Project, f: i64| {
        assert!(r.draw(p, f, (512, 288), true));
        let px = r.grab(false).read(&gpu).unwrap();
        [0, 1, 2].map(|i| px[(144 * 512 + 256) * 4 + i] as i32)
    };
    let near =
        |a: [i32; 3], b: [i32; 3], what: &str| assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 3), "{what}: {a:?} is not {b:?}");
    const NOTHING: [i32; 3] = [0; 3];
    for (f, want) in [(5, NOTHING), (30, [255, 0, 0]), (50, NOTHING), (70, [0, 255, 0])] {
        near(shot(&p, f), want, &format!("frame {f}"));
    }
    // the other title fades in alone, not out of the one that cuts
    p.clip_mut(other).unwrap().trans = Some(Trans { sits: Sits::After, ..Trans::new("to_dissolve", 11) });
    near(shot(&p, 65), [0, 127, 0], "half way into the other one");
    // a track with a closed eye still cuts, and shows nothing at all
    p.tracks[1].hide = true;
    near(shot(&p, 30), [255, 0, 0], "cut by a hidden track");
    near(shot(&p, 80), NOTHING, "a hidden track");
    p.tracks[1].hide = false;
    // cut in two, the piece that has nothing below it is still no picture
    let white = p.tracks[1].clips[0].id;
    let mut q = p.clone();
    q.split(white, 45).unwrap();
    near(shot(&q, 50), NOTHING, "the second piece");
    near(shot(&q, 30), [255, 0, 0], "the first piece");
    // with nothing left to cut it is a picture again
    p.clip_mut(cut).unwrap().off = true;
    near(shot(&p, 5), [255; 3], "the clip it cut is switched off");
    crate::media::tests::clear(&d);
}

#[test]
fn a_faded_clip_stays_dark_under_a_transition() {
    let d = dir("fadedark");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let f = d.join("white.png");
    make(&["-f", "lavfi", "-i", "color=white:s=64x36", "-frames:v", "1", "-pix_fmt", "rgb24"], &f);
    let mut p = Project { w: 64, h: 36, ..Default::default() };
    let old = put(&mut p, 0, &f, 0, 40, 0);
    let new = put(&mut p, 0, &f, 40, 40, 0);
    p.clip_mut(old).unwrap().fade_out = 20;
    p.clip_mut(new).unwrap().trans = Some(Trans { sits: Sits::After, ..Trans::new("to_dissolve", 20) });
    let light = [30, 39, 40, 41, 50, 60].map(|f| {
        assert!(r.draw(&p, f, (64, 36), true));
        r.grab(false).read(&gpu).unwrap()[(18 * 64 + 32) * 4]
    });
    assert!(light[1] < 12 && light[2] < 20, "it does not flash up at the cut: {light:?}");
    assert!(light[2] < light[3] && light[3] < light[4] && light[5] == 255, "only the new one gets brighter: {light:?}");
    crate::media::tests::clear(&d);
}
