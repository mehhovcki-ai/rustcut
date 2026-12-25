use super::handles::{Grab, angle, dragged, shaped, snap, stops};
use crate::media::Pool;
use crate::model::*;
use crate::render::{Gpu, Renderer, spec};
use eframe::egui::vec2;
use eframe::wgpu;
use std::time::{Duration, Instant};

const SIZE: (u32, u32) = (960, 540);

fn ffmpegs() -> usize {
    let me = std::process::id().to_string();
    let o = std::process::Command::new("pgrep").args(["-c", "-P", &me, "ffmpeg"]).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().parse().unwrap_or(0)
}

/// Not a test, it prints numbers to compare before and after a change to playback:
/// RUSTCUT_DEMO=~/rustcut/media/demo.rustcut cargo test measure_playback -- --ignored --nocapture
#[test]
#[ignore]
fn measure_playback() {
    let p = Project::load(std::env::var("RUSTCUT_DEMO").unwrap().as_ref()).unwrap();
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let fps = p.fps.f64();
    let fresh = || {
        let mut pool = Pool::default();
        pool.keep = 512 << 20;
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
        println!("play {name}: {} of {:.0} refreshes made, {} late, longest wait {} ms", draws, secs * fps, draws - good, gap.as_millis());
    }

    r.pool = fresh();
    let t: Vec<u128> = [20, 250, 130, 420, 330, 590, 60, 510].iter().map(|f| until(&mut r, *f)).collect();
    println!("seek to the right frame: {t:?} ms");
    until(&mut r, 280);
    let t: Vec<u128> = (200..280).rev().map(|f| until(&mut r, f)).collect();
    println!("80 steps back: {} ms on average, {} at most", t.iter().sum::<u128>() / 80, t.iter().max().unwrap());

    // a mouse dragging the playhead to and fro inside one clip
    r.pool = fresh();
    let c = &p.tracks[0].clips[0];
    let s = spec(&p, c, p.media_of(c).unwrap(), SIZE);
    let (mut most, mut shown, mut old) = (0, 0, None);
    let at = |i: i64| (150.0 + 140.0 * (i as f64 / 14.0).sin()) as i64;
    for i in 0..180 {
        let (f, _) = r.pool.get(c.id, &s, at(i), false);
        shown += f.as_ref().is_some_and(|f| old.as_ref().is_none_or(|o| !std::sync::Arc::ptr_eq(f, o))) as usize;
        old = f;
        most = if i % 10 == 0 { most.max(ffmpegs()) } else { most };
        std::thread::sleep(Duration::from_millis(16));
    }
    let t = Instant::now();
    while !r.pool.get(c.id, &s, at(179), false).1 {
        std::thread::sleep(Duration::from_millis(3));
    }
    println!("scrubbing 3 s: {shown} pictures shown, {most} ffmpeg at most, right frame {} ms after stopping", t.elapsed().as_millis());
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
