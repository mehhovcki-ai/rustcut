use super::*;
use crate::export::tests::put;
use crate::media::tests::{counter, dir, make};
use crate::model::*;

#[test]
fn colours_transforms_and_transitions() {
    let d = dir("look");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let shot = |r: &mut Renderer, p: &Project, f: i64| {
        assert!(r.draw(p, f, (p.w, p.h), true));
        let px = r.grab(false).read(&gpu).unwrap();
        move |x: usize, y: usize| [px[(y * 320 + x) * 4], px[(y * 320 + x) * 4 + 1], px[(y * 320 + x) * 4 + 2]]
    };
    let near = |a: [u8; 3], b: [u8; 3]| {
        assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 4), "{a:?} instead of {b:?}");
    };
    // the same colour through every matrix, range and size
    for (i, (args, size)) in [
        ("scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=colorspace=bt709:range=tv", "1280x720"),
        ("scale=out_color_matrix=bt601:out_range=tv,format=yuv420p,setparams=colorspace=smpte170m:range=tv", "1280x720"),
        ("scale=out_color_matrix=bt601:out_range=tv,format=yuv420p", "640x360"),
        ("scale=out_color_matrix=bt709:out_range=pc,format=yuvj420p,setparams=colorspace=bt709:range=pc", "1280x720"),
    ]
    .iter()
    .enumerate()
    {
        let f = d.join(format!("c{i}.mp4"));
        make(
            &["-f", "lavfi", "-i", &format!("color=0xC86432:s={size}:r=30:d=1,format=gbrp"), "-vf", args, "-c:v", "libx264", "-qp", "2"],
            &f,
        );
        let mut p = Project { w: 320, h: 180, ..Default::default() };
        put(&mut p, 0, &f, 0, 30, 0);
        near(shot(&mut r, &p, 3)(160, 90), [0xC8, 0x64, 0x32]);
    }
    let (red, blue) = (d.join("red.png"), d.join("blue.png"));
    make(&["-f", "lavfi", "-i", "color=red:s=320x180", "-frames:v", "1", "-pix_fmt", "rgb24"], &red);
    make(&["-f", "lavfi", "-i", "color=blue:s=320x180", "-frames:v", "1", "-pix_fmt", "rgb24"], &blue);
    const R: [u8; 3] = [255, 0, 0];
    const B: [u8; 3] = [0, 0, 255];
    const K: [u8; 3] = [0, 0, 0];
    let mut p = Project { w: 320, h: 180, ..Default::default() };
    put(&mut p, 0, &red, 0, 30, 0);
    let b = put(&mut p, 0, &blue, 30, 30, 0);
    let c = p.clip_mut(b).unwrap();
    c.anim(Param::Scale).v = 0.5;
    c.anim(Param::X).v = 0.25;
    c.anim(Param::CropL).v = 0.5;
    let s = shot(&mut r, &p, 45);
    // half size, moved a quarter right: x 160..320, left half cut off
    for (x, y, want) in [(242, 90, B), (318, 90, B), (238, 90, K), (260, 43, K), (260, 47, B)] {
        near(s(x, y), want);
    }
    p.clip_mut(b).unwrap().params.clear();
    for (kind, at) in [
        (TransKind::WipeLeft, [R, B]),
        (TransKind::WipeRight, [B, R]),
        (TransKind::PushLeft, [R, B]),
        (TransKind::PushRight, [B, R]),
        (TransKind::Dissolve, [[128, 0, 128]; 2]),
        (TransKind::Black, [K; 2]),
    ] {
        p.clip_mut(b).unwrap().trans = Some(Trans { kind, len: 11 });
        let s = shot(&mut r, &p, 35);
        near(s(40, 90), at[0]);
        near(s(280, 90), at[1]);
    }
    let t =
        TextStyle { text: "Hey, привет".into(), size: 300.0, outline: 12.0, outline_color: [0, 255, 0, 255], ..Default::default() };
    let id = p.id();
    p.place(TrackKind::Video, Clip::new(id, Kind::Text(t), 0, 30));
    let s = shot(&mut r, &p, 5);
    let all: Vec<_> = (0..180).flat_map(|y| (0..320).map(move |x| (x, y))).map(|(x, y)| s(x, y)).collect();
    assert!(all.iter().filter(|c| **c == [255; 3]).count() > 300, "white letters");
    assert!(all.iter().filter(|c| **c == [0, 255, 0]).count() > 300, "green outline");
    std::fs::remove_dir_all(d).unwrap();
}

