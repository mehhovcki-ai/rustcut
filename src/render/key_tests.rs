//! Green screens that are drawn, so it is known what should be left of them.
use super::*;
use crate::export::tests::put;
use crate::media::tests::{dir, make};
use crate::model::*;

const W: usize = 960;
const H: usize = 540;

/// what stands before the screen, colours multiplied with how much of it there is
struct Actor {
    colour: Vec<[f32; 3]>,
    there: Vec<f32>,
}

impl Actor {
    fn put(&mut self, colour: [f32; 3], there: impl Fn(f32, f32) -> f32) {
        for i in 0..W * H {
            let a = there((i % W) as f32 + 0.5, (i / W) as f32 + 0.5).clamp(0.0, 1.0);
            if a > 0.0 {
                self.colour[i] = [0, 1, 2].map(|k| self.colour[i][k] * (1.0 - a) + colour[k] * a);
                self.there[i] += a - self.there[i] * a;
            }
        }
    }
    /// a shirt, a head with hair in two colours, buttons, and an arm that is out of focus
    fn new() -> Actor {
        let mut s = Actor { colour: vec![[0.0; 3]; W * H], there: vec![0.0; W * H] };
        let disc = |x: f32, y: f32, r: f32| move |a: f32, b: f32| r - (a - x).hypot(b - y) + 0.5;
        s.put([0.92, 0.92, 0.95], |x, y| (90.0 - (x - 480.0).abs()).min(y - 330.0) + 0.5);
        s.put([0.85, 0.62, 0.5], disc(480.0, 240.0, 60.0));
        s.put([0.9, 0.8, 0.1], disc(400.0, 440.0, 20.0));
        s.put([0.5, 0.5, 0.5], disc(480.0, 440.0, 20.0));
        s.put([0.8, 0.1, 0.15], disc(540.0, 440.0, 20.0));
        s.put([0.7, 0.45, 0.35], |x, y| {
            if (600.0..800.0).contains(&x) { (40.0 - (y - 360.0 - (x - 650.0) * 0.3).abs()) / 24.0 + 0.5 } else { 0.0 }
        });
        for n in 0..90 {
            let angle = std::f32::consts::PI * (1.0 + n as f32 / 89.0);
            let (long, thick) = (75.0 + (n * 37 % 40) as f32, 0.5 + (n * 53 % 10) as f32 / 12.0);
            let bend = ((n * 29 % 21) as f32 - 10.0) * 2.0;
            let hair = |t: f32| [480.0 + angle.cos() * (50.0 + long * t) + bend * t * t, 240.0 + angle.sin() * (50.0 + long * t)];
            let steps: Vec<[f32; 2]> = (0..=40).map(|i| hair(i as f32 / 40.0)).collect();
            let colour = if n % 2 == 0 { [0.12, 0.08, 0.06] } else { [0.75, 0.6, 0.35] };
            let mut near = std::collections::BTreeMap::new();
            for p in steps.windows(2) {
                let way = [p[1][0] - p[0][0], p[1][1] - p[0][1]];
                let (l, r) = (p[0][0].min(p[1][0]) as usize - 2, p[0][0].max(p[1][0]) as usize + 3);
                let (t, b) = (p[0][1].min(p[1][1]) as usize - 2, p[0][1].max(p[1][1]) as usize + 3);
                for (x, y) in (t..b).flat_map(|y| (l..r).map(move |x| (x, y))) {
                    let to = [x as f32 + 0.5 - p[0][0], y as f32 + 0.5 - p[0][1]];
                    let k = ((to[0] * way[0] + to[1] * way[1]) / (way[0] * way[0] + way[1] * way[1])).clamp(0.0, 1.0);
                    let a = (thick - (to[0] - way[0] * k).hypot(to[1] - way[1] * k) + 0.5).clamp(0.0, 1.0);
                    let old = near.entry(y * W + x).or_insert(0.0f32);
                    *old = old.max(a);
                }
            }
            for (i, a) in near {
                s.colour[i] = [0, 1, 2].map(|k| s.colour[i][k] * (1.0 - a) + colour[k] * a);
                s.there[i] += a - s.there[i] * a;
            }
        }
        s
    }
}

