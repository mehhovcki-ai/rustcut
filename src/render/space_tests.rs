//! Layers in space, a camera, light and focus, compared with what they have to be.
use super::*;
use crate::export::tests::put;
use crate::media::tests::{clear, dir, make};
use crate::model::*;
use std::path::Path;

const SIZE: (u32, u32) = (640, 360);

struct Stage {
    gpu: Gpu,
    r: Renderer,
    p: Project,
}

impl Stage {
    fn new() -> Stage {
        let gpu = Gpu::headless().unwrap();
        let mut p = Project { w: 640, h: 360, magnetic: false, ..Default::default() };
        p.tracks.clear();
        Stage { r: Renderer::new(gpu.clone()), gpu, p }
    }
    /// on a track of its own, over everything that is there
    fn add(&mut self, c: Clip) -> Id {
        let id = self.p.id();
        let t = self.p.add_track(TrackKind::Video);
        self.p.tracks[t].clips.push(Clip { id, ..c });
        id
    }
    /// one colour, as large as the canvas times `size`
    fn colour(&mut self, rgb: [f32; 3], size: f32, change: &[(Param, f32)]) -> Id {
        let mut c = MATERIAL_PRESETS.iter().find(|m| m.kind == "mat_solid").unwrap().clip(self.p.fps, 0);
        let slots = c.picture_slots();
        for (s, v) in slots[0].parts().into_iter().zip([rgb[0], rgb[1], rgb[2], 1.0]) {
            c.anim_mut(s).unwrap().v = v;
        }
        c.anim(Param::Scale).v = size;
        self.deep(c, change)
    }
    fn deep(&mut self, mut c: Clip, change: &[(Param, f32)]) -> Id {
        c.stand(true);
        change.iter().for_each(|(p, v)| c.anim(*p).v = *v);
        self.add(c)
    }
    fn stage(&mut self, kind: &str, change: &[(Param, f32)], values: &[(&str, f32)]) -> Id {
        let mut c = Clip::stage(EffectKind::find(kind).unwrap(), 150);
        change.iter().for_each(|(p, v)| c.anim(*p).v = *v);
        for (key, v) in values {
            let s = c.effect(STAGE).unwrap().slot(key, 0).unwrap();
            c.anim_mut(s).unwrap().v = *v;
        }
        self.add(c)
    }
    fn shot(&mut self, f: i64) -> Vec<u8> {
        let p = self.p.clone();
        self.shot_of(&p, f)
    }
    fn shot_of(&mut self, p: &Project, f: i64) -> Vec<u8> {
        assert!(self.r.draw(p, f, SIZE, true), "frame {f}");
        self.r.grab(false).read(&self.gpu).unwrap()
    }
    fn save(&self, px: &[u8], name: &str) {
        if std::env::var_os("SHEET").is_none() {
            return;
        }
        let raw = std::env::temp_dir().join(format!("rustcut-3d-{name}"));
        std::fs::write(&raw, px).unwrap();
        let out = format!("shots/space-{name}.png");
        make(&["-f", "rawvideo", "-pix_fmt", "rgba", "-s", "640x360", "-i", raw.to_str().unwrap()], Path::new(&out));
        std::fs::remove_file(raw).unwrap();
    }
}

fn at(px: &[u8], x: usize, y: usize) -> [u8; 3] {
    px[(y * 640 + x) * 4..][..3].try_into().unwrap()
}
#[track_caller]
fn near(a: [u8; 3], b: [u8; 3], by: u8, what: &str) {
    assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= by), "{what}: {a:?} instead of {b:?}");
}
#[track_caller]
fn same(a: &[u8], b: &[u8], what: &str) {
    let all = || a.iter().zip(b).map(|(a, b)| a.abs_diff(*b));
    // which letter a pixel between two of them belongs to is one or the other, the last bit of a number can decide it
    let off = all().filter(|d| *d > 2).count();
    assert!(off < 20, "{what}: {} of 255, {off} values off by more than 2", all().max().unwrap());
}
fn line(a: (i64, f32), b: (i64, f32)) -> Vec<Key> {
    [a, b].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into()
}
fn text(s: &str, size: f32) -> Clip {
    Clip::new(0, Kind::Text(TextStyle { text: s.into(), size, ..Default::default() }), 0, 150)
}

const RED: [f32; 3] = [1.0, 0.0, 0.0];
const BLUE: [f32; 3] = [0.0, 0.0, 1.0];
const WHITE: [f32; 3] = [1.0; 3];

#[test]
fn nothing_changes_when_a_layer_only_gets_the_switch() {
    let d = dir("space_same");
    let one = d.join("one.mp4");
    make(&["-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=5", "-c:v", "libx264", "-qp", "12", "-pix_fmt", "yuv420p"], &one);
    let mut s = Stage::new();
    let fps = s.p.fps;
    s.p.add_track(TrackKind::Video);
    let a = put(&mut s.p, 0, &one, 0, 60, 0);
    let b = put(&mut s.p, 0, &one, 60, 60, 60);
    s.p.clip_mut(b).unwrap().trans = Some(Trans::new("to_push", 20));
    s.p.clip_mut(a).unwrap().anim(Param::Scale).keys = line((0, 0.7), (50, 1.3));
    let mut t = text("Depth", 200.0);
    t.anim(Param::Rotation).v = 20.0;
    t.anim(Param::AnchorX).v = 0.5;
    t.add_effect(EffectKind::find("shadow").unwrap());
    t.add_motion(When::In, Motion::new(MotionKind::Slide, fps));
    t.blend = Blend::Screen;
    s.add(t);
    let mut t = text("letters", 90.0);
    t.anim(Param::Y).v = 0.3;
    t.add_motion(When::Loop, Motion::new(MotionKind::Wave, fps));
    t.add_motion(When::In, Motion::new(MotionKind::Iris, fps));
    s.add(t);
    s.p.shutter = 180.0;
    let mut deep = s.p.clone();
    deep.tracks.iter_mut().flat_map(|t| &mut t.clips).for_each(|c| c.stand(true));
    let mut filmed = Stage { gpu: s.gpu.clone(), r: Renderer::new(s.gpu.clone()), p: deep.clone() };
    filmed.stage("camera", &[], &[]);
    for f in [5, 12, 40, 58, 65, 100] {
        let flat = s.shot(f);
        same(&flat, &s.shot_of(&deep, f), &format!("frame {f} in space"));
        same(&flat, &filmed.shot(f), &format!("frame {f} with a camera"));
    }
    clear(&d);
}

