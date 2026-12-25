use super::*;
use crate::export::tests::put;
use crate::media::tests::{dir, make, proxies, proxy_file};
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

#[test]
fn proxies_look_like_the_source() {
    let d = dir("proxylook");
    let gpu = Gpu::headless().unwrap();
    let bars = |size: &str| format!("smptebars=s={size}:r=30:d=0.5");
    let x264 = ["-c:v", "libx264", "-qp", "4"];
    let hd = "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=colorspace=bt709:range=tv";
    let sd = "scale=out_color_matrix=bt601:out_range=tv,format=yuv420p";
    let full = "scale=out_color_matrix=bt709:out_range=pc,format=yuvj420p,setparams=colorspace=bt709:range=pc";
    let hdr = "scale=out_color_matrix=bt2020:out_range=tv,format=yuv420p10le,setparams=colorspace=bt2020nc:color_primaries=bt2020:color_trc=smpte2084:range=tv";
    for (name, size, vf) in [("hd.mp4", "1280x720", hd), ("sd.mp4", "640x360", sd), ("full.mp4", "1280x720", full), ("hdr.mp4", "1280x720", hdr)] {
        make(&["-f", "lavfi", "-i", &bars(size), "-vf", vf].into_iter().chain(x264).collect::<Vec<_>>(), &d.join(name));
    }
    let hd = d.join("hd.mp4").to_string_lossy().into_owned();
    make(&["-display_rotation", "90", "-i", &hd, "-c", "copy"], &d.join("turned.mp4"));

    for name in ["hd.mp4", "sd.mp4", "full.mp4", "hdr.mp4", "turned.mp4"] {
        let mut p = Project { w: 320, h: 180, ..Default::default() };
        if name == "turned.mp4" {
            (p.w, p.h) = (180, 320);
        }
        put(&mut p, 0, &d.join(name), 0, 10, 0);
        let m = p.media[0].clone();
        assert_eq!((m.hdr, m.h > m.w), (name == "hdr.mp4", name == "turned.mp4"), "{name}");
        let mut r = Renderer::new(gpu.clone());
        r.pool.use_proxies(&proxies(&p.media), false);
        let [real, small] = [true, false].map(|wait| {
            r.pool.step = if wait { 0 } else { -1 };
            while !r.draw(&p, 5, (p.w, p.h), wait) {}
            r.grab(false).read(&gpu).unwrap()
        });
        assert!(real != small, "{name}: this is no proxy");
        assert!(real.iter().any(|v| *v < 60) && real.iter().enumerate().any(|(i, v)| i % 4 < 3 && *v > 100), "{name}: nothing to see");
        // compare away from the edges between two bars, where a smaller picture has to be softer
        let at = |px: &[u8], x: usize, y: usize| [0, 1, 2].map(|i| px[(y * p.w as usize + x) * 4 + i]);
        let mut spots = 0;
        for (x, y) in (4..p.w as usize - 4).step_by(7).flat_map(|x| (4..p.h as usize - 4).step_by(7).map(move |y| (x, y))) {
            let a = at(&real, x, y);
            let flat = |(dx, dy): (i32, i32)| at(&real, (x as i32 + dx) as usize, (y as i32 + dy) as usize) == a;
            if [(-4, 0), (4, 0), (0, -4), (0, 4)].into_iter().all(flat) {
                let b = at(&small, x, y);
                assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 5), "{name} at {x},{y}: {b:?} instead of {a:?}");
                spots += 1;
            }
        }
        assert!(spots > 300, "{name}: {spots}");
        std::fs::remove_file(proxy_file(&m)).unwrap();
    }
    std::fs::remove_dir_all(d).unwrap();
}
