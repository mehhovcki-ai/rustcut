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

fn paint(gpu: &Gpu, c: &Clip) -> Vec<[f32; 4]> {
    let all: Vec<_> = chart().iter().map(|c| c.map(half)).collect();
    let effects = c.effects_at(0.0);
    let out = if effects.is_empty() { all } else { through(gpu, &effects, &all, 256).unwrap() };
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
