//! Colour effects against the same formulas worked out here.
use super::*;
use crate::model::*;
use eframe::wgpu;
use std::sync::Arc;

/// Every 15th step of each colour, then all greys, then some colours that are half there: 256 wide.
fn chart() -> Vec<[f32; 4]> {
    let v = |i: usize| (i % 18) as f32 * 15.0 / 255.0;
    let mut all: Vec<[f32; 4]> = (0..5832).map(|i| [v(i), v(i / 18), v(i / 324), 1.0]).collect();
    all.extend((0..256).map(|i| [i as f32 / 255.0; 3]).map(|[r, g, b]| [r, g, b, 1.0]));
    all.resize(all.len().next_multiple_of(256), [0.0; 4]);
    all.extend((0..256).map(|i| [v(i) * 0.5, v(i / 4) * 0.5, v(i / 16) * 0.5, 0.5]));
    all
}

/// Colour effects do nothing until something is set.
pub fn touch(e: &mut VisualEffect) {
    let (key, v) = match e.kind.as_str() {
        "colour" => ("temperature", 0.8),
        "wheels" => ("gain", 0.4),
        "balance" => ("temperature", 0.8),
        "selective" => {
            return drop(
                [("width", 180.0), ("light", -0.6)].map(|(k, v)| e.values.insert(k.into(), vec![Anim { v, ..Default::default() }])),
            );
        }
        "curves" => {
            let up = [0.0, 0.2, 1.0, 1.0].into_iter().chain([NOWHERE; 12]);
            return drop(e.values.insert("all".into(), up.map(|v| Anim { v, ..Default::default() }).collect()));
        }
        LUT => return e.lut = Some(Arc::new(odd()).into()),
        _ => return,
    };
    e.values.insert(key.into(), vec![Anim { v, ..Default::default() }]);
}

/// a clip with one effect and these values, a part of a value is "key.1"
fn with(key: &str, values: &[(&str, f32)]) -> Clip {
    let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 60);
    let id = c.add_effect(EffectKind::find(key).unwrap());
    for (key, v) in values {
        let (key, part) = key.split_once('.').map_or((*key, 0), |(k, p)| (k, p.parse().unwrap()));
        let slot = c.effect(id).unwrap().slot(key, part).unwrap();
        c.anim_mut(slot).unwrap().v = *v;
    }
    c
}

fn run_through(gpu: &Gpu, effects: &[EffectNow], all: &[[u16; 4]]) -> Result<Vec<[u16; 4]>, String> {
    let mut chain = Chain::new(gpu, gpu.device.create_sampler(&Default::default()));
    through(gpu, &mut chain, effects, all, 256)
}

fn paint(gpu: &Gpu, c: &Clip) -> Vec<[f32; 4]> {
    let all: Vec<_> = chart().iter().map(|c| c.map(half)).collect();
    let effects = c.effects_at(0.0);
    let out = if effects.is_empty() { all } else { run_through(gpu, &effects, &all).unwrap() };
    out.into_iter().map(|c| c.map(unhalf)).collect()
}

/// the largest difference of any colour, in steps of 255
fn worst(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    a.iter().flatten().zip(b.iter().flatten()).map(|(a, b)| (a - b).abs() * 255.0).fold(0.0, f32::max)
}

/// what the chart has to be when every colour goes through `f`
fn by_hand(f: impl Fn([f32; 3]) -> [f32; 3]) -> Vec<[f32; 4]> {
    let one = |[r, g, b, a]: [f32; 4]| {
        let [r, g, b] = f([r, g, b].map(|v| v / a.max(1e-5))).map(|v| v.clamp(0.0, 1.0) * a);
        [r, g, b, a]
    };
    chart().into_iter().map(one).collect()
}

/// as good as the same: half floats, and cards that do not round alike
const SAME: f32 = 0.3;

/// a table that turns colours around and goes past both ends
fn odd() -> Cube {
    let at = |[r, g, b]: [f32; 3]| [1.2 * b - 0.1, r * g + 0.1 * b, (1.0 - r).powi(2)];
    let data = Cube::plain(17).data.iter().map(|c| at(c.map(unhalf)).map(half)).collect();
    Cube::new("odd".into(), 17, [[-0.1, 0.0, 0.0], [1.0, 1.0, 1.5]], data).unwrap()
}