/// how bright the screen is at a place: darker at the edges, and with a shadow on the floor
fn light(x: f32, y: f32) -> (f32, bool) {
    let far = ((x - 480.0) / 480.0).hypot((y - 270.0) / 270.0) / 1.42;
    let shadow = ((40.0 - ((x - 700.0) * 0.6).hypot(y - 480.0)) / 30.0 + 0.5).clamp(0.0, 1.0);
    ((1.0 - 0.25 * far) * (1.0 - 0.4 * shadow), shadow > 0.0)
}

/// how far off everything is, from 0 to 255: the empty screen, what stands before it, its soft edges, the shadow, and a
/// yellow button right at the edge. Then the colour in the soft edges: how much of the screen is left in it, and how much is
/// missing of a colour across from that of the screen, which is what taking out too much looks like
#[derive(Debug)]
struct Score {
    screen: f32,
    solid: f32,
    edge: f32,
    shadow: f32,
    button: f32,
    left: f32,
    faded: f32,
}

fn score(got: &[u8], a: &Actor, ground: [f32; 3], screen: [f32; 3]) -> Score {
    let grey = |c: [f32; 3]| c.map(|v| v - (c[0] + c[1] + c[2]) / 3.0);
    let way = grey(screen).map(|v| v / grey(screen).iter().map(|v| v * v).sum::<f32>().sqrt());
    let cast = |c: [f32; 3]| (0..3).map(|k| grey(c)[k] * way[k]).sum::<f32>();
    let mut sum = [[0.0f32; 2]; 7];
    for i in 0..W * H {
        let there = a.there[i];
        let ideal = [0, 1, 2].map(|k| a.colour[i][k] + (1.0 - there) * ground[k]);
        let px = [0, 1, 2].map(|k| got[i * 4 + k] as f32 / 255.0);
        let off = (0..3).map(|k| (px[k] - ideal[k]).abs()).sum::<f32>() / 3.0;
        let (_, shadow) = light((i % W) as f32, (i / W) as f32);
        let mut add = |n: usize, v: f32| (sum[n][0], sum[n][1]) = (sum[n][0] + v, sum[n][1] + 1.0);
        match there {
            0.0 if shadow => add(4, off),
            0.0 => add(0, off),
            1.0 => add(1, off),
            _ => {
                add(2, off);
                let (is, should) = (cast(px), cast(ideal));
                add(3, (is - should.max(0.0)).max(0.0));
                add(5, (is.min(0.0) - should.min(0.0)).max(0.0));
            }
        }
        if ((i % W) as f32 - 400.0).hypot((i / W) as f32 - 440.0) < 17.0 {
            add(6, off);
        }
    }
    let [screen, solid, edge, left, shadow, faded, button] = sum.map(|s| s[0] / s[1] * 255.0);
    Score { screen, solid, edge, shadow, button, left, faded }
}

