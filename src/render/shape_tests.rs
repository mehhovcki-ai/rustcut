use super::shape::draw;
use super::*;
use crate::export::tests::put;
use crate::media::tests::{clear, dir};
use crate::model::*;

fn clip(name: &str, change: &[(&str, f32)]) -> Clip {
    let mut c = ShapePreset::find(name).unwrap().clip(Fps { num: 30, den: 1 });
    c.draws_itself(None);
    change.iter().for_each(|(key, v)| set(&mut c, key, *v));
    c
}
fn set(c: &mut Clip, key: &str, v: f32) {
    let all = c.picture_slots();
    let find = |s: &&Slot| matches!(s, Slot::Effect(_, k, 0) | Slot::Mask(_, k, 0) if k.key == key);
    let s = *all.iter().find(find).unwrap_or_else(|| panic!("{key} is not there"));
    c.anim_mut(s).unwrap().v = v;
}
const WIDE: f32 = 16.0 / 9.0;

/// how much of a canvas height squared is covered
fn area(c: &Clip, t: f64, unit: f32) -> f32 {
    let (f, unit) = draw(&c.shape_at(t, WIDE).unwrap(), unit, &mut None);
    f.data.chunks(4).map(|p| p[3] as f32 / 255.0).sum::<f32>() / unit / unit
}
fn near(a: f32, b: f32, by: f32) {
    assert!((a - b).abs() <= by, "{a} instead of {b}");
}

#[test]
fn surfaces_and_lines_have_their_size() {
    let pi = std::f32::consts::PI;
    for unit in [360.0, 1080.0] {
        let all = |name, change: &[(&str, f32)]| area(&clip(name, change), 0.0, unit);
        // half a pixel along its edge is as good as it gets
        let by = 1.0 / unit;
        near(all("Rectangle", &[]), 0.15, 0.0001);
        near(all("Rectangle", &[("round", 1.0)]), 0.2 * 0.3 + pi * 0.15 * 0.15, 0.001);
        near(all("Dot", &[]), pi * 0.15 * 0.15, 0.001);
        // half of the base times the height
        near(all("Triangle", &[]), 0.16 * 0.277, 0.001);
        near(all("Hexagon", &[]), 0.277 * 0.24, 0.001);
        // a line around it with sharp corners lies half inside and half outside
        near(all("Rectangle", &[("thick", 0.02), ("ends", 0.0)]), 0.52 * 0.32, 0.0002);
        near(all("Rectangle", &[("thick", 0.02), ("fill", 0.0), ("ends", 0.0)]), 0.52 * 0.32 - 0.48 * 0.28, 0.0002);
        // sharp corners of less than 90 degrees: a larger triangle, each side 0.01 further out
        let (inner, outer) = (all("Triangle", &[]), all("Triangle", &[("thick", 0.02), ("ends", 0.0)]));
        let grown = 1.0 + 0.02 * 3f32.sqrt() / 0.32;
        near(outer / inner, grown * grown, 0.004);
        near(all("Line", &[("thick", 0.1), ("ends", 0.0)]), 0.05, 0.0002);
        near(all("Line", &[("thick", 0.1)]), 0.05 + pi * 0.05 * 0.05, 0.0005);
        // ten dashes and nine gaps, the last piece is what is left
        near(all("Line", &[("thick", 0.04), ("ends", 0.0), ("dash", 0.03), ("gap", 0.02)]), 0.3 * 0.04, 0.0002);
        near(all("Circle", &[("thick", 0.02)]), pi * 0.34 * 0.02, by * 0.2);
        // a dot for every step and one at the start
        near(all("Dotted line", &[("thick", 0.02), ("gap", 0.05), ("dash", 0.0001)]), 10.0 * pi * 0.01 * 0.01, 0.0004);
    }
}

