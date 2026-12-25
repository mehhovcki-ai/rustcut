use super::*;
use crate::export::tests::put;
use crate::media::tests::{dir, make};
use crate::model::*;

#[test]
fn colours_transforms_and_transitions() {
    let d = dir("look");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let shot = |r: &mut Renderer, p: &Project, f: i64| {
        assert!(r.draw(p, f, (p.w, p.h), true));
        let px = r.grab(false).read(&gpu).unwrap();
        move |x: usize, y: usize| [px[(y * 320 + x) * 4], px[(y * 320 + x) * 4 + 1], px[(y * 320 + x) * 4 + 2]]
    };
    let near = |a: [u8; 3], b: [u8; 3]| {
        assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 4), "{a:?} instead of {b:?}");
    };
    // the same colour through every matrix, range and size
    for (i, (args, size)) in [
        ("scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=colorspace=bt709:range=tv", "1280x720"),
        ("scale=out_color_matrix=bt601:out_range=tv,format=yuv420p,setparams=colorspace=smpte170m:range=tv", "1280x720"),
        ("scale=out_color_matrix=bt601:out_range=tv,format=yuv420p", "640x360"),
        ("scale=out_color_matrix=bt709:out_range=pc,format=yuvj420p,setparams=colorspace=bt709:range=pc", "1280x720"),
    ]
    .iter()
    .enumerate()
    {
        let f = d.join(format!("c{i}.mp4"));
        make(
            &["-f", "lavfi", "-i", &format!("color=0xC86432:s={size}:r=30:d=1,format=gbrp"), "-vf", args, "-c:v", "libx264", "-qp", "2"],
            &f,
        );
        let mut p = Project { w: 320, h: 180, ..Default::default() };
        put(&mut p, 0, &f, 0, 30, 0);
        near(shot(&mut r, &p, 3)(160, 90), [0xC8, 0x64, 0x32]);
    }
    let (red, blue) = (d.join("red.png"), d.join("blue.png"));
    make(&["-f", "lavfi", "-i", "color=red:s=320x180", "-frames:v", "1", "-pix_fmt", "rgb24"], &red);
    make(&["-f", "lavfi", "-i", "color=blue:s=320x180", "-frames:v", "1", "-pix_fmt", "rgb24"], &blue);
    const R: [u8; 3] = [255, 0, 0];
    const B: [u8; 3] = [0, 0, 255];
    const K: [u8; 3] = [0, 0, 0];
    let mut p = Project { w: 320, h: 180, ..Default::default() };
    put(&mut p, 0, &red, 0, 30, 0);
    let b = put(&mut p, 0, &blue, 30, 30, 0);
    let c = p.clip_mut(b).unwrap();
    c.anim(Param::Scale).v = 0.5;
    c.anim(Param::X).v = 0.25;
    c.anim(Param::CropL).v = 0.5;
    let s = shot(&mut r, &p, 45);
    // half size, moved a quarter right: x 160..320, left half cut off
    for (x, y, want) in [(242, 90, B), (318, 90, B), (238, 90, K), (260, 43, K), (260, 47, B)] {
        near(s(x, y), want);
    }
    p.clip_mut(b).unwrap().params.clear();
    for (kind, at) in [
        (TransKind::WipeLeft, [R, B]),
        (TransKind::WipeRight, [B, R]),
        (TransKind::PushLeft, [R, B]),
        (TransKind::PushRight, [B, R]),
        (TransKind::Dissolve, [[128, 0, 128]; 2]),
        (TransKind::Black, [K; 2]),
    ] {
        p.clip_mut(b).unwrap().trans = Some(Trans { kind, len: 11 });
        let s = shot(&mut r, &p, 35);
        near(s(40, 90), at[0]);
        near(s(280, 90), at[1]);
    }
    let t =
        TextStyle { text: "Hey, привет".into(), size: 300.0, outline: 12.0, outline_color: [0, 255, 0, 255], ..Default::default() };
    let id = p.id();
    p.place(TrackKind::Video, Clip::new(id, Kind::Text(t), 0, 30));
    let s = shot(&mut r, &p, 5);
    let all: Vec<_> = (0..180).flat_map(|y| (0..320).map(move |x| (x, y))).map(|(x, y)| s(x, y)).collect();
    assert!(all.iter().filter(|c| **c == [255; 3]).count() > 300, "white letters");
    assert!(all.iter().filter(|c| **c == [0, 255, 0]).count() > 300, "green outline");
    std::fs::remove_dir_all(d).unwrap();
}
