use super::tests::far;
use super::*;
use crate::export::tests::put;
use crate::media::tests::{dir, make};
use crate::model::*;

const SIZE: (u32, u32) = (640, 360);

#[test]
fn adjustment_layers_work_on_what_is_below() {
    let d = dir("adjust");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let mut shot = |p: &Project, f: i64| {
        assert!(r.draw(p, f, SIZE, true));
        r.grab(false).read(&gpu).unwrap()
    };
    let px = |v: &[u8], x: usize, y: usize| [0, 1, 2].map(|i| v[(y * 640 + x) * 4 + i]);
    let near = |a: [u8; 3], b: [u8; 3], by: u8| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= by);
    let picture = |name: &str, source: &str| {
        let f = d.join(name);
        make(&["-f", "lavfi", "-i", source, "-frames:v", "1", "-pix_fmt", "rgb24"], &f);
        f
    };
    let (back, white) = (picture("back.png", "testsrc2=s=1920x1080"), picture("white.png", "color=white:s=1920x1080"));

    // the picture, the layer from 10 to 30, and a small white one over it that nothing may happen to
    let mut p = Project { w: 1920, h: 1080, magnetic: false, ..Default::default() };
    let below = put(&mut p, 0, &back, 0, 60, 0);
    let id = p.id();
    p.place_on_top(Clip::new(id, Kind::Adjust, 10, 20));
    p.add_track(TrackKind::Video);
    let top = p.tracks.len() - 1;
    let small = put(&mut p, top, &white, 0, 60, 0);
    let c = p.clip_mut(small).unwrap();
    (c.anim(Param::Scale).v, c.anim(Param::X).v) = (0.2, 0.3);

    let plain = shot(&p, 5);
    assert!(shot(&p, 15) == plain, "a layer without effects changes nothing");
    let blur = EffectKind::find("blur").unwrap();
    p.clip_mut(id).unwrap().add_effect(blur);
    // a blur ends with a little noise against steps, both get the same
    [id, below].iter().for_each(|id| p.clip_mut(*id).unwrap().seed = 7);
    // what the same effect does on the clip itself
    let mut q = p.clone();
    q.clip_mut(id).unwrap().effects.clear();
    q.clip_mut(below).unwrap().add_effect(blur);
    let (on_clip, on_layer) = (shot(&q, 15), shot(&p, 15));
    assert!(far(&on_clip, &plain, 640, 1) > 2.0);
    let worst = on_layer.iter().zip(&on_clip).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    // the layer starts from the canvas, which is rounded to whole steps
    assert!(worst <= 1, "{worst}");
    for (f, on) in [(9, false), (10, true), (29, true), (30, false)] {
        assert!((shot(&p, f) == plain) != on, "frame {f}");
    }
    assert_eq!(px(&on_layer, 512, 180), [255; 3]);

    // half of it is half way, its mask says where, its size too, and a cut changes nothing
    let at = |v: &[u8]| px(v, 200, 100);
    let mut q = p.clone();
    q.clip_mut(id).unwrap().anim(Param::Opacity).v = 0.5;
    let half = shot(&q, 15);
    let want: [u8; 3] = std::array::from_fn(|i| ((at(&plain)[i] as u16 + at(&on_layer)[i] as u16) / 2) as u8);
    assert!(near(at(&half), want, 2), "{:?} is not {want:?}", at(&half));

    let mut q = p.clone();
    q.clip_mut(id).unwrap().add_mask(0, Form::Half, [16.0 / 9.0, 1.0]);
    let masked = shot(&q, 15);
    let same = |a: &[u8], b: &[u8], x: std::ops::Range<usize>| (0..360).all(|y| x.clone().all(|x| near(px(a, x, y), px(b, x, y), 1)));
    assert!(same(&masked, &on_layer, 0..319) && same(&masked, &plain, 321..640));

    let mut q = p.clone();
    q.clip_mut(id).unwrap().anim(Param::Scale).v = 0.5;
    let small = shot(&q, 15);
    assert!(same(&small, &plain, 0..159) && !same(&small, &plain, 170..470) && same(&small, &plain, 481..640));

    let mut q = p.clone();
    q.split(id, 20).unwrap();
    assert!(shot(&q, 25) == on_layer);

    // a blend mode without any effect lays the picture on itself
    let mut q = p.clone();
    let c = q.clip_mut(id).unwrap();
    (c.effects.clear(), c.blend = Blend::Multiply).0;
    let dark = shot(&q, 15);
    let want = at(&plain).map(|v| (v as f32 * v as f32 / 255.0).round() as u8);
    assert!(near(at(&dark), want, 2), "{:?} is not {want:?}", at(&dark));

    // the first thing there is, over nothing
    let mut q = p.clone();
    q.tracks.iter_mut().for_each(|t| t.clips.retain(|c| c.id == id));
    assert!(shot(&q, 15).chunks(4).all(|c| c[..3] == [0; 3]));
    std::fs::remove_dir_all(d).unwrap();
}
