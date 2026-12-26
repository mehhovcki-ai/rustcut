use super::tests::far;
use super::*;
use crate::export::tests::put;
use crate::media::tests::{dir, make};
use crate::model::*;

/// How far the picture is moved at a frame, in heights of it: a calm pan, and on top of that what a hand does.
fn shake(n: f64) -> ([f64; 2], [f64; 2], f64) {
    let pan = [0.0016 * n, 0.0];
    let hand = [0.022 * (n * 1.9).sin() + 0.014 * (n * 2.9 + 1.0).sin(), 0.018 * (n * 2.3).sin() + 0.012 * (n * 1.3 + 2.0).sin()];
    (pan, hand, 0.008 * (n * 1.7).sin())
}

/// rms of the second difference: what the eye sees as shaking, a pan has none
fn wild(v: &[f64]) -> f64 {
    (v.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).powi(2)).sum::<f64>() / (v.len() - 2) as f64).sqrt()
}

#[test]
fn a_shaking_camera_becomes_calm() {
    let d = dir("steady");
    let gpu = Gpu::headless().unwrap();
    let still = d.join("still.png");
    make(&["-f", "lavfi", "-i", "mandelbrot=s=2560x1440:start_scale=0.02:start_x=-0.743643:start_y=-0.131825", "-frames:v", "1"], &still);
    let film = d.join("film.mp4");
    // cut out of a large picture, 720 lines that become 360, so half pixels are there too
    let x = "(iw-ow)/2+720*(0.0016*n+0.022*sin(n*1.9)+0.014*sin(n*2.9+1))-90";
    let y = "(ih-oh)/2+720*(0.018*sin(n*2.3)+0.012*sin(n*1.3+2))";
    let vf = format!("format=gbrp,rotate=a='0.008*sin(n*1.7)',crop=1280:720:'{x}':'{y}':exact=1,scale=640:360,format=yuv420p");
    let loops = ["-loop", "1", "-framerate", "30", "-i", still.to_str().unwrap(), "-frames:v", "90", "-vf", &vf];
    make(&[&loops[..], &["-c:v", "libx264", "-qp", "14", "-g", "30"]].concat(), &film);

    let mut p = Project { w: 640, h: 360, ..Default::default() };
    p.add_track(TrackKind::Video);
    let lime = d.join("lime.png");
    make(&["-f", "lavfi", "-i", "color=lime:s=640x360", "-frames:v", "1", "-pix_fmt", "rgb24"], &lime);
    put(&mut p, 0, &lime, 0, 90, 0);
    let video = p.of_kind(TrackKind::Video)[1];
    let id = put(&mut p, video, &film, 0, 90, 0);
    let m = p.media.last().unwrap().clone();

    // what is left when the repair is laid over the true way
    let way = crate::media::camera_way(&m, true).unwrap();
    for axis in 0..3 {
        let truth = |n: usize| {
            let (pan, hand, turn) = shake(n as f64);
            // the frame goes right, so what is in it goes left
            if axis == 2 { turn } else { -pan[axis] - hand[axis] }
        };
        let before: Vec<f64> = (0..90).map(truth).collect();
        let after: Vec<f64> = (0..90).map(|n| truth(n) + way.fix(n as f64 / 30.0, 0.5)[axis] as f64).collect();
        let left = wild(&after) / wild(&before);
        println!("axis {axis}: {:.1} % of the shaking is left", left * 100.0);
        assert!(left < 0.08, "axis {axis}: {left}");
    }
    let (zoom, part) = way.crop(0.0, 3.0, 0.5, 1.5, 16.0 / 9.0);
    println!("{:.1} % larger", (zoom - 1.0) * 100.0);
    assert!(part == 1.0 && zoom > 1.03 && zoom < 1.25);
    // with less room it repairs less, and does not cut more than it may
    let (zoom, part) = way.crop(0.0, 3.0, 0.5, 1.03, 16.0 / 9.0);
    assert!(zoom <= 1.0301 && part > 0.05 && part < 0.9, "{zoom} {part}");

    let mut r = Renderer::new(gpu.clone());
    let mut run = |p: &Project| -> Vec<Vec<u8>> {
        let mut shot = |f| {
            assert!(r.draw(p, f, (640, 360), true));
            r.grab(false).read(&gpu).unwrap()
        };
        (20..50).map(&mut shot).collect()
    };
    let apart = |all: &[Vec<u8>]| all.windows(2).map(|w| far(&w[0], &w[1], 640, 1)).sum::<f32>() / 29.0;
    let shaky = apart(&run(&p));
    let c = p.clip_mut(id).unwrap();
    c.add_effect(EffectKind::find("steady").unwrap());
    let most = c.effects[0].slot("most", 0).unwrap();
    c.anim_mut(most).unwrap().v = 0.5;
    let calm = run(&p);
    println!("from one frame to the next: {shaky:.2} before, {:.2} after", apart(&calm));
    assert!(apart(&calm) < 0.5 * shaky);
    // nothing of the green below shows at the edges
    for px in &calm {
        let at = |x: usize, y: usize| &px[(y * 640 + x) * 4..][..3];
        let edge = (0..640).flat_map(|x| [(x, 0), (x, 359)]).chain((0..360).flat_map(|y| [(0, y), (639, y)]));
        assert!(edge.into_iter().all(|(x, y)| !(at(x, y)[1] > 235 && at(x, y)[0] < 20 && at(x, y)[2] < 20)), "an edge shows");
    }
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn flickering_light_gets_even() {
    let d = dir("flicker");
    let gpu = Gpu::headless().unwrap();
    let film = d.join("film.mp4");
    // a lamp that pumps, and light that slowly gets brighter, which has to stay
    let light =
        "geq=r='r(X,Y)*(0.6+0.002*N+0.12*sin(N*2.4))':g='g(X,Y)*(0.6+0.002*N+0.12*sin(N*2.4))':b='b(X,Y)*(0.6+0.002*N+0.12*sin(N*2.4))'";
    let vf = format!("format=gbrp,{light},format=yuv420p");
    make(&["-f", "lavfi", "-i", "mandelbrot=s=320x180:r=30", "-t", "3", "-vf", &vf, "-c:v", "libx264", "-qp", "8"], &film);
    let mut p = Project { w: 320, h: 180, ..Default::default() };
    let id = put(&mut p, 0, &film, 0, 90, 0);
    let mut r = Renderer::new(gpu.clone());
    let mut mean = |p: &Project| -> Vec<f64> {
        let mut one = |f| {
            assert!(r.draw(p, f, (320, 180), true));
            let px = r.grab(false).read(&gpu).unwrap();
            px.iter().enumerate().filter(|(i, _)| i % 4 != 3).map(|(_, v)| *v as f64).sum::<f64>() / (px.len() as f64 * 0.75)
        };
        (10..80).map(&mut one).collect()
    };
    let before = mean(&p);
    p.clip_mut(id).unwrap().add_effect(EffectKind::find("deflicker").unwrap());
    let after = mean(&p);
    println!("{:.1} % of the flicker is left", 100.0 * wild(&after) / wild(&before));
    assert!(wild(&after) < 0.2 * wild(&before));
    let trend = |v: &[f64]| v[50..].iter().sum::<f64>() / v[..20].iter().sum::<f64>();
    assert!((trend(&after) / trend(&before) - 1.0).abs() < 0.05, "the slow change stays: {} and {}", trend(&before), trend(&after));
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn light_is_not_evened_out_over_a_cut() {
    let d = dir("lightcut");
    let film = d.join("film.mp4");
    // a dark shot for 20 frames, then a bright one
    let two = ["-f", "lavfi", "-i", "mandelbrot=s=320x180:r=30:start_scale=0.3", "-f", "lavfi", "-i", "testsrc=s=320x180:r=30"];
    let vf = "[0:v]geq=r='r(X,Y)*0.3':g='g(X,Y)*0.3':b='b(X,Y)*0.3',format=yuv420p[a];[a][1:v]overlay=enable='gte(n,20)',format=yuv420p";
    make(&[&two[..], &["-filter_complex", vf, "-frames:v", "40", "-c:v", "libx264", "-qp", "8"]].concat(), &film);
    let way = crate::media::camera_way(&crate::media::probe(&film).unwrap(), true).unwrap();
    for f in [10, 18, 19, 20, 21, 30] {
        let gain = way.even_light(f as f64 / 30.0);
        assert!((gain - 1.0).abs() < 0.1, "frame {f} gets {gain} times as bright");
    }
    // and nothing jumps at the cut because of the camera of the shot before
    assert!(way.fix(20.0 / 30.0, 0.5).iter().all(|v| v.abs() < 0.02));
    std::fs::remove_dir_all(d).unwrap();
}
