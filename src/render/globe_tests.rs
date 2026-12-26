//! What is seen of a 360° picture, compared with where one looks.
use super::*;
use crate::export::tests::put;
use crate::media::tests::{clear, dir, make};
use crate::model::*;
use std::path::Path;

/// 720 x 360: red says how far around it is from the left edge to the right one, green how far down
const MAP: &str = "color=black:s=720x360:r=30:d=2,format=gbrp,geq=r='round(X*255/719)':g='round(Y*255/359)':b='0'";

struct Around {
    gpu: Gpu,
    r: Renderer,
    p: Project,
    id: Id,
}

impl Around {
    fn new(d: &Path, size: (u32, u32)) -> Around {
        let file = d.join("map.png");
        make(&["-f", "lavfi", "-i", MAP, "-frames:v", "1"], &file);
        let gpu = Gpu::headless().unwrap();
        let mut p = Project { w: size.0, h: size.1, magnetic: false, ..Default::default() };
        let id = put(&mut p, 0, &file, 0, 60, 0);
        p.clip_mut(id).unwrap().look_around(true);
        Around { r: Renderer::new(gpu.clone()), gpu, p, id }
    }
    fn set(&mut self, values: &[(&str, f32)]) {
        for (key, v) in values {
            let c = self.p.clip_mut(self.id).unwrap();
            let s = c.effect(GLOBE).unwrap().slot(key, 0).unwrap();
            c.anim_mut(s).unwrap().v = *v;
        }
    }
    fn shot(&mut self) -> Vec<u8> {
        assert!(self.r.draw(&self.p, 0, (self.p.w, self.p.h), true));
        self.r.grab(false).read(&self.gpu).unwrap()
    }
    /// which way is seen at a pixel: degrees around from the middle of the picture, and up
    fn way(&self, px: &[u8], x: u32, y: u32) -> [f32; 2] {
        let p = &px[((y * self.p.w + x) * 4) as usize..][..2];
        [(p[0] as f32 / 255.0 - 0.5) * 360.0, (0.5 - p[1] as f32 / 255.0) * 180.0]
    }
}

#[track_caller]
fn near(a: [f32; 2], b: [f32; 2], what: &str) {
    let around = (a[0] - b[0] + 540.0).rem_euclid(360.0) - 180.0;
    // a step of a colour is 1.4 degrees around and 0.7 down, and on its way through a video each is off by up to three
    assert!(around.abs() < 3.0 && (a[1] - b[1]).abs() < 2.2, "{what}: {a:?} instead of {b:?}");
}

#[test]
fn one_sees_where_one_looks() {
    let d = dir("globe_flat");
    let mut s = Around::new(&d, (640, 360));
    let px = s.shot();
    near(s.way(&px, 320, 180), [0.0, 0.0], "straight on");
    // a lens of 90 degrees over the longer side, and as many pixels to the side are as many degrees up
    near(s.way(&px, 639, 180), [45.0, 0.0], "the right edge");
    near(s.way(&px, 0, 180), [-45.0, 0.0], "the left edge");
    near(s.way(&px, 320, 0), [0.0, (180.0f32 / 320.0).atan().to_degrees()], "the upper edge");
    s.set(&[("turn", 60.0)]);
    let px = s.shot();
    near(s.way(&px, 320, 180), [60.0, 0.0], "turned to the right");
    s.set(&[("turn", 0.0), ("tilt", 30.0)]);
    let px = s.shot();
    near(s.way(&px, 320, 180), [0.0, 30.0], "up");
    // behind, where both ends of the picture meet, there is no line
    s.set(&[("turn", 180.0), ("tilt", 0.0), ("angle", 60.0)]);
    let px = s.shot();
    near(s.way(&px, 640 * 3 / 4, 180), [180.0 + 0.5f32.atan2(3f32.sqrt()).to_degrees(), 0.0], "right of what is behind");
    let green: Vec<u8> = (300..340).map(|x| px[(180 * 640 + x) * 4 + 1]).collect();
    assert!(green.iter().all(|g| g.abs_diff(127) <= 2), "{green:?}");
    // level: turned clockwise by a quarter, what was up is on the right
    s.set(&[("turn", 0.0), ("angle", 90.0), ("roll", 90.0)]);
    let px = s.shot();
    near(s.way(&px, 639, 180), [0.0, 45.0], "rolled");
    // a narrower lens is closer
    s.set(&[("roll", 0.0), ("angle", 30.0)]);
    let px = s.shot();
    near(s.way(&px, 639, 180), [15.0, 0.0], "a long lens");
    clear(&d);
}

