use super::handles::{Grab, angle, dragged, lines_of, shaped, snap, stops};
use crate::media::tests::proxy_file;
use crate::media::{Frame, Pool, Proxies};
use crate::model::*;
use crate::render::{Gpu, Renderer, spec};
use eframe::egui::{Vec2, vec2};
use eframe::wgpu;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SIZE: (u32, u32) = (960, 540);

fn ffmpegs() -> usize {
    let me = std::process::id().to_string();
    let o = std::process::Command::new("pgrep").args(["-c", "-P", &me, "ffmpeg"]).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().parse().unwrap_or(0)
}

/// a picture reduced to a few colours, to tell which frame it is whatever size and format it has
fn tiny(f: &Frame) -> Vec<f32> {
    let (w, h) = (f.w as usize, f.h as usize);
    let at = |x: usize, y: usize| {
        if f.rgba {
            let p = &f.data[(y * w + x) * 4..];
            return 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32;
        }
        (f.data[y * w + x] as f32 - 16.0) * 255.0 / 219.0
    };
    let mut out = vec![];
    for (cy, cx) in (0..36).flat_map(|y| (0..64).map(move |x| (y, x))) {
        let (x, y) = (cx * w / 64..(cx + 1) * w / 64, cy * h / 36..(cy + 1) * h / 36);
        let n = x.len() * y.len();
        out.push(y.flat_map(|y| x.clone().map(move |x| (x, y))).map(|(x, y)| at(x, y)).sum::<f32>() / n as f32);
    }
    out
}

