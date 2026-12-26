//! "Remove background" with a network that takes bright things for people (media/people/tests.rs), so it is known what has to stay.
use super::*;
use crate::export::tests::put;
use crate::media::tests::{clear, dir, make};
use crate::model::*;

const SIZE: (u32, u32) = (640, 360);

/// A white block 160 wide that moves 8 to the right with every picture, before black, and lime below it.
fn scene(d: &std::path::Path) -> (Project, Id) {
    let (film, lime) = (d.join("film.mp4"), d.join("lime.png"));
    let block = "color=black:s=640x360:r=30,format=gbrp,geq=r='255*between(X-8*N,40,199)':g='255*between(X-8*N,40,199)':b='255*between(X-8*N,40,199)',format=yuv420p";
    make(&["-f", "lavfi", "-i", block, "-frames:v", "50", "-c:v", "libx264", "-qp", "4", "-g", "12"], &film);
    make(&["-f", "lavfi", "-i", "color=lime:s=640x360", "-frames:v", "1", "-pix_fmt", "rgb24"], &lime);
    let mut p = Project { w: 640, h: 360, ..Default::default() };
    put(&mut p, 0, &lime, 0, 50, 0);
    let top = p.add_track(TrackKind::Video);
    let id = put(&mut p, top, &film, 0, 50, 0);
    p.clip_mut(id).unwrap().add_effect(EffectKind::find("people").unwrap());
    (p, id)
}

/// what an export does before it draws
fn find(p: &Project) {
    people_in(p, 0, (0, i64::MAX)).into_iter().for_each(|(m, part, _)| crate::media::people_finish(m, part, |_| true));
}

/// which columns of the middle line are not lime, first and last
fn stays(px: &[u8]) -> Option<(usize, usize)> {
    let there = |x: &usize| {
        let c = &px[(180 * 640 + x) * 4..][..3];
        c[0] > 128 || c[1] < 128 || c[2] > 128
    };
    Some(((0..640).find(there)?, (0..640).rev().find(there)?))
}

#[test]
fn who_stays_is_known_for_every_picture() {
    let d = dir("people-cut");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let (p, id) = scene(&d);
    let mut shot = |p: &Project, f: i64| {
        find(p);
        assert!(r.draw(p, f, SIZE, true) && !r.looking);
        r.grab(false).read(&gpu).unwrap()
    };
    let near = |got: Option<(usize, usize)>, from: i64, what: &str| {
        let (a, b) = got.unwrap_or_else(|| panic!("{what}: nothing stays"));
        assert!((a as i64 - from).abs() <= 2 && (b as i64 - from - 159).abs() <= 2, "{what}: {a} to {b}, not from {from}");
    };
    for f in [0, 7, 31] {
        near(stays(&shot(&p, f)), 40 + 8 * f, "as it is");
    }
    // in the block nothing changed, and nothing of the black is left at its edge
    let px = shot(&p, 7);
    assert!(px[(180 * 640 + 170) * 4..][..3].iter().all(|v| *v > 250));
    let dark = px.chunks_exact(4).filter(|c| c[1] < 100).count();
    assert!(dark < 640 * 360 / 1000, "{dark} dark pixels");

    // cut, twice as quick, backwards, mirrored: always the matte of the picture that is shown
    let mut q = p.clone();
    let right = q.split(id, 20).unwrap();
    near(stays(&shot(&q, 30)), 40 + 8 * 30, "cut");
    q.set_speed(right, 2.0);
    near(stays(&shot(&q, 24)), 40 + 8 * 28, "twice as quick");
    let mut q = p.clone();
    q.clip_mut(id).unwrap().turn_around();
    near(stays(&shot(&q, 10)), 40 + 8 * 39, "backwards");
    let mut q = p.clone();
    q.clip_mut(id).unwrap().flip_h = true;
    near(stays(&shot(&q, 7)), 640 - (40 + 56) - 160, "mirrored");
    let mut q = p.clone();
    q.clip_mut(id).unwrap().anim(Param::CropL).v = 0.25;
    let (a, b) = stays(&shot(&q, 7)).unwrap();
    assert!((a, b) == (160, 255) || a.abs_diff(160) < 3 && b.abs_diff(255) < 3, "cropped at 160: {a} {b}");

    // the other way round the block goes
    let value = |p: &Project, key: &str, v: f32| {
        let mut p = p.clone();
        let c = p.clip_mut(id).unwrap();
        let slot = c.effects[0].slot(key, 0).unwrap();
        c.anim_mut(slot).unwrap().v = v;
        p
    };
    let px = shot(&value(&p, "keep", 1.0), 7);
    let at = |x: usize| &px[(180 * 640 + x) * 4..][..3];
    assert!(at(170)[1] > 250 && at(170)[0] < 5 && at(400)[1] < 5, "{:?} {:?}", at(170), at(400));
    // and the edge can be moved in: 0.01 of 360 lines is 3.6 pixels
    let (a, b) = stays(&shot(&value(&p, "shrink", 0.01), 7)).unwrap();
    assert!((2..=5).contains(&(a - 96)) && (2..=5).contains(&(255 - b)), "{a} {b}");
    clear(&d);
}