/// average difference of two pictures, the first `k` times as large as the second
fn far(a: &[u8], b: &[u8], w: usize, k: usize) -> f32 {
    let sum: u64 = (0..b.len())
        .filter(|i| i % 4 != 3)
        .map(|i| {
            let (x, y, c) = (i / 4 % w, i / 4 / w, i % 4);
            let block = (0..k * k).map(|n| a[((y * k + n / k) * w * k + x * k + n % k) * 4 + c] as u64).sum::<u64>();
            (block / (k * k) as u64).abs_diff(b[i] as u64)
        })
        .sum();
    sum as f32 / (b.len() as f32 * 0.75)
}

#[test]
fn animations() {
    let d = dir("anim");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let shot = |r: &mut Renderer, p: &Project, f: i64, size: (u32, u32)| {
        assert!(r.draw(p, f, size, true));
        r.grab(false).read(&gpu).unwrap()
    };
    let (small, big) = ((640, 360), (1920, 1080));
    let back = d.join("back.png");
    make(&["-f", "lavfi", "-i", "testsrc=s=1280x720", "-frames:v", "1", "-pix_fmt", "rgb24"], &back);
    let mut p = Project { w: 1920, h: 1080, magnetic: false, ..Default::default() };
    // a video turned and off centre, and a text over it
    let video = put(&mut p, 0, &back, 0, 90, 0);
    let c = p.clip_mut(video).unwrap();
    c.anim(Param::Scale).v = 0.5;
    c.anim(Param::X).v = -0.15;
    c.anim(Param::Rotation).v = 12.0;
    let style = TextStyle {
        text: "Wave, привет".into(),
        size: 180.0,
        outline: 10.0,
        shadow: 8.0,
        back: Some([200, 60, 30, 160]),
        ..Default::default()
    };
    let text = p.id();
    p.place(TrackKind::Video, Clip::new(text, Kind::Text(style), 0, 90));
    let rest = shot(&mut r, &p, 45, small);
    assert!(far(&shot(&mut r, &p, 45, big), &rest, 640, 3) < 3.0);

    for (n, kind) in MotionKind::IN.into_iter().chain(MotionKind::LOOP).enumerate() {
        let mut p = p.clone();
        let m = Some(Motion { len: 20, ..Motion::new(kind, p.fps) });
        let round = n >= MotionKind::IN.len();
        for id in [video, text] {
            let c = p.clip_mut(id).unwrap();
            if round { c.anim_loop = m } else { (c.anim_in, c.anim_out) = (m, m) }
        }
        let a = shot(&mut r, &p, 6, small);
        if round {
            assert!(shot(&mut r, &p, 26, small) == a, "{kind:?} has the same picture every round");
        } else {
            for f in [20, 69] {
                assert!(shot(&mut r, &p, f, small) == rest, "{kind:?} leaves the clip alone at frame {f}");
            }
            let first = shot(&mut r, &p, 0, small);
            assert!(far(&first, &rest, 640, 1) > 1.0, "{kind:?} starts away from the finished picture");
            assert!(shot(&mut r, &p, 89, small) == first, "{kind:?} ends where it began");
        }
        assert!(shot(&mut Renderer::new(gpu.clone()), &p, 6, small) == a, "{kind:?} is the same in the export");
        let apart = far(&shot(&mut r, &p, 6, big), &a, 640, 3);
        // fine lines are a little softer in the small one
        assert!(apart < 6.0, "{kind:?} looks different at another size: {apart}");
    }
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn animations_as_keys() {
    let natural = (1200.0, 700.0);
    let mut baked = 0;
    for kind in MotionKind::IN.into_iter().chain(MotionKind::LOOP) {
        let round = MotionKind::LOOP.contains(&kind);
        for slot in if round { 0..1 } else { 1..3 } {
            let mut p = Project::default();
            let mut c = Clip::new(5, Kind::Text(TextStyle::default()), 0, 90);
            let m = Some(Motion { done: 7, ..Motion::new(kind, p.fps) });
            match slot {
                0 => c.anim_loop = m,
                1 => c.anim_in = m,
                _ => c.anim_out = m,
            }
            c.anim(Param::Rotation).v = 20.0;
            c.anim(Param::AnchorX).v = 0.4;
            c.anim(Param::X).keys = vec![Key { t: 0, v: 0.0, ease: Ease::Linear }, Key { t: 80, v: 0.1, ease: Ease::Linear }];
            p.tracks[0].clips.push(c.clone());
            let Some(k) = bake(&p, &c, slot, natural) else { continue };
            baked += 1;
            assert_eq!([k.anim_loop, k.anim_in, k.anim_out], [None; 3]);
            let half = if slot == 0 { 0.0 } else { 0.5 };
            for t in 0..90 {
                let a = place(&c, t as f64, &c.poses(t as f64 - half, 0, p.fps), natural, (1920.0, 1080.0));
                let b = place(&k, t as f64, &[], natural, (1920.0, 1080.0));
                for (a, b) in a.corners().iter().zip(b.corners()) {
                    assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 9.0, "{kind:?} {slot} frame {t}: {a:?} {b:?}");
                }
                assert!((a.more[0] - b.more[0]).abs() < 0.03, "{kind:?} {slot} opacity at {t}");
            }
        }
    }
    assert_eq!(baked, 11 * 2 + 9);
    // the simple ones stay simple
    let p = Project::default();
    let mut c = Clip::new(5, Kind::Text(TextStyle::default()), 0, 90);
    (c.anim_in, c.anim_out) = (Some(Motion::new(MotionKind::Slide, p.fps)), Some(Motion::new(MotionKind::Slide, p.fps)));
    let k = bake(&p, &c, 1, natural).unwrap();
    assert_eq!(k.params[&Param::X].keys.len(), 2);
    assert_eq!(bake(&p, &k, 2, natural).unwrap().params[&Param::X].keys.len(), 4);
}