#[test]
fn depth_makes_small_and_covers() {
    let mut s = Stage::new();
    // 50 mm: where the camera stands is 640 * 50 / 36 px away, that much further everything is half as large
    let far = 640.0 * 50.0 / 36.0 / 360.0;
    let red = s.colour(RED, 0.5, &[(Param::Z, far)]);
    let px = s.shot(0);
    let wide = (0..640).filter(|x| at(&px, *x, 180)[0] > 127).count();
    let high = (0..360).filter(|y| at(&px, 320, *y)[0] > 127).count();
    assert_eq!((wide, high), (160, 90));
    // the closer one covers it, whatever track it is on
    let blue = s.colour(BLUE, 0.1, &[]);
    near(at(&s.shot(0), 320, 180), [0, 0, 255], 0, "in front");
    s.p.clip_mut(blue).unwrap().anim(Param::Z).v = far + 0.1;
    near(at(&s.shot(0), 320, 180), [255, 0, 0], 0, "behind");
    s.p.clip_mut(red).unwrap().anim(Param::Z).v = far + 0.1;
    near(at(&s.shot(0), 320, 180), [0, 0, 255], 0, "at the same depth the upper track is seen");
    // a flat layer between them keeps them apart, and lies where its track is
    s.p.clip_mut(blue).unwrap().anim(Param::Z).v = far + 1.0;
    s.p.clip_mut(blue).unwrap().stand(true);
    let green = s.colour([0.0, 1.0, 0.0], 0.02, &[]);
    s.p.clip_mut(green).unwrap().stand(false);
    let track = s.p.tracks.remove(2);
    near(at(&s.shot(0), 320, 180), [255, 0, 0], 0, "both in one group");
    s.p.tracks.insert(1, track);
    let px = s.shot(0);
    near(at(&px, 320, 180), [0, 0, 255], 0, "two groups, the upper one is over all");
    near(at(&px, 322, 180), [0, 0, 255], 0, "two groups");
}

#[test]
fn layers_go_through_each_other_along_a_line() {
    let mut s = Stage::new();
    s.colour(RED, 0.5, &[]);
    let id = s.colour(BLUE, 0.5, &[(Param::TurnY, 45.0)]);
    let px = s.shot(0);
    s.save(&px, "cross");
    // the left half of the blue one is closer: it covers the red one up to the middle and lies behind it from there
    near(at(&px, 300, 180), [0, 0, 255], 0, "left of the line");
    near(at(&px, 340, 180), [255, 0, 0], 0, "right of it");
    let edge = (250..640).find(|x| at(&px, *x, 100)[0] > 127).unwrap();
    assert!((319..=321).contains(&edge), "the line is at {edge}");
    // no pixel of the background shines through where they meet
    for y in [100, 180, 250] {
        for x in 316..325 {
            let [r, g, b] = at(&px, x, y);
            assert!(r as u32 + b as u32 >= 252 && g < 3, "a gap at {x} {y}: {r} {g} {b}");
        }
    }
    // moved to the side the line goes along: they meet where the blue one has depth 0
    s.p.clip_mut(id).unwrap().anim(Param::Z).v = 0.1;
    let px = s.shot(0);
    let edge = (250..640).find(|x| at(&px, *x, 100)[0] > 127).unwrap();
    assert!((283..=285).contains(&edge), "the line is at {edge}, 36 px to the left for 36 px of depth");
    // half transparent the layer in the back is seen through the other one, and still there is no line between its halves
    s.p.tracks[0].clips[0].anim(Param::Opacity).v = 0.0;
    s.p.clip_mut(id).unwrap().anim(Param::Opacity).v = 0.5;
    let px = s.shot(0);
    for x in 270..300 {
        near(at(&px, x, 180), [0, 0, 128], 2, &format!("one half transparent layer in two pieces, at {x}"));
    }
}

#[test]
fn a_camera_goes_around_and_two_take_turns() {
    let mut s = Stage::new();
    s.colour(RED, 0.3, &[(Param::Z, -0.2)]);
    s.colour(BLUE, 0.3, &[(Param::Z, 0.2)]);
    let cam = s.stage("camera", &[], &[]);
    near(at(&s.shot(0), 320, 180), [255, 0, 0], 0, "from the front");
    s.p.clip_mut(cam).unwrap().anim(Param::TurnY).v = 180.0;
    near(at(&s.shot(0), 320, 180), [0, 0, 255], 0, "from behind");
    s.p.clip_mut(cam).unwrap().anim(Param::TurnY).v = 90.0;
    near(at(&s.shot(0), 320, 180), [0, 0, 0], 0, "seen from the side there is nothing between them");
    // twice the lens, twice as large
    let c = s.p.clip_mut(cam).unwrap();
    c.anim(Param::TurnY).v = 0.0;
    let wide = |px: &[u8]| (0..640).filter(|x| at(px, *x, 180) != [0; 3]).count() as f32;
    let before = wide(&s.shot(0));
    let lens = s.p.clip(cam).unwrap().effect(STAGE).unwrap().slot("lens", 0).unwrap();
    s.p.clip_mut(cam).unwrap().anim_mut(lens).unwrap().v = 100.0;
    let after = wide(&s.shot(0));
    assert!((after / before - 2.0).abs() < 0.02, "{before} {after}");
    // the camera ends, and the view is the usual one again. In the frame before nothing of that is seen, not even with a blur
    s.p.shutter = 360.0;
    s.p.clip_mut(cam).unwrap().len = 50;
    let still = s.shot(20);
    same(&still, &s.shot(49), "the last frame of the camera");
    assert!((wide(&s.shot(50)) / before - 1.0).abs() < 0.02);
    // switched off or on a hidden track it films nothing
    s.p.clip_mut(cam).unwrap().off = true;
    assert!((wide(&s.shot(20)) / before - 1.0).abs() < 0.02);
}

