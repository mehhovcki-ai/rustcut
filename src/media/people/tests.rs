use super::*;
use crate::media::tests::{clear, counter, dir, make};
use net::Net;

/// what comes out, what goes in and the side of the kernel of every fold in the file of the network
#[rustfmt::skip]
const SHAPES: [(usize, usize, usize); 85] = [
    (16, 3, 3), (16, 1, 3), (16, 16, 1), (64, 16, 1), (64, 1, 3), (24, 64, 1), (72, 24, 1), (72, 1, 3), (24, 72, 1), (72, 24, 1),
    (72, 1, 5), (24, 72, 1), (72, 24, 1), (40, 72, 1), (120, 40, 1), (120, 1, 5), (32, 120, 1), (120, 32, 1), (40, 120, 1), (120, 40, 1),
    (120, 1, 5), (32, 120, 1), (120, 32, 1), (40, 120, 1), (240, 40, 1), (240, 1, 3), (80, 240, 1), (200, 80, 1), (200, 1, 3), (80, 200, 1),
    (184, 80, 1), (184, 1, 3), (80, 184, 1), (184, 80, 1), (184, 1, 3), (80, 184, 1), (480, 80, 1), (480, 1, 3), (120, 480, 1), (480, 120, 1),
    (112, 480, 1), (672, 112, 1), (672, 1, 3), (168, 672, 1), (672, 168, 1), (112, 672, 1), (672, 112, 1), (672, 1, 5), (168, 672, 1), (672, 168, 1),
    (160, 672, 1), (960, 160, 1), (960, 1, 5), (240, 960, 1), (960, 240, 1), (160, 960, 1), (960, 160, 1), (960, 1, 5), (240, 960, 1), (960, 240, 1),
    (160, 960, 1), (960, 160, 1), (128, 960, 1), (128, 960, 1), (128, 128, 3), (64, 128, 3), (80, 171, 3), (80, 80, 3), (40, 80, 3), (40, 107, 3),
    (40, 40, 3), (20, 40, 3), (32, 59, 3), (32, 32, 3), (16, 32, 3), (16, 35, 3), (16, 16, 3), (4, 16, 1), (4, 1, 3), (4, 1, 3),
    (4, 1, 3), (4, 1, 3), (16, 24, 1), (16, 16, 1), (4, 16, 1),
];
/// this one is only added up, and four use the same small blur
const NO_BIAS: usize = 63;
const BLUR: usize = 78;

/// A file like that of the network with other numbers in it: `number(fold, is it a bias, which one)`.
fn file(mut number: impl FnMut(usize, bool, usize) -> f32) -> Vec<u8> {
    fn field(out: &mut Vec<u8>, n: u8, data: &[u8]) {
        out.push(n << 3 | 2);
        let mut len = data.len();
        while len > 127 {
            out.push(len as u8 | 128);
            len >>= 7;
        }
        out.push(len as u8);
        out.extend(data);
    }
    let mut graph = vec![];
    for (i, (to, from, k)) in SHAPES.into_iter().enumerate() {
        let blur = (BLUR..BLUR + 4).contains(&i);
        let of = if blur { BLUR } else { i };
        let mut node = vec![];
        field(&mut node, 1, b"picture");
        for (bias, dims) in [(false, vec![to, from, k, k]), (true, vec![to])] {
            if bias && (blur || i == NO_BIAS) {
                continue;
            }
            let name = format!("{of} {bias}");
            field(&mut node, 1, name.as_bytes());
            if of != i {
                continue;
            }
            let mut table = vec![];
            for d in &dims {
                // the same as a number of its own, each file may have either
                let d: Vec<u8> = if *d < 128 { vec![*d as u8] } else { vec![*d as u8 | 128, (*d >> 7) as u8] };
                if bias { field(&mut table, 1, &d) } else { table.extend([&[8], &d[..]].concat()) }
            }
            table.extend([16, 10]);
            field(&mut table, 8, name.as_bytes());
            let data: Vec<u8> = (0..dims.iter().product()).flat_map(|n| half(number(i, bias, n)).to_le_bytes()).collect();
            field(&mut table, 9, &data);
            field(&mut graph, 5, &table);
        }
        field(&mut node, 4, b"Conv");
        field(&mut graph, 1, &node);
    }
    let mut out = vec![];
    field(&mut out, 7, &graph);
    out
}

