//! Made footage in which everybody knows where the thing is, and how far off the tracker was.
use super::tests::{clear, dir};
use super::tracker::*;
use super::*;
use crate::model::plane::{Mat, at, corners, mul, undo};
use crate::model::*;
use std::io::Write;
use std::sync::Arc;

const W: usize = 480;
const H: usize = 270;

fn dice(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) & 0xffff) as f32 / 65535.0
}
fn noise(x: f64, y: f64, seed: u32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let soft = |t: f64| (t * t * (3.0 - 2.0 * t)) as f32;
    let (u, v) = (soft(x - i), soft(y - j));
    let (i, j) = (i as i32, j as i32);
    let line = |j: i32| dice(i, j, seed) * (1.0 - u) + dice(i + 1, j, seed) * u;
    line(j) * (1.0 - v) + line(j + 1) * v
}
/// something like the surface of a stone
fn stone(x: f64, y: f64, seed: u32) -> f32 {
    let of = |size: f64, seed| noise(x / size, y / size, seed);
    40.0 + 170.0 * (0.5 * of(24.0, seed) + 0.3 * of(9.0, seed + 1) + 0.2 * of(3.5, seed + 2))
}

/// one picture of a thing over a background
#[derive(Clone, Copy)]
struct Shot {
    /// from the box of the thing to pixels
    thing: Mat,
    light: f32,
    /// up to so many steps of grey off
    noise: f32,
    /// a post in front of it: its middle and how far it goes to both sides
    post: Option<(f64, f64)>,
    /// how far the shutter smears it, in pixels
    smear: f64,
    /// where the background is
    back: f64,
}
impl Shot {
    fn plain(thing: Mat, back: f64) -> Shot {
        Shot { thing, light: 1.0, noise: 0.0, post: None, smear: 0.0, back }
    }
    fn draw(&self, n: u32) -> Vec<f32> {
        let into = undo(&self.thing).unwrap();
        let steps = if self.smear > 0.0 { 8 } else { 1 };
        let one = |x: f64, y: f64| match self.post {
            Some((mid, wide)) if (x - mid).abs() < wide => stone(x, y, 77),
            _ => match at(&into, [x, y]) {
                [u, v] if u.abs() < 0.5 && v.abs() < 0.5 => stone(u * 80.0 + 500.0, v * 60.0 + 500.0, 5),
                _ => stone(x + self.back, y, 9),
            },
        };
        let mut data = vec![0f32; W * H];
        std::thread::scope(|t| {
            for (part, rows) in data.chunks_mut(W * 34).enumerate() {
                t.spawn(move || {
                    for (i, v) in rows.iter_mut().enumerate() {
                        let (x, y) = (i % W, part * 34 + i / W);
                        let by = |k: i32| ((k as f64 + 0.5) / steps as f64 - 0.5) * self.smear;
                        let sum: f32 = (0..steps).map(|k| one(x as f64 + 0.5 - by(k), y as f64 + 0.5)).sum();
                        let (a, b) = (dice(x as i32, y as i32, 1000 + n), dice(x as i32, y as i32, 5000 + n));
                        *v = (sum / steps as f32 * self.light + (a + b - 1.0) * self.noise).clamp(0.0, 255.0).round();
                    }
                });
            }
        });
        data
    }
}

fn thing(c: [f64; 2], k: f64, degrees: f64) -> Mat {
    let (s, co) = degrees.to_radians().sin_cos();
    [[co * 80.0 * k, -s * 60.0 * k, c[0]], [s * 80.0 * k, co * 60.0 * k, c[1]], [0.0, 0.0, 1.0]]
}

/// pixels its worst corner was off, on average and at most, how sure it was at least, and where it was lost
struct Found {
    mean: f64,
    worst: f64,
    sure: f64,
    lost: Vec<usize>,
}