#[test]
fn light_falls_off_and_a_sun_does_not() {
    let mut s = Stage::new();
    let wall = s.colour(WHITE, 1.0, &[]);
    let dark = s.shot(0);
    near(at(&dark, 320, 180), [255; 3], 0, "no light changes nothing");
    // straight on with full strength a sun leaves everything as it was
    let sun = s.stage("light_sun", &[(Param::X, 0.0), (Param::Y, 0.0), (Param::Z, -1.0)], &[("fill", 0.0)]);
    let px = s.shot(0);
    near(at(&px, 320, 180), [255; 3], 1, "a sun from the front");
    near(at(&px, 20, 20), [255; 3], 1, "a sun is as bright everywhere");
    // from 60 degrees it is half as bright
    let c = s.p.clip_mut(sun).unwrap();
    c.anim(Param::X).v = 3f32.sqrt() * 360.0 / 640.0;
    near(at(&s.shot(0), 320, 180), [128; 3], 2, "a sun from 60 degrees");
    // and from behind there is only what is everywhere
    let c = s.p.clip_mut(sun).unwrap();
    c.anim(Param::Z).v = 1.0;
    let fill = c.effect(STAGE).unwrap().slot("fill", 0).unwrap();
    c.anim_mut(fill).unwrap().v = 0.4;
    near(at(&s.shot(0), 320, 180), [102; 3], 2, "a sun from behind");
    s.p.clip_mut(sun).unwrap().off = true;

    // a lamp in front of the middle: as bright as it says at its reach, and a quarter of that at twice the way
    let lamp = s.stage("light_point", &[(Param::X, 0.0), (Param::Y, 0.0), (Param::Z, -0.5)], &[("fill", 0.0), ("reach", 0.5)]);
    let px = s.shot(0);
    near(at(&px, 320, 180), [255; 3], 2, "at its reach");
    // half a height away and half a height to the side: 45 degrees, and twice the square of the way
    near(at(&px, 500, 180), [(255.0 * 0.5 * 0.5f32.sqrt()) as u8; 3], 2, "to the side");
    s.p.clip_mut(lamp).unwrap().anim(Param::Z).v = -1.0;
    near(at(&s.shot(0), 320, 180), [64; 3], 2, "at twice the way");
    // some do not care
    s.p.clip_mut(wall).unwrap().space.as_mut().unwrap().takes = Takes::Nothing;
    near(at(&s.shot(0), 320, 180), [255; 3], 0, "a layer that takes no light");
    // 3D without light, and light without 3D
    s.p.clip_mut(wall).unwrap().stand(false);
    near(at(&s.shot(0), 320, 180), [255; 3], 0, "a flat layer");
}

#[test]
fn shadows_lie_where_the_light_says() {
    let mut s = Stage::new();
    s.colour(WHITE, 1.0, &[]);
    // a board of 64 x 36 px, 72 px in front of the wall
    let board = s.colour(RED, 0.1, &[(Param::Z, -0.2), (Param::X, 0.1)]);
    let values = [("fill", 0.0), ("soft", 0.0), ("dark", 1.0)];
    // from the upper left at 45 degrees: the shadow is as far to the right as the board is high
    let sun = s.stage("light_sun", &[(Param::X, -360.0 / 640.0), (Param::Y, 0.0), (Param::Z, -1.0)], &values);
    let px = s.shot(0);
    s.save(&px, "shadow");
    let lit = at(&px, 100, 180)[0];
    near([lit; 3], [180; 3], 2, "the wall at 45 degrees");
    let dark: Vec<usize> = (0..640).filter(|x| at(&px, *x, 180) == [0; 3]).collect();
    // it begins at 320 + 64 - 32 + 72 px, the board itself covers the start of it
    assert_eq!(dark.last(), Some(&487), "the end of the shadow");
    let high = (0..360).filter(|y| at(&px, 470, *y) == [0; 3]).count();
    assert_eq!(high, 36);
    // a lamp twice as far from the wall as the board throws one twice as large
    s.p.clip_mut(sun).unwrap().off = true;
    let lamp = s.stage(
        "light_point",
        &[(Param::X, 0.0), (Param::Y, 0.0), (Param::Z, -0.4)],
        &[("reach", 0.4), ("fill", 0.0), ("soft", 0.0), ("dark", 1.0)],
    );
    let px = s.shot(0);
    s.save(&px, "lamp");
    let edge = (0..640).rev().find(|x| at(&px, *x, 180) == [0; 3]).unwrap();
    assert!((511..=512).contains(&edge), "{edge} instead of 320 + 2 * 96");
    let high = (0..360).filter(|y| at(&px, 480, *y) == [0; 3]).count();
    assert!((71..=73).contains(&high), "{high}");
    // something on a lamp that is wide has a soft edge, and it is still where it was
    let soft = s.p.clip(lamp).unwrap().effect(STAGE).unwrap().slot("soft", 0).unwrap();
    s.p.clip_mut(lamp).unwrap().anim_mut(soft).unwrap().v = 0.3;
    let px = s.shot(0);
    s.save(&px, "soft");
    let (inside, edge, outside) = (at(&px, 480, 180)[0], at(&px, 512, 180)[0], at(&px, 550, 180)[0]);
    assert!(inside < 3 && outside > 30 && edge > inside + 10 && edge < outside, "{inside} {edge} {outside}");
    // one that throws none
    s.p.clip_mut(board).unwrap().space.as_mut().unwrap().throws = false;
    assert!(at(&s.shot(0), 480, 180)[0] > 40);
    // only the shadow is seen, over what lies below
    let c = s.p.clip_mut(board).unwrap();
    c.space.as_mut().unwrap().throws = true;
    s.p.tracks[0].clips[0].space.as_mut().unwrap().takes = Takes::Shadows;
    let ground = s.colour([0.0, 1.0, 0.0], 1.0, &[]);
    s.p.clip_mut(ground).unwrap().stand(false);
    let t = s.p.tracks.pop().unwrap();
    s.p.tracks.insert(0, t);
    let px = s.shot(0);
    near(at(&px, 100, 180), [0, 255, 0], 1, "nothing is seen of the wall");
    near(at(&px, 480, 180), [0, 0, 0], 3, "but the shadow on it");
}

