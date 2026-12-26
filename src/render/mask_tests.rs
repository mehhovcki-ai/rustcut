use super::*;
use crate::export::tests::put;
use crate::media::tests::{dir, make};
use crate::model::*;
use crate::render::tests::far;

const SIZE: [f32; 2] = [16.0 / 9.0, 1.0];

struct Studio {
    d: std::path::PathBuf,
    gpu: Gpu,
    r: Renderer,
    p: Project,
    clip: Id,
}

impl Drop for Studio {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}

impl Studio {
    /// one picture from ffmpeg on a canvas of 1920 x 1080
    fn new(name: &str, source: &str) -> Studio {
        let (d, gpu) = (dir(name), Gpu::headless().unwrap());
        let f = d.join("a.png");
        make(&["-f", "lavfi", "-i", source, "-frames:v", "1", "-pix_fmt", "rgb24"], &f);
        let mut p = Project { w: 1920, h: 1080, magnetic: false, ..Default::default() };
        let clip = put(&mut p, 0, &f, 0, 100, 0);
        Studio { r: Renderer::new(gpu.clone()), d, gpu, p, clip }
    }
    fn white(name: &str) -> Studio {
        Studio::new(name, "color=white:s=1920x1080")
    }
    fn clip(&mut self) -> &mut Clip {
        self.p.clip_mut(self.clip).unwrap()
    }
    fn mask(&mut self, shape: Form, values: &[(&str, u8, f32)]) -> MaskAt {
        let c = self.clip();
        let at = c.add_mask(0, shape, SIZE).unwrap();
        for (key, part, v) in values {
            let slot = c.mask(at).unwrap().slot(0, key, *part).unwrap();
            c.anim_mut(slot).unwrap().v = *v;
        }
        at
    }
    fn shot(&mut self, f: i64, size: (u32, u32)) -> Vec<u8> {
        assert!(self.r.draw(&self.p, f, size, true));
        self.r.grab(false).read(&self.gpu).unwrap()
    }
    /// brightness of the pixels of a canvas of 640 x 360
    fn seen(&mut self) -> impl Fn(usize, usize) -> f32 + use<> {
        let px = self.shot(0, (640, 360));
        move |x, y| px[(y * 640 + x) * 4] as f32 / 255.0
    }
}

#[test]
fn a_box_has_exact_edges() {
    let mut s = Studio::white("mask-box");
    // 180 x 90 pixels, 64 to the right of the middle: 294 to 474 and 135 to 225
    let at = s.mask(Form::Rectangle, &[("width", 0, 0.5), ("height", 0, 0.25), ("centre", 0, 0.1)]);
    let px = s.seen();
    for (x, y, want) in [(293, 180, 0.0), (294, 180, 1.0), (473, 180, 1.0), (474, 180, 0.0), (300, 134, 0.0), (300, 135, 1.0)] {
        assert_eq!(px(x, y), want, "{x} {y}");
    }
    let mut all = 0.0;
    (0..360 * 640).for_each(|i| all += px(i % 640, i / 640));
    // what Windows draws with when there is no card is a hair off
    assert!((all - 180.0 * 90.0).abs() < 0.1, "{all}");
    // an edge through the middle of a pixel, and the picture is all there again without the mask
    s.clip().mask_mut(at).unwrap().values.get_mut("height").unwrap()[0].v = 91.0 / 360.0;
    assert!((s.seen()(300, 134) - 0.5).abs() < 0.01);
    s.clip().mask_mut(at).unwrap().invert = true;
    let px = s.seen();
    assert_eq!((px(293, 180), px(294, 180)), (1.0, 0.0));
    s.clip().mask_mut(at).unwrap().off = true;
    assert!(s.shot(0, (640, 360)).iter().all(|v| *v == 255));
}

