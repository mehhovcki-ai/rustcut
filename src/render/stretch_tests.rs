//! Width and height apart from each other, measured in the pixels that come out.
use super::*;
use crate::export::Format;
use crate::export::tests::{decode, go, put};
use crate::media::tests::{clear, dir, make};
use crate::model::*;

const SIZE: (u32, u32) = (640, 360);

fn key(t: i64, v: f32) -> Key {
    Key { t, v, ease: Ease::Linear }
}

/// left, top, right and bottom of what is brighter than half
fn seen(px: &[u8]) -> [usize; 4] {
    let mut out = [usize::MAX, usize::MAX, 0, 0];
    for i in (0..px.len() / 4).filter(|i| px[i * 4 + 1] > 127) {
        let (x, y) = (i % SIZE.0 as usize, i / SIZE.0 as usize);
        out = [out[0].min(x), out[1].min(y), out[2].max(x + 1), out[3].max(y + 1)];
    }
    out
}
fn near(a: [usize; 4], b: [usize; 4], what: &str) {
    assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1), "{what}: {a:?} instead of {b:?}");
}

#[test]
fn a_clip_is_as_wide_and_as_high_as_it_says() {
    let d = dir("stretch");
    let white = d.join("white.png");
    make(&["-f", "lavfi", "-i", "color=white:s=640x360", "-frames:v", "1", "-pix_fmt", "rgb24"], &white);
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let mut p = Project { w: SIZE.0, h: SIZE.1, magnetic: false, ..Default::default() };
    let id = put(&mut p, 0, &white, 0, 10, 0);
    let c = p.clip_mut(id).unwrap();
    (c.anim(Param::Scale).v, c.anim(Param::Width).v, c.anim(Param::Height).v) = (0.4, 1.25, 0.5);
    let mut shot = |p: &Project, f: i64| {
        assert!(r.draw(p, f, SIZE, true));
        seen(&r.grab(false).read(&gpu).unwrap())
    };
    let with = |f: &dyn Fn(&mut Clip)| {
        let mut p = p.clone();
        f(p.clip_mut(id).unwrap());
        p
    };
    // 320 x 72 in the middle
    let flat = [160, 144, 480, 216];
    near(shot(&p, 0), flat, "plain");
    near(shot(&with(&|c| c.flip_h = true), 0), flat, "mirrored");
    near(shot(&with(&|c| c.anim(Param::Rotation).v = 90.0), 0), [284, 20, 356, 340], "along its own axes, not those of the canvas");
    near(shot(&with(&|c| c.anim(Param::CropL).v = 0.25), 0), [240, 144, 480, 216], "cropped");
    // its left edge is at 0 at 100 %, and stays there
    near(shot(&with(&|c| c.anim(Param::AnchorX).v = -1.0), 0), [0, 144, 320, 216], "around the anchor");
    // a texture of its own first, with an effect and with a mask
    let effect = with(&|c| _ = c.add_effect(EffectKind::find("pixelate").unwrap()));
    near(shot(&effect, 0), flat, "with an effect");
    let masked = with(&|c| {
        c.add_mask(0, Form::Rectangle, [16.0 / 9.0, 1.0]);
        let m = &mut c.masks[0];
        for (key, v) in [("width", 16.0 / 18.0), ("height", 0.5), ("feather", 0.0)] {
            m.values.insert(key.into(), vec![Anim { v, ..Default::default() }]);
        }
    });
    near(shot(&masked, 0), [240, 162, 400, 198], "a mask of half its picture is half of it");
    near(shot(&with(&|c| c.stand(true)), 0), flat, "in space, seen from the front");
    // width alone has keys, the height does not move
    let keyed = with(&|c| c.anim(Param::Width).keys = vec![key(0, 1.0), key(8, 2.0)]);
    for (t, half) in [(0, 128), (4, 192), (8, 256)] {
        near(shot(&keyed, t), [320 - half, 144, 320 + half, 216], "keys");
    }
    // a compound clip is stretched like its video would be
    let mut q = p.clone();
    let outer = q.make_compound(&[id].into()).unwrap().0;
    let c = q.clip_mut(outer).unwrap();
    c.anim(Param::Width).v = 1.5;
    near(shot(&q, 0), [80, 144, 560, 216], "a compound clip");
    // an adjustment layer works as far as it reaches: white turned to black, and that to white again below the layer
    let negative = Look::ALL.iter().find(|l| l.key == "negative").unwrap().effects();
    let mut q = with(&|c| {
        c.params.clear();
        c.put_effects(&negative);
    });
    q.place_on_top(Clip { id: 99, len: 10, params: p.clip(id).unwrap().params.clone(), ..Clip::layer(p.fps, &negative) });
    near(shot(&q, 0), flat, "an adjustment layer");

    // what the export writes is what the player shows
    let film = go(&keyed, &d.join("o.mov"), |s| s.format = Format::ProRes).unwrap();
    let px = decode(&film, &["-pix_fmt", "rgba", "-f", "rawvideo"]);
    let frame = SIZE.0 as usize * SIZE.1 as usize * 4;
    assert_eq!(px.len(), 10 * frame);
    for t in [0, 4, 8] {
        near(seen(&px[t * frame..][..frame]), shot(&keyed, t as i64), "exported");
    }
    clear(&d);
}