#[test]
fn focus_is_sharp_where_it_should_be() {
    let mut s = Stage::new();
    s.colour(WHITE, 1.0, &[]);
    let near_one = s.colour(RED, 0.2, &[(Param::Z, -0.8), (Param::X, 0.0)]);
    let cam = s.stage("camera", &[], &[("blur", 1.0)]);
    let steps = |px: &[u8]| (1..640).filter(|x| (3..252).contains(&at(px, *x, 180)[1])).count();
    // the wall is sharp and fills the picture to its edges, the one in front has a soft edge
    let px = s.shot(0);
    s.save(&px, "focus-wall");
    near(at(&px, 2, 2), [255; 3], 0, "a full picture keeps its corner");
    let soft = steps(&px);
    assert!(soft > 10, "{soft} soft pixels");
    let sharp = s.p.clip(near_one).unwrap().family();
    s.p.clip_mut(cam).unwrap().space.as_mut().unwrap().focus = sharp;
    let px = s.shot(0);
    s.save(&px, "focus-front");
    assert!(steps(&px) <= 2, "{} soft pixels", steps(&px));
    near(at(&px, 2, 2), [255; 3], 1, "a blurred picture that covers the canvas has no dark border");
}

#[test]
fn what_is_out_of_focus_stays_where_it_is() {
    let mut s = Stage::new();
    // 192 x 108 px, off the middle so that no size of a texture fits by chance
    let id = s.colour(WHITE, 0.3, &[(Param::X, 0.0713), (Param::Y, 0.043)]);
    let cam = s.stage("camera", &[], &[("blur", 0.0)]);
    let slot = |s: &Stage, key| s.p.clip(cam).unwrap().effect(STAGE).unwrap().slot(key, 0).unwrap();
    let edges = |px: &[u8]| {
        // where it is half as bright, between two pixels
        let find = |of: &dyn Fn(usize) -> f32, all: std::ops::Range<usize>| {
            let v: Vec<f32> = all.map(of).collect();
            let up = (1..v.len()).find(|i| v[*i] >= 127.5).unwrap();
            let down = (up..v.len()).find(|i| v[*i] < 127.5).unwrap();
            let at = |i: usize| i as f32 - (v[i] - 127.5) / (v[i] - v[i - 1]);
            [at(up), at(down)]
        };
        let [l, r] = find(&|x| at(px, x, 195)[0] as f32, 0..640);
        let [t, b] = find(&|y| at(px, 365, y)[0] as f32, 0..360);
        [l, r, t, b]
    };
    let sharp = edges(&s.shot(0));
    for blur in [0.1, 0.2, 0.3, 0.5, 0.8] {
        let (a, b) = (slot(&s, "blur"), slot(&s, "focus"));
        let c = s.p.clip_mut(cam).unwrap();
        c.anim_mut(a).unwrap().v = blur;
        c.anim_mut(b).unwrap().v = 8.0;
        for quick in [false, true] {
            s.r.quick = quick;
            let px = s.shot(0);
            s.save(&px, &format!("blur-{blur}"));
            let off = edges(&px).iter().zip(sharp).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(off < 1.0, "blur {blur}, quick {quick}: {off} px beside its place, {:?} {sharp:?}", edges(&px));
        }
    }
    s.p.clip_mut(id).unwrap().off = true;
}