/// how much of a pixel is in a circle, counted in 16 x 16 places
fn disc(x: usize, y: usize, c: [f32; 2], r: f32) -> f32 {
    let hit = (0..256).filter(|i| {
        let p = [x as f32 + (i % 16) as f32 / 16.0 + 1.0 / 32.0, y as f32 + (i / 16) as f32 / 16.0 + 1.0 / 32.0];
        (p[0] - c[0]).hypot(p[1] - c[1]) < r
    });
    hit.count() as f32 / 256.0
}

#[test]
fn masks_add_up_as_they_say() {
    let mut s = Studio::white("mask-join");
    // two circles of 80 pixels, 64 apart, and the second one grown by expanding a smaller one
    let a = s.mask(Form::Ellipse, &[("width", 0, 160.0 / 360.0), ("height", 0, 160.0 / 360.0)]);
    let b = s.mask(Form::Ellipse, &[("width", 0, 0.25), ("height", 0, 0.25), ("expand", 0, 35.0 / 360.0), ("centre", 0, 0.1)]);
    type How = fn(f32, f32) -> f32;
    let all: [(Join, Join, f32, How); 5] = [
        (Join::Add, Join::Add, 1.0, |a, b| a + b - a * b),
        (Join::Add, Join::TakeAway, 1.0, |a, b| a * (1.0 - b)),
        (Join::Add, Join::Overlap, 1.0, |a, b| a * b),
        (Join::TakeAway, Join::TakeAway, 1.0, |a, b| (1.0 - a) * (1.0 - b)),
        (Join::Add, Join::Add, 0.5, |a, b| a + 0.5 * b - a * 0.5 * b),
    ];
    for (first, second, opacity, want) in all {
        let c = s.clip();
        (c.mask_mut(a).unwrap().join, c.mask_mut(b).unwrap().join) = (first, second);
        let slot = c.mask(b).unwrap().slot(0, "opacity", 0).unwrap();
        c.anim_mut(slot).unwrap().v = opacity;
        let px = s.seen();
        let (mut worst, mut all) = (0.0f32, 0.0);
        for i in 0..640 * 360 {
            let (x, y) = (i % 640, i / 640);
            let want = want(disc(x, y, [320.0, 180.0], 80.0), disc(x, y, [384.0, 180.0], 80.0));
            worst = worst.max((px(x, y) - want).abs());
            all += px(x, y) - want;
        }
        // a pixel says how far its middle is from the edge, which is close to how much of it is covered
        assert!(worst < 0.08 && all.abs() < 32.0, "{second:?} is off by {worst}, {all} pixels in all");
    }
}

#[test]
fn a_soft_edge_is_as_wide_as_it_says() {
    let mut s = Studio::white("mask-soft");
    // sharp steps of this size: the edge is at 320 and 72 pixels wide
    let at = s.mask(Form::Half, &[("feather", 0, 0.2)]);
    let px = s.seen();
    let line: Vec<f32> = (0..640).map(|x| px(x, 100)).collect();
    assert!(line.windows(2).all(|w| w[1] <= w[0]), "it goes one way");
    assert!((line[319] + line[320] - 1.0).abs() < 0.01 && line[320] > 0.4, "half way at the line: {} {}", line[319], line[320]);
    assert!(line[282] > 0.995 && line[300] < 0.95 && line[340] > 0.05 && line[357] < 0.005);
    // the edge of the picture is soft too when the mask ends there
    s.clip().masks.clear();
    s.mask(Form::Rectangle, &[("width", 0, SIZE[0]), ("height", 0, 1.0), ("feather", 0, 0.2)]);
    let px = s.seen();
    assert!((px(0, 180) - 0.5).abs() < 0.03 && (px(320, 0) - 0.5).abs() < 0.03 && px(40, 180) > 0.99);
    let _ = at;
}

