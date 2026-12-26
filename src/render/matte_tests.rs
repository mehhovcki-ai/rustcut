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
    std::fs::remove_dir_all(d).unwrap();
}