#[test]
fn everything_that_works_flat_works_in_space() {
    let d = dir("space_all");
    let one = d.join("one.mp4");
    make(&["-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=5", "-c:v", "libx264", "-qp", "12", "-pix_fmt", "yuv420p"], &one);
    let mut s = Stage::new();
    let fps = s.p.fps;
    s.p.add_track(TrackKind::Video);
    let a = put(&mut s.p, 0, &one, 0, 60, 0);
    let b = put(&mut s.p, 0, &one, 60, 60, 30);
    let c = s.p.clip_mut(a).unwrap();
    c.add_mask(0, Form::Ellipse, [16.0 / 9.0, 1.0]);
    c.anim(Param::TurnY).v = 25.0;
    c.stand(true);
    let c = s.p.clip_mut(b).unwrap();
    c.trans = Some(Trans::new("to_wipe", 20));
    c.anim(Param::TurnY).v = -25.0;
    c.stand(true);
    let t = s.p.add_track(TrackKind::Video);
    let cut = put(&mut s.p, t, &one, 0, 120, 0);
    let mut words = text("CUT", 260.0);
    words.add_effect(EffectKind::find("glow").unwrap());
    words.anim(Param::Z).v = -0.5;
    words.stand(true);
    s.add(words);
    let by = s.p.tracks.len() - 1;
    let track = s.p.track_id(by);
    let c = s.p.clip_mut(cut).unwrap();
    c.matte = Some(Matte { track, luma: false, invert: false });
    c.anim(Param::Z).v = -0.6;
    c.stand(true);
    let mut floor = MATERIAL_PRESETS[0].clip(fps, 0);
    (floor.anim(Param::TurnX).v, floor.anim(Param::Y).v, floor.anim(Param::Scale).v) = (90.0, 0.4, 3.0);
    s.deep(floor, &[]);
    s.stage("light_soft", &[], &[]);
    s.stage("light_point", &[], &[]);
    let cam = s.stage("camera", &[(Param::TurnX, 12.0)], &[("blur", 0.5)]);
    s.p.clip_mut(cam).unwrap().anim(Param::TurnY).keys = line((0, -30.0), (110, 30.0));
    s.p.shutter = 60.0;

    let frames = [3, 60, 100];
    let want: Vec<_> = frames.iter().map(|f| s.shot(*f)).collect();
    frames.iter().zip(&want).for_each(|(f, px)| s.save(px, &format!("all-{f:03}")));
    // the same in any order, by another renderer, and out of a file
    let mut other = Stage { gpu: s.gpu.clone(), r: Renderer::new(s.gpu.clone()), p: s.p.clone() };
    let file = d.join("p.rustcut");
    s.p.save(&file).unwrap();
    let back = Project::load(&file).unwrap();
    assert_eq!(back, s.p);
    for i in [2, 0, 1] {
        assert!(other.shot(frames[i]) == want[i], "frame {} by another renderer", frames[i]);
        assert!(s.shot_of(&back, frames[i]) == want[i], "frame {} out of the file", frames[i]);
    }
    // as a compound clip it is filmed inside, by its own camera
    let all = s.p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    let mut inside = s.p.clone();
    inside.make_compound(&all).unwrap();
    for (f, want) in frames.iter().zip(&want) {
        same(want, &s.shot_of(&inside, *f), &format!("frame {f} of the compound clip"));
    }
    clear(&d);
}

#[test]
fn following_in_space() {
    let mut s = Stage::new();
    let lead = s.deep(Clip::new(0, Kind::Controller, 0, 150), &[(Param::X, 0.1), (Param::Z, 0.3)]);
    let child = s.deep(text("ab", 120.0), &[(Param::X, 0.3), (Param::Y, 0.1), (Param::Z, 0.2), (Param::TurnY, 15.0)]);
    let label = s.add(Clip { params: [(Param::Y, Anim { v: -0.2, ..Default::default() })].into(), ..text("label", 40.0) });
    s.stage("camera", &[(Param::TurnY, 20.0)], &[]);
    let c = s.p.clip_mut(lead).unwrap();
    c.anim(Param::TurnY).keys = line((0, 0.0), (90, 90.0));
    c.anim(Param::Scale).keys = line((0, 1.0), (90, 1.5));
    let corners = |s: &mut Stage, p: &Project, id, t| {
        let c = p.clip(id).unwrap();
        let (n, l) = (s.r.natural(p, c), s.r.leads(p, c));
        placed(p, c, t, n, &l).corners()
    };
    let near = |a: [[f32; 2]; 4], b: [[f32; 2]; 4], by: f32, what: &str| {
        let far = a.iter().zip(b).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).fold(0.0, f32::max);
        assert!(far < by, "{what}: {far} pixels off");
    };
    let p = s.p.clone();
    let before = [child, label].map(|id| corners(&mut s, &p, id, 40));
    let mut p = p;
    s.r.follow(&mut p, child, Some(lead), 40);
    s.r.follow(&mut p, label, Some(child), 40);
    near(corners(&mut s, &p, child, 40), before[0], 0.1, "following begins");
    near(corners(&mut s, &p, label, 40), before[1], 0.1, "a flat one behind one in space");
    // where the child has to be, worked out by hand: around the leader by the way that one turned
    let world = |p: &Project, id: Id, t: i64, s: &mut Stage| {
        let c = p.clip(id).unwrap();
        let l = s.r.leads(
            p,
            &Clip { follow: Some(Follow { to: id, place: true, size: true, turn: true, rest: [0.0; 4], deep: None }), ..c.clone() },
        );
        super::follow::stands_in_space(p, c, t as f64, &l).unwrap()
    };
    let (l0, c0) = (world(&p, lead, 40, &mut s), world(&p, child, 40, &mut s));
    let (l1, c1) = (world(&p, lead, 85, &mut s), world(&p, child, 85, &mut s));
    let want = l1.of(l0.undo()).of(c0);
    let off = want.0.iter().flatten().zip(c1.0.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    assert!(off < 0.02, "{off}: {want:?} {c1:?}");
    // cut in front it goes on, and let go it stays where it is, on every key too
    let seen = corners(&mut s, &p, child, 85);
    let mut q = p.clone();
    q.split(lead, 60).unwrap();
    near(corners(&mut s, &q, child, 85), seen, 0.1, "a cut in front");
    s.r.follow(&mut q, child, None, 85);
    assert!(q.clip(child).unwrap().follow.is_none());
    near(corners(&mut s, &q, child, 85), seen, 0.2, "let go");
    // a camera can go along, and what it follows may follow something it films
    let mut q = p.clone();
    let cam = q.tracks.last().unwrap().clips[0].id;
    let was = corners(&mut s, &q, child, 40);
    s.r.follow(&mut q, cam, Some(label), 40);
    near(corners(&mut s, &q, child, 40), was, 0.2, "the camera begins to follow");
    corners(&mut s, &q, label, 80).iter().flatten().for_each(|x| assert!(x.is_finite()));
}