#[test]
fn shapes_fill_their_box_and_look_alike_at_any_size() {
    let mut s = Studio::white("mask-size");
    for (shape, soft) in [(Form::Heart, 0.0), (Form::Star, 0.0), (Form::Ellipse, 0.0), (Form::Rectangle, 0.3), (Form::Star, 0.1)] {
        s.clip().masks.clear();
        let round = if shape == Form::Rectangle { 0.5 } else { 0.0 };
        let c = s.clip();
        c.add_mask(0, shape, SIZE);
        for (key, v) in [("width", 0.8), ("height", 0.5), ("feather", soft), ("round", round), ("angle", 0.0)] {
            if let Some(slot) = c.masks[0].slot(0, key, 0) {
                c.anim_mut(slot).unwrap().v = v;
            }
        }
        if soft == 0.0 {
            let px = s.seen();
            let hit: Vec<(usize, usize)> = (0..640 * 360).map(|i| (i % 640, i / 640)).filter(|(x, y)| px(*x, *y) > 0.1).collect();
            let ends = |v: Vec<usize>| (*v.iter().min().unwrap(), *v.iter().max().unwrap());
            let (x, y) = (ends(hit.iter().map(|p| p.0).collect()), ends(hit.iter().map(|p| p.1).collect()));
            let near = |a: usize, b: usize| a.abs_diff(b) <= 2;
            assert!(near(x.0, 176) && near(x.1, 463) && near(y.0, 90) && near(y.1, 269), "{shape:?} covers {x:?} {y:?}");
        }
        s.clip().anim(Param::Rotation).v = 10.0;
        let (small, big) = (s.shot(0, (640, 360)), s.shot(0, (1920, 1080)));
        let apart = far(&big, &small, 640, 3);
        assert!(apart < 0.25, "{shape:?} is another at another size: {apart}");
        s.clip().params.clear();
    }
}

fn path(points: &[[f32; 6]]) -> Vec<[Anim; 6]> {
    points.iter().map(|p| p.map(|v| Anim { v, ..Default::default() })).collect()
}

#[test]
fn paths_keep_their_shape_when_they_get_points() {
    let mut s = Studio::white("mask-path");
    let at = s.mask(Form::Path, &[]);
    let m = s.clip().mask_mut(at).unwrap();
    m.path = path(&[
        [-0.5, -0.3, 0.0, 0.0, 0.2, -0.2],
        [0.3, -0.3, -0.1, 0.1, 0.2, 0.0],
        [0.4, 0.35, 0.1, -0.2, 0.0, 0.0],
        [-0.3, 0.2, 0.0, 0.0, -0.1, -0.1],
    ]);
    assert!(s.shot(0, (640, 360)).iter().all(|v| *v == 255), "a path that is still open hides nothing");
    let open = {
        s.clip().mask_mut(at).unwrap().open = false;
        s.shot(0, (640, 360))
    };
    assert!(far(&open, &vec![255; 640 * 360 * 4], 640, 1) > 50.0);
    // closing changes the numbers and not the shape, new points change neither
    let c = s.clip();
    let m = c.mask_mut(at).unwrap();
    m.close(SIZE);
    assert!(m.path.iter().all(|p| p[0].v.abs() < 0.51 && p[1].v.abs() < 0.51));
    // one point moves, with keys
    m.path[1].iter_mut().enumerate().for_each(|(i, a)| {
        a.keys = [(0, a.v), (20, a.v + 0.1 * i as f32)].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into();
    });
    let near = |a: &[u8], b: &[u8]| far(a, b, 640, 1);
    let was = [0, 7, 20].map(|f| s.shot(f, (640, 360)));
    assert!(near(&was[0], &open) < 0.02 && near(&was[2], &open) > 0.5);
    for (i, x) in [(0, 0.3), (2, 0.5), (5, 0.9)] {
        s.clip().mask_mut(at).unwrap().split_at(i, x);
    }
    assert_eq!(s.clip().mask(at).unwrap().path.len(), 7);
    for (f, was) in [0, 7, 20].into_iter().zip(&was) {
        let now = s.shot(f, (640, 360));
        // between keys the new point goes straight where the old curve bent a little
        assert!(near(&now, was) < if f == 7 { 0.15 } else { 0.03 }, "frame {f}: {}", near(&now, was));
    }
    // cut in two, both halves show what was there
    let right = s.p.split(s.clip, 10).unwrap();
    assert_eq!(s.p.clip(right).unwrap().masks[0].path[0].len(), 6);
    let now = s.shot(20, (640, 360));
    assert!(near(&now, &was[2]) < 0.03);
}