/// the same as lut.wgsl, going from corner to corner
fn look_up(t: &Cube, c: [f32; 3]) -> [f32; 3] {
    let last = (t.side - 1) as f32;
    let at: [f32; 3] = std::array::from_fn(|i| ((c[i] - t.ends[0][i]) / (t.ends[1][i] - t.ends[0][i])).clamp(0.0, 1.0) * last);
    let mut low = at.map(|v| (v as usize).min(t.side - 2));
    let f: [f32; 3] = std::array::from_fn(|i| at[i] - low[i] as f32);
    let entry = |p: [usize; 3]| t.data[p[0] + t.side * (p[1] + t.side * p[2])].map(unhalf);
    let mut order = [0, 1, 2];
    order.sort_by(|a, b| f[*b].total_cmp(&f[*a]));
    let mut out = entry(low).map(|v| v * (1.0 - f[order[0]]));
    for (i, axis) in order.into_iter().enumerate() {
        low[axis] += 1;
        let k = f[axis] - order.get(i + 1).map_or(0.0, |n| f[*n]);
        entry(low).iter().zip(&mut out).for_each(|(v, o)| *o += v * k);
    }
    out
}

#[test]
fn a_lut_in_numbers() {
    let gpu = Gpu::headless().unwrap();
    let mut c = with(LUT, &[]);
    assert!(c.effects_at(0.0).is_empty(), "without a table there is nothing to draw");
    let table = |t: Cube| {
        let mut c = with(LUT, &[]);
        c.effects[0].lut = Some(Arc::new(t).into());
        c
    };
    // every colour stays what it is, in tables of any size
    for side in [2, 17, 33, 64, 65] {
        let off = worst(&paint(&gpu, &table(Cube::plain(side))), &by_hand(|c| c));
        // below half a step all colours of a video come out as they were
        assert!(off < 0.2, "{side}: {off}");
    }
    let odd = odd();
    c = table(odd.clone());
    let off = worst(&paint(&gpu, &c), &by_hand(|c| look_up(&odd, c)));
    assert!(off < SAME, "{off}");
    // half of it
    let mix = c.effects[0].slot("mix", 0).unwrap();
    c.anim_mut(mix).unwrap().v = 0.5;
    let half = by_hand(|c| {
        let new = look_up(&odd, c);
        std::array::from_fn(|i| (c[i] + new[i].clamp(0.0, 1.0)) / 2.0)
    });
    let off = worst(&paint(&gpu, &c), &half);
    assert!(off < SAME, "{off}");
}

#[test]
fn a_grade_as_a_lut_gives_the_same_picture() {
    let gpu = Gpu::headless().unwrap();
    // a table comes out as it went in
    let data = Cube::plain(33).data.iter().map(|c| [c[2], half(unhalf(c[0]) * 0.5), c[1]]).collect();
    let turned = Cube::new("x".into(), 33, [[0.0; 3], [1.0; 3]], data).unwrap();
    let mut c = with(LUT, &[]);
    c.effects[0].lut = Some(Arc::new(turned.clone()).into());
    assert_eq!(grade_to_lut(&gpu, &c.effects_at(0.0), "x", 33).unwrap(), turned);

    let values = [("exposure", 0.4), ("contrast", 0.3), ("saturation", 0.3), ("temperature", 0.3), ("fade", 0.2), ("shadows", 0.4)];
    let grade = with("colour", &values);
    let want = paint(&gpu, &grade);
    for side in [33, 65] {
        let made = grade_to_lut(&gpu, &grade.effects_at(0.0), "grade", side).unwrap();
        let read = Cube::parse("grade", &made.text()).unwrap();
        assert_eq!(read, made);
        c.effects[0].lut = Some(Arc::new(read).into());
        let got = paint(&gpu, &c);
        let sum: f32 = got.iter().flatten().zip(want.iter().flatten()).map(|(a, b)| (a - b).abs() * 255.0).sum();
        println!("{side}: at most {} off, {:.3} on average", worst(&got, &want), sum / want.len() as f32 / 4.0);
        assert!(worst(&got, &want) < 3.0);
    }
    assert!(grade_to_lut(&gpu, &[], "", 33).is_err());
}