fn solid(s: &mut Stage, c: Clip, values: &[(&str, f32)], change: &[(Param, f32)]) -> Id {
    let mut c = Clip { ..c };
    c.thicken(true);
    for (key, v) in values {
        let slot = c.effect(BODY).unwrap().slot(key, 0).unwrap();
        c.anim_mut(slot).unwrap().v = *v;
    }
    s.deep(c, change)
}
fn block(rgb: [f32; 3], size: f32) -> Clip {
    let mut c = MATERIAL_PRESETS.iter().find(|m| m.kind == "mat_solid").unwrap().clip(Fps { num: 30, den: 1 }, 0);
    let slots = c.picture_slots();
    slots[0].parts().into_iter().zip([rgb[0], rgb[1], rgb[2], 1.0]).for_each(|(s, v)| c.anim_mut(s).unwrap().v = v);
    c.anim(Param::Scale).v = size;
    c
}

#[test]
fn a_thick_layer_is_as_thick_as_it_says() {
    let mut s = Stage::new();
    // 128 x 72 px and 36 px thick, seen exactly from the side where a sheet is nothing
    let id = solid(&mut s, block(RED, 0.2), &[("thick", 0.1 / 0.2), ("edge", 0.0)], &[(Param::TurnY, 90.0)]);
    let wide = |px: &[u8]| (0..640).filter(|x| at(px, *x, 180)[0] > 50).count();
    let high = |px: &[u8]| (0..360).filter(|y| at(px, 320, *y)[0] > 50).count();
    let px = s.shot(0);
    s.save(&px, "thick-side");
    // the side that is seen is 64 px closer than the middle: 1 / (1 - 64 / 889)
    let by = 1.0 / (1.0 - 64.0 / (640.0 * 50.0 / 36.0));
    assert!((wide(&px) as f64 - 36.0 * by).abs() < 1.6, "{} px wide", wide(&px));
    assert!((high(&px) as f64 - 72.0 * by).abs() < 1.6, "{} px high", high(&px));
    // from the front it is what it was, a little closer by half of its thickness
    let c = s.p.clip_mut(id).unwrap();
    c.anim(Param::TurnY).v = 0.0;
    let px = s.shot(0);
    s.save(&px, "thick-front");
    self::near(at(&px, 320, 180), [255, 0, 0], 1, "the front keeps its colour");
    let by = 1.0 / (1.0 - 18.0 / (640.0 * 50.0 / 36.0));
    assert!((wide(&px) as f64 - 128.0 * by).abs() < 1.6, "{} px wide", wide(&px));
    // half as dense, it is one thing: no side shines through the front
    s.p.clip_mut(id).unwrap().anim(Param::Opacity).v = 0.5;
    self::near(at(&s.shot(0), 320, 180), [128, 0, 0], 2, "half as dense");
    // without the switch it is a sheet again
    let c = s.p.clip_mut(id).unwrap();
    c.thicken(false);
    c.anim(Param::TurnY).v = 90.0;
    assert_eq!(wide(&s.shot(0)), 0);
}

#[test]
fn a_thick_layer_throws_the_shadow_of_a_thick_thing() {
    let mut s = Stage::new();
    s.colour(WHITE, 1.0, &[]);
    // 64 x 36 px and 36 px thick, its middle 72 px in front of the wall. The sun comes from the left at 45 degrees
    let id = solid(&mut s, block(RED, 0.1), &[("thick", 1.0), ("edge", 0.0)], &[(Param::Z, -0.2), (Param::X, 0.1)]);
    let sun = [(Param::X, -360.0 / 640.0), (Param::Y, 0.0), (Param::Z, -1.0)];
    s.stage("light_sun", &sun, &[("fill", 0.0), ("soft", 0.0), ("dark", 1.0)]);
    let dark = |px: &[u8]| (0..640).rev().find(|x| at(px, *x, 180)[1] < 90).unwrap();
    let px = s.shot(0);
    s.save(&px, "thick-shadow");
    // the far end is thrown by the corner in front on the right: 320 + 64 + 32 + 72 + 18
    assert!((504..=507).contains(&dark(&px)), "{}", dark(&px));
    let high = (0..360).filter(|y| at(&px, 490, *y)[1] < 90).count();
    assert!((35..=37).contains(&high), "{high}");
    // a sheet there throws less
    s.p.clip_mut(id).unwrap().thicken(false);
    let flat = dark(&s.shot(0));
    assert!((486..=489).contains(&flat), "{flat}");
}

#[test]
fn something_goes_through_a_thick_layer_without_a_seam() {
    let mut s = Stage::new();
    let gold = [("thick", 0.8), ("edge", 0.05), ("stuff", 2.0), ("front", 1.0)];
    solid(&mut s, block(RED, 0.3), &gold, &[(Param::TurnY, 35.0), (Param::TurnX, 10.0)]);
    let whole = s.shot(0);
    s.save(&whole, "thick-whole");
    // one that nobody sees cuts it all the same, and the halves are as dense as the whole
    let sheet = s.colour(BLUE, 0.6, &[(Param::Opacity, 0.0)]);
    let px = s.shot(0);
    s.save(&px, "thick-cut");
    let off = whole.iter().zip(&px).filter(|(a, b)| a.abs_diff(**b) > 24).count();
    assert!(off < 200, "{off} values of the seam are seen");
    // one that is seen hides the half behind it and not the one in front
    s.p.clip_mut(sheet).unwrap().anim(Param::Opacity).v = 1.0;
    let px = s.shot(0);
    s.save(&px, "thick-through");
    let blue = |x: usize, y: usize| at(&px, x, y) == [0, 0, 255];
    assert!(blue(150, 180) && blue(480, 180), "the sheet on both sides");
    let gold = (0..640).filter(|x| !blue(*x, 180) && at(&px, *x, 180) != [0; 3]).count();
    let all = (0..640).filter(|x| at(&whole, *x, 180) != [0; 3]).count();
    assert!(gold > all / 3 && gold < all - 20, "{gold} of {all} px of it are in front");
}