/// In the tests bright things are people: a place is as opaque as it is bright in the small picture. Nothing has to be fetched for that.
/// `RUSTCUT_PEOPLE` is the real file, for looking at footage.
pub fn model() -> Option<Vec<u8>> {
    if let Some(p) = std::env::var_os("RUSTCUT_PEOPLE") {
        return std::fs::read(p).ok();
    }
    // the last three folds before the filter hand the colours through, and the filter does not look around
    Some(file(|fold, bias, n| match (fold, bias) {
        (75, false) if [32, 33, 34].map(|colour| colour * 9 + 4).contains(&n) => 1.0 / 3.0,
        (76, false) if n == 4 => 1.0,
        (77, false) if n == 3 * 16 => 1.0,
        (BLUR, false) if n % 9 == 4 => 1.0,
        _ => 0.0,
    }))
}

/// The same numbers as onnxruntime 1.32 finds with the network of the authors, with weights that need no download. On every kind
/// of processor, whatever way it has to go.
#[test]
fn the_network_is_the_one_of_its_authors() {
    let mut x = 1u32;
    let bytes = file(|fold, bias, _| {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        let (_, from, k) = SHAPES[fold];
        let small = if bias { 2.0 } else { (((from * k * k) as f64).log2() / 2.0).round_ties_even() };
        ((x >> 16) as f32 % 1024.0 - 512.0) / 512.0 * 0.5f32.powi(small as i32)
    });
    let right = [
        [[-0.170329, 0.011163], [-0.1627, -0.035246], [-0.166925, -0.052135], [-0.175735, -0.016944]],
        [[-0.170471, 0.00995], [-0.159456, -0.040806], [-0.164099, -0.055734], [-0.174357, -0.024277]],
        [[-0.1702, 0.008141], [-0.157004, -0.047067], [-0.160899, -0.050294], [-0.171978, -0.031705]],
    ];
    for (threads, quick) in [(1, true), (3, true), (2, false)] {
        let mut net = Net::new(&bytes, threads).unwrap();
        if !quick {
            net.slowly();
        }
        // what was seen before is forgotten, or the second round would be another one
        for _ in 0..2 {
            net.forget();
            for (k, right) in right.iter().enumerate() {
                let rgb: Vec<u8> = (0..48 * 64 * 3)
                    .map(|i| (i % 3, i / 3 % 64, i / 192))
                    .map(|(c, x, y)| ((x * (3 + c) + y * (5 - c) + k * 17) % 256) as u8)
                    .collect();
                let got = net.look(64, 48, &rgb);
                for ((x, y), right) in [(0, 0), (63, 47), (31, 20), (5, 33)].into_iter().zip(right) {
                    let got = got[y * 64 + x];
                    let off = (0..2).map(|i| (got[i] - right[i]).abs()).fold(0.0, f32::max);
                    assert!(off < 2e-4, "picture {k} at {x} {y}, {threads} threads, quick {quick}: {got:?} and not {right:?}");
                }
            }
        }
    }
    assert!(Net::new(&bytes[..bytes.len() / 2], 1).is_none() && Net::new(b"<html>", 1).is_none(), "half a file is none");
}

#[test]
fn lines_come_back_as_they_were() {
    // out, in, an edge and noise
    let line = |i: usize| match i {
        0..900 => [0.3, -1.5],
        900..1000 => [2.0, -0.5 + i as f32 / 5000.0],
        1000..3000 => [-0.2, 1.9],
        _ => [(i as f32 * 0.7).sin() * 3.0, (i as f32 * 1.3).cos()],
    };
    let lines: Vec<_> = (0..4000).map(line).collect();
    let rgb: Vec<u8> = (0..12000).map(|i| (i * 7 % 256) as u8).collect();
    let (data, much) = packed(&lines, &rgb);
    let got = unpacked(&data, 4000).unwrap();
    let mut mean = 0.0;
    for (i, (l, got)) in lines.iter().zip(&got).enumerate() {
        let of = |[a, b]: [f32; 2], g: f32| (a * g + b).clamp(0.0, 1.0);
        let grey = rgb[i * 3..][..3].iter().map(|v| *v as f32).sum::<f32>() / 765.0;
        mean += of(*l, grey) / 4000.0;
        // also when the large picture is a little brighter or darker there. What is far outside is only kept as outside
        let far = !(LOW..=HIGH).contains(&(l[0] * grey + l[1])) && i >= 3000;
        for d in if far { [0.0; 3] } else { [-0.1, 0.0, 0.1] } {
            let off = (of(*l, grey + d) - of(got.map(unhalf), grey + d)).abs();
            assert!(off < 0.01, "{i}: {off}");
        }
    }
    assert!((much - mean).abs() < 1e-3, "{much} {mean}");
    let plain = packed(&vec![[0.0, 0.0]; 331_776], &vec![0; 331_776 * 3]).0;
    assert!(plain.len() < 8, "nobody takes no room");
    // files in the cache can be broken
    for cut in [0, 1, data.len() / 2, data.len() - 1] {
        assert!(unpacked(&data[..cut], 4000).is_none());
    }
    assert!(unpacked(&[255; 40], 4000).is_none() && unpacked(&data, 3999).is_none());
}