#[test]
fn a_small_planet_has_the_ground_in_its_middle() {
    let d = dir("globe_planet");
    let mut s = Around::new(&d, (360, 360));
    s.set(&[("view", 1.0)]);
    let px = s.shot();
    let [_, up] = s.way(&px, 180, 180);
    assert!(up < -87.0, "straight down in the middle: {up}");
    // the horizon is a circle: as far in every direction, and further out there is sky
    let horizon =
        |s: &Around, dx: i32, dy: i32| (0..180).find(|r| s.way(&px, (180 + dx * r) as u32, (180 + dy * r) as u32)[1] > 0.0).unwrap();
    let all = [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(x, y)| horizon(&s, x, y));
    assert!(all.iter().all(|r| (r - all[0]).abs() <= 2), "{all:?}");
    assert!((all[0] as f32 - 180.0 / 1.35).abs() < 2.0, "{all:?}");
    // what is in front is at the top
    near([s.way(&px, 180, 180 - all[0] as u32)[0], 0.0], [0.0, 0.0], "front");
    s.set(&[("size", 0.5)]);
    let px = s.shot();
    let smaller = (0..180).find(|r| s.way(&px, 180 + r, 180)[1] > 0.0).unwrap();
    assert!((smaller as i32 * 2 - all[0]).abs() <= 2, "half as large: {smaller} and {all:?}");
    clear(&d);
}

#[test]
fn a_timeline_that_is_all_around_keeps_all_of_it() {
    let d = dir("globe_whole");
    let mut s = Around::new(&d, (720, 360));
    let file = s.p.media[0].clone();
    s.p.media[0] = Media { globe: true, ..file };
    s.p.go_around(true, (720, 360));
    let px = s.shot();
    for (x, y) in [(5, 180), (360, 20), (360, 340), (715, 60), (200, 100)] {
        let want = [(x as f32 / 719.0 - 0.5) * 360.0, (0.5 - y as f32 / 359.0) * 180.0];
        near(s.way(&px, x, y), want, &format!("at {x} {y}"));
    }
    // turned to the right the front is further left
    s.set(&[("turn", 90.0)]);
    let px = s.shot();
    near(s.way(&px, 360, 180), [90.0, 0.0], "turned");
    near(s.way(&px, 180, 180), [0.0, 0.0], "the front");

    // Something flat that stands there looks flat to somebody who looks at it. A square of 60 px, a quarter around and 30 degrees up.
    let mut c = ShapePreset::find("Rectangle").unwrap().clip(s.p.fps);
    c.draws_itself(None);
    let mut plain = Around { gpu: s.gpu.clone(), r: Renderer::new(s.gpu.clone()), p: s.p.clone(), id: s.id };
    c.id = s.p.id();
    (c.anim(Param::X).v, c.anim(Param::Y).v) = (0.25, -30.0 / 180.0);
    c.anim(Param::Scale).v = 0.5;
    let without = s.shot();
    s.p.place_on_top(c);
    let with = s.shot();
    // where it is, in degrees around and up
    let hit =
        |x: u32, y: u32| (0..3).any(|i| without[((y * 720 + x) * 4 + i) as usize].abs_diff(with[((y * 720 + x) * 4 + i) as usize]) > 30);
    assert!(hit(540, 120), "it is where it was put");
    // its lower edge is nearly straight there, on the sphere higher up it gets wider
    let wide = |y: u32| (400..700).filter(|x| hit(*x, y)).count();
    let rows: Vec<usize> = (60..180).map(wide).collect();
    let first = rows.iter().position(|w| *w > 0).unwrap();
    let last = rows.iter().rposition(|w| *w > 0).unwrap();
    assert!(rows[first + 10] > rows[last - 10] + 5, "bent as it has to be: {rows:?}");
    // looked at straight on it is a rectangle again
    let mut e = VisualEffect::new(GLOBE, &VIEW);
    for (key, v) in [("turn", 90.0), ("tilt", 30.0), ("angle", 60.0)] {
        let s = e.slot(key, 0).unwrap();
        let Slot::Effect(_, value, _) = s else { unreachable!() };
        e.values.insert(value.key.into(), vec![Anim { v, ..Default::default() }]);
    }
    let look = Clip { globe: Some(e), ..Clip::new(1, Kind::Media(1), 0, 9) }.globe_at(0.0).unwrap();
    s.r.look_around(&look, (640, 360));
    let t = s.r.shown(true).clone();
    let seen = read(&mut s.r, &s.gpu, t);
    let base = {
        plain.shot();
        plain.r.look_around(&look, (640, 360));
        let t = plain.r.shown(true).clone();
        read(&mut plain.r, &plain.gpu, t)
    };
    let hit = |x: usize, y: usize| (0..3).any(|i| seen[(y * 640 + x) * 4 + i].abs_diff(base[(y * 640 + x) * 4 + i]) > 30);
    let row = |y: usize| {
        let all: Vec<usize> = (0..640).filter(|x| hit(*x, y)).collect();
        (all[0], all[all.len() - 1])
    };
    let rows: Vec<usize> = (0..360).filter(|y| (0..640).any(|x| hit(x, *y))).collect();
    let (top, low) = (rows[0] + 6, rows[rows.len() - 1] - 6);
    let ((a, b), (c, e)) = (row(top), row(low));
    assert!(a.abs_diff(c) <= 3 && b.abs_diff(e) <= 3, "{a}..{b} above and {c}..{e} below");
    assert!((a + b).abs_diff(640) <= 6 && (top + low).abs_diff(360) <= 6, "in the middle: {a}..{b}, {top}..{low}");
    clear(&d);
}

fn read(r: &mut Renderer, gpu: &Gpu, t: eframe::wgpu::Texture) -> Vec<u8> {
    let mine = std::mem::replace(&mut r.target, t);
    let px = r.grab(false).read(gpu).unwrap();
    r.target = mine;
    px
}