#[test]
fn light_and_shadow_around_a_thick_layer_are_no_thing() {
    // seen from the side, where only what is solid has a width: a glow and a shadow must not make it fatter
    let high = |effect: Option<&str>| {
        let mut s = Stage::new();
        let mut c = block(RED, 0.3);
        if let Some(e) = effect {
            let id = c.add_effect(EffectKind::find(e).unwrap());
            c.effect(id).unwrap().slot("width", 0).into_iter().for_each(|s| c.anim_mut(s).unwrap().v = 0.04);
        }
        solid(&mut s, c, &[("thick", 0.5), ("edge", 0.0), ("front", 1.0)], &[(Param::TurnY, 90.0)]);
        let px = s.shot(0);
        s.save(&px, &format!("around-{}", effect.unwrap_or("plain")));
        (0..360).filter(|y| at(&px, 320, *y)[0] > 100).count()
    };
    let plain = high(None);
    for e in ["glow", "shadow", "blur", "bloom", "long_shadow"] {
        assert!(high(Some(e)).abs_diff(plain) <= 1, "{e}: {} instead of {plain}", high(Some(e)));
    }
    // an outline is one
    assert!(high(Some("outline")) > plain + 2);
}

#[test]
fn a_thick_layer_goes_along_with_everything_else() {
    let mut s = Stage::new();
    let fps = s.p.fps;
    s.colour([0.2, 0.3, 0.4], 1.0, &[(Param::Z, 1.0), (Param::Scale, 2.0)]);
    let mut words = text("Ag", 260.0);
    words.anim(Param::TurnY).keys = line((0, -60.0), (100, 200.0));
    words.add_motion(When::In, Motion::new(MotionKind::Wipe, fps));
    words.add_effect(EffectKind::find("glow").unwrap());
    let look = SOLID_PRESETS.iter().find(|p| p.name == "Gold").unwrap();
    look.put(&mut words);
    let a = s.deep(words, &[(Param::X, -0.2), (Param::Z, -0.2)]);
    let mut glass = text("%", 300.0);
    SOLID_PRESETS.iter().find(|p| p.name == "Glass").unwrap().put(&mut glass);
    s.deep(glass, &[(Param::X, 0.2), (Param::TurnY, 30.0)]);
    // one goes and another one comes, both thick
    let t = s.p.tracks.iter().position(|t| t.clips.iter().any(|c| c.id == a)).unwrap();
    s.p.tracks[t].clips[0].len = 70;
    let mut next = Clip { id: s.p.id(), start: 70, len: 80, trans: Some(Trans::new("to_wipe", 20)), ..s.p.tracks[t].clips[0].clone() };
    next.kind = text("B", 300.0).kind;
    SOLID_PRESETS.iter().find(|p| p.name == "Neon blue").unwrap().put(&mut next);
    s.p.tracks[t].clips.push(next);
    s.stage("light_sun", &[], &[("fill", 0.3)]);
    let cam = s.stage("camera", &[(Param::TurnX, 8.0)], &[("blur", 0.3)]);
    s.p.clip_mut(cam).unwrap().anim(Param::TurnY).keys = line((0, -20.0), (110, 20.0));
    s.p.shutter = 120.0;

    let frames = [2, 40, 70, 120];
    let want: Vec<_> = frames.iter().map(|f| s.shot(*f)).collect();
    frames.iter().zip(&want).for_each(|(f, px)| s.save(px, &format!("thick-all-{f:03}")));
    let d = dir("space_thick");
    let file = d.join("p.rustcut");
    s.p.save(&file).unwrap();
    let back = Project::load(&file).unwrap();
    assert_eq!(back, s.p);
    // the same out of a file, by another renderer, in any order, and after a rough one was drawn
    let mut other = Stage { gpu: s.gpu.clone(), r: Renderer::new(s.gpu.clone()), p: back };
    for i in [3, 1, 0, 2] {
        other.r.quick = true;
        other.shot(frames[i]);
        other.r.quick = false;
        assert!(other.shot(frames[i]) == want[i], "frame {} by another renderer", frames[i]);
    }
    let all = s.p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    let mut inside = s.p.clone();
    inside.make_compound(&all).unwrap();
    for (f, want) in frames.iter().zip(&want) {
        same(want, &s.shot_of(&inside, *f), &format!("frame {f} of the compound clip"));
    }
    // and what an export writes is what the player shows at rest
    let out = d.join("one.png");
    crate::export::tests::go(&s.p, &out, |x| (x.format, x.range) = (crate::export::Format::Png, Some((40, 41)))).unwrap();
    let px = crate::export::tests::decode(&out, &["-f", "rawvideo", "-pix_fmt", "rgb24"]);
    let shown: Vec<u8> = want[1].chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    assert_eq!(px.len(), shown.len());
    assert!(px == shown, "the export differs from the preview");
    clear(&d);
}

