//! Compound clips have to look like the clips they were made of.
use super::tests::far;
use super::*;
use crate::export::tests::put;
use crate::media::tests::{dir, make};
use crate::model::*;
use std::collections::BTreeSet;
use std::path::Path;
use std::time::Instant;

const SIZE: (u32, u32) = (640, 360);
const LEN: i64 = 60;

struct Screen(Gpu, Renderer);

impl Screen {
    fn new() -> Screen {
        let gpu = Gpu::headless().unwrap();
        Screen(gpu.clone(), Renderer::new(gpu))
    }
    fn shot(&mut self, p: &Project, f: i64) -> Vec<u8> {
        assert!(self.1.draw(p, f, SIZE, true), "frame {f}");
        self.1.grab(false).read(&self.0).unwrap()
    }
}

/// the largest difference of two pictures, and how many values differ by more than 2
fn differ(a: &[u8], b: &[u8]) -> (u8, usize) {
    let all = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b));
    (all.clone().max().unwrap(), all.filter(|d| *d > 2).count())
}
#[track_caller]
fn same(a: &[u8], b: &[u8], what: &str) {
    let d = differ(a, b);
    // Rounded once more for every timeline. The software renderer of Windows had 4 of a million values 4 steps off.
    assert!(d.0 <= 2 || (d.0 <= 6 && d.1 < 50), "{what}: up to {} of 255, {} values off by more than 2", d.0, d.1);
}

fn moving(d: &Path, name: &str, more: &str) -> std::path::PathBuf {
    let f = d.join(name);
    let src = format!("testsrc2=s=640x360:r=30:d=3{more}");
    make(&["-f", "lavfi", "-i", &src, "-c:v", "libx264", "-qp", "10", "-g", "30", "-pix_fmt", "yuv420p"], &f);
    f
}

/// Two clips with a transition, a turned one over them, letters with an effect, a pattern, and a layer that changes all.
fn film(d: &Path) -> (Project, BTreeSet<Id>) {
    let (one, two) = (moving(d, "one.mp4", ""), moving(d, "two.mp4", ",hflip"));
    let mut p = Project { w: 640, h: 360, magnetic: false, ..Default::default() };
    put(&mut p, 0, &one, 0, 30, 5);
    let b = put(&mut p, 0, &two, 30, LEN - 30, 20);
    p.clip_mut(b).unwrap().trans = Some(Trans::new("to_wipe", 10));
    let mut on_top = |c: Clip| {
        let id = p.id();
        p.place_on_top(Clip { id, ..c });
        id
    };
    let mut c = Clip::new(0, Kind::Text(TextStyle { text: "Inside".into(), size: 200.0, ..Default::default() }), 0, LEN);
    c.add_effect(EffectKind::find("shadow").unwrap());
    c.anim(Param::Opacity).v = 0.6;
    c.anim(Param::X).keys = vec![Key { t: 0, v: -0.2, ease: Ease::Linear }, Key { t: LEN, v: 0.2, ease: Ease::Linear }];
    on_top(c);
    let layer = on_top(Clip::new(0, Kind::Adjust, 10, LEN - 20));
    // one with hard steps would turn a rounding error into another step
    p.clip_mut(layer).unwrap().add_effect(EffectKind::find("vignette").unwrap());
    let t = p.add_track(TrackKind::Video);
    let c = put(&mut p, t, &one, 0, LEN, 10);
    let c = p.clip_mut(c).unwrap();
    c.anim(Param::Scale).v = 0.4;
    c.anim(Param::X).v = 0.25;
    c.anim(Param::Rotation).v = 15.0;
    let all = p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    (p, all)
}

#[test]
fn an_export_rejects_a_frame_that_dropped_a_compound_layer() {
    let mut p = Project { w: 640, h: 360, magnetic: false, ..Default::default() };
    let id = p.id();
    p.place_on_top(Clip::new(id, Kind::Text(TextStyle { text: "Inside".into(), ..Default::default() }), 0, LEN));
    p.make_compound(&BTreeSet::from([id])).unwrap();
    // Exercise the real render path without allocating a gigabyte of textures.
    let mut r = Screen::new().1;
    assert!(r.draw_with_room(&p, 0, SIZE, false, 1));
    assert!(r.nested_over_budget());
    assert!(!r.draw_with_room(&p, 0, SIZE, true, 1));
    assert!(r.nested_over_budget());
    assert!(r.draw(&p, 0, SIZE, true));
    assert!(!r.nested_over_budget());
}

