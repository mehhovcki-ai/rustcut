//! Footage with something special about it: turned, squeezed, transparent, HDR, flipped. What comes out is
//! compared with numbers worked out here, not with what ffmpeg makes of the same file.
use super::*;
use crate::export::tests::put;
use crate::media::tests::{cannot_make, clear, dir, make};
use crate::media::{probe, thumbs};
use crate::model::*;
use std::path::Path;

struct Desk {
    gpu: Gpu,
    r: Renderer,
}

struct Shot(Vec<u8>, usize, usize);

impl Shot {
    fn at(&self, x: f64, y: f64) -> [u8; 3] {
        let i = ((y * self.2 as f64) as usize * self.1 + (x * self.1 as f64) as usize) * 4;
        [self.0[i], self.0[i + 1], self.0[i + 2]]
    }
    fn mirrored(&self, over: bool) -> Vec<u8> {
        let row = self.1 * 4;
        if over {
            return self.0.chunks(row).rev().flatten().copied().collect();
        }
        self.0.chunks(row).flat_map(|r| r.chunks(4).rev().flatten().copied().collect::<Vec<_>>()).collect()
    }
}

impl Desk {
    fn new() -> Desk {
        let gpu = Gpu::headless().unwrap();
        Desk { r: Renderer::new(gpu.clone()), gpu }
    }
    fn draw(&mut self, p: &Project, frame: i64) -> Shot {
        assert!(self.r.draw(p, frame, (p.w, p.h), true));
        Shot(self.r.grab(false).read(&self.gpu).unwrap(), p.w as usize, p.h as usize)
    }
    /// the file alone on a canvas of its own shape
    fn file(&mut self, f: &Path, size: (u32, u32), frame: i64) -> Shot {
        let mut p = Project { w: size.0, h: size.1, fps: Fps { num: 25, den: 1 }, ..Default::default() };
        put(&mut p, 0, f, 0, 25, 0);
        self.draw(&p, frame)
    }
}

fn near(a: [u8; 3], b: [u8; 3], off: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= off)
}

const COLOURS: [[u8; 3]; 4] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]];
/// red, green over blue, white
fn corners(size: &str) -> String {
    format!(
        "color=black:s={size}:r=25:d=1,format=gbrp,geq=r='255*(lt(X,W/2)*lt(Y,H/2)+gte(X,W/2)*gte(Y,H/2))':g='255*gte(X,W/2)':b='255*gte(Y,H/2)'"
    )
}

#[test]
fn phone_videos_stand_upright() {
    let d = dir("phone");
    let mut desk = Desk::new();
    let plain = d.join("plain.mp4");
    make(&["-f", "lavfi", "-i", &corners("192x128"), "-c:v", "libx264", "-qp", "4", "-pix_fmt", "yuv420p"], &plain);
    let bytes = std::fs::read(&plain).unwrap();
    // the picture's track header holds a matrix: where a point of the stored picture belongs on the screen
    let at = bytes.windows(4).position(|w| w == b"tkhd").unwrap() + 44;
    let (w, h) = (192, 128);
    for (name, [a, b, c, e]) in [
        ("as it is", [1, 0, 0, 1]),
        ("right", [0, 1, -1, 0]),
        ("over", [-1, 0, 0, -1]),
        ("left", [0, -1, 1, 0]),
        ("mirrored", [-1, 0, 0, 1]),
        ("mirrored over", [1, 0, 0, -1]),
        ("mirrored right", [0, 1, 1, 0]),
        ("mirrored left", [0, -1, -1, 0]),
    ] {
        // moved so that everything is right of and below 0
        let (tx, ty) = ((-a).max(0) * w + (-c).max(0) * h, (-b).max(0) * w + (-e).max(0) * h);
        let one = 1 << 16;
        let matrix = [a * one, b * one, 0, c * one, e * one, 0, tx * one, ty * one, 1 << 30];
        let mut bytes = bytes.clone();
        bytes[at..at + 36].copy_from_slice(&matrix.map(|v: i32| v.to_be_bytes()).concat());
        let f = d.join(format!("{name}.mp4"));
        std::fs::write(&f, bytes).unwrap();

        let size = if a == 0 { (h, w) } else { (w, h) };
        let m = probe(&f).unwrap();
        assert_eq!((m.w as i32, m.h as i32), size, "{name}");
        let shot = desk.file(&f, (m.w, m.h), 10);
        let t = thumbs(&m).unwrap();
        let small = Shot(t.frames[0].clone(), t.w as usize, t.h as usize);
        for (i, colour) in COLOURS.into_iter().enumerate() {
            let (x, y) = ((w / 4 + i as i32 % 2 * w / 2) as f64, (h / 4 + i as i32 / 2 * h / 2) as f64);
            let (x, y) = (a as f64 * x + c as f64 * y + tx as f64, b as f64 * x + e as f64 * y + ty as f64);
            let (x, y) = (x / size.0 as f64, y / size.1 as f64);
            for (what, s) in [("player", &shot), ("thumbnail", &small)] {
                assert!(near(s.at(x, y), colour, 10), "{name}, {what}: {:?} instead of {colour:?}", s.at(x, y));
            }
        }
    }
    drop(desk); // its decoders have the files open
    clear(&d);
}