/// Not a test: all looks on a title into `shots/`, from the front and from the side. `ONLY=gold` for some
#[test]
#[ignore]
fn sheet_of_solids() {
    let only = std::env::var("ONLY").unwrap_or_default();
    let dark = std::env::var_os("ROOM").is_none();
    for what in SOLID_PRESETS.iter().filter(|w| w.found(&only)) {
        let mut all = vec![];
        for (turn, lean) in [(0.0, 0.0), (-35.0, 10.0), (70.0, 15.0)] {
            let mut s = Stage::new();
            (s.p.w, s.p.h) = (1920, 1080);
            let mut ground = MATERIAL_PRESETS[if dark { 6 } else { 9 }].clip(s.p.fps, 0);
            ground.len = 150;
            s.add(ground);
            let mut c = what.title(&s.p);
            if let Kind::Text(t) = &mut c.kind {
                (t.text, t.size) = ("Rag3&".into(), 430.0);
            }
            c.params.clear();
            let c = Clip { ..c };
            s.deep(c, &[(Param::TurnY, turn), (Param::TurnX, lean)]);
            let p = s.p.clone();
            assert!(s.r.draw(&p, 0, (1280, 720), true));
            all.extend(s.r.grab(false).read(&s.gpu).unwrap());
        }
        let raw = std::env::temp_dir().join("rustcut-a515-solid");
        std::fs::write(&raw, all).unwrap();
        let out = format!("shots/solid-{}.png", what.name.to_lowercase().replace(' ', "-"));
        make(&["-f", "rawvideo", "-pix_fmt", "rgba", "-s", "1280x2160", "-i", raw.to_str().unwrap()], Path::new(&out));
        std::fs::remove_file(raw).unwrap();
    }
}

/// Not a test: how long a frame takes. `cargo test cost_of_space -- --ignored --nocapture`, with `RAW=folder` it keeps the
/// pictures there and says the next time how far off the new ones are. `QUICK=1` as while playing.
#[test]
#[ignore]
fn cost_of_space() {
    let mut s = Stage::new();
    (s.p.w, s.p.h) = (1920, 1080);
    for i in 0..10 {
        let mut c = ShapePreset::find("Rectangle").unwrap().clip(s.p.fps);
        c.draws_itself(None);
        (c.anim(Param::X).v, c.anim(Param::Y).v) = ((i % 5) as f32 * 0.18 - 0.36, (i / 5) as f32 * 0.3 - 0.15);
        s.add(c);
    }
    s.r.quick = std::env::var_os("QUICK").is_some();
    let time = |what: &str, s: &mut Stage| {
        let gpu = s.gpu.clone();
        let mut run = |n: i64| {
            let from = std::time::Instant::now();
            for f in 0..n {
                assert!(s.r.draw(&s.p, f * 17 % 100, (1920, 1080), true));
            }
            let px = s.r.grab(false).read(&gpu).unwrap();
            let took = from.elapsed();
            if let Some(d) = std::env::var_os("RAW").filter(|_| n > 1) {
                let file = Path::new(&d).join(what.replace(' ', "-"));
                match std::fs::read(&file) {
                    Ok(old) => {
                        let off = |by: u8| px.iter().zip(&old).filter(|(a, b)| a.abs_diff(**b) > by).count();
                        let most = px.iter().zip(&old).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                        println!("  off by {most} at most, more than 1: {}, more than 2: {}, more than 4: {}", off(1), off(2), off(4));
                    }
                    Err(_) => std::fs::write(file, px).unwrap(),
                }
            }
            took.as_secs_f64() * 1000.0 / n as f64
        };
        run(1);
        println!("{what}: {:.1} ms", run(6));
    };
    time("10 flat layers", &mut s);
    s.p.tracks.iter_mut().flat_map(|t| &mut t.clips).enumerate().for_each(|(i, c)| {
        c.stand(true);
        c.anim(Param::Z).v = i as f32 * 0.1;
    });
    time("in space", &mut s);
    let cam = s.stage("camera", &[], &[]);
    s.p.clip_mut(cam).unwrap().anim(Param::TurnY).keys = line((0, -40.0), (99, 40.0));
    time("with a camera", &mut s);
    s.p.tracks[..10].iter_mut().flat_map(|t| &mut t.clips).enumerate().for_each(|(i, c)| c.anim(Param::TurnY).v = i as f32 * 20.0);
    time("turned, some cross", &mut s);
    let sun = s.stage("light_sun", &[], &[]);
    time("with a sun and shadows", &mut s);
    s.p.clip_mut(sun).unwrap().off = true;
    let blur = s.p.clip(cam).unwrap().effect(STAGE).unwrap().slot("blur", 0).unwrap();
    s.p.clip_mut(cam).unwrap().anim_mut(blur).unwrap().v = 1.0;
    time("out of focus", &mut s);
    s.p.clip_mut(sun).unwrap().off = false;
    time("all of it", &mut s);
    // a title that fills most of the picture
    s.p.tracks.clear();
    let gold = SOLID_PRESETS.iter().find(|w| w.name == "Gold").unwrap();
    let mut c = gold.title(&s.p);
    c.stand(true);
    let id = s.add(c);
    let keys = std::mem::take(&mut s.p.clip_mut(id).unwrap().anim(Param::TurnY).keys);
    time("a gold title that stands still", &mut s);
    s.p.clip_mut(id).unwrap().anim(Param::TurnY).keys = keys;
    time("a gold title that turns", &mut s);
    s.p.shutter = 180.0;
    time("with motion blur", &mut s);
    s.p.shutter = 0.0;
    let ids = [id].into();
    let room = SPACE_PRESETS.iter().find(|w| w.name == "Title in a room").unwrap();
    s.p.put_in_space(room, &ids, 0, 0.1);
    time("in a room", &mut s);
    s.p.clip_mut(id).unwrap().thicken(false);
    time("a flat title in a room", &mut s);
    let all: Vec<Id> = s.p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.light().is_some()).map(|c| c.id).collect();
    all.into_iter().for_each(|id| s.p.clip_mut(id).unwrap().off = true);
    time("and without light", &mut s);
    let floor = s.p.tracks.iter().flat_map(|t| &t.clips).find(|c| c.is_floor()).unwrap().id;
    s.p.clip_mut(floor).unwrap().masks.clear();
    time("and the floor without its soft edge", &mut s);
}