/// how opaque the middle of the picture is where it is black, times 219: twice the number of the picture
fn number(m: &Media, frame: usize, part: (f64, f64)) -> Option<f32> {
    people_finish(m, part, |_| true);
    let Seen::Here(l) = people_at(m, frame as f64 / 30.0, part) else { return None };
    assert_eq!((l.w, l.h), (160, 96));
    let [a, b] = l.at[l.at.len() / 2].map(unhalf);
    // the picture is as bright as its number says
    Some((a * (frame as f32 * 2.0 / 219.0) + b) * 219.0 / 2.0)
}

#[test]
fn only_what_is_used_is_looked_at_and_only_once() {
    let d = dir("people");
    let film = d.join("film.mp4");
    let args = counter("30", 60);
    make(&[&args.iter().map(|s| &**s).collect::<Vec<_>>()[..], &["-c:v", "libx264", "-qp", "0", "-g", "20"]].concat(), &film);
    let m = probe(&film).unwrap();
    let part = |a: usize, b: usize| (a as f64 / 30.0, b as f64 / 30.0);
    let done = |a, b| people_going(&m, part(a, b)).done;
    assert!(matches!(people_at(&m, 1.0, part(30, 35)), Seen::NotYet), "nobody asked for it");
    for k in [30, 33, 35] {
        let got = number(&m, k, part(30, 35)).unwrap();
        assert!((got - k as f32).abs() < 1.0, "picture {k} is {got}");
    }
    assert_eq!((done(0, 29), done(30, 35), done(36, 59)), (0, 6, 0), "no more than the clip has");
    // another clip reaches further to both sides
    assert!((number(&m, 26, part(26, 38)).unwrap() - 26.0).abs() < 1.0);
    assert_eq!((done(0, 25), done(26, 38), done(39, 59)), (0, 13, 0));
    let size = |m: &Media| shop().film(m).end;
    let before = size(&m);
    number(&m, 31, part(28, 36));
    assert_eq!(size(&m), before, "all of that was known");

    // the window asks for the second half, from the playhead on
    people_wanted(&[(&m, part(40, 59), Some(50.0 / 30.0))]);
    let began = std::time::Instant::now();
    while done(50, 59) < 10 {
        assert!(done(40, 49) == 0 && began.elapsed().as_secs() < 60, "the playhead goes first");
        std::thread::sleep(Duration::from_millis(1));
    }
    while done(40, 59) < 20 {
        assert!(began.elapsed().as_secs() < 60);
        std::thread::sleep(Duration::from_millis(5));
    }
    people_wanted(&[]);
    // behind the end the last picture stays, also when a file says that it is longer
    assert!((number(&m, 200, part(55, 200)).unwrap() - 59.0).abs() < 1.0);
    assert_eq!(people_going(&m, part(55, 200)).all, 5);

    // the next time rustcut starts all of it is there, also when the last picture was only written half
    let (all, file) = (size(&m), shop().films.as_mut().unwrap().remove(&m.path).unwrap().file.unwrap());
    file.set_len(all - 3).unwrap();
    drop(file);
    people_open(&m);
    assert_eq!((done(0, 25), done(26, 38), done(39, 59)), (0, 13, 19));
    assert!((number(&m, 40, part(40, 40)).unwrap() - 40.0).abs() < 1.0);
    // the first picture is black
    people_finish(&m, part(0, 0), |_| true);
    assert!(matches!(people_at(&m, 0.0, part(0, 0)), Seen::Nobody));
    assert!(people_going(&m, part(0, 0)).nobody && !people_going(&m, part(0, 40)).nobody);

    // and one that is no video says so instead of hanging
    let mut broken = m.clone();
    broken.path = d.join("broken.mp4");
    std::fs::write(&broken.path, "nothing").unwrap();
    people_finish(&broken, part(0, 20), |_| true);
    assert!(matches!(people_at(&broken, 0.5, part(0, 20)), Seen::NotYet));
    assert!(people_going(&broken, part(0, 20)).failed.is_some());
    shop().films = None;
    clear(&d);
}