#[test]
fn a_line_draws_itself() {
    let part = |name: &str, change: &[(&str, f32)], from: f32, to: f32| {
        let mut c = clip(name, change);
        (set(&mut c, "start", from), set(&mut c, "end", to));
        area(&c, 0.0, 1080.0)
    };
    let flat: &[(&str, f32)] = &[("thick", 0.02), ("ends", 0.0)];
    for (name, all) in [("Line", 0.01), ("Circle", std::f32::consts::PI * 0.34 * 0.02)] {
        near(part(name, flat, 0.0, 0.0), 0.0, 0.0);
        near(part(name, flat, 0.0, 0.5), all / 2.0, 0.0002);
        near(part(name, flat, 0.25, 0.5), all / 4.0, 0.0002);
        near(part(name, flat, 0.0, 1.0), all, 0.0002);
        // pulled past each other they mean the same
        near(part(name, flat, 0.5, 0.25), all / 4.0, 0.0002);
    }
    // the arrowhead is always at the end of what is drawn, and grows out of the start
    let c = |to| {
        let mut c = clip("Arrow", &[]);
        set(&mut c, "end", to);
        let (f, _) = draw(&c.shape_at(0.0, WIDE).unwrap(), 1000.0, &mut None);
        let seen = |x: usize| (0..f.h as usize).filter(|y| f.data[(y * f.w as usize + x) * 4 + 3] > 127).count();
        let columns: Vec<usize> = (0..f.w as usize).map(seen).collect();
        let last = columns.iter().rposition(|n| *n > 0).unwrap_or(0) as f32 - f.w as f32 / 2.0;
        (last, columns.into_iter().max().unwrap())
    };
    near(c(1.0).0, 250.0, 4.0);
    near(c(0.5).0, 0.0, 4.0);
    // as high as the head is, with its round corners
    near(c(1.0).1 as f32, 4.0 * 18.0 + 9.0, 3.0);
    assert!(c(0.05).1 < c(0.5).1);
    assert_eq!(c(0.0).1, 0);
    // dashes do not walk while the line is drawn: what was there is still there
    let mut c = clip("Line", &[("thick", 0.02), ("ends", 0.0), ("dash", 0.03), ("gap", 0.02)]);
    let mut shot = |from: f32, to: f32| {
        (set(&mut c, "start", from), set(&mut c, "end", to));
        draw(&c.shape_at(0.0, WIDE).unwrap(), 1000.0, &mut None).0.data.clone()
    };
    let all = shot(0.0, 1.0);
    for (from, to) in [(0.0, 0.63), (0.37, 1.0)] {
        assert!(shot(from, to).iter().zip(&all).all(|(a, b)| *a <= b.saturating_add(2)), "{from} to {to}");
    }
}

#[test]
fn shapes_on_the_canvas() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let mut p = Project { w: 1920, h: 1080, ..Default::default() };
    let mut c = clip("Rectangle", &[("fill", 2.0), ("angle", 0.0)]);
    (c.id, c.start) = (p.id(), 0);
    for (i, (one, two)) in [(0.0, 1.0), (0.25, 0.5), (1.0, 0.0)].into_iter().enumerate() {
        let s = c.shape_mut().unwrap();
        s.set("colour", std::array::from_fn(|k| if k == i { one } else { (k == 3) as u8 as f32 }));
        s.set("second", std::array::from_fn(|k| if k == i { two } else { (k == 3) as u8 as f32 }));
        p.tracks[0].clips = vec![c.clone()];
        for size in [(640, 360), (1920, 1080)] {
            assert!(r.draw(&p, 0, size, true));
            let px = r.grab(false).read(&gpu).unwrap();
            let at = |x: f32, y: f32| {
                let (x, y) = ((x * size.0 as f32) as usize, (y * size.1 as f32) as usize);
                px[(y * size.0 as usize + x) * 4 + i] as f32
            };
            // half as wide as the canvas is high, so from 0.359 to 0.641
            for k in [0.02, 0.25, 0.5, 0.75, 0.98] {
                near(at(0.5 + (k - 0.5) * 0.5 / WIDE, 0.5), (one + (two - one) * k) * 255.0, 2.5);
            }
            near(at(0.35, 0.5), 0.0, 0.0);
            near(at(0.65, 0.5), 0.0, 0.0);
            near(at(0.5, 0.345), 0.0, 0.0);
        }
    }
    // see-through colours, and a line that is not darker where its head begins
    let mut c = clip("Arrow", &[("thick", 0.05)]);
    c.shape_mut().unwrap().set("ink", [1.0, 0.5, 0.0, 0.5]);
    c.id = p.id();
    c.anim(Param::Rotation).v = 30.0;
    p.tracks[0].clips = vec![c];
    assert!(r.draw(&p, 0, (1920, 1080), true));
    let px = r.grab(false).read(&gpu).unwrap();
    let most = px.chunks(4).fold([0; 3], |m, p| [m[0].max(p[0]), m[1].max(p[1]), m[2].max(p[2])]);
    assert!(most[0].abs_diff(128) <= 2 && most[1].abs_diff(64) <= 2 && most[2] == 0, "{most:?}");
    // and it never gets darker than it should at an edge: as much red as twice the green
    assert!(px.chunks(4).all(|p| (p[0] as i32 - 2 * p[1] as i32).abs() <= 3));
}