#[test]
fn squeezed_footage_gets_its_shape_back() {
    let d = dir("squeezed");
    let mut desk = Desk::new();
    let dv = "-c:v dvvideo -pix_fmt yuv420p";
    let mpeg = "-c:v mpeg2video -q:v 2 -pix_fmt yuv420p";
    // stored size, shape of its pixels, what it should look like
    for (name, size, pixel, shape, how) in [
        ("dv pal 4:3.avi", "720x576", "16/15", 4.0 / 3.0, dv),
        ("dv pal 16:9.avi", "720x576", "64/45", 16.0 / 9.0, dv),
        ("dv ntsc 4:3.mov", "720x480", "8/9", 4.0 / 3.0, "-c:v dvvideo -pix_fmt yuv411p -r 30000/1001"),
        ("dv ntsc 16:9.mov", "720x480", "32/27", 16.0 / 9.0, "-c:v dvvideo -pix_fmt yuv411p -r 30000/1001"),
        ("dvd.mpg", "720x576", "64/45", 16.0 / 9.0, mpeg),
        ("hdv.ts", "1440x1080", "4/3", 16.0 / 9.0, mpeg),
        ("hdv.mp4", "1440x1080", "4/3", 16.0 / 9.0, "-c:v libx264 -preset ultrafast -pix_fmt yuv420p"),
        ("cinema.mov", "1440x1080", "2/1", 8.0 / 3.0, "-c:v prores_ks"),
    ] {
        let f = d.join(name.replace(':', " "));
        let (picture, filter) =
            (corners(size), format!("setsar={pixel},scale=out_color_matrix={}", if size.ends_with("1080") { "bt709" } else { "bt601" }));
        let args = [vec!["-f", "lavfi", "-i", &picture, "-t", "0.4", "-vf", &filter], how.split(' ').collect()].concat();
        if cannot_make(&args, &f).is_some() {
            continue;
        }
        let m = probe(&f).unwrap();
        assert!((m.w as f64 / m.h as f64 / shape - 1.0).abs() < 0.005, "{name}: {}x{}", m.w, m.h);
        // on a canvas of that shape it reaches every edge
        let (w, h) = ((shape * 240.0) as u32 / 2 * 2, 240);
        let shot = desk.file(&f, (w, h), 3);
        for (i, colour) in COLOURS.into_iter().enumerate() {
            let (x, y) = ([0.012, 0.985][i % 2], [0.02, 0.975][i / 2]);
            assert!(near(shot.at(x, y), colour, 14), "{name}: {:?} instead of {colour:?}", shot.at(x, y));
        }
    }
    drop(desk); // its decoders have the files open
    clear(&d);
}