/// Not a test, it prints numbers to compare before and after a change to playback, without proxies and with them:
/// RUSTCUT_DEMO=~/rustcut/media/demo.rustcut cargo test measure_playback -- --ignored --nocapture
#[test]
#[ignore]
fn measure_playback() {
    let p = Project::load(std::env::var("RUSTCUT_DEMO").unwrap().as_ref()).unwrap();
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let fps = p.fps.f64();
    // every frame of the first clip the slow way, to tell what the others show
    let c = &p.tracks[0].clips[0];
    let s = spec(&p, c, p.media_of(c).unwrap(), SIZE, u32::MAX);
    let mut slow = Pool::default();
    let all: Vec<Vec<f32>> = (0..c.len).map(|k| tiny(&slow.get(1, &s, k, true).0.unwrap())).collect();
    drop(slow);
    let near = |f: &Frame, k: i64| {
        let t = tiny(f);
        let off = |a: &Vec<f32>| a.iter().zip(&t).map(|(a, b)| (a - b).abs()).sum::<f32>();
        let best = (0..all.len()).min_by(|a, b| off(&all[*a]).total_cmp(&off(&all[*b]))).unwrap() as i64;
        (best - k).abs() <= 1
    };

    for on in [false, true] {
        println!("--- {}", if on { "with proxies" } else { "without proxies" });
        let small = Proxies::default();
        if on {
            for m in &p.media {
                let _ = std::fs::remove_file(proxy_file(m));
            }
            for m in p.media.iter().filter(|m| m.video) {
                let t = Instant::now();
                let one = Proxies::default();
                while one.keep(std::slice::from_ref(m), u64::MAX) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                let mb = std::fs::metadata(proxy_file(m)).unwrap().len() as f64 / 1e6;
                let min = m.dur / 60.0;
                println!(
                    "proxy of {}, {} x {} at {:.0} fps: {:.1} s and {:.0} MB for each minute",
                    m.name,
                    m.w,
                    m.h,
                    m.fps,
                    t.elapsed().as_secs_f64() / min,
                    mb / min
                );
            }
            while small.keep(&p.media, u64::MAX) {}
        }
        let fresh = || {
            let mut pool = Pool::default();
            pool.keep = 512 << 20;
            if on {
                pool.use_proxies(&small, false);
            }
            pool
        };
        let draw = |r: &mut Renderer, f: i64, step: i64| {
            r.pool.step = step;
            let ok = r.draw(&p, f, SIZE, false);
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            ok
        };
        let until = |r: &mut Renderer, f: i64| {
            let t = Instant::now();
            while !draw(r, f, 0) {
                std::thread::sleep(Duration::from_millis(3));
                assert!(t.elapsed().as_secs() < 20, "frame {f} never came");
            }
            t.elapsed().as_millis()
        };

        // a second and a half again and again, with and without having the start ready
        for round in [None, Some((60, 150))] {
            r.pool = fresh();
            r.pool.keep = 0; // as if the part was too long to remember
            until(&mut r, 60);
            r.round = round;
            let (start, mut last, mut gap) = (Instant::now(), Instant::now(), Duration::ZERO);
            while start.elapsed().as_secs_f64() < 6.0 {
                if draw(&mut r, 60 + (start.elapsed().as_secs_f64() * fps) as i64 % 90, 1) {
                    gap = gap.max(last.elapsed());
                    last = Instant::now();
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            println!("around and around, ready {}: longest wait {} ms", round.is_some(), gap.as_millis());
            r.round = None;
        }
        for (name, from, rate, secs) in [
            ("1x", 0, 1.0, 5.0),
            ("1x over the cuts", 270, 1.0, 5.0),
            ("-1x", 599, -1.0, 5.0),
            ("2x", 0, 2.0, 4.5),
            ("4x", 0, 4.0, 2.4),
            ("-8x", 599, -8.0, 1.2),
        ] {
            r.pool = fresh();
            until(&mut r, from);
            let step = if rate < 0.0 { f64::min(rate, -1.0) } else { rate } as i64;
            let (start, mut last, mut good) = (Instant::now(), Instant::now(), 0);
            let (mut draws, mut gap) = (0, Duration::ZERO);
            while start.elapsed().as_secs_f64() < secs {
                let tick = Instant::now();
                draws += 1;
                if draw(&mut r, from + (start.elapsed().as_secs_f64() * rate * fps) as i64, step) {
                    good += 1;
                    gap = gap.max(last.elapsed());
                    last = Instant::now();
                }
                std::thread::sleep(Duration::from_secs_f64(1.0 / fps).saturating_sub(tick.elapsed()));
            }
            println!(
                "play {name}: {} of {:.0} refreshes made, {} late, longest wait {} ms",
                draws,
                secs * fps,
                draws - good,
                gap.as_millis()
            );
        }

        // from a jump to any picture of the right place, and to the real one
        r.pool = fresh();
        let jumps = [20, 250, 130, 290, 90, 200, 60, 170];
        r.pool.get(c.id, &s, 0, false);
        let t: Vec<(f64, u128)> = jumps
            .iter()
            .map(|k| {
                std::thread::sleep(Duration::from_millis(500));
                let (t, mut any) = (Instant::now(), None);
                loop {
                    let (f, right) = r.pool.get(c.id, &s, *k, false);
                    let now = t.elapsed();
                    if any.is_none() && (right || f.is_some_and(|f| near(&f, *k))) {
                        any = Some(now.as_secs_f64() * 1000.0);
                    }
                    if right {
                        return (any.unwrap(), now.as_millis());
                    }
                    std::thread::sleep(Duration::from_millis(3));
                }
            })
            .collect();
        println!("jump to a right picture: {:.1?} ms", t.iter().map(|t| t.0).collect::<Vec<_>>());
        println!("jump to the real picture: {:?} ms", t.iter().map(|t| t.1).collect::<Vec<_>>());
        until(&mut r, 280);
        let t: Vec<u128> = (200..280).rev().map(|f| until(&mut r, f)).collect();
        println!("80 steps back: {} ms on average, {} at most", t.iter().sum::<u128>() / 80, t.iter().max().unwrap());

        // a mouse dragging the playhead to and fro inside one clip
        r.pool = fresh();
        while ffmpegs() > 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        let (mut most, mut shown) = (0, vec![]);
        let mut longest = Duration::ZERO;
        let at = |i: i64| (150.0 + 140.0 * (i as f64 / 14.0).sin()) as i64;
        for i in 0..180 {
            let t = Instant::now();
            let (f, _) = r.pool.get(c.id, &s, at(i), false);
            longest = longest.max(t.elapsed());
            shown.push((at(i), f));
            most = if i % 10 == 0 { most.max(ffmpegs()) } else { most };
            std::thread::sleep(Duration::from_millis(16));
        }
        let t = Instant::now();
        while !r.pool.get(c.id, &s, at(179), false).1 {
            std::thread::sleep(Duration::from_millis(3));
        }
        let stopped = t.elapsed().as_millis();
        let same = |a: &Option<Arc<Frame>>, b: &Option<Arc<Frame>>| a.as_ref().map(Arc::as_ptr) == b.as_ref().map(Arc::as_ptr);
        let new = 1 + shown.windows(2).filter(|w| !same(&w[0].1, &w[1].1)).count();
        let right = shown.iter().filter(|(k, f)| f.as_ref().is_some_and(|f| near(f, *k))).count();
        println!(
            "scrubbing 3 s: {new} pictures shown, right at {right} of 180 places, {most} ffmpeg at most, window held up {:.1} ms at most, real picture {stopped} ms after stopping",
            longest.as_secs_f64() * 1000.0
        );
    }
    for m in &p.media {
        let _ = std::fs::remove_file(proxy_file(m));
    }
}

#[test]
fn dragging_handles() {
    let (canvas, natural) = (vec2(1920.0, 1080.0), vec2(1920.0, 1080.0));
    let mut c = Clip::new(1, Kind::Media(1), 0, 100);
    c.anim(Param::Scale).v = 0.5;
    c.anim(Param::Rotation).v = 90.0;
    let go = |c: &Clip, grab, from, to| dragged(c, 0.0, grab, natural, canvas, from, to, 0.0);
    // from the middle of the canvas a quarter to the right and to the top edge
    let to = vec2(960.0 + 480.0, 0.0);
    assert_eq!(go(&c, Grab::Move, vec2(960.0, 540.0), to), [(Param::X, 0.25), (Param::Y, -0.5)]);
    // a corner twice as far from the anchor is twice the size, also when it goes sideways from there
    let corner = vec2(960.0 + 270.0, 540.0 - 480.0);
    let [(Param::Scale, s)] = go(&c, Grab::Scale, corner, corner + vec2(270.0, -480.0))[..] else { panic!() };
    assert!((s - 1.0).abs() < 1e-4, "{s}");
    let [(Param::Scale, s)] = go(&c, Grab::Scale, corner, corner + vec2(480.0, 270.0))[..] else { panic!() };
    assert!((s - 0.5).abs() < 1e-4, "{s}");
    // turned by 90 degrees the left edge is on top: 240 of 960 pixels down cuts off a quarter
    let [(Param::CropL, v)] = go(&c, Grab::Crop(0), vec2(960.0, 60.0), vec2(1000.0, 300.0))[..] else { panic!() };
    assert!((v - 0.25).abs() < 1e-4, "{v}");
    let [(Param::CropR, v)] = go(&c, Grab::Crop(2), vec2(960.0, 1020.0), vec2(960.0, -5000.0))[..] else { panic!() };
    assert_eq!(v, 0.99);

    // turned like that its right side is below: twice as far from the middle is twice as wide, and to the side nothing happens
    let below = vec2(960.0, 540.0 + 480.0);
    assert_eq!(go(&c, Grab::Stretch(2), below, vec2(700.0, 540.0 + 960.0)), [(Param::Width, 2.0)]);
    let [(Param::Height, s)] = go(&c, Grab::Stretch(1), vec2(960.0 + 270.0, 540.0), vec2(960.0 + 135.0, 0.0))[..] else { panic!() };
    assert!((s - 0.5).abs() < 1e-4, "{s}");
    c.anim(Param::AnchorX).v = 1.0;
    let edge = vec2(960.0 + 960.0, 540.0);
    assert_eq!(go(&c, Grab::Stretch(2), edge, edge + vec2(0.0, 99.0)), [(Param::Width, 1.0)], "the side with the anchor stays");
    c.anim(Param::AnchorX).v = 0.0;

    assert!((angle(vec2(5.0, 5.0), vec2(5.0, 0.0), vec2(10.0, 5.0)) - 90.0).abs() < 1e-3, "clockwise is more");
    assert!((angle(vec2(0.0, 0.0), vec2(-9.0, 1.0), vec2(-9.0, -1.0)) - 12.68).abs() < 0.01, "the short way around");

    assert_eq!(snap([10.0, 50.0, 90.0], &[0.0, 52.0, 97.0], 6.0), Some((2.0, 52.0)));
    assert_eq!(snap([10.0, 50.0, 90.0], &[0.0, 60.0, 100.0], 6.0), None);

    c.anim(Param::X).key(10, 0.1);
    c.anim(Param::Y).key(10, 0.1);
    c.anim(Param::Y).key(30, 0.1);
    assert_eq!(stops(&c).into_iter().collect::<Vec<_>>(), [10, 30]);
}

#[test]
fn a_crop_keeps_its_shape() {
    // a square out of a picture twice as wide as high
    for (side, crop) in [(0, [0.3, 0.0, 0.2, 0.0]), (2, [0.1, 0.0, 0.6, 0.0]), (1, [0.25, 0.4, 0.25, 0.0]), (3, [0.0, 0.0, 0.0, 0.1])] {
        let [l, t, r, b] = shaped(crop, side, 0.5);
        assert!(((1.0 - l - r) / (1.0 - t - b) - 0.5).abs() < 1e-4, "{side}: {l} {t} {r} {b}");
        assert!([l, t, r, b].iter().all(|v| (-1e-4..1.0).contains(v)), "{side}: {l} {t} {r} {b}");
        let still = [r, b, l, t][side];
        assert!((still - [crop[2], crop[3], crop[0], crop[1]][side]).abs() < 1e-4, "the side across stays");
    }
}

/// Pulled at its side a text gets longer lines: its box is as wide as was asked for, and wider never breaks a line that was whole.
#[test]
fn the_box_of_a_text_goes_with_the_mouse() {
    let mut r = Renderer::new(Gpu::headless().unwrap());
    let canvas = vec2(1920.0, 1080.0);
    let mut p = Project { w: 1920, h: 1080, ..Default::default() };
    for (text, outline, back) in [("one two three four", 0.0, None), ("one two three four", 12.0, Some([0, 0, 0, 160]))] {
        let mut s = TextStyle { text: text.into(), size: 120.0, outline, back, ..Default::default() };
        let mut size = |s: &TextStyle| {
            p.tracks[0].clips = vec![Clip::new(1, Kind::Text(s.clone()), 0, 30)];
            Vec2::from(r.natural(&p, &p.tracks[0].clips[0]))
        };
        let own = size(&s);
        for k in [1.0, 1.001, 1.3, 1.6] {
            s.wide = Some(lines_of(&TextStyle { wide: None, ..s.clone() }, own, canvas, k));
            let now = size(&s);
            assert_eq!(now.y, own.y, "{k}: still one line");
            assert!(now.x >= own.x && now.x <= (own.x * k).max(own.x + 20.0) + 8.0, "{k}: {now} from {own}");
        }
        s.wide = Some(lines_of(&TextStyle { wide: None, ..s.clone() }, own, canvas, 0.6));
        let half = size(&s);
        assert!((half.x - own.x * 0.6).abs() < 8.0 && half.y > own.y * 1.5, "{half} from {own}");
        // from there it goes on without a jump
        assert!((lines_of(&s, half, canvas, 1.0) - s.wide.unwrap()).abs() < 0.004);
        s.wide = None;
        assert_eq!(size(&s), own);
    }
}