#[test]
fn drawings() {
    let ink = |points: &[[f32; 3]], colour: [u8; 4]| Ink { colour, width: 0.1, erase: false, flat: false, points: points.into() };
    let mut c = Clip::new(1, Kind::Shape(Figure::drawing()), 0, 100);
    let red = [255, 0, 0, 255];
    c.draw(0.0, Ink { flat: true, ..ink(&[[-0.2, 0.0, 1.0], [0.2, 0.0, 1.0]], red) }, WIDE);
    near(area(&c, 0.0, 1000.0), 0.04, 0.0002);
    // a rubber takes away, and what is drawn later is on top of that
    c.draw(0.0, Ink { erase: true, ..ink(&[[0.0, -0.3, 1.0], [0.0, 0.3, 1.0]], red) }, WIDE);
    near(area(&c, 0.0, 1000.0), 0.03, 0.0002);
    c.draw(0.0, ink(&[[0.0, 0.0, 0.5]], [0, 0, 255, 255]), WIDE);
    let dot = std::f32::consts::PI * 0.025 * 0.025;
    near(area(&c, 0.0, 1000.0), 0.03 + dot, 0.0002);
    // pressure: from nothing to all of it, a long triangle with a round end
    let mut one = Clip::new(1, Kind::Shape(Figure::drawing()), 0, 100);
    one.draw(0.0, ink(&[[-0.2, 0.0, 0.0], [0.2, 0.0, 1.0]], red), WIDE);
    near(area(&one, 0.0, 1000.0), 0.02 + std::f32::consts::PI * 0.05 * 0.05 / 2.0, 0.0008);
    // stroke by stroke over the clip
    c.draws_itself(Some(100));
    let (all, mut last) = (c.shape_at(100.0, WIDE).unwrap().inked().len(), 0);
    assert_eq!((c.shape_at(0.0, WIDE).unwrap().inked().len(), all), (0, 3));
    for t in 0..=100 {
        let n = c.shape_at(t as f64, WIDE).unwrap().inked().len();
        assert!(n >= last, "nothing goes away");
        last = n;
    }
    near(area(&c, 21.0, 1000.0), 0.04 * 0.5, 0.004);
}

/// While a drawing draws itself only the line that grows is painted, and every picture is the one that painting all makes.
#[test]
fn finished_lines_stay_painted() {
    let mut c = Clip::new(1, Kind::Shape(Figure::drawing()), 0, 100);
    for i in 0..400 {
        let (x, y) = ((i % 25) as f32 * 0.05 - 0.6, (i / 25) as f32 * 0.05 - 0.4);
        let line = [[x, y, 0.5], [x + 0.08, y + 0.03, 1.0], [x + 0.02, y + 0.07, 0.7]];
        // lines that let something through, and every tenth takes away what is below it
        let ink = Ink { points: line.to_vec(), colour: [255, 60, (i % 200) as u8, 140], width: 0.02, flat: false, erase: i % 10 == 9 };
        c.shape_mut().unwrap().strokes.push(ink.into());
    }
    c.draws_itself(Some(100));
    let mut kept = None;
    let (mut quick, mut slow) = (0.0, 0.0);
    // on frame by frame, a jump, back, and past the end
    for t in (0..60).chain([80, 81, 30, 31, 99, 100, 100]) {
        let now = c.shape_at(t as f64, WIDE).unwrap();
        let start = std::time::Instant::now();
        let some = draw(&now, 300.0, &mut kept).0;
        let middle = std::time::Instant::now();
        let all = draw(&now, 300.0, &mut None).0;
        if (30..60).contains(&t) {
            quick += (middle - start).as_secs_f64();
            slow += middle.elapsed().as_secs_f64();
        }
        assert!(some.data == all.data, "frame {t}");
    }
    println!("{:.2} ms a frame instead of {:.2}", quick * 1000.0 / 30.0, slow * 1000.0 / 30.0);
    // another line in a drawing that is finished: the sheet got larger, or only that line is painted
    c.shape_mut().unwrap().strokes[3] =
        Ink { points: vec![[0.0, 0.0, 1.0]], colour: [0, 0, 255, 255], width: 0.1, flat: false, erase: false }.into();
    let now = c.shape_at(100.0, WIDE).unwrap();
    assert!(draw(&now, 300.0, &mut kept).0.data == draw(&now, 300.0, &mut None).0.data);
}

