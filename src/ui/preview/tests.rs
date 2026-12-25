use crate::media::Pool;
use crate::model::*;
use crate::render::{Gpu, Renderer, spec};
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

    for (name, from, rate, secs) in
        [("1x", 0, 1.0, 5.0), ("1x over the cuts", 270, 1.0, 5.0), ("-1x", 599, -1.0, 5.0), ("4x", 0, 4.0, 2.4), ("-8x", 599, -8.0, 1.2)]
    {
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
