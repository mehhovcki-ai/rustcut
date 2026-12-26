//! Numeric checks on synthetic colour bars, a grey ramp and a hard light edge.
use super::*;
use crate::media::Frame;
use std::sync::Arc;

const BARS: [[u8; 3]; 8] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [192, 128, 96], [160, 80, 72], [128; 3], [255, 0, 10], [0; 3]];

fn chart() -> Arc<Frame> {
    let data = (0..256 * 128)
        .flat_map(|i| {
            let x = i % 256;
            let [r, g, b] = match i / 256 {
                0..48 => BARS[x / 32],
                48..96 => [x as u8; 3],
                _ => [if x < 128 { 0 } else { 255 }; 3],
            };
            [r, g, b, 255]
        })
        .collect();
    Arc::new(Frame { w: 256, h: 128, rgba: true, data })
}

fn px(data: &[u8], x: usize, y: usize) -> [u8; 3] {
    [0, 1, 2].map(|i| data[(y * 256 + x) * 4 + i])
}
fn bar(data: &[u8], index: usize) -> [u8; 3] {
    px(data, 32 * index + 16, 24)
}
fn near(got: [u8; 3], want: [u8; 3]) {
    assert!(got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 2), "{got:?} expected {want:?}");
}

fn painter() -> impl FnMut(&str, &[(&str, f32)]) -> Vec<u8> {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let pic = chart();
    move |key, values| {
        let mut c = Clip::new(1, Kind::Adjust, 0, 1);
        let id = c.add_effect(EffectKind::find(key).unwrap());
        for &(name, value) in values {
            let (name, part) = name.split_once('.').map_or((name, 0), |(name, part)| (name, part.parse().unwrap()));
            let slot = c.effect(id).unwrap().slot(name, part).unwrap();
            c.anim_mut(slot).unwrap().v = value;
        }
        r.effect_picture(std::slice::from_ref(&pic), 0, &c.effects_at(0.0), 0.0).data
    }
}

#[test]
fn neutral_grades_balance_and_wheels() {
    let mut paint = painter();
    let source = chart();
    for key in ["balance", "wheels", "log_wheels", "curves", "selective"] {
        let plain = paint(key, &[]);
        let worst = plain.iter().zip(&source.data).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(worst <= 1, "{key} changes a channel by {worst}");
    }
    let sample = [("neutral", 192.0 / 255.0), ("neutral.1", 128.0 / 255.0), ("neutral.2", 96.0 / 255.0)];
    near(bar(&paint("balance", &sample), 3), [139; 3]);
    let target = [("goal", 0.4), ("goal.1", 0.6), ("goal.2", 0.8), ("match_light", 1.0)];
    near(bar(&paint("balance", &[sample.as_slice(), &target].concat()), 3), [102, 153, 204]);

    let lift = paint("wheels", &[("lift", 1.0)]);
    near(px(&lift, 0, 64), [64; 3]);
    near(px(&lift, 255, 64), [255; 3]);
    near(px(&paint("wheels", &[("gamma", 1.0)]), 64, 64), [128; 3]);
    near(px(&paint("wheels", &[("gain", 1.0)]), 64, 64), [128; 3]);
    let tint = paint("wheels", &[("offset_xy", 1.0)]);
    let [red, green, blue] = px(&tint, 128, 64);
    assert!(red > 195 && green < 110 && blue == green);
    let log = paint("log_wheels", &[("midtones", 0.5)]);
    near(px(&log, 0, 64), [0; 3]);
    near(px(&log, 224, 64), [224; 3]);
    assert!(px(&log, 88, 64)[0] > 105);
    // Keep red and blue below the clipping point so their order is observable.
    let log = paint("log_wheels", &[("highlights_xy.1", 0.25)]);
    near(px(&log, 88, 64), [88; 3]);
    let [red, green, blue] = px(&log, 220, 64);
    assert!(blue > red && red > green, "{red} {green} {blue}");
}