/// `cargo test how_long_grades -- --ignored --nocapture`
#[test]
#[ignore]
fn how_long_grades_take() {
    let gpu = Gpu::headless().unwrap();
    println!("{}, 1920 x 1080", gpu.name);
    let mut r = Renderer::new(gpu.clone());
    let input = canvas(&gpu.device, 1920, 1080, wgpu::TextureFormat::Rgba8Unorm);
    let scene = Scene { solid: true, turn: [1.0; 4], ..Scene::of_turn((1920, 1080), 1.0, 1.0) };
    for kind in EffectKind::all().filter(|k| k.group == COLOUR) {
        let mut c = with(kind.key, &[]);
        touch(&mut c.effects[0]);
        let effects = c.effects_at(0.0);
        let mut run = |n: u32| {
            let start = std::time::Instant::now();
            for _ in 0..n {
                let mut enc = gpu.device.create_command_encoder(&Default::default());
                let out = r.chain.run(&gpu, &mut enc, &input, &effects, scene, &Masks::new()).unwrap();
                r.chain.shelf.give(out);
                gpu.queue.submit([enc.finish()]);
                gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            }
            start.elapsed().as_secs_f64() * 1000.0 / n as f64
        };
        run(3);
        println!("{:<20} {:.2} ms", kind.name, run(30));
    }
}