#[test]
fn transparent_footage_lets_the_track_below_through() {
    let d = dir("through");
    let mut desk = Desk::new();
    let back = d.join("back.png");
    make(&["-f", "lavfi", "-i", "color=0x0A46C8:s=320x180", "-frames:v", "1", "-pix_fmt", "rgb24"], &back);
    // orange: seen, half seen, not at all
    let over = "color=black:s=320x180:r=25:d=1,format=gbrap,geq=r=200:g=100:b=50:a='255*lt(X,W/3)+128*between(X,W/3,W*2/3)'";
    for (name, how) in [
        ("prores.mov", "-c:v prores_ks -profile:v 4444 -pix_fmt yuva444p10le"),
        ("animation.mov", "-c:v qtrle -pix_fmt argb"),
        ("png in.mov", "-c:v png -pix_fmt rgba"),
        ("vp8.webm", "-c:v libvpx -b:v 4M -auto-alt-ref 0 -pix_fmt yuva420p"),
        ("vp9.webm", "-c:v libvpx-vp9 -crf 6 -b:v 0 -cpu-used 5 -pix_fmt yuva420p"),
        ("ffv1.mkv", "-c:v ffv1 -pix_fmt yuva444p"),
        ("picture.png", "-frames:v 1 -pix_fmt rgba"),
        ("deep.png", "-frames:v 1 -pix_fmt rgba64be"),
        ("web.webp", "-frames:v 1 -c:v libwebp -lossless 1 -pix_fmt bgra"),
        ("hard.gif", "-vf format=rgb24,colorkey=black"),
    ] {
        let gif = name.ends_with("gif");
        // a gif pixel is there or not
        let hard = "color=black:s=320x180:r=25:d=1,format=gbrap,geq=r=200:g=100:b=50:a='255*lt(X,W*2/3)',format=rgba,split[a][b];[a]palettegen[p];[b][p]paletteuse";
        let f = d.join(name);
        let mut args = vec!["-f", "lavfi", "-i", if gif { hard } else { over }];
        if !gif {
            args.extend(how.split(' '));
        }
        if cannot_make(&args, &f).is_some() {
            continue;
        }
        let mut p = Project { w: 320, h: 180, fps: Fps { num: 25, den: 1 }, ..Default::default() };
        p.add_track(TrackKind::Video);
        put(&mut p, 0, &back, 0, 25, 0);
        put(&mut p, 2, &f, 0, 25, 0);
        let s = desk.draw(&p, 7);
        let middle = if gif { [200, 100, 50] } else { [105, 85, 125] };
        for (x, want) in [(0.15, [200, 100, 50]), (0.5, middle), (0.85, [10, 70, 200])] {
            assert!(near(s.at(x, 0.5), want, 5), "{name} at {x}: {:?} instead of {want:?}", s.at(x, 0.5));
        }
    }
    drop(desk); // its decoders have the files open
    clear(&d);
}

/// Rec.709 values as they are stored in a BT.2020 file with 10 bits, for a screen where SDR white is 203 nits
/// (ITU-R BT.2408). Beyond 255 it is brighter than that. Written after BT.2100.
fn hdr(rgb: [f64; 3], hlg: bool) -> [u16; 3] {
    let [r, g, b] = rgb.map(|v| (v / 255.0).powf(2.4) * 203.0);
    let wide = [0.6274 * r + 0.3293 * g + 0.0433 * b, 0.0691 * r + 0.9195 * g + 0.0114 * b, 0.0164 * r + 0.0880 * g + 0.8956 * b];
    let bright = |c: [f64; 3]| 0.2627 * c[0] + 0.678 * c[1] + 0.0593 * c[2];
    let coded = if hlg {
        let y = (bright(wide) / 1000.0).max(1e-9);
        wide.map(|v| {
            let e = v / 1000.0 * y.powf(1.0 / 1.2 - 1.0);
            if e <= 1.0 / 12.0 { (3.0 * e).sqrt() } else { 0.17883277 * (12.0 * e - 0.28466892).ln() + 0.55991073 }
        })
    } else {
        wide.map(|v| {
            let y = (v / 10000.0).powf(0.1593017578125);
            ((0.8359375 + 18.8515625 * y) / (1.0 + 18.6875 * y)).powf(78.84375)
        })
    };
    let y = bright(coded);
    [64.0 + 876.0 * y, 512.0 + 896.0 * (coded[2] - y) / 1.8814, 512.0 + 896.0 * (coded[0] - y) / 1.4746].map(|v| v.round() as u16)
}