/// The counter video, and how bright each of its frames comes out at 64 x 36.
fn counted(gpu: &Gpu, f: &std::path::Path) -> Vec<f64> {
    let c = counter("30", 100);
    make(
        &c.iter()
            .map(|s| s.as_str())
            .chain(["-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv420p", "-color_range", "tv"])
            .collect::<Vec<_>>(),
        f,
    );
    let mut p = Project { w: 64, h: 36, ..Default::default() };
    put(&mut p, 0, f, 0, 100, 0);
    let mut r = Renderer::new(gpu.clone());
    let all: Vec<f64> = (0..100)
        .map(|k| {
            assert!(r.draw(&p, k, (64, 36), true));
            middle(&r.grab(false).read(gpu).unwrap())
        })
        .collect();
    assert!(all.windows(2).all(|w| w[0] <= w[1]), "{all:?}");
    all
}
fn middle(px: &[u8]) -> f64 {
    px[(18 * 64 + 32) * 4] as f64
}

#[test]
fn frames_through_ramps_are_exact() {
    let d = dir("ramps");
    let f = d.join("n.mp4");
    let gpu = Gpu::headless().unwrap();
    let count = counted(&gpu, &f);
    for (name, mut p, id) in crate::model::tests::paces() {
        (p.w, p.h) = (64, 36);
        p.media[0] = Media { id: 100, ..crate::media::probe(&f).unwrap() };
        // the test clips use seconds 20 to 30, the film has three
        let c = p.clip_mut(id).unwrap();
        c.src_in = 0.5;
        c.ramp.iter_mut().flat_map(|r| &mut r.points).for_each(|p| p.at = (p.at - 20.0) / 4.0 + 0.5);
        c.params.values_mut().flat_map(|a| &mut a.keys).for_each(|k| k.v /= 2.5);
        c.len = if name == "remap" { 300 } else { (c.run_to(3.0) * 30.0) as i64 };
        let c = p.clip(id).unwrap().clone();
        let mut r = Renderer::new(gpu.clone());
        // as it is exported, and here and there
        for k in (0..c.len).chain([c.len / 2, 3, c.len - 1, c.len / 3]) {
            assert!(r.draw(&p, k, (64, 36), true));
            let px = r.grab(false).read(&gpu).unwrap();
            let n = middle(&px);
            let s = c.source_at(k as f64, p.fps) * 30.0;
            // exactly between two frames either is right
            let right = [s, s + 0.06].iter().any(|s| n == count[(s.floor() as usize).min(99)]);
            assert!(right, "{name} reverse {} frame {k}: {n} instead of {s}", c.reverse);
        }
    }
    std::fs::remove_dir_all(d).unwrap();
}