#[test]
fn selective_grades_respect_hue_luma_and_skin_ranges() {
    let mut paint = painter();
    let turn = paint("selective", &[("hue", 120.0)]);
    near(bar(&turn, 0), [0, 255, 0]);
    near(bar(&turn, 6), [10, 255, 0]);
    for i in [1, 2, 5, 7] {
        near(bar(&turn, i), BARS[i]);
    }
    let keep_red = paint("selective", &[("saturation", -1.0), ("invert", 1.0)]);
    near(bar(&keep_red, 0), BARS[0]);
    near(bar(&keep_red, 1), [128; 3]);
    let luma = paint("selective", &[("which", 1.0), ("low", 0.4), ("high", 0.6), ("lightness", 0.4)]);
    for (x, want) in [(25, 25), (128, 179), (205, 205)] {
        near(px(&luma, x, 64), [want; 3]);
    }
    let skin = paint("selective", &[("which", 2.0), ("even", 1.0)]);
    // Same saturation and lightness, the red cast moves towards orange.
    near(bar(&skin, 4), [160, 109, 72]);
    near(bar(&skin, 2), BARS[2]);
    near(bar(&skin, 5), BARS[5]);
}

#[test]
fn curve_channels_interpolate_and_hue_wraps() {
    let mut paint = painter();
    let red = paint("curves", &[("channel", 1.0), ("k4", 0.25)]);
    for (x, want) in [(0, 0), (96, 96), (112, 145), (128, 191), (160, 160), (255, 255)] {
        near(px(&red, x, 64), [want, x as u8, x as u8]);
    }
    let hue = paint("curves", &[("channel", 4.0), ("k0", 2.0 / 3.0)]);
    near(bar(&hue, 0), [0, 255, 0]);
    assert!(bar(&hue, 6)[1] > 245, "magenta side of red did not move with red");
    near(bar(&hue, 1), BARS[1]);
    let desaturate = paint("curves", &[("channel", 5.0), ("k0", -1.0)]);
    near(bar(&desaturate, 0), [128; 3]);
    near(bar(&desaturate, 1), BARS[1]);
    let light = paint("curves", &[("channel", 9.0), ("k8", -0.5)]);
    near(bar(&light, 0), [128, 0, 0]);
    near(bar(&light, 5), BARS[5]);
    let bright = paint("curves", &[("channel", 10.0), ("k4", -2.0 / 3.0)]);
    near(bar(&bright, 0), [0, 0, 255]);
}

#[test]
fn halation_colours_dark_neighbours_only() {
    let mut paint = painter();
    let edge = paint("halation", &[("radius", 0.08)]);
    let [red, green, blue] = px(&edge, 126, 112);
    assert!(red > 40 && red > green && green > blue);
    near(px(&edge, 110, 112), [0; 3]);
    near(px(&edge, 129, 112), [255; 3]);
    near(px(&edge, 96, 64), [96; 3]);
    let off = paint("halation", &[("radius", 0.0)]);
    near(px(&off, 127, 112), [0; 3]);
}

#[test]
fn lut_interpolates_in_rgb_order_before_clipping_and_respects_mix() {
    let mut r = Renderer::new(Gpu::headless().unwrap());
    let pic = chart();
    let mut c = Clip::new(1, Kind::Adjust, 0, 60);
    let id = c.add_effect(EffectKind::find(LUT).unwrap());
    assert!(c.effects_at(0.0).is_empty(), "an empty slot must leave the clip alone");
    let placeholder = VisualEffect::new(MATERIAL, EffectKind::find(LUT).unwrap());
    assert!(Clip::new(1, Kind::Material(placeholder), 0, 60).material_at(0.0).is_none());
    let rows = (0..8)
        .map(|i| {
            let [red, green, blue] = [1, 2, 4].map(|bit| f32::from(i & bit != 0));
            [2.0 * blue - 0.5, red * green, 1.0 - red]
        })
        .collect();
    c.effects[0].cube = Some(Arc::new(Cube::new(2, rows).unwrap()));
    let mix = c.effect(id).unwrap().slot("mix", 0).unwrap();
    c.anim_mut(mix).unwrap().keys = vec![Key { t: 0, v: 0.0, ease: Ease::Linear }, Key { t: 10, v: 1.0, ease: Ease::Linear }];
    let c: Clip = serde_json::from_slice(&serde_json::to_vec(&c).unwrap()).unwrap();
    let mut shot = |t| r.effect_picture(std::slice::from_ref(&pic), 0, &c.effects_at(t), 0.0).data;
    let first = shot(10.0);
    near(bar(&first, 0), [0; 3]);
    near(bar(&first, 2), [255, 0, 255]);
    near(bar(&first, 3), [65, 96, 63]);
    near(bar(&shot(5.0), 3), [128, 112, 80]);
    near(bar(&shot(0.0), 3), BARS[3]);
    assert!(shot(10.0) == first);
}