#[test]
fn hdr_looks_like_sdr_of_the_same_scene() {
    let d = dir("hdr");
    let mut desk = Desk::new();
    let grey = |v: f64| [v; 3];
    let patches: [[f64; 3]; 16] = [
        [140.0, 70.0, 40.0],
        [60.0, 140.0, 60.0],
        [50.0, 60.0, 140.0],
        [145.0, 112.0, 95.0],
        grey(16.0),
        grey(60.0),
        grey(100.0),
        grey(140.0),
        // up to here nothing may change, from here on it is bent to fit
        [224.0, 172.0, 140.0],
        [255.0, 120.0, 60.0],
        grey(200.0),
        grey(255.0),
        grey(330.0),
        grey(400.0),
        grey(480.0),
        [90.0, 120.0, 220.0],
    ];
    for hlg in [false, true] {
        // 16 patches next to each other
        let (w, h) = (640usize, 64usize);
        let plane = |i: usize, w: usize, h: usize| {
            let row: Vec<u8> = (0..w).flat_map(|x| hdr(patches[x * 16 / w], hlg)[i].to_le_bytes()).collect();
            row.repeat(h)
        };
        let raw = d.join("raw.yuv");
        std::fs::write(&raw, [plane(0, w, h), plane(1, w / 2, h / 2), plane(2, w / 2, h / 2)].concat().repeat(10)).unwrap();
        let curve = if hlg { "arib-std-b67" } else { "smpte2084" };
        let tags = format!("log-level=none:colorprim=bt2020:transfer={curve}:colormatrix=bt2020nc:range=limited");
        let light = ":master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(40000000,1):max-cll=4000,400:hdr10=1";
        for (name, more) in [("plain", ""), ("with metadata", if hlg { "" } else { light })] {
            let f = d.join(format!("{name} {curve}.mp4"));
            let input = ["-f", "rawvideo", "-pix_fmt", "yuv420p10le", "-s", "640x64", "-r", "25", "-i", raw.to_str().unwrap()];
            let tags = tags.clone() + more;
            let how = ["-c:v", "libx265", "-crf", "3", "-pix_fmt", "yuv420p10le", "-tag:v", "hvc1", "-x265-params", &tags];
            if cannot_make(&[&input[..], &how[..]].concat(), &f).is_some() {
                // the x265 in our own ffmpeg has 8 bits, its AV1 has 10
                let how = ["-c:v", "libsvtav1", "-crf", "2", "-preset", "6", "-pix_fmt", "yuv420p10le", "-color_range", "tv"];
                let tags = ["-color_primaries", "bt2020", "-color_trc", curve, "-colorspace", "bt2020nc"];
                make(&[&input[..], &how[..], &tags[..]].concat(), &f);
            }
            let m = probe(&f).unwrap();
            assert!(m.hdr, "{name}");
            let shot = desk.file(&f, (640, 64), 4);
            let t = thumbs(&m).unwrap();
            let small = Shot(t.frames[0].clone(), t.w as usize, t.h as usize);
            let at = |i: usize| shot.at((i as f64 + 0.5) / 16.0, 0.5);
            for i in 0..16 {
                let (got, want) = (at(i), patches[i].map(|v| v.min(255.0) as u8));
                let off = got.iter().zip(small.at((i as f64 + 0.5) / 16.0, 0.5)).map(|(a, b)| a.abs_diff(b)).max().unwrap();
                assert!(off <= 8, "{curve} {name}: thumbnail {:?}, player {got:?}", small.at((i as f64 + 0.5) / 16.0, 0.5));
                if i < 8 {
                    assert!(near(got, want, 5), "{curve} {name}: {got:?} instead of {want:?}");
                }
            }
            let greys: Vec<u8> = (10..15).map(|i| at(i)[1]).collect();
            assert!(greys.is_sorted_by(|a, b| a < b), "highlights keep apart: {greys:?}");
            assert!((205..=225).contains(&at(11)[1]) && at(14)[1] >= 245, "{greys:?}");
            // bright colours keep their tone, only darker
            for i in [8, 9, 15] {
                let light = |v: f64| (v / 255.0).powf(2.4);
                let (got, want) = (at(i).map(|v| light(v as f64)), patches[i].map(light));
                let top = |c: [f64; 3]| c.into_iter().fold(0.0, f64::max);
                for (a, b) in got.iter().zip(want) {
                    assert!((a / top(got) - b / top(want)).abs() < 0.05, "{curve} patch {i}: {:?}", at(i));
                }
            }
        }
    }
    drop(desk); // its decoders have the files open
    clear(&d);
}