/// average difference per colour, 0 to 255
fn error(a: &[u8], b: &[u8]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / (a.len() as f64 * 0.75)
}

/// a picture that is computed, `at` gives red, green and blue from 0 to 1
fn drawn(w: u32, h: u32, at: impl Fn(f32, f32) -> [f32; 3]) -> std::sync::Arc<crate::media::Frame> {
    let px = (0..w * h).flat_map(|i| {
        let [r, g, b] = at((i % w) as f32, (i / w) as f32).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        [r, g, b, 255]
    });
    std::sync::Arc::new(crate::media::Frame { w, h, rgba: true, data: px.collect() })
}

/// what the passes make of two pictures
fn halfway(gpu: &Gpu, a: &std::sync::Arc<crate::media::Frame>, b: &std::sync::Arc<crate::media::Frame>, x: f32, how: Between) -> Vec<u8> {
    let passes = between::Passes::new(&gpu.device);
    let mut slot = None;
    passes.make(&gpu.device, &gpu.queue, &mut slot, [a, b], x, how);
    let mut r = Renderer::new(gpu.clone());
    r.target = slot.unwrap().out;
    r.grab(false).read(gpu).unwrap()
}

/// smooth hills, every place looks different
fn hills(x: f32, y: f32) -> f32 {
    0.5 + 0.2 * (x * 0.05).sin() * (y * 0.037).cos() + 0.15 * (x * 0.13 + y * 0.11).sin() + 0.1 * (x * 0.31 - y * 0.23).sin()
}

#[test]
fn flow_beats_blending() {
    let gpu = Gpu::headless().unwrap();
    // a square with a pattern of its own moves over a background that moves the other way
    let scene = |t: f32| {
        drawn(640, 360, move |x, y| {
            let (u, v) = (x - 200.0 - 50.0 * t, y - 120.0 - 14.0 * t);
            if (0.0..110.0).contains(&u) && (0.0..110.0).contains(&v) {
                let k = hills(u * 3.0 + 70.0, v * 3.0);
                [k, 0.3, 1.0 - k]
            } else {
                [hills(x + 6.0 * t, y); 3]
            }
        })
    };
    for x in [0.25, 0.5, 0.75] {
        let (a, b, truth) = (scene(0.0), scene(1.0), scene(x));
        let [blend, flow] = [Between::Blend, Between::Flow].map(|how| error(&halfway(&gpu, &a, &b, x, how), &truth.data));
        println!("at {x}: blend {blend:.2}, flow {flow:.2}");
        assert!(flow < blend * 0.35, "at {x}: flow is off by {flow}, blending by {blend}");
    }
    // the same bars again and again: the short way is the likely one
    let bars = |t: f32| drawn(640, 360, move |x, _| [0.5 + 0.4 * ((x - 5.0 * t) * 0.2).sin(); 3]);
    let flow = error(&halfway(&gpu, &bars(0.0), &bars(1.0), 0.5, Between::Flow), &bars(0.5).data);
    assert!(flow < 2.0, "a pattern that repeats: {flow}");
    // a cut: one of both, whole
    let (a, b) = (scene(0.0), drawn(640, 360, |x, y| [0.9 - 0.3 * (y / 360.0), 0.1 + 0.1 * hills(y, x), 0.05]));
    for (x, want) in [(0.4, &a), (0.6, &b)] {
        assert!(error(&halfway(&gpu, &a, &b, x, Between::Flow), &want.data) < 0.01);
        assert!(error(&halfway(&gpu, &a, &b, x, Between::Blend), &want.data) < 0.01);
    }
}