fn follow(name: &str, flat: bool, n: usize, shot: impl Fn(f64) -> Shot) -> Found {
    let views = |s: &Shot, i: usize| Views::new(Grey::new(W, H, s.draw(i as u32)));
    let first = shot(0.0);
    let mut t = Tracker::new(views(&first, 0), first.thing, flat);
    let mut all = Found { mean: 0.0, worst: 0.0, sure: 1.0, lost: vec![] };
    let mut time = std::time::Duration::ZERO;
    for i in 1..n {
        let s = shot(i as f64);
        let pic = views(&s, i);
        let start = std::time::Instant::now();
        let seen = t.step(pic);
        time += start.elapsed();
        if seen.sure == 0.0 {
            all.lost.push(i);
            continue;
        }
        all.sure = all.sure.min(seen.sure);
        if seen.sure < 0.45 {
            continue; // the job takes those back when it is lost soon after
        }
        let (a, b) = (corners(&seen.m), corners(&s.thing));
        let off = (0..4).map(|k| (a[k][0] - b[k][0]).hypot(a[k][1] - b[k][1])).fold(0.0, f64::max);
        (all.mean, all.worst) = (all.mean + off, all.worst.max(off));
    }
    all.mean /= (n - 1 - all.lost.len()).max(1) as f64;
    println!(
        "{name:<10} corners off by {:.2} px, at most {:.2}, sure {:.2}, lost {:?}, {:.1} ms",
        all.mean,
        all.worst,
        all.sure,
        all.lost,
        time.as_secs_f64() * 1000.0 / n as f64
    );
    all
}

/// on its way over the picture
fn on(i: f64) -> [f64; 2] {
    [130.0 + i * 2.5, 135.0 + (i * 0.12).sin() * 30.0]
}

#[test]
fn a_thing_is_followed_to_a_part_of_a_pixel() {
    let good = |r: Found, mean: f64, worst: f64| {
        assert!(r.lost.is_empty() && r.mean < mean && r.worst < worst, "{:.2} {:.2} {:?}", r.mean, r.worst, r.lost)
    };
    good(follow("moves", false, 50, |i| Shot::plain(thing(on(i), 1.0, 0.0), i * 1.3)), 0.1, 0.3);
    good(follow("turns", false, 60, |i| Shot::plain(thing(on(i), 1.0, i * 3.0), i * 1.3)), 0.1, 0.3);
    good(follow("grows", false, 60, |i| Shot::plain(thing(on(i), 1.0 + i * 0.015, 0.0), i)), 0.2, 0.6);
    good(follow("shrinks", false, 60, |i| Shot::plain(thing(on(i), 1.0 - i * 0.008, 0.0), i)), 0.2, 0.6);
    let dark = |i: f64| 1.0 - 0.6 * (i * 0.08).sin().abs() as f32;
    good(follow("light", false, 50, |i| Shot { light: dark(i), ..Shot::plain(thing(on(i), 1.0, 0.0), i) }), 0.2, 0.6);
    good(follow("noise", false, 50, |i| Shot { noise: 40.0, ..Shot::plain(thing(on(i), 1.0, i * 0.5), i) }), 1.0, 2.5);
    good(follow("fast", false, 14, |i| Shot::plain(thing([70.0 + i * 24.0, 135.0], 1.0, 0.0), i)), 0.2, 0.6);
    // from standing still to 20 pixels a picture and back, as smeared as with an open shutter
    let run = |i: f64| [80.0 + 10.0 * (i - (i * 0.3).sin() / 0.3), 135.0];
    let smeared = |i: f64| Shot { smear: 10.0 * (1.0 - (i * 0.3).cos()), ..Shot::plain(thing(run(i), 1.0, 0.0), i) };
    good(follow("smeared", false, 26, smeared), 0.6, 1.8);
}