#[test]
fn green_screens_leave_no_green() {
    let d = dir("key");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let actor = Actor::new();
    let ground = [0.5, 0.5, 0.5];
    for (name, colour) in [("green", [0.15, 0.72, 0.25]), ("blue", [0.1, 0.25, 0.8])] {
        let raw: Vec<u8> = (0..W * H)
            .flat_map(|i| {
                let q = light((i % W) as f32, (i / W) as f32).0;
                // the noise of a camera, the same every time
                let noise = |k: usize| (((i * 3 + k) as u32).wrapping_mul(2654435761) >> 16) as f32 / 65535.0 * 0.05 - 0.025;
                let c = [0, 1, 2].map(|k| actor.colour[i][k] + (1.0 - actor.there[i]) * colour[k] * q + noise(k));
                c.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
            })
            .collect();
        // as a camera writes it, with colour at half the size
        let (file, video) = (d.join("raw"), d.join(format!("{name}.mp4")));
        std::fs::write(&file, raw).unwrap();
        let size = format!("{W}x{H}");
        make(
            &[
                ["-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &size, "-i", file.to_str().unwrap()].as_slice(),
                &["-vf", "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=colorspace=bt709:range=tv"],
                &["-c:v", "libx264", "-crf", "16"],
            ]
            .concat(),
            &video,
        );
        let mut p = Project { w: W as u32, h: H as u32, magnetic: false, ..Default::default() };
        let back = d.join("ground.png");
        make(&["-f", "lavfi", "-i", &format!("color=gray:s={size}"), "-frames:v", "1", "-pix_fmt", "rgb24"], &back);
        put(&mut p, 0, &back, 0, 1, 0);
        p.tracks.insert(1, Track::new(TrackKind::Video, "2".into()));
        let id = put(&mut p, 1, &video, 0, 1, 0);
        let c = p.clip_mut(id).unwrap();
        let of = c.add_effect(EffectKind::find("chroma_key").unwrap());
        for (i, v) in colour.iter().enumerate() {
            let slot = c.effect(of).unwrap().slot("colour", i as u8).unwrap();
            c.anim_mut(slot).unwrap().v = *v;
        }
        let mut shot = |p: &Project| {
            assert!(r.draw(p, 0, (W as u32, H as u32), true));
            r.grab(false).read(&gpu).unwrap()
        };
        let got = shot(&p);
        let s = score(&got, &actor, ground, colour);
        println!("{name}: {s:?}");
        if std::env::var_os("KEEP").is_some() {
            let mut q = p.clone();
            let slot = q.clip(id).unwrap().effects[0].slot("view", 0).unwrap();
            q.clip_mut(id).unwrap().anim_mut(slot).unwrap().v = 1.0;
            let mut plain = p.clone();
            plain.clip_mut(id).unwrap().effects.clear();
            std::fs::create_dir_all("shots").unwrap();
            for (n, px) in [("result", got), ("matte", shot(&q)), ("plain", shot(&plain))] {
                std::fs::write(&file, px).unwrap();
                let out = std::path::PathBuf::from(format!("shots/key-{name}-{n}.png"));
                make(&["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-i", file.to_str().unwrap(), "-pix_fmt", "rgb24"], &out);
            }
        }
        assert!(s.screen < 1.0 && s.shadow < 12.0 && s.solid < 7.0 && s.button < 12.0, "{name}: {s:?}");
        assert!(s.edge < 20.0 && s.left < 2.0 && s.faded < 9.0, "{name}: {s:?}");
    }
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn dark_goes_and_bright_stays() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let grey = |i: usize| (i % 256) as u8;
    let data = (0..256 * 8).flat_map(|i| [grey(i), grey(i), grey(i), 255]).collect();
    let pic = std::sync::Arc::new(crate::media::Frame { w: 256, h: 8, rgba: true, data });
    let mut look = |which: f32| {
        let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 1);
        let of = c.add_effect(EffectKind::find("luma_key").unwrap());
        for (key, v) in [("which", which), ("level", 0.5), ("soft", 0.1), ("view", 1.0)] {
            let slot = c.effect(of).unwrap().slot(key, 0).unwrap();
            c.anim_mut(slot).unwrap().v = v;
        }
        let f = r.effect_picture(std::slice::from_ref(&pic), 0, &c.effects_at(0.0), 0.0);
        // the cards draw such a picture a little smaller, with a grey ground around it
        [70, 110, 150, 190].map(|x| f.data[(4 * 256 + x) * 4])
    };
    let (dark, bright) = (look(0.0), look(1.0));
    assert!(dark[0] == 0 && dark[1] == 0 && dark[2] > 250 && dark[3] > 250, "{dark:?}");
    assert!(bright[0] > 250 && bright[1] > 250 && bright[2] == 0 && bright[3] == 0, "{bright:?}");
}
