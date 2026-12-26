use crate::model::*;

const WIDE: f32 = 16.0 / 9.0;
const FPS: Fps = Fps { num: 30, den: 1 };

fn preset(name: &str) -> &'static ShapePreset {
    ShapePreset::find(name).unwrap()
}

/// where the points of the outline are on the canvas, in canvas heights from its middle
fn points(c: &Clip) -> Vec<[f32; 2]> {
    let s = c.shape_at(0.0, WIDE).unwrap();
    let Lines::Form(f) = &s.what else { panic!() };
    let g = |p| c.get(p, 0.0);
    let anchor = [g(Param::AnchorX) / 2.0 * s.size()[0], g(Param::AnchorY) / 2.0 * s.size()[1]];
    let (sin, cos) = g(Param::Rotation).to_radians().sin_cos();
    let flip = [c.flip_h, c.flip_v].map(|f| if f { -1.0 } else { 1.0 });
    let place = |p: [f32; 2]| {
        let [x, y] = [0, 1].map(|i| (p[i] * flip[i] - anchor[i]) * g(Param::Scale));
        [g(Param::X) * WIDE + anchor[0] + x * cos - y * sin, g(Param::Y) + anchor[1] + x * sin + y * cos]
    };
    f.outline.nodes.iter().map(|n| place(n[0])).collect()
}
fn same(a: &[[f32; 2]], b: &[[f32; 2]]) {
    assert_eq!(a.len(), b.len());
    let far = a.iter().zip(b).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).fold(0.0, f32::max);
    assert!(far < 1e-3, "{a:?} is not {b:?}");
}

#[test]
fn a_line_goes_where_the_mouse_went() {
    for name in ["Arrow", "Curved arrow", "Underline", "Checkmark", "Wave"] {
        for to in [[1.2, 0.3], [0.2, 0.9], [0.4, 0.1]] {
            let c = preset(name).drawn(FPS, [0.4, 0.5], to, false, WIDE);
            let all = points(&c);
            let at = |p: [f32; 2]| [p[0] - WIDE / 2.0, p[1] - 0.5];
            same(&[all[0], all[all.len() - 1]], &[at([0.4, 0.5]), at(to)]);
        }
    }
    let c = preset("Box").drawn(FPS, [1.0, 0.7], [0.4, 0.5], false, WIDE);
    let m = c.shape().unwrap().outline().unwrap();
    assert!((m.get("width", 0, 0.0) - 0.6).abs() < 1e-5 && (m.get("height", 0, 0.0) - 0.2).abs() < 1e-5);
    assert!((c.get(Param::X, 0.0) * WIDE - (0.7 - WIDE / 2.0)).abs() < 1e-5);
    // with Shift it keeps its shape
    let c = preset("Circle").drawn(FPS, [0.4, 0.5], [0.5, 0.8], true, WIDE);
    let m = c.shape().unwrap().outline().unwrap();
    assert_eq!(m.get("width", 0, 0.0), m.get("height", 0, 0.0));
}

#[test]
fn nothing_else_moves_when_a_point_does() {
    let mut c = preset("Lightning").clip(FPS);
    for (p, v) in [(Param::X, 0.2), (Param::Y, -0.1), (Param::Scale, 1.7), (Param::Rotation, 33.0), (Param::AnchorX, 0.6)] {
        c.anim(p).v = v;
    }
    c.flip_h = true;
    let was = points(&c);
    let size = c.shape_at(0.0, WIDE).unwrap().size();
    c.shape_mut().unwrap().outline_mut().unwrap().reshape(0, |all| all[2][0] += 1.5);
    c.settle_outline(0.0, size, WIDE);
    let now = points(&c);
    let without = |all: &[[f32; 2]]| all.iter().enumerate().filter(|p| p.0 != 2).map(|p| *p.1).collect::<Vec<_>>();
    same(&without(&was), &without(&now));
    assert!((now[2][0] - was[2][0]).hypot(now[2][1] - was[2][1]) > 0.5);
    // its box fits again
    let b = c.shape().unwrap().outline().unwrap().bounds(0.0);
    assert!([0.5, 0.5, 0.5, 0.5].iter().zip(b).all(|(a, b)| (a - b.abs()).abs() < 1e-3), "{b:?}");
    // the same for lines of a drawing
    let mut d = Clip { kind: Kind::Shape(Figure::drawing()), ..c };
    let ink = |x: f32| Ink { colour: [255; 4], width: 0.02, erase: false, flat: false, points: vec![[x, 0.1, 1.0], [x + 0.1, 0.2, 1.0]] };
    let first = |c: &Clip| {
        let s = c.shape_at(0.0, WIDE).unwrap();
        let Lines::Ink(all, middle) = &s.what else { panic!() };
        let p = all[0].points[0];
        let half = Mask::new(1, Form::Path, [1.0; 2]);
        let mut stand_in = Clip { kind: Kind::Shape(Figure::drawing()), ..c.clone() };
        stand_in.shape_mut().unwrap().look.masks = vec![half];
        // the place of a point is that of a picture that small
        let g = |p| c.get(p, 0.0);
        let anchor = [g(Param::AnchorX) / 2.0 * s.size()[0], 0.0];
        let (sin, cos) = g(Param::Rotation).to_radians().sin_cos();
        let (x, y) = ((-(p[0] - middle[0]) - anchor[0]) * g(Param::Scale), (p[1] - middle[1]) * g(Param::Scale));
        [g(Param::X) * WIDE + anchor[0] + x * cos - y * sin, g(Param::Y) + x * sin + y * cos]
    };
    d.draw(0.0, ink(0.0), WIDE);
    let was = first(&d);
    d.draw(0.0, ink(0.6), WIDE);
    same(&[was], &[first(&d)]);
    d.undraw(0.0, 1, WIDE);
    same(&[was], &[first(&d)]);
}