#[test]
fn lut_export_load_and_render_match_an_unmasked_grade() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let pic = chart();
    let mut c = Clip::new(1, Kind::Adjust, 0, 60);
    for (name, key, value) in [("colour", "whites", -0.5), ("wheels", "offset_xy", 0.2), ("colour", "saturation", -0.4)] {
        let id = c.add_effect(EffectKind::find(name).unwrap());
        let slot = c.effect(id).unwrap().slot(key, 0).unwrap();
        c.anim_mut(slot).unwrap().v = value;
    }
    let steps = c.effects_at(0.0);
    let want = r.effect_picture(std::slice::from_ref(&pic), 0, &steps, 0.0);
    let d = dir("lut-export");
    let path = d.join("Żółć.cube");
    let table = Chain::grade_lut(&gpu, &steps).unwrap();
    replace_file(&path, table.text().as_bytes()).unwrap();
    let imported = Cube::load(&path).unwrap();
    assert_eq!(imported.name(), "Żółć.cube");
    assert_eq!(imported.size(), 33);
    std::fs::remove_dir_all(d).unwrap();
    c.effects.clear();
    c.add_effect(EffectKind::find(LUT).unwrap());
    c.effects[0].cube = Some(Arc::new(imported));
    let got = r.effect_picture(std::slice::from_ref(&pic), 0, &c.effects_at(0.0), 0.0);
    for i in 0..8 {
        near(bar(&got.data, i), bar(&want.data, i));
    }
    for i in (0..256).step_by(4) {
        near(px(&got.data, i, 64), px(&want.data, i, 64));
    }
    // Effects with spatial information cannot be represented in a colour table.
    c.add_mask(1, Form::Half, [2.0, 1.0]).unwrap();
    assert!(Chain::grade_lut(&gpu, &c.effects_at(0.0)).is_err());
    c.effects.clear();
    c.add_effect(EffectKind::find("blur").unwrap());
    assert!(Chain::grade_lut(&gpu, &c.effects_at(0.0)).is_err());
}

#[test]
fn nested_lut_adjustments_keep_half_opacity_on_transparent_exports() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    r.transparent = true;
    let white = MATERIAL_PRESETS.iter().find(|p| p.name == "White").unwrap();
    let mut flat = crate::render::material_tests::only(white, (256, 128));
    let source = flat.tracks[0].clips[0].id;
    flat.clip_mut(source).unwrap().anim(Param::Opacity).v = 0.5;
    let grade = flat.id();
    let mut layer = Clip::new(grade, Kind::Adjust, 0, flat.duration());
    layer.add_effect(EffectKind::find(LUT).unwrap());
    layer.effects[0].cube = Some(Arc::new(Cube::new(2, vec![[0., 1., 0.]; 8]).unwrap()));
    flat.place_on_top(layer);
    let mut inside = flat.clone();
    inside.make_compound(&[source, grade].into()).unwrap();
    let mut outside = flat.clone();
    outside.make_compound(&[source].into()).unwrap();
    for p in [flat, inside, outside] {
        let mut p: Project = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        p.check().unwrap();
        assert!(r.draw(&p, 0, (256, 128), true));
        let rgba = r.grab(false).read(&gpu).unwrap();
        // The grade replaces its input. Blending it over the original a second
        // time would raise alpha to 75% and leave white under the green.
        for pixel in rgba.chunks_exact(4) {
            assert!(pixel.iter().zip([0, 128, 0, 128]).all(|(got, want)| got.abs_diff(want) <= 2), "{pixel:?}");
        }
    }
}