#[test]
fn until_somebody_has_looked_the_picture_stays_as_it_is() {
    let d = dir("people-wait");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let (mut p, id) = scene(&d);
    let mut plain = p.clone();
    plain.clip_mut(id).unwrap().effects.clear();
    let shot = |r: &mut Renderer, p: &Project, wait: bool| {
        while !r.draw(p, 7, SIZE, wait) {}
        r.grab(false).read(&gpu).unwrap()
    };
    let before = shot(&mut r, &plain, false);
    assert!(shot(&mut r, &p, false) == before && r.looking);
    // the window asks for all of the clip
    assert!(people_in(&p, 7, (60, 90)).is_empty());
    let asks = people_in(&p, 7, (0, 90));
    assert_eq!((asks.len(), asks[0].2), (1, Some(7.0 / 30.0)));
    assert!(asks[0].1.0 == 0.0 && (asks[0].1.1 - 49.0 / 30.0).abs() < 1e-6, "{:?}", asks[0].1);
    // small pictures of the project wait for decoders, but not for this
    assert!(shot(&mut r, &p, true) == before && r.looking);
    find(&p);
    assert!(shot(&mut r, &p, false) != before && !r.looking);
    assert_eq!(crate::media::people_going(asks[0].0, asks[0].1).done, 50);

    // where nobody is the clip is not empty
    let black = d.join("black.mp4");
    make(&["-f", "lavfi", "-i", "color=black:s=640x360:r=30", "-frames:v", "20", "-c:v", "libx264"], &black);
    let m = crate::media::probe(&black).unwrap();
    let c = p.clip(id).unwrap().media().unwrap();
    let m = Media { id: c, ..m };
    *p.media.iter_mut().find(|old| old.id == c).unwrap() = m;
    p.clip_mut(id).unwrap().len = 20;
    find(&p);
    let px = shot(&mut r, &p, true);
    assert!(px.chunks_exact(4).all(|c| c[1] < 20), "the black picture is still there");
    clear(&d);
}

/// The film that comes out has the same pictures as the player, also when nobody has looked before.
#[test]
fn an_export_looks_for_people_first() {
    let d = dir("people-export");
    let gpu = Gpu::headless().unwrap();
    let (p, id) = scene(&d);
    let mut p = p;
    p.clip_mut(id).unwrap().start = 4;
    let out = crate::export::tests::go(&p, &d.join("out.mp4"), |s| s.quality = 100).unwrap();
    let film = crate::export::tests::decode(&out, &["-pix_fmt", "rgba", "-f", "rawvideo"]);
    let mut r = Renderer::new(gpu.clone());
    for f in [4, 20, 49] {
        assert!(r.draw(&p, f, SIZE, true) && !r.looking);
        let seen = r.grab(false).read(&gpu).unwrap();
        let (a, b) = (stays(&film[f as usize * seen.len()..][..seen.len()]).unwrap(), stays(&seen).unwrap());
        assert!(a.0.abs_diff(b.0) < 3 && a.1.abs_diff(b.1) < 3, "picture {f}: {a:?} in the film, {b:?} in the player");
    }
    clear(&d);
}