fn luma([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}
/// the same as in header.wgsl
fn tint([x, y]: [f32; 2]) -> [f32; 3] {
    let far = x.hypot(y).max(1.0);
    let (x, y) = (x / far, y / far);
    [1.5748 * y, -0.1873 * x - 0.4681 * y, 1.8556 * x].map(|v| v / 1.8556)
}
fn each(f: impl Fn(usize) -> f32) -> [f32; 3] {
    std::array::from_fn(f)
}

#[test]
fn wheels_in_numbers() {
    let gpu = Gpu::headless().unwrap();
    assert!(with("wheels", &[]).effects_at(0.0).is_empty());
    let test = |values: &[(&str, f32)]| {
        let of = |key: &str| values.iter().find(|v| v.0 == key).map_or(0.0, |v| v.1);
        let push = |name: &str| tint([of(&format!("{name}_tint.0")), of(&format!("{name}_tint.1"))]);
        let [lift, gamma, gain, offset] = ["lift", "gamma", "gain", "offset"].map(|n| (push(n), of(n)));
        let want = by_hand(|c| {
            each(|i| {
                let v = c[i] + (0.2 * lift.0[i] + 0.25 * lift.1) * (1.0 - c[i]);
                let v = (v * (0.6 * gain.0[i] + gain.1).exp2()).max(0.0).powf((-0.6 * gamma.0[i] - gamma.1).exp2());
                v + 0.2 * offset.0[i] + 0.25 * offset.1
            })
        });
        let got = paint(&gpu, &with("wheels", values));
        assert!(worst(&got, &want) < SAME, "{values:?}: {}", worst(&got, &want));
        got
    };
    for name in ["lift", "gamma", "gain", "offset"] {
        for v in [-1.0, -0.4, 0.3, 1.0] {
            test(&[(name, v)]);
            test(&[(&format!("{name}_tint.0"), v), (&format!("{name}_tint.1"), 0.5)]);
        }
    }
    test(&[("lift", 0.2), ("gamma", -0.3), ("gain", 0.4), ("offset", -0.1), ("gain_tint.1", 0.7), ("lift_tint.0", 0.6)]);
    // what their names promise, black and white are the first and the last grey
    let ends = |values: &[(&str, f32)]| {
        let p = test(values);
        [p[5832], p[5832 + 255]].map(|c| (c[0] * 255.0).round())
    };
    // half of 255 is 127 on one graphics card and 128 on another
    let near = |values: &[(&str, f32)], want: [f32; 2]| {
        let got = ends(values);
        assert!((0..2).all(|i| (got[i] - want[i]).abs() <= 1.0), "{values:?}: {got:?}");
    };
    near(&[("lift", 0.2)], [13.0, 255.0]);
    near(&[("gain", -1.0)], [0.0, 128.0]);
    near(&[("gamma", 0.5)], [0.0, 255.0]);
    // a push towards a colour is no brighter: more red and less green, by as much light
    for p in [[1.0, 0.0], [-0.3, 0.6], [0.2, -5.0]] {
        assert!(luma(tint(p)).abs() < 1e-3);
    }
}

#[test]
fn curves_in_numbers() {
    let gpu = Gpu::headless().unwrap();
    let shape = [[0.0, 0.1], [0.3, 0.15], [0.6, 0.8], [1.0, 0.95]];
    let lay = |c: &mut Clip, key: &str, points: &[[f32; 2]]| {
        let id = c.effects[0].id;
        let slot = c.effect(id).unwrap().slot(key, 0).unwrap();
        points[1..points.len() - 1].iter().for_each(|p| _ = c.add_bend(slot, 0.0, p[0]));
        points.iter().enumerate().for_each(|(i, p)| c.move_bend(slot, i, 0, *p));
        assert_eq!(bends(&c.bends(slot, 0.0)), points);
    };
    let one = |x: f32| heights(&shape, [x].into_iter())[0];
    for key in ["all", "red", "green", "blue", "light"] {
        let mut c = with("curves", &[]);
        assert!(c.effects_at(0.0).is_empty());
        lay(&mut c, key, &shape);
        let want = by_hand(|c| {
            let more = one(luma(c)) - luma(c);
            each(|i| match key {
                "all" => one(c[i]),
                "light" => c[i] + more,
                k if k == ["red", "green", "blue"][i] => one(c[i]),
                _ => c[i],
            })
        });
        let off = worst(&paint(&gpu, &c), &want);
        assert!(off < SAME, "{key}: {off}");
    }
    // one colour first, then all of them
    let mut c = with("curves", &[]);
    lay(&mut c, "all", &shape);
    lay(&mut c, "red", &[[0.0, 1.0], [1.0, 0.0]]);
    let off = worst(&paint(&gpu, &c), &by_hand(|c| [one(1.0 - c[0]), one(c[1]), one(c[2])]));
    assert!(off < 2.0 * SAME, "{off}");
}

#[test]
fn white_balance_in_numbers() {
    let gpu = Gpu::headless().unwrap();
    assert!(with("balance", &[]).effects_at(0.0).is_empty());
    // lamp light on a grey wall
    let wall = [200.0 / 255.0, 160.0 / 255.0, 110.0 / 255.0];
    let light = |v: f32| v.powf(2.4);
    let y = luma(wall.map(light));
    let c = with("balance", &[("grey", wall[0]), ("grey.1", wall[1]), ("grey.2", wall[2])]);
    let got = paint(&gpu, &c);
    // too much light turns white
    let burnt = |c: [f32; 3]| {
        let top = c[0].max(c[1]).max(c[2]);
        if top <= 1.0 { c } else { c.map(|v| (v / top) / top + 1.0 - 1.0 / top) }
    };
    let want = by_hand(|c| burnt(each(|i| c[i] * (y / light(wall[i])).powf(1.0 / 2.4))));
    assert!(worst(&got, &want) < SAME, "{}", worst(&got, &want));
    // the wall itself is grey now, as bright as before
    let all: Vec<_> = vec![[half(wall[0]), half(wall[1]), half(wall[2]), half(1.0)]; 256];
    let [r, g, b, _] = run_through(&gpu, &c.effects_at(0.0), &all).unwrap()[0].map(unhalf);
    assert!((r - g).abs() < 0.002 && (g - b).abs() < 0.002 && (light(g) - y).abs() < 0.003, "{r} {g} {b}, {y}");
    // the sliders are those of the Colour effect
    let values = [("temperature", -0.6), ("tint", 0.3)];
    let (a, b) = (paint(&gpu, &with("balance", &values)), paint(&gpu, &with("colour", &values)));
    let dark = |p: &[[f32; 4]]| {
        p.iter().zip(chart()).filter(|(_, c)| c[3] == 1.0 && c[..3].iter().all(|v| *v < 0.6)).map(|(p, _)| *p).collect::<Vec<_>>()
    };
    assert!(worst(&dark(&a), &dark(&b)) < SAME);
}

/// linear light to Oklab and back, by its author's numbers
fn to_lab(c: [f32; 3]) -> [f32; 3] {
    let l = c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
    let dot = |k: [f32; 3], v: [f32; 3]| k[0] * v[0] + k[1] * v[1] + k[2] * v[2];
    let m = [[0.41222146, 0.53633255, 0.051445995], [0.2119035, 0.6806995, 0.10739696], [0.08830246, 0.28171885, 0.6299787]]
        .map(|k| dot(k, l).cbrt());
    [[0.21045426, 0.7936178, -0.004072047], [1.9779985, -2.4285922, 0.4505937], [0.025904037, 0.78277177, -0.80867577]].map(|k| dot(k, m))
}

#[test]
fn one_colour_changes_alone() {
    let gpu = Gpu::headless().unwrap();
    assert!(with("selective", &[("width", 60.0), ("others", 1.0)]).effects_at(0.0).is_empty(), "nothing to do yet");
    let red = [("colour", 1.0), ("colour.1", 0.0), ("colour.2", 0.0)];
    let run = |values: &[(&str, f32)], c: [f32; 3]| {
        let effects = with("selective", &[&red, values].concat()).effects_at(0.0);
        let [r, g, b, _] = run_through(&gpu, &effects, &[[half(c[0]), half(c[1]), half(c[2]), half(1.0)]; 256]).unwrap()[0].map(unhalf);
        [r, g, b]
    };
    let same = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.0015);
    let (skin, sky, leaf, grey, brick) = ([0.8, 0.55, 0.45], [0.3, 0.5, 0.9], [0.2, 0.6, 0.1], [0.5; 3], [0.6, 0.15, 0.1]);
    // red goes, everything else stays to the last bit
    let bw = run(&[("saturation", -1.0)], brick);
    let l = to_lab(brick)[0];
    let want = (1.055 * (l * l * l).powf(1.0 / 2.4) - 0.055).clamp(0.0, 1.0);
    assert!(same(bw, [want; 3]), "{bw:?} {want}");
    for c in [sky, leaf, grey] {
        assert_eq!(run(&[("saturation", -1.0)], c), c.map(|v| unhalf(half(v))));
    }
    // the other way round only red is left
    assert!(same(run(&[("saturation", -1.0), ("others", 1.0)], brick), brick));
    let [r, g, b] = run(&[("saturation", -1.0), ("others", 1.0)], sky);
    assert!((r - g).abs() < 0.002 && (g - b).abs() < 0.002);
    // a turn keeps brightness and strength, and goes from red to yellow to green
    let turned = run(&[("hue", 60.0), ("width", 180.0)], skin);
    let (a, b) = (to_lab(skin), to_lab(turned));
    let hue = |c: [f32; 3]| c[2].atan2(c[1]).to_degrees();
    assert!((a[0] - b[0]).abs() < 0.002 && (a[1].hypot(a[2]) - b[1].hypot(b[2])).abs() < 0.002);
    assert!((hue(b) - hue(a) - 60.0).abs() < 0.5, "{} {}", hue(a), hue(b));
    // by brightness: every hue, but only what is dark
    let dark = [("width", 180.0), ("high", 0.3), ("soft", 0.0), ("light", 0.5)];
    assert!(same(run(&dark, [0.6; 3]), [0.6; 3]) && run(&dark, [0.2; 3])[0] > 0.22);
    // shown is the range itself, the rest is dim and grey
    let show = [("show", 1.0)];
    assert!(same(run(&show, brick), brick));
    let [r, g, b] = run(&show, sky);
    assert!(r == g && g == b && r < 0.4);
}

#[test]
fn whites_and_blacks_move_their_end_only() {
    let gpu = Gpu::headless().unwrap();
    let greys = |values: &[(&str, f32)]| paint(&gpu, &with("colour", values))[5832..6088].iter().map(|c| c[0] * 255.0).collect::<Vec<_>>();
    for (key, moved, still) in [("whites", 230, 100), ("blacks", 20, 150)] {
        for v in [-1.0, 1.0] {
            let g = greys(&[(key, v)]);
            assert!((g[moved] - moved as f32) * v > 8.0 && (g[still] - still as f32).abs() < 0.2, "{key} {v}");
            assert!(g.windows(2).all(|w| w[1] >= w[0] - 0.1), "{key} at {v} turns a ramp around");
        }
    }
}