#[test]
fn a_compound_clip_looks_like_its_clips() {
    let d = dir("nested");
    let mut s = Screen::new();
    let (film, all) = film(&d);
    let frames = [0, 13, 27, 31, 45, LEN - 1];
    let want: Vec<_> = frames.iter().map(|f| s.shot(&film, *f)).collect();
    assert!(differ(&want[0], &want[4]).1 > 10_000, "it moves");

    let mut p = film.clone();
    let id = p.make_compound(&all).unwrap().0;
    let line = p.media_of(p.clip(id).unwrap()).unwrap().id;
    for (f, want) in frames.iter().zip(&want) {
        same(&s.shot(&p, *f), want, &format!("frame {f}"));
    }
    // once and twice more around it
    let mut deep = p.clone();
    for n in 2..=3 {
        let again = deep.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
        deep.make_compound(&again).unwrap();
        for (f, want) in frames.iter().zip(&want) {
            same(&s.shot(&deep, *f), want, &format!("{n} deep, frame {f}"));
        }
    }
    // twice as fast
    let mut fast = p.clone();
    fast.set_speed(id, 2.0);
    assert_eq!(fast.clip(id).unwrap().len, LEN / 2);
    for f in [0, 7, 14, 29] {
        same(&s.shot(&fast, f), &s.shot(&film, 2 * f), &format!("double speed, frame {f}"));
    }
    // backwards, and one after the other like in an export
    let mut back = p.clone();
    back.clip_mut(id).unwrap().reverse = true;
    for f in (0..LEN).step_by(3) {
        let want = s.shot(&film, LEN - 1 - f);
        same(&s.shot(&back, f), &want, &format!("backwards, frame {f}"));
    }
    // held on one picture
    let mut still = p.clone();
    let c = still.clip_mut(id).unwrap();
    (c.freeze, c.src_in) = (true, 1.0);
    same(&s.shot(&still, 50), &s.shot(&film, 30), "frozen");

    // the same one twice, a second apart: the left half of one and the right half of the other
    let mut twice = p.clone();
    let mut c = Clip { id: twice.id(), src_in: 1.0, len: 30, ..twice.clip(id).unwrap().clone() };
    c.anim(Param::CropL).v = 0.5;
    twice.clip_mut(id).unwrap().anim(Param::CropR).v = 0.5;
    twice.place_on_top(c);
    for f in [0, 1, 2, 12, 28] {
        let (now, a, b) = (s.shot(&twice, f), s.shot(&film, f), s.shot(&film, f + 30));
        let half = |v: &[u8], right: usize| v.chunks(640 * 4).flat_map(|r| r[right * 1300..][..1260].to_vec()).collect::<Vec<_>>();
        same(&half(&now, 0), &half(&a, 0), &format!("left, frame {f}"));
        same(&half(&now, 1), &half(&b, 1), &format!("right, frame {f}"));
    }
    // open it, and it is the film
    p.open_line(line);
    same(&s.shot(&p, 31), &want[3], "opened");
    crate::media::tests::clear(&d);
}