#[test]
fn what_is_hidden_is_missed_and_found_again() {
    // a post of 140 pixels, the thing has 80 and goes 6 in each picture: ten pictures without any of it
    let post = |i: f64| Shot { post: Some((250.0, 70.0)), ..Shot::plain(thing([100.0 + i * 6.0, 135.0], 1.0, 0.0), 0.0) };
    let r = follow("hidden", false, 50, post);
    assert!((20..=30).all(|i| r.lost.contains(&i)), "{:?}", r.lost);
    assert!(r.lost.iter().all(|i| (12..40).contains(i)), "{:?}", r.lost);
    assert!(r.mean < 1.5, "{}", r.mean);

    let gone = |i: f64| if i < 20.0 { Shot::plain(thing(on(i), 1.0, 0.0), i) } else { Shot::plain(thing([-900.0, 0.0], 1.0, 0.0), i) };
    let r = follow("gone", false, 50, gone);
    // the job takes back what it was unsure about before that
    assert!((32..50).all(|i| r.lost.contains(&i)) && r.lost[0] >= 20, "{:?}", r.lost);
}

#[test]
fn four_corners_of_a_surface() {
    let tilted = |i: f64, c: [f64; 2]| {
        let s = (i * 0.05).sin();
        let m = mul(&thing(c, 1.8, i * 0.3), &[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.35 * s, 0.2 * s, 1.0]]);
        Shot::plain(m, i)
    };
    let r = follow("tilts", true, 80, |i| tilted(i, [200.0 + i, 135.0]));
    assert!(r.lost.is_empty() && r.mean < 0.15 && r.worst < 0.4, "{} {}", r.mean, r.worst);
    let r = follow("noisy", true, 40, |i| Shot { noise: 25.0, ..tilted(i, [200.0 + i, 135.0]) });
    assert!(r.lost.is_empty() && r.mean < 1.5 && r.worst < 4.0, "{} {}", r.mean, r.worst);
    // a stripe goes over a third of it
    let r = follow("covered", true, 90, |i| Shot { post: Some((240.0, 25.0)), ..tilted(i, [140.0 + i * 2.0, 135.0]) });
    assert!(r.lost.is_empty() && r.mean < 0.5 && r.worst < 2.5, "{} {}", r.mean, r.worst);
}

/// a file without losses, 25 pictures a second
fn film(path: &std::path::Path, n: usize, shot: impl Fn(f64) -> Shot) {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    writeln!(f, "YUV4MPEG2 W{W} H{H} F25:1 Ip A1:1 C420jpeg XCOLORRANGE=FULL").unwrap();
    for i in 0..n {
        f.write_all(b"FRAME\n").unwrap();
        f.write_all(&shot(i as f64).draw(i as u32).iter().map(|v| *v as u8).collect::<Vec<_>>()).unwrap();
        f.write_all(&vec![128u8; W * H / 2]).unwrap();
    }
}

fn quad(m: &Mat) -> Quad {
    corners(m).map(|p| [(p[0] / W as f64 - 0.5) as f32, (p[1] / H as f64 - 0.5) as f32])
}