/// Flipping a clip gives the mirror image of the whole canvas, once everything that has a side changes it too.
#[test]
fn flipped_is_the_mirror_image() {
    let d = dir("flip");
    let mut desk = Desk::new();
    let f = d.join("f.png");
    make(&["-f", "lavfi", "-i", "testsrc2=s=240x160", "-frames:v", "1", "-pix_fmt", "rgb24"], &f);
    let base = Project { w: 320, h: 180, ..Default::default() };
    let text = TextStyle { text: "Flip ЖQ".into(), size: 300.0, outline: 10.0, ..Default::default() };
    let shapes: [(&str, &[(Param, f32)]); 5] = [
        ("plain", &[]),
        ("turned", &[(Param::Rotation, 33.0), (Param::Scale, 0.7)]),
        ("cropped", &[(Param::CropL, 0.4), (Param::CropT, 0.25), (Param::CropB, 0.1)]),
        ("moved", &[(Param::X, 0.15), (Param::Y, -0.1), (Param::Scale, 0.5)]),
        (
            "everything",
            &[
                (Param::Rotation, -70.0),
                (Param::CropR, 0.3),
                (Param::AnchorX, 0.6),
                (Param::AnchorY, -0.4),
                (Param::X, -0.1),
                (Param::Scale, 0.8),
                (Param::Opacity, 0.6),
            ],
        ),
    ];
    let mut bad = vec![];
    for words in [false, true] {
        for motion in [None, Some(MotionKind::Pop), Some(MotionKind::LettersRise), Some(MotionKind::Wave)] {
            if motion.is_some_and(|m| m.info().letters) && !words {
                continue;
            }
            for (name, values) in shapes {
                for over in [false, true] {
                    let mut p = base.clone();
                    let id = if words {
                        let id = p.id();
                        p.tracks[0].clips.push(Clip::new(id, Kind::Text(text.clone()), 0, 60));
                        id
                    } else {
                        put(&mut p, 0, &f, 0, 60, 0)
                    };
                    let c = p.clip_mut(id).unwrap();
                    values.iter().for_each(|(k, v)| c.anim(*k).v = *v);
                    let m = motion.map(|m| Motion::new(m, Fps { num: 30, den: 1 })).into_iter().collect();
                    if motion == Some(MotionKind::Wave) {
                        c.anim_loop = m
                    } else {
                        c.anim_in = m
                    }
                    let was = desk.draw(&p, 5);
                    let c = p.clip_mut(id).unwrap();
                    c.flip(over);
                    let sides = if over { [Param::Y, Param::AnchorY] } else { [Param::X, Param::AnchorX] };
                    for k in sides.into_iter().chain([Param::Rotation]) {
                        c.anim(k).v *= -1.0;
                    }
                    let now = desk.draw(&p, 5);
                    // letters rise and wave up and down, that does not turn around
                    if over && motion.is_some_and(|m| m.info().letters) {
                        assert!(now.0.iter().filter(|v| **v > 200).count() * 10 > was.0.iter().filter(|v| **v > 200).count() * 9);
                        continue;
                    }
                    let off = now.0.iter().zip(was.mirrored(over)).map(|(a, b)| a.abs_diff(b) as f64).sum::<f64>() / now.0.len() as f64;
                    if off > 1.0 {
                        bad.push(format!("{name}, text {words}, {motion:?}, over {over}: {off:.2}"));
                    }
                    twice(&mut p, id, over, &mut desk, &was, sides);
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
    drop(desk); // its decoders have the files open
    clear(&d);
}

/// twice is where it was
fn twice(p: &mut Project, id: Id, over: bool, desk: &mut Desk, was: &Shot, sides: [Param; 2]) {
    let c = p.clip_mut(id).unwrap();
    c.flip(over);
    for k in sides.into_iter().chain([Param::Rotation]) {
        c.anim(k).v *= -1.0;
    }
    assert!(desk.draw(p, 5).0 == was.0);
}

/// Look at files that can not be made here: RUSTCUT_REAL=folder cargo test real_files -- --ignored --nocapture
/// puts the first second of all of them on one sheet, shots/real.png.
#[test]
#[ignore]
fn real_files() {
    let mut files: Vec<_> = std::fs::read_dir(std::env::var("RUSTCUT_REAL").unwrap()).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    let mut desk = Desk::new();
    let (w, h) = (320, 180);
    let mut sheet = vec![];
    for f in &files {
        let name = f.file_name().unwrap().to_string_lossy();
        match probe(f) {
            Ok(m) => {
                println!(
                    "{name}: {} {}x{} still {} {:.2} s, transparent {}, hdr {}, sound {}",
                    m.vcodec, m.w, m.h, m.still, m.dur, m.alpha, m.hdr, m.audio
                );
                let frame = ((m.dur * 25.0) as i64 / 2).clamp(0, 24);
                sheet.extend(if m.video { desk.file(f, (w, h), frame).0 } else { vec![90; (w * h * 4) as usize] });
            }
            Err(e) => println!("REFUSED {e}"),
        }
    }
    let raw = std::env::temp_dir().join("rustcut-real.rgba");
    std::fs::write(&raw, sheet).unwrap();
    let tile = format!("tile=5x{}", files.len().div_ceil(5));
    make(
        &["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-i", raw.to_str().unwrap(), "-vf", &tile, "-frames:v", "1"],
        Path::new("shots/real.png"),
    );
    std::fs::remove_file(raw).unwrap();
}