#[test]
fn one_can_see_through_where_nothing_is() {
    let d = dir("nestedclear");
    let mut s = Screen::new();
    let (film, _) = film(&d);
    // everything but the main track and the layer, over the main track
    let ids: BTreeSet<Id> = film.tracks[1..].iter().flat_map(|t| &t.clips).filter(|c| c.kind != Kind::Adjust).map(|c| c.id).collect();
    let mut plain = film.clone();
    plain.tracks.iter_mut().for_each(|t| t.clips.retain(|c| c.kind != Kind::Adjust));
    let mut p = plain.clone();
    p.make_compound(&ids).unwrap();
    for f in [0, 31, 59] {
        same(&s.shot(&p, f), &s.shot(&plain, f), &format!("frame {f}"));
    }
    // A layer that changes all below it takes the place of what is there and does not lie on it twice: half of
    // white letters stays half of white letters.
    let mut p = Project { w: 640, h: 360, magnetic: false, ..Default::default() };
    let red = d.join("red.png");
    make(&["-f", "lavfi", "-i", "color=red:s=640x360", "-frames:v", "1", "-pix_fmt", "rgb24"], &red);
    put(&mut p, 0, &red, 0, 30, 0);
    let mut text = Clip::new(p.id(), Kind::Text(TextStyle { text: "Half".into(), size: 400.0, ..Default::default() }), 0, 30);
    text.anim(Param::Opacity).v = 0.5;
    let without = {
        let mut p = p.clone();
        p.place_on_top(text.clone());
        s.shot(&p, 3)
    };
    let mut layer = Clip::new(p.id(), Kind::Adjust, 0, 30);
    layer.add_effect(EffectKind::find("posterise").unwrap());
    let ids = BTreeSet::from([text.id, layer.id]);
    for blend in [Blend::Normal, Blend::Darken] {
        let mut p = p.clone();
        p.place_on_top(text.clone());
        p.place_on_top(Clip { blend, ..layer.clone() });
        p.make_compound(&ids).unwrap();
        same(&s.shot(&p, 3), &without, "white in as many steps is still white");
    }
    crate::media::tests::clear(&d);
}

#[test]
fn compound_clips_take_effects_like_a_video() {
    let d = dir("nestedfx");
    let mut s = Screen::new();
    let one = moving(&d, "one.mp4", "");
    let mut film = Project { w: 640, h: 360, magnetic: false, ..Default::default() };
    let clip = put(&mut film, 0, &one, 0, LEN, 0);
    let mut p = film.clone();
    let id = p.make_compound(&[clip].into()).unwrap().0;
    let both = |change: &dyn Fn(&mut Clip)| {
        let (mut a, mut b) = (film.clone(), p.clone());
        change(a.clip_mut(clip).unwrap());
        change(b.clip_mut(id).unwrap());
        (a, b)
    };
    let effect = |key: &'static str| move |c: &mut Clip| _ = c.add_effect(EffectKind::find(key).unwrap());
    // a blur leaves the edges of a full picture alone, an echo asks for earlier pictures
    for key in ["blur", "glow", "backdrop", "echo", "slit_scan"] {
        let (a, b) = both(&effect(key));
        for f in [0, 20, 21] {
            // each picture that is mixed in was rounded once more
            let (most, off) = differ(&s.shot(&b, f), &s.shot(&a, f));
            assert!(most <= 3 && off < 10, "{key}, frame {f}: up to {most}, {off} by more than 2");
        }
    }
    let (a, b) = both(&|c| {
        c.add_mask(0, Form::ALL[1].0, [1.6, 1.0]);
        (c.fade_in, c.flip_h) = (20, true);
        c.anim(Param::CropT).v = 0.2;
    });
    same(&s.shot(&b, 10), &s.shot(&a, 10), "mask, fade, flip and crop");
    // small, it is drawn small, and that is not the same as making a large one smaller
    let (a, b) = both(&|c| c.anim(Param::Scale).v = 0.5);
    assert!(far(&s.shot(&b, 10), &s.shot(&a, 10), 640, 1) < 1.0);
    crate::media::tests::clear(&d);
}

#[test]
fn billions_of_clips_do_not_stop_the_picture() {
    // ten levels, each shows the one below ten times at once
    let mut p = Project { w: 640, h: 360, magnetic: false, ..Default::default() };
    let text = Clip::new(p.id(), Kind::Text(TextStyle::default()), 0, 30);
    let mut all = vec![text.id];
    p.tracks[0].clips.push(text);
    for _ in 1..NESTING {
        let id = p.make_compound(&all.iter().copied().collect()).unwrap().0;
        let one = p.clip(id).unwrap().clone();
        all = vec![id];
        for _ in 0..9 {
            let c = Clip { id: p.id(), ..one.clone() };
            all.push(c.id);
            p.place(TrackKind::Video, c);
        }
    }
    let mut s = Screen::new();
    let t = Instant::now();
    s.1.draw(&p, 3, (1920, 1080), false);
    s.1.pool.step = 1;
    s.1.draw(&p, 4, (1920, 1080), false);
    println!("{:?}", t.elapsed());
    assert!(t.elapsed().as_secs() < 60);
}