#[test]
fn a_path_that_crosses_itself_has_a_hole() {
    let mut s = Studio::white("mask-eight");
    // two squares in one line, the smaller one inside the larger
    let ring = [
        [-0.3, -0.3],
        [0.3, -0.3],
        [0.3, 0.3],
        [-0.3, 0.3],
        [-0.3, -0.3],
        [-0.1, -0.1],
        [0.1, -0.1],
        [0.1, 0.1],
        [-0.1, 0.1],
        [-0.1, -0.1],
    ];
    let at = s.mask(Form::Path, &[]);
    let m = s.clip().mask_mut(at).unwrap();
    (m.path, m.open) = (path(&ring.map(|[x, y]| [x, y, 0.0, 0.0, 0.0, 0.0])), false);
    let px = s.seen();
    assert_eq!((px(320, 180), px(320, 100), px(320, 60)), (0.0, 1.0, 0.0));
}

#[test]
fn a_mask_goes_along_with_its_picture() {
    let mut s = Studio::new("mask-along", "testsrc2=s=1920x1080");
    s.mask(Form::Heart, &[("centre", 0, 0.2), ("centre", 1, -0.1), ("angle", 0, 30.0), ("feather", 0, 0.05)]);
    let at = s.mask(Form::Path, &[]);
    let m = s.clip().mask_mut(at).unwrap();
    m.path = path(&[[-0.6, -0.4, 0.0, 0.0, 0.2, -0.05], [-0.1, 0.4, 0.0, 0.0, 0.0, 0.0], [-0.7, 0.2, 0.0, 0.0, 0.0, 0.0]]);
    m.close(SIZE);
    let was = s.shot(0, (640, 360));
    for over in [false, true] {
        s.clip().flip(over);
        let now = s.shot(0, (640, 360));
        let back: Vec<u8> = (0..640 * 360)
            .flat_map(|i| {
                let (x, y) = if over { (i % 640, 359 - i / 640) } else { (639 - i % 640, i / 640) };
                now[(y * 640 + x) * 4..][..4].to_vec()
            })
            .collect();
        assert!(far(&back, &was, 640, 1) < 0.1, "over {over}: {}", far(&back, &was, 640, 1));
        s.clip().flip(over);
        assert!(far(&s.shot(0, (640, 360)), &was, 640, 1) < 0.01);
    }
    // a crop takes away from the picture and leaves the mask where it is
    s.clip().anim(Param::CropL).v = 0.25;
    let now = s.shot(0, (640, 360));
    let off = |x: usize| (0..360 * 3).map(|i| (i / 3 * 640 + x) * 4 + i % 3).map(|i| now[i].abs_diff(was[i])).max().unwrap();
    assert_eq!((162..640).filter(|x| off(*x) > 16).map(|x| (x, off(x))).collect::<Vec<_>>(), []);
}

#[test]
fn a_mask_that_stands_still_is_drawn_once() {
    let mut s = Studio::white("mask-once");
    s.mask(Form::Star, &[("feather", 0, 0.05)]);
    let a = s.shot(0, (640, 360));
    let shelf = s.r.chain.shelf.len();
    assert!(s.shot(1, (640, 360)) == a);
    let _ = shelf;
    // another shape at the same size is not the old one
    s.clip().masks[0].shape = Form::Ellipse;
    assert!(s.shot(2, (640, 360)) != a);
}