#[test]
fn an_outline_with_keys_does_not_shake() {
    let mut c = preset("Lightning").clip(FPS);
    let size = c.shape_at(0.0, WIDE).unwrap().size();
    let m = c.shape_mut().unwrap().outline_mut().unwrap();
    for t in [0, 30] {
        m.path.iter_mut().flatten().for_each(|a| a.key(t, a.at(t as f64)));
    }
    m.reshape(30, |all| all[0][1] -= 2.0);
    c.settle_outline(30.0, size, WIDE);
    let all: Vec<[f32; 2]> = (0..=30).map(|t| c.shape_at(t as f64, WIDE).unwrap().half).collect();
    assert!(all.iter().all(|h| *h == all[0]) && all[0][1] > 0.36 * 2.5 - 0.01, "{all:?}");
}

#[test]
fn shapes_in_files() {
    let mut p = Project::default();
    for (i, s) in SHAPE_PRESETS.iter().enumerate() {
        let id = p.id();
        p.place_above(Clip { id, start: i as i64 * 150, ..s.clip(FPS) });
    }
    let text = serde_json::to_string(&p).unwrap();
    let mut back: Project = serde_json::from_str(&text).unwrap();
    back.check().unwrap();
    assert_eq!(back, p);
    // one of a newer version stays as it is, and is not drawn
    let newer = text.replacen("shape_form", "shape_hologram", 1);
    let mut back: Project = serde_json::from_str(&newer).unwrap();
    back.check().unwrap();
    assert_eq!(serde_json::to_string(&back).unwrap(), newer);
    let first = back.tracks.iter().flat_map(|t| &t.clips).find(|c| c.start == 0).unwrap();
    assert!(first.shape_at(0.0, WIDE).is_none());
    // what nobody could draw
    let mut s = Figure::drawing();
    let point = |x: f32| [x, 0.0, 1.0];
    s.strokes = vec![Ink { colour: [0; 4], width: f32::NAN, erase: false, flat: false, points: vec![point(1e30), point(0.1)] }.into()];
    let mut p = Project::default();
    p.place_above(Clip::new(5, Kind::Shape(s), 0, 10));
    p.check().unwrap();
    let c = p.clip(5).unwrap();
    assert_eq!(c.shape().unwrap().strokes[0].points.len(), 1);
    assert!(c.shape_at(0.0, WIDE).unwrap().size().iter().all(|x| x.is_finite()));
}

#[test]
fn drawing_itself_stays_at_the_start() {
    let mut p = Project::default();
    p.place_above(Clip { id: 7, ..preset("Arrow").clip(FPS) });
    let to = |p: &Project, t: f64| p.clip(7).unwrap().shape_at(t, WIDE).unwrap().to;
    assert_eq!((to(&p, 0.0), to(&p, 15.0), p.clip(7).unwrap().drawn_in()), (0.0, 1.0, Some(15)));
    p.trim_end(7, 300, false);
    assert_eq!((to(&p, 7.5), to(&p, 15.0)), (0.5, 1.0));
    // over the whole clip it goes on doing so
    p.clip_mut(7).unwrap().draws_itself(Some(300));
    p.trim_end(7, 100, false);
    assert_eq!(p.clip(7).unwrap().drawn_in(), Some(100));
    p.clip_mut(7).unwrap().draws_itself(None);
    assert_eq!((to(&p, 0.0), p.clip(7).unwrap().drawn_in()), (1.0, None));
}

#[test]
fn a_shaking_hand_draws_a_smooth_line() {
    let raw: Vec<[f32; 3]> = (0..200).map(|i| [i as f32 * 0.003, if i % 2 == 0 { 0.002 } else { -0.002 }, 1.0]).collect();
    let line = Ink::smooth(&raw);
    assert_eq!((line[0], line.last()), ([0.0, 0.002, 1.0], raw.last()));
    assert!(line.len() < 30, "{} points", line.len());
    assert!(line[1..line.len() - 1].iter().filter(|p| p[0] > 0.03 && p[0] < 0.56).all(|p| p[1].abs() < 5e-4));
    // a corner that was meant is still there
    let raw = [[0.0, 0.0, 1.0], [0.3, 0.0, 1.0], [0.3, 0.3, 1.0]];
    assert!(Ink::smooth(&raw).iter().any(|p| (p[0] - 0.3).hypot(p[1]) < 0.012));
    assert_eq!(Ink::smooth(&raw[..1]).len(), 1);
}