#[test]
fn a_file_is_followed_both_ways_and_put_right() {
    let d = dir("trace");
    let f = d.join("post.y4m");
    let shot = |i: f64| Shot { post: Some((250.0, 70.0)), ..Shot::plain(thing([100.0 + i * 6.0, 135.0], 1.0, 0.0), 0.0) };
    film(&f, 60, shot);
    let m = probe(&f).unwrap();
    assert_eq!((m.w, m.h), (W as u32, H as u32));
    let off = |t: &Trail, n: i64| {
        let (a, b) = (t.get(n).unwrap().at, quad(&shot(n as f64).thing));
        (0..4).map(|i| ((a[i][0] - b[i][0]) * W as f32).hypot((a[i][1] - b[i][1]) * H as f32)).fold(0.0, f32::max)
    };
    let go = |mark: Marked, range, old| {
        let watch = Watch::default();
        let c = Chase { mark, flat: false, range, old };
        (follow_thing(&m, &c, &watch).unwrap(), watch.count())
    };
    let mark = |n: i64, by: f32| Marked { n, at: quad(&shot(n as f64).thing).map(|[x, y]| [x + by, y]) };

    // from the middle of its way, before the post
    let (t, looked) = go(mark(4, 0.0), 0..60, None);
    assert_eq!((t.first, looked), (0, 60));
    assert!(t.end() > 50, "{}", t.end());
    let lost: Vec<i64> = (0..t.end()).filter(|n| t.get(*n).unwrap().sure == 0.0).collect();
    assert!((20..=30).all(|n| lost.contains(&n)) && lost.len() < 28, "{lost:?}");
    for n in (0..t.end()).filter(|n| !lost.contains(n)) {
        assert!(off(&t, n) < 2.0, "picture {n} is off by {}", off(&t, n));
    }
    // while nobody sees it, it goes on evenly
    assert!((20..=30).all(|n| off(&t, n) < 12.0), "{:?}", (20..=30).map(|n| off(&t, n)).collect::<Vec<_>>());

    // only what is asked for
    let (part, _) = go(mark(4, 0.0), 2..12, None);
    assert_eq!((part.first, part.end()), (2, 12));

    // It went wrong at 40, and somebody puts it right at 45: before that it is right again soon, and everything after it is new.
    let mut bad = t.clone();
    (40..t.end()).for_each(|n| bad.spots[n as usize].at.iter_mut().for_each(|p| p[0] -= 0.1));
    let old = Some((Arc::new(bad.clone()), [4].into()));
    let (right, looked) = go(mark(45, 0.0), 0..60, old);
    assert!(
        (0..12).chain(40..right.end()).all(|n| off(&right, n) < 2.0),
        "{:?}",
        (0..right.end()).map(|n| off(&right, n)).collect::<Vec<_>>()
    );
    // behind the post it meets what was right
    assert!(looked < 56, "{looked} pictures were looked at again");
    // a place somebody marked is not touched, nor what is behind it
    let old = Some((Arc::new(bad), [4, 50].into()));
    let (right, _) = go(mark(45, 0.0), 0..60, old);
    assert!((45..50).all(|n| off(&right, n) < 2.0) && off(&right, 50) > 40.0);
    // one that is a little beside it all the time stays so
    let (beside, _) = go(mark(6, 0.03), 0..60, Some((Arc::new(t), [4].into())));
    assert!((5..10).all(|n| (off(&beside, n) - 0.03 * W as f32).abs() < 2.0));

    let watch = Watch::default();
    watch.stop();
    let c = Chase { mark: mark(4, 0.0), flat: false, range: 0..60, old: None };
    assert_eq!(follow_thing(&m, &c, &watch).unwrap().spots.len(), 1);
    std::fs::write(&f, "nothing").unwrap();
    assert!(follow_thing(&m, &c, &Watch::default()).is_err());
    clear(&d);
}

/// How fast it is and what it finds in real footage: RUSTCUT_FOOTAGE=file AT="picture x y w h", all of the box from 0 to 1.
#[test]
#[ignore]
fn follow_in_footage() {
    let m = probe(std::path::Path::new(&std::env::var("RUSTCUT_FOOTAGE").unwrap())).unwrap();
    let v: Vec<f32> = std::env::var("AT").unwrap().split(' ').map(|v| v.parse().unwrap()).collect();
    let (x, y, w, h) = (v[1] - 0.5, v[2] - 0.5, v[3] / 2.0, v[4] / 2.0);
    let mark = Marked { n: v[0] as i64, at: [[x - w, y - h], [x + w, y - h], [x + w, y + h], [x - w, y + h]] };
    let start = std::time::Instant::now();
    let c = Chase { mark, flat: std::env::var("FLAT").is_ok(), range: 0..(m.dur * m.fps) as i64, old: None };
    let watch = Watch::default();
    let t = follow_thing(&m, &c, &watch).unwrap();
    let secs = start.elapsed().as_secs_f64();
    println!("{} pictures of {}x{} in {secs:.2} s, {:.0} a second", watch.count(), m.w, m.h, watch.count() as f64 / secs);
    for (i, s) in t.spots.iter().enumerate().step_by(5) {
        let (mid, size, turn) = about_quad(&s.at);
        println!("{:5} {:.3} {:.3} size {size:.3} turn {turn:5.1} sure {:.2}", t.first + i as i64, mid[0], mid[1], s.sure);
    }
}
