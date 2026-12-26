//! What moves with a sound shows that sound, and the same in the preview and the export.
use super::tests::*;
use super::*;
use crate::audio::Bank;
use crate::media::tests::{dir, make};
use crate::model::*;

#[test]
fn visualisers_show_the_sound() {
    let d = dir("visual");
    let gpu = Gpu::headless().unwrap();
    let bank = Bank::default();
    // a second of silence, then a deep tone
    let song = d.join("deep.wav");
    make(&["-f", "lavfi", "-i", "sine=80:r=48000:d=3,volume='if(gte(t,1),4,0)':eval=frame"], &song);
    let mut p = Project { w: 320, h: 200, magnetic: false, ..Default::default() };
    p.media.push(Media { id: 50, ..crate::media::probe(&song).unwrap() });
    p.next_id = 51;
    let (_, c) = p.clip_from(50, 0).unwrap();
    p.tracks[1].clips.push(c);
    let track = p.track_id(1);
    let v = Visual { count: 16, high: 1.0, color: [255, 0, 0, 255], color2: [0, 0, 255, 255], smooth: 0.0, ..Default::default() };
    p.tracks[0].clips.push(Clip::new(60, Kind::Visual(v.clone()), 0, 90));
    let set = |p: &Project, v: Visual| {
        let mut p = p.clone();
        p.tracks[0].clips[0].kind = Kind::Visual(v);
        p
    };
    let mut r = Renderer::new(gpu.clone());
    r.sound = bank.clone();
    let shot = |r: &mut Renderer, p: &Project, f: i64, (w, h): (u32, u32)| {
        assert!(r.draw(p, f, (w, h), true));
        r.grab(false).read(&gpu).unwrap()
    };
    let small = (320, 200);
    // how many pixels are lit left and right of a place
    let lit = |px: &[u8], x: std::ops::Range<usize>, y: std::ops::Range<usize>| -> usize {
        y.map(|y| x.clone().filter(|x| px[(y * 320 + x) * 4..][..3].iter().any(|c| *c > 60)).count()).sum()
    };
    let quiet = shot(&mut r, &p, 10, small);
    let loud = shot(&mut r, &p, 60, small);
    // 80 Hz is in the first quarter of the bars, only they grow
    assert!(lit(&loud, 0..80, 0..150) > 1000 && lit(&quiet, 0..320, 0..150) == 0);
    assert_eq!(lit(&loud, 200..320, 0..150), 0);
    // red at the bottom, bluer above
    let at =
        |px: &[u8], y: usize| (0..80).map(|x| &px[(y * 320 + x) * 4..][..3]).max_by_key(|c| c[0] as u32 + c[2] as u32).unwrap().to_vec();
    let (low, high) = (at(&loud, 190), at(&loud, 100));
    assert!(low[0] > 200 && high[2] > low[2] + 80, "{low:?} {high:?}");

    // At the same loud frame an animated style must give the same pixels as setting it by hand.
    let mut keys = p.clone();
    let c = &mut keys.tracks[0].clips[0];
    for (param, start, end) in
        [(Param::VisualR, 1.0, 0.0), (Param::VisualG, 0.0, 1.0), (Param::VisualHigh, 1.0, 0.5), (Param::VisualSides, 0.0, 1.0)]
    {
        c.anim(param).key(40, start);
        c.anim(param).key(60, end);
    }
    let changed = set(&p, Visual { color: [0, 255, 0, 255], high: 0.5, sides: true, ..v.clone() });
    let expected = shot(&mut r, &changed, 60, small);
    assert!(expected != loud);
    assert!(shot(&mut r, &keys, 60, small) == expected);
    assert!(shot(&mut r, &keys, 40, small) == shot(&mut r, &p, 40, small));

    // the other looks grow with the sound too
    for shown in [Shown::Line, Shown::Wave, Shown::Circle, Shown::Dots] {
        let q = set(&p, Visual { shown, count: if shown == Shown::Wave { 200 } else { 24 }, ..v.clone() });
        let (a, b) = (shot(&mut r, &q, 10, small), shot(&mut r, &q, 60, small));
        let (a, b) = (lit(&a, 0..320, 0..200), lit(&b, 0..320, 0..200));
        assert!(b > a + 100, "{shown:?}: {a} pixels in silence, {b} with sound");
        // a fresh renderer, asked for this frame only, makes the same picture: that is the export
        let mut other = Renderer::new(gpu.clone());
        other.sound = bank.clone();
        assert!(shot(&mut other, &q, 60, small) == shot(&mut r, &q, 60, small), "{shown:?} differs in the export");
        // and a larger one differs only in its edges
        let big = shot(&mut r, &q, 60, (1280, 800));
        let there = shot(&mut r, &q, 60, small);
        assert!(far(&big, &there, 320, 4) < 12.0, "{shown:?} at another size: {}", far(&big, &there, 320, 4));
    }
    // mirrored: both sides alike, the deep tones in the middle
    let q = set(&p, Visual { sides: true, ..v.clone() });
    let px = shot(&mut r, &q, 60, small);
    assert!(lit(&px, 120..200, 0..150) > 1000 && lit(&px, 0..80, 0..150) == 0);
    assert!(lit(&px, 0..160, 0..200).abs_diff(lit(&px, 160..320, 0..200)) < 20);
    // a track that is muted can still drive a picture, the mix is silent then
    p.tracks[1].mute = true;
    let px = shot(&mut r, &p, 60, small);
    assert_eq!(lit(&px, 0..320, 0..150), 0);
    let px = shot(&mut r, &set(&p, Visual { hear: Hear::Track(track), ..v }), 60, small);
    assert!(lit(&px, 0..80, 0..150) > 1000);
    crate::media::tests::clear(&d);
}