#[test]
fn moving_stickers_go_round() {
    let d = dir("stickers");
    // ten greys at ten pictures a second, and nothing in the left half
    let film = "color=black:s=64x36:r=10:d=1,format=rgba,geq=r='20*N+20':g='20*N+20':b='20*N+20':a='255*gte(X,32)'";
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let gif = "[0]split[a][b];[a]palettegen=reserve_transparent=1[p];[b][p]paletteuse=dither=none";
    for (name, args) in [("a.gif", vec!["-filter_complex", gif]), ("a.apng", vec!["-f", "apng", "-pix_fmt", "rgba"])] {
        let f = d.join(name);
        // our own ffmpeg for Windows reads APNG, but can not write it
        if crate::media::tests::cannot_make(&[&["-f", "lavfi", "-i", film], &args[..]].concat(), &f).is_some() {
            assert!(name != "a.gif");
            continue;
        }
        let mut p = Project { w: 64, h: 36, ..Default::default() };
        let id = put(&mut p, 0, &f, 0, 30, 0);
        let m = p.media_of(p.clip(id).unwrap()).unwrap();
        assert!(m.loops && m.alpha && (m.dur - 1.0).abs() < 0.11, "{name}: {} seconds", m.dur);
        let round = m.dur;
        // as long as one likes, cut in two and backwards too
        p.trim_end(id, 200, false);
        assert_eq!(p.clip(id).unwrap().len, 200);
        let right = p.split(id, 100).unwrap();
        p.clip_mut(right).unwrap().reverse = true;
        for f in [0, 4, 29, 30, 65, 99, 100, 131, 199] {
            assert!(r.draw(&p, f, (64, 36), true));
            let px = r.grab(false).read(&gpu).unwrap();
            let at = |x: usize| px[(18 * 64 + x) * 4];
            let secs = p.clip(p.tracks[0].clips[p.tracks[0].at(f).unwrap()].id).unwrap();
            let secs = secs.source_at((f - secs.start) as f64, p.fps).rem_euclid(round);
            let want = 20 + 20 * ((secs + 0.001) * 10.0).floor().min(9.0) as u8;
            assert!(at(48).abs_diff(want) <= 6 && at(10) == 0, "{name} at {f}: {} and {} instead of {want}", at(48), at(10));
        }
    }
    clear(&d);
}

/// `ONLY=Arrow cargo test shape_sheet -- --ignored`, into shots/shapes.png
#[test]
#[ignore]
fn shape_sheet() {
    let only = std::env::var("ONLY").unwrap_or_default();
    let all: Vec<_> = SHAPE_PRESETS.iter().filter(|s| s.name.contains(&only)).collect();
    let (w, h) = (480usize, 270usize);
    let columns = 5.min(all.len());
    let rows = all.len().div_ceil(columns);
    let mut sheet = vec![90u8; w * columns * h * rows * 4];
    for (i, s) in all.iter().enumerate() {
        let c = s.clip(Fps { num: 30, den: 1 });
        let now = c.shape_at(149.0, WIDE).unwrap();
        let took = [1080.0, 2160.0].map(|unit| {
            let start = std::time::Instant::now();
            (0..5).for_each(|_| _ = draw(&now, unit, &mut None));
            start.elapsed().as_secs_f64() * 200.0
        });
        println!("{:15} {:5.1} ms at 1080 lines, {:5.1} ms at 2160", s.name, took[0], took[1]);
        let t = std::env::var("AT").ok().and_then(|t| t.parse().ok()).unwrap_or(60.0);
        let f = shape_picture(&c, t, (w as u32, h as u32), true);
        for y in 0..h {
            let to = ((i / columns * h + y) * columns + i % columns) * w * 4;
            for (to, p) in sheet[to..][..w * 4].chunks_mut(4).zip(f.data[y * w * 4..].chunks(4)) {
                (0..3).for_each(|k| to[k] = (to[k] as u32 * (255 - p[3] as u32) / 255 + p[k] as u32) as u8);
            }
        }
    }
    std::fs::create_dir_all("shots").unwrap();
    std::fs::write("shots/shapes.raw", &sheet).unwrap();
    let size = format!("{}x{}", w * columns, h * rows);
    let args = ["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-i", "shots/shapes.raw", "-pix_fmt", "rgb24"];
    crate::media::tests::make(&args, std::path::Path::new("shots/shapes.png"));
    std::fs::remove_file("shots/shapes.raw").unwrap();
}