#[test]
fn slow_motion_in_a_project() {
    let d = dir("slow");
    let gpu = Gpu::headless().unwrap();
    let f = d.join("n.mp4");
    let count = counted(&gpu, &f);
    for how in [Between::Repeat, Between::Blend, Between::Flow] {
        for reverse in [false, true] {
            let mut p = Project { w: 64, h: 36, ..Default::default() };
            let id = put(&mut p, 0, &f, 0, 120, 10);
            let c = p.clip_mut(id).unwrap();
            (c.speed, c.between, c.reverse) = (0.25, how, reverse);
            let c = c.clone();
            let mut r = Renderer::new(gpu.clone());
            for k in (0..40).chain([7, 6, 90]) {
                assert!(r.draw(&p, k, (64, 36), true));
                let px = r.grab(false).read(&gpu).unwrap();
                let s = c.source_at(k as f64, p.fps) * 30.0;
                // one brightness moves by nothing, so flow comes out as the mix too
                let i = (s + 0.03).floor();
                let x = if how == Between::Repeat { 0.0 } else { (s - i).max(0.0) };
                let want = count[i as usize] * (1.0 - x) + count[i as usize + 1] * x;
                assert!((middle(&px) - want).abs() <= if x == 0.0 { 0.0 } else { 1.5 }, "{how:?} reverse {reverse} frame {k}, {s}");
            }
        }
    }
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn motion_blur() {
    let d = dir("blur");
    let gpu = Gpu::headless().unwrap();
    let f = d.join("w.png");
    make(&["-f", "lavfi", "-i", "color=white:s=64x64", "-frames:v", "1", "-pix_fmt", "rgb24"], &f);
    let mut r = Renderer::new(gpu.clone());
    let mut p = Project { w: 640, h: 360, ..Default::default() };
    let id = put(&mut p, 0, &f, 0, 60, 0);
    let c = p.clip_mut(id).unwrap();
    c.anim(Param::Scale).v = 0.25;
    c.anim(Param::Rotation).v = 7.0;
    let mut shot = |p: &Project, k: i64| {
        assert!(r.draw(p, k, (640, 360), true));
        r.grab(false).read(&gpu).unwrap()
    };
    let with = |p: &Project, own: Option<f32>, all: f32| {
        let mut p = Project { shutter: all, ..p.clone() };
        p.clip_mut(id).unwrap().shutter = own;
        p
    };
    // a layer that stands still
    let still = shot(&p, 30);
    assert!(shot(&with(&p, Some(360.0), 0.0), 30) == still);

    // 64 pixels per frame to the right: half a frame of light is a ramp of 32 pixels on both sides
    let c = p.clip_mut(id).unwrap();
    c.anim(Param::Rotation).v = 0.0;
    c.anim(Param::X).keys = vec![Key { t: 25, v: -0.5, ease: Ease::Linear }, Key { t: 35, v: 0.5, ease: Ease::Linear }];
    let sharp = shot(&p, 30);
    let light = |px: &[u8]| (0..640).map(|x| px[(180 * 640 + x) * 4] as f64 / 255.0).collect::<Vec<_>>();
    let blurred = shot(&with(&p, Some(180.0), 0.0), 30);
    let (a, b) = (light(&sharp), light(&blurred));
    assert!((a.iter().sum::<f64>() - 90.0).abs() < 1.5 && (b.iter().sum::<f64>() - 90.0).abs() < 1.5, "as much light as before");
    for x in 0..640 {
        let edge = (x as f64 + 0.5 - 320.0).abs() - 45.0;
        let want = (0.5 - edge / 32.0).clamp(0.0, 1.0);
        assert!((b[x] - want).abs() < 0.05, "at {x}: {} instead of {want}", b[x]);
    }
    // the project can ask for it, a clip can say no
    assert!(shot(&with(&p, None, 180.0), 30) == blurred);
    assert!(shot(&with(&p, Some(0.0), 180.0), 30) == sharp);
    // and before it moves nothing changes
    assert!(shot(&with(&p, Some(180.0), 0.0), 10) == shot(&p, 10));
    std::fs::remove_dir_all(d).unwrap();
}

/// Leaves out every second frame of real footage and makes it again. Prints how far off that is, how long it takes,
/// and puts pictures into shots/: RUSTCUT_FOOTAGE=file cargo test flow_on_footage -- --ignored --nocapture
#[test]
#[ignore]
fn flow_on_footage() {
    let file = std::path::PathBuf::from(std::env::var("RUSTCUT_FOOTAGE").unwrap());
    let gpu = Gpu::headless().unwrap();
    let m = crate::media::probe(&file).unwrap();
    println!("measured on {}: {} x {}, {} fps", gpu.name, m.w, m.h, m.fps);
    let passes = between::Passes::new(&gpu.device);
    let secs: Vec<f64> = std::env::var("AT").unwrap_or("1,3,5".into()).split(',').map(|s| s.parse().unwrap()).collect();
    for at in secs {
        let mut p = Project { w: m.w, h: m.h, fps: Fps::nearest(m.fps), ..Default::default() };
        put(&mut p, 0, &file, 0, 9, (at * m.fps) as i64);
        let mut r = Renderer::new(gpu.clone());
        let frames: Vec<_> = (0..9)
            .map(|k| {
                assert!(r.draw(&p, k, (m.w, m.h), true));
                std::sync::Arc::new(crate::media::Frame { w: m.w, h: m.h, rgba: true, data: r.grab(false).read(&gpu).unwrap() })
            })
            .collect();
        let (mut sum, mut slot) = ([0.0; 3], None);
        for k in [0, 2, 4, 6] {
            for (i, how) in [Between::Blend, Between::Flow].into_iter().enumerate() {
                let start = std::time::Instant::now();
                passes.make(&gpu.device, &gpu.queue, &mut slot, [&frames[k], &frames[k + 2]], 0.5, how);
                r.target = slot.as_ref().unwrap().out.clone();
                let px = r.grab(false).read(&gpu).unwrap();
                if i == 1 {
                    sum[2] += start.elapsed().as_secs_f64() / 4.0;
                }
                sum[i] += error(&px, &frames[k + 1].data) / 4.0;
                if k == 2 {
                    for (name, data) in [(["blend", "flow"][i], &px), ("true", &frames[3].data)] {
                        let raw = std::env::temp_dir().join(format!("rustcut-time-{}.rgba", std::process::id()));
                        std::fs::write(&raw, data).unwrap();
                        let size = format!("{}x{}", m.w, m.h);
                        make(
                            &["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-i", raw.to_str().unwrap(), "-pix_fmt", "rgb24"],
                            &std::path::PathBuf::from(format!("shots/{name}-{at}.png")),
                        );
                        std::fs::remove_file(raw).unwrap();
                    }
                }
            }
        }
        println!("measured at {at} s: blend {:.2}, flow {:.2}, {:.0} ms", sum[0], sum[1], sum[2] * 1000.0);
    }
}