#[test]
#[cfg(target_os = "linux")]
fn an_ffmpeg_that_dies_makes_no_video_shorter() {
    let d = dir("people-dies");
    let f = d.join("long.mp4");
    make(&["-f", "lavfi", "-i", "testsrc=s=64x36:r=30:d=20", "-pix_fmt", "yuv420p"], &f);
    let m = probe(&f).unwrap();
    let all = (0.0, 20.0);
    people_finish(&m, all, |done| {
        (done > 2).then(|| crate::media::tests::kill(&f));
        done < 400
    });
    let g = people_going(&m, all);
    assert!(g.failed.is_some() && g.all >= 600 && g.done < 600, "{g:?}");
    crate::media::forget_failures();
    people_open(&m);
    let g = people_going(&m, all);
    assert!(g.failed.is_none() && g.done > 2, "{g:?}");
    clear(&d);
}

/// How long it takes to open what was found in an hour of video. Sparse, so the disk has less to do than for a real one.
#[test]
#[ignore]
fn an_hour_is_opened() {
    let d = dir("people-hour");
    let f = d.join("a.mp4");
    make(&["-f", "lavfi", "-i", "testsrc=s=64x36:r=30:d=1", "-pix_fmt", "yuv420p"], &f);
    let m = Media { dur: 3600.0, ..probe(&f).unwrap() };
    let mut film = Film::new(&m);
    film.open().unwrap();
    let each = 6000u32;
    for k in 0..108_000u32 {
        let head = [k.to_le_bytes(), each.to_le_bytes(), 0.5f32.to_le_bytes()].concat();
        let file = film.file.as_mut().unwrap();
        file.seek(SeekFrom::Start(8 + k as u64 * (12 + each as u64))).unwrap();
        file.write_all(&head).unwrap();
    }
    film.file.take().unwrap().set_len(8 + 108_000 * (12 + each as u64)).unwrap();
    let mut again = Film::new(&m);
    let began = std::time::Instant::now();
    again.open().unwrap();
    println!("MEASURE {} pictures in {:.0} ms", again.at.len(), began.elapsed().as_secs_f64() * 1000.0);
    // the window asks with every picture and never waits
    let began = std::time::Instant::now();
    drop(again);
    people_wanted(&[(&m, (0.0, 3600.0), Some(0.0))]);
    println!("MEASURE the window waited {:.1} ms", began.elapsed().as_secs_f64() * 1000.0);
    people_open(&m);
    println!("MEASURE it was there after {:.0} ms", began.elapsed().as_secs_f64() * 1000.0);
    people_wanted(&[]);
    let mut s = shop();
    s.film(&m).file.as_mut().unwrap().set_len(8).unwrap();
    s.films = None;
    drop(s);
    clear(&d);
}

/// Look at footage with the real network: `RUSTCUT_PEOPLE=model RUSTCUT_FOOTAGE=film FROM=1 TO=3`. Says how quick it is.
#[test]
#[ignore]
fn look_for_people() {
    let var = |k: &str| std::env::var(k).ok();
    let m = probe(Path::new(&var("RUSTCUT_FOOTAGE").unwrap())).unwrap();
    let [from, to] = [("FROM", 0.0), ("TO", m.dur)].map(|(k, v)| var(k).and_then(|s| s.parse().ok()).unwrap_or(v));
    let began = std::time::Instant::now();
    people_finish(&m, (from, to), |_| true);
    let seen = people_at(&m, from, (from, to));
    let went = people_going(&m, (from, to));
    let secs = began.elapsed().as_secs_f64();
    let mut s = shop();
    let f = s.film(&m);
    println!(
        "{} pictures of {} x {} in {secs:.1} s, {:.1} a second, {} KB each",
        went.done,
        f.spec.w,
        f.spec.h,
        went.done as f64 / secs,
        f.end / 1000 / went.done as u64
    );
    println!("somebody: {}, most of a picture {:.3}", matches!(seen, Seen::Here(_)), f.at.iter().map(|p| p.much).fold(0.0, f32::max));
}