/// Who follows a clip that is stretched stays on its spot of it and keeps its own shape, and so does one that goes with a thing
/// in its picture.
#[test]
fn who_follows_is_not_stretched_along() {
    let mut r = Renderer::new(Gpu::headless().unwrap());
    let mut p = Project { w: 1280, h: 720, fps: Fps { num: 25, den: 1 }, magnetic: false, ..Default::default() };
    let sight = Sight { at: [[0.15, -0.05], [0.25, -0.05], [0.25, 0.05], [0.15, 0.05]], sure: 1.0 };
    let trail = std::sync::Arc::new(Trail { fps: p.fps, first: 0, spots: vec![sight; 100] });
    let traces = vec![Trace { id: 91, name: "it".into(), flat: false, smooth: 0.0, hand: Default::default(), trail }];
    p.media.push(Media { id: 50, w: 1920, h: 1080, fps: 25.0, dur: 4.0, video: true, traces, ..Default::default() });
    p.next_id = 100;
    let (film, text) = (p.id(), p.id());
    p.place(TrackKind::Video, Clip::new(film, Kind::Media(50), 0, 100));
    p.place_above(Clip::new(text, Kind::Text(TextStyle::default()), 0, 100));
    let c = p.clip_mut(film).unwrap();
    // stretched already when it begins, and more later
    (c.anim(Param::X).v, c.anim(Param::Scale).v, c.anim(Param::Rotation).v) = (0.05, 0.6, 20.0);
    c.anim(Param::Height).v = 0.8;
    c.anim(Param::Width).keys = vec![key(20, 1.5), key(80, 3.0)];
    (p.clip_mut(text).unwrap().anim(Param::X).v, p.clip_mut(text).unwrap().anim(Param::Y).v) = (0.2, 0.1);
    let at = |r: &mut Renderer, p: &Project, id: Id, t: i64| {
        let c = p.clip(id).unwrap();
        let (n, leads) = (r.natural(p, c), r.leads(p, c));
        placed(p, c, t, n, &leads)
    };
    let near = |a: [f32; 2], b: [f32; 2], what: &str| assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 0.3, "{what}: {a:?} {b:?}");
    let was = at(&mut r, &p, text, 20);
    let mid = was.at(0.5, 0.5);
    let spot = at(&mut r, &p, film, 20).find(mid[0], mid[1]).unwrap();
    for thing in [None, Some(91)] {
        for (size, turn) in [(true, true), (false, true), (true, false)] {
            let mut p = p.clone();
            r.follow_thing(&mut p, text, Some(film), thing, 20);
            let f = p.clip_mut(text).unwrap().follow.as_mut().unwrap();
            (f.size, f.turn) = (size, turn && thing.is_none());
            let what = format!("{thing:?}, size {size}, turn {turn}");
            for (a, b) in at(&mut r, &p, text, 20).corners().into_iter().zip(was.corners()) {
                near(a, b, &format!("{what}: nothing jumps when it begins"));
            }
            let (now, film_now) = (at(&mut r, &p, text, 80), at(&mut r, &p, film, 80));
            if thing.is_none() {
                near(now.at(0.5, 0.5), film_now.at(spot[0], spot[1]), &format!("{what}: it stays on its spot"));
            }
            let shape = |u: &Uniform| u.ax[2].hypot(u.ax[3]) / u.ax[0].hypot(u.ax[1]);
            assert!((shape(&now) / shape(&was) - 1.0).abs() < 1e-3, "{what}: it is not stretched");
            // and lets go without a jump
            let mut q = p.clone();
            r.follow(&mut q, text, None, 80);
            near(at(&mut r, &q, text, 80).at(0.5, 0.5), now.at(0.5, 0.5), &format!("{what}: let go"));
        }
    }
}