#[test]
fn grading_stack_survives_reload_keys_masks_mix_and_order() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let mut draw = |p: &Project, t, wait| {
        assert!(r.draw(p, t, (256, 128), wait));
        r.grab(false).read(&gpu).unwrap()
    };
    let preset = MATERIAL_PRESETS.iter().find(|p| p.name == "Black").unwrap();
    let mut p = crate::render::material_tests::only(preset, (256, 128));
    let c = &mut p.tracks[0].clips[0];
    let id = c.add_effect(EffectKind::find("colour").unwrap());
    let black = c.effect(id).unwrap().slot("blacks", 0).unwrap();
    c.anim_mut(black).unwrap().keys = vec![Key { t: 0, v: 0.0, ease: Ease::Linear }, Key { t: 20, v: 1.0, ease: Ease::Linear }];
    let id = c.add_effect(EffectKind::find("wheels").unwrap());
    let offset = c.effect(id).unwrap().slot("offset", 0).unwrap();
    c.anim_mut(offset).unwrap().v = 0.4;
    let id = c.add_effect(EffectKind::find("selective").unwrap());
    for (key, v) in [("which", 1.0), ("low", 0.12), ("soft", 0.0), ("lightness", 0.4), ("mix", 0.5)] {
        let slot = c.effect(id).unwrap().slot(key, 0).unwrap();
        c.anim_mut(slot).unwrap().v = v;
    }
    c.add_mask(id, Form::Half, [2.0, 1.0]).unwrap();
    let mut p: Project = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
    for (t, left, right) in [(0, 26, 26), (10, 77, 51), (20, 102, 77)] {
        let pic = draw(&p, t, true);
        near(px(&pic, 32, 64), [left; 3]);
        near(px(&pic, 224, 64), [right; 3]);
        assert!(draw(&p, t, false) == pic);
    }
    p.tracks[0].clips[0].effects.swap(0, 1);
    near(px(&draw(&p, 20, true), 32, 64), [92; 3]);
    p.tracks[0].clips[0].effects[2].off = true;
    near(px(&draw(&p, 20, true), 32, 64), [66; 3]);
}

#[test]
fn track_matted_lut_preserves_translucent_source_inside_and_outside_compounds() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let white = MATERIAL_PRESETS.iter().find(|p| p.name == "White").unwrap();
    let size = (256, 128);
    let mut film = crate::render::material_tests::only(white, size);
    let source = film.tracks[0].clips[0].id;
    film.clip_mut(source).unwrap().anim(Param::Opacity).v = 0.5;
    let grades = film.add_track(TrackKind::Video);
    let shapes = film.add_track(TrackKind::Video);
    let grade = film.id();
    let shape = film.id();
    let mut layer = Clip::new(grade, Kind::Adjust, 0, film.duration());
    layer.add_effect(EffectKind::find(LUT).unwrap());
    layer.effects[0].cube = Some(Arc::new(Cube::new(2, vec![[0., 1., 0.]; 8]).unwrap()));
    layer.matte = Some(Matte { track: film.track_id(shapes), luma: false, invert: false });
    film.tracks[grades].clips.push(layer);
    let mut window = Clip { id: shape, ..white.clip(film.fps, 0) };
    window.anim(Param::Scale).v = 0.5;
    film.tracks[shapes].clips.push(window);

    // In premultiplied RGBA the ungraded pixel is [128,128,128,128] and the
    // fully graded one is [0,128,0,128]. Matte coverage interpolates between
    // these colours. Neither endpoint nor the midpoint may increase alpha.
    let mut failures = vec![];
    for (coverage, channel) in [(1.0, 0u8), (0.5, 64)] {
        let mut flat = film.clone();
        flat.clip_mut(shape).unwrap().anim(Param::Opacity).v = coverage;
        let mut nested = flat.clone();
        nested.make_compound(&[source, grade, shape].into()).unwrap();
        for (case, p, clear) in [("flat alpha", &flat, true), ("nested alpha", &nested, true), ("nested on black", &nested, false)] {
            r.transparent = clear;
            assert!(r.draw(p, 0, size, true));
            let pixels = r.grab(false).read(&gpu).unwrap();
            let alpha = if clear { 128 } else { 255 };
            for (x, expected) in [(128, [channel, 128, channel, alpha]), (16, [128, 128, 128, alpha])] {
                let i = (64 * 256 + x) * 4;
                let got = &pixels[i..i + 4];
                if got.iter().zip(expected).any(|(a, b)| a.abs_diff(b) > 2) {
                    failures.push(format!("{case}, matte {coverage}, x={x}: got {got:?}, expected {expected:?}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