#[test]
fn clips_follow_into_a_compound_clip_and_out_of_it() {
    let d = dir("nestedfollow");
    let mut s = Screen::new();
    let one = moving(&d, "one.mp4", "");
    let mut p = Project { w: 640, h: 360, magnetic: false, ..Default::default() };
    let lead = put(&mut p, 0, &one, 0, LEN, 0);
    let keys = |a: f32, b: f32| vec![Key { t: 0, v: a, ease: Ease::Linear }, Key { t: LEN, v: b, ease: Ease::Linear }];
    let c = p.clip_mut(lead).unwrap();
    c.anim(Param::Scale).keys = keys(0.3, 0.6);
    c.anim(Param::X).keys = keys(-0.3, 0.2);
    c.anim(Param::Rotation).keys = keys(0.0, 40.0);
    let behind = ["Name", "Two"].map(|text| {
        let mut c = Clip::new(p.id(), Kind::Text(TextStyle { text: text.into(), size: 120.0, ..Default::default() }), 0, LEN);
        c.anim(Param::Y).v = if text == "Two" { 0.3 } else { -0.2 };
        let id = c.id;
        p.place_on_top(c);
        s.1.follow(&mut p, id, Some(lead), 0);
        id
    });
    let frames = [0, 20, 50];
    let want: Vec<_> = frames.iter().map(|f| s.shot(&p, *f)).collect();
    // only the ones behind, then the compound clip follows for them. Or the leader, and they come along
    for (ids, stay) in [(BTreeSet::from(behind), 1), (BTreeSet::from([lead]), 0)] {
        let mut q = p.clone();
        q.make_compound(&ids).unwrap();
        assert_eq!(q.tracks.iter().flat_map(|t| &t.clips).count(), 1 + stay);
        for (f, want) in frames.iter().zip(&want) {
            // moved as one picture letters are sampled twice, that is no rounding
            let now = s.shot(&q, *f);
            if stay == 0 { same(&now, want, &format!("frame {f}")) } else { assert!(far(&now, want, 640, 1) < 0.5, "frame {f}") }
        }
    }
    crate::media::tests::clear(&d);
}

/// what a compound clip costs: RUSTCUT_FOOTAGE=some.mp4 cargo test cost_of_a_compound -- --ignored --nocapture
#[test]
#[ignore]
fn cost_of_a_compound() {
    let file = std::path::PathBuf::from(std::env::var("RUSTCUT_FOOTAGE").unwrap());
    let mut p = Project { w: 1920, h: 1080, magnetic: false, ..Default::default() };
    for (t, (scale, x)) in [(1.0, 0.0), (0.5, -0.2), (0.5, 0.2)].into_iter().enumerate() {
        while p.of_kind(TrackKind::Video).len() <= t {
            p.add_track(TrackKind::Video);
        }
        let n = p.of_kind(TrackKind::Video)[t];
        let id = put(&mut p, n, &file, 0, 120, t as i64 * 10);
        p.clip_mut(id).unwrap().anim(Param::Scale).v = scale;
        p.clip_mut(id).unwrap().anim(Param::X).v = x;
    }
    let mut q = p.clone();
    q.make_compound(&p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect()).unwrap();
    let gpu = Gpu::headless().unwrap();
    println!("{}", gpu.name);
    for round in 0..3 {
        for (name, p) in [("three layers", &p), ("as a compound clip", &q)] {
            let mut r = Renderer::new(gpu.clone());
            r.draw(p, 0, (1920, 1080), true);
            r.grab(false).read(&gpu).unwrap();
            let t = Instant::now();
            for f in 1..100 {
                r.draw(p, f, (1920, 1080), true);
                r.grab(false).read(&gpu).unwrap();
            }
            println!("{round}: {name}: {:.2} ms a frame", t.elapsed().as_secs_f64() * 1000.0 / 99.0);
        }
    }
}
