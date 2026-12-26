use super::*;
use crate::model::*;
use std::collections::HashSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

pub fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rustcut-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Our own small ffmpeg reads everything, but writes only what rustcut needs. None when it worked, else why this one
/// can not make the file. Any other trouble is a mistake in the test.
pub fn cannot_make(args: &[&str], out: &Path) -> Option<String> {
    const LACKS: [&str; 11] = [
        "is not known",
        "not compiled with",
        "Encoder not found",
        "Unrecognized option", // of an encoder
        "Unknown encoder",
        "Unable to choose an output format",
        "Unable to find a suitable output format",
        "not a suitable output format",
        "is not supported",
        "does not support",
        "No such filter",
    ];
    let r = ffmpeg().args(args).arg(out).stderr(Stdio::piped()).output().unwrap();
    if r.status.success() {
        return None;
    }
    let _ = std::fs::remove_file(out);
    let said = String::from_utf8_lossy(&r.stderr).into_owned();
    assert!(LACKS.iter().any(|l| said.contains(l)), "{said}");
    Some(said.lines().next().unwrap_or("").into())
}
/// Filters in these arguments that our own small ffmpeg for Windows does not have. Here on Linux nobody would notice.
fn not_ours(args: &[&str]) -> Vec<String> {
    let ours: Vec<&str> = include_str!("../../tools/ffmpeg.sh").split(|c: char| !(c.is_alphanumeric() || c == '_')).collect();
    let graph = |i: &usize| {
        *i > 0 && ["-vf", "-af", "-filter_complex"].contains(&args[i - 1]) || *i > 2 && args[i - 3..*i] == ["-f", "lavfi", "-i"]
    };
    let (mut quoted, mut before) = (false, ' ');
    let mut split = |c: char| {
        quoted ^= c == '\'';
        !quoted && std::mem::replace(&mut before, c) != '\\' && (c == ',' || c == ';')
    };
    let all = (0..args.len()).filter(graph).flat_map(|i| args[i].split(&mut split).collect::<Vec<_>>());
    let name = |f: &str| {
        f.trim_start_matches(|c| c == ' ').rsplit(']').next().unwrap_or("").split(['=', '@', '[']).next().unwrap_or("").to_string()
    };
    all.map(|f| name(f.split('=').next().unwrap_or(""))).filter(|n| !n.is_empty() && !ours.contains(&n.as_str())).collect()
}
#[test]
fn filters_we_do_not_ship_are_noticed() {
    let args =
        ["-f", "lavfi", "-i", "color=red:s=4x4,geq=r='mod(X,2)':g=0:b=0[a];[a]hue=h=1", "-i", "a,b.mp4", "-vf", "geq=r=mod(X\\,2),concat"];
    assert_eq!(not_ours(&args), ["hue", "concat"]);
}

pub fn make(args: &[&str], out: &Path) {
    assert!(not_ours(args).is_empty(), "add {:?} to tools/ffmpeg.sh or take another filter", not_ours(args));
    let r = ffmpeg().args(args).arg(out).stderr(Stdio::piped()).output().unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
}
/// frame n is a flat grey of 16 + n * 2, so a decoded frame tells its own number
pub fn counter(fps: &str, n: u32) -> Vec<String> {
    let src = format!("color=black:s=320x180:r={fps}:d=1000,format=yuv420p,geq=lum='16+2*N':cb=128:cr=128,");
    ["-f", "lavfi", "-i", &src, "-frames:v", &n.to_string()].iter().map(|s| s.to_string()).collect()
}
pub fn spec(m: &Media, fps: Fps) -> Spec {
    Spec {
        path: m.path.clone(),
        src_in: 0.0,
        speed: 1.0,
        fps,
        reverse: None,
        hold: m.still,
        still: m.still,
        w: 64,
        h: 36,
        alpha: m.alpha,
        hdr: m.hdr,
        matrix: m.matrix.clone(),
        vcodec: m.vcodec.clone(),
        dur: m.dur,
    }
}
fn number(f: &Frame) -> i64 {
    (f.data[(f.w * f.h / 2 + f.w / 2) as usize] as f64 / 2.0 - 8.0).round() as i64
}

#[test]
fn frames_are_exact() {
    let d = dir("exact");
    let x264 = ["-c:v", "libx264", "-qp", "4", "-bf", "3", "-g", "30", "-pix_fmt", "yuv420p", "-color_range", "tv"];
    for (rate, num, den) in [("30", 30, 1), ("30000/1001", 30000, 1001), ("60", 60, 1)] {
        let f = d.join(format!("c{num}.mp4"));
        let c = counter(rate, 100);
        make(&c.iter().map(|s| s.as_str()).chain(x264).collect::<Vec<_>>(), &f);
        let m = probe(&f).unwrap();
        assert_eq!((m.w, m.h, m.audio, m.still), (320, 180, false, false));
        let s = spec(&m, Fps { num, den });
        let mut pool = Pool::default();
        pool.keep = 1 << 24;
        for k in [0, 1, 2, 50, 51, 29, 30, 31, 3, 99, 98, 60] {
            let (f, right) = pool.get(1, &s, k, true);
            assert!(right);
            assert_eq!(number(&f.unwrap()), k, "at {rate}");
        }
        // held past the end, and cut in the middle of the source
        assert_eq!(number(&pool.get(1, &s, 108, true).0.unwrap()), 99);
        let cut = Spec { src_in: s.fps.secs(37), ..s.clone() };
        assert_eq!(number(&pool.get(2, &cut, 5, true).0.unwrap()), 42);
        let fast = Spec { speed: 2.0, ..cut.clone() };
        assert_eq!(number(&pool.get(3, &fast, 10, true).0.unwrap()), 57);
        let back = Spec { reverse: Some(50), ..cut.clone() };
        for k in [0, 1, 40, 49] {
            assert_eq!(number(&pool.get(4, &back, k, true).0.unwrap()), 37 + 49 - k, "backwards at {rate}");
        }
        // playing backwards and fast, also past both ends
        pool.step = -1;
        for k in [62, 61, 60, 59, 30, 29, 0, -5] {
            assert_eq!(number(&pool.get(6, &cut, k, true).0.unwrap()), 37 + k, "playing backwards at {rate}");
        }
        assert_eq!(number(&pool.get(7, &s, 170, true).0.unwrap()), 99);
        assert_eq!(number(&pool.get(7, &s, 98, true).0.unwrap()), 98);
        for k in [0, 1, 40, 49] {
            assert_eq!(number(&pool.get(8, &back, k, true).0.unwrap()), 37 + 49 - k, "backwards twice at {rate}");
        }
        for step in [4, -4] {
            pool.step = step;
            for k in [48, 53, 90, 22] {
                assert_eq!(number(&pool.get(9, &s, k, true).0.unwrap()), k / 4 * 4, "every fourth at {rate}");
            }
        }
        pool.step = 0;
        let hold = Spec { hold: true, ..cut };
        assert_eq!(number(&pool.get(5, &hold, 77, true).0.unwrap()), 37);
    }
    clear(&d);
}

/// the number of the picture that comes in the end
fn until_end(pool: &mut Pool, s: &Spec, k: i64) -> i64 {
    let start = std::time::Instant::now();
    loop {
        if let (Some(f), true) = pool.get(1, s, k, false) {
            return number(&f);
        }
        assert!(start.elapsed().as_secs() < 20, "frame {k} never came");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn scrubbing_never_mistakes_a_frame() {
    let d = dir("scrub");
    let f = d.join("s.mp4");
    let c = counter("30", 100);
    make(&c.iter().map(|s| s.as_str()).chain(["-c:v", "libx264", "-qp", "4", "-pix_fmt", "yuv420p"]).collect::<Vec<_>>(), &f);
    let s = spec(&probe(&f).unwrap(), Fps { num: 30, den: 1 });
    let mut pool = Pool::default();
    pool.keep = 1 << 24;
    let until = |pool: &mut Pool, k: i64| {
        let start = std::time::Instant::now();
        let mut shown = vec![];
        loop {
            let (f, right) = pool.get(1, &s, k, false);
            shown.extend(f.as_deref().map(number));
            if right {
                assert_eq!(*shown.last().unwrap(), k);
                return shown;
            }
            assert!(start.elapsed().as_secs() < 20);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    // the wish changes before the first decoder has said anything
    pool.get(1, &s, 50, false);
    until(&mut pool, 20);
    until(&mut pool, 80);
    // one step back brings the frames before it along, and shows none of them on the way
    assert!(until(&mut pool, 79).iter().all(|n| [80, 79].contains(n)));
    assert_eq!(until(&mut pool, 66), [66]);
    // behind the end of the file its last frame stays
    let last = until_end(&mut pool, &s, 160);
    assert_eq!(last, 99);
    // what was seen is kept, and counted once
    until(&mut pool, 66);
    assert_eq!(pool.bytes, pool.recent.values().map(|f| f.data.len()).sum::<usize>());
    clear(&d);
}

#[test]
fn variable_rate_holds_the_last_frame() {
    let d = dir("vfr");
    let f = d.join("v.mkv");
    // frames 0..40 at 30 fps, then only every tenth
    let mut c = counter("30", 1000);
    c.truncate(4);
    c.extend(
        ["-vf", "select='lt(n,40)+not(mod(n,10))'", "-frames:v", "46", "-fps_mode", "vfr", "-c:v", "libx264", "-qp", "4", "-g", "300"]
            .map(String::from),
    );
    make(&c.iter().map(|s| s.as_str()).collect::<Vec<_>>(), &f);
    let s = spec(&probe(&f).unwrap(), Fps { num: 30, den: 1 });
    for k in [55, 39, 40, 47, 49, 50, 68] {
        let want = if k < 40 { k } else { k / 10 * 10 };
        assert_eq!(number(&Pool::default().get(1, &s, k, true).0.unwrap()), want, "seek to {k}");
    }
    clear(&d);
}

#[test]
fn pictures_alpha_and_bad_files() {
    let d = dir("still");
    let f = d.join("ein bild ü.png");
    make(&["-f", "lavfi", "-i", "color=red@0.5:s=64x36,format=rgba", "-frames:v", "1"], &f);
    let m = probe(&f).unwrap();
    assert!(m.still && m.alpha);
    let (p, _) = Pool::default().get(1, &spec(&m, Fps { num: 30, den: 1 }), 500, true);
    let px = p.unwrap().data[..4].to_vec();
    assert!(px[0] > 250 && px[1] < 5 && (126..=129).contains(&px[3]), "{px:?}");
    assert_eq!(thumbs(&m).unwrap().frames.len(), 1);
    std::fs::write(d.join("bad.mp4"), "nope").unwrap();
    assert!(probe(&d.join("bad.mp4")).is_err());
    assert!(probe(&d.join("gone.mp4")).unwrap_err().contains("not found"));
    clear(&d);
}

/// proxies of these files, finished. They sit in the real cache, `no_files` takes them out again.
pub fn proxies(media: &[Media]) -> Proxies {
    let p = Proxies::default();
    wait_for(&p, media);
    p
}
fn wait_for(p: &Proxies, media: &[Media]) {
    let start = std::time::Instant::now();
    while p.keep(media, u64::MAX) {
        assert!(start.elapsed().as_secs() < 60, "the proxies never got ready");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // the thread that made them lets go a moment later, and Windows locks the files until then
    while p.0.list.lock().unwrap().values().any(|p| std::sync::Arc::strong_count(p) > 1) {
        assert!(start.elapsed().as_secs() < 60);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}
/// Windows does not delete what a dying ffmpeg or a decoder still has open. A folder that is left over is no reason to fail.
pub fn clear(d: &Path) {
    for _ in 0..500 {
        if std::fs::remove_dir_all(d).is_ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    println!("{} can not be deleted", d.display());
}
pub fn proxy_file(m: &Media) -> PathBuf {
    cache_dir().join(Proxy::new(m).name().unwrap())
}
/// the number in a proxy picture of the counter video, whose greys go from 16 to 235 there and from 0 to 255 here
fn small_number(f: &Frame) -> i64 {
    assert!(f.rgba);
    let at = (f.w * f.h / 2 + f.w / 2) as usize * 4;
    (f.data[at] as f64 * 219.0 / 255.0 / 2.0).round() as i64
}
fn counted(d: &Path, name: &str, rate: &str, more: &[&str]) -> Media {
    let f = d.join(name);
    let x264 = ["-c:v", "libx264", "-qp", "4", "-pix_fmt", "yuv420p", "-color_range", "tv"];
    make(&counter(rate, 100).iter().map(|s| s.as_str()).chain(more.iter().copied()).chain(x264).collect::<Vec<_>>(), &f);
    Media { id: 1, ..probe(&f).unwrap() }
}

#[test]
fn proxies_show_the_same_frames() {
    let d = dir("proxy");
    let vfr = ["-vf", "select='lt(n,40)+not(mod(n,10))'", "-fps_mode", "vfr", "-frames:v", "46"];
    let plain = counted(&d, "plain.mp4", "30", &[]);
    let turned = d.join("turned.mp4");
    make(&["-display_rotation", "-90", "-i", plain.path.to_str().unwrap(), "-c", "copy"], &turned);
    let turned = Media { id: 1, ..probe(&turned).unwrap() };
    assert_eq!((turned.w, turned.h), (180, 320));
    let mut files = vec![
        // an upright phone video
        (turned, 30, 1),
        (counted(&d, "ntsc.mp4", "30000/1001", &[]), 30000, 1001),
        (counted(&d, "30.mp4", "30", &[]), 30, 1),
        (counted(&d, "60.mp4", "60", &[]), 60, 1),
        // its rate on average is not the one of its frames
        (counted(&d, "vfr.mkv", "30", &vfr), 30, 1),
    ];
    // a camera file whose clock starts anywhere and that has no list of key frames
    let camera = d.join("camera.ts");
    if cannot_make(&["-i", plain.path.to_str().unwrap(), "-c:v", "libx264", "-qp", "4", "-g", "12"], &camera).is_none() {
        files.push((Media { id: 1, ..probe(&camera).unwrap() }, 30, 1));
    }
    for (m, num, den) in &files {
        let small = proxies(std::slice::from_ref(m));
        // without another matrix the greys come out of the real decoder as they went in
        let same = Spec { fps: Fps { num: *num, den: *den }, matrix: "bt709".into(), ..spec(m, Fps { num: 30, den: 1 }) };
        let vfr = m.name.starts_with("vfr");
        for k in 0..100 {
            let (p, i) = small.find(&same, k).unwrap();
            let small = p.picture(i).unwrap();
            assert_eq!(small.w < small.h, m.w < m.h);
            let n = small_number(&small);
            if !vfr {
                assert_eq!((i as i64, n), (k, k), "{}", m.name);
            }
        }
        // clips that start somewhere, are faster, backwards, or in a project with another rate
        for s in [
            same.clone(),
            Spec { src_in: same.fps.secs(21), speed: 1.5, ..same.clone() },
            Spec { src_in: same.fps.secs(10), reverse: Some(60), ..same.clone() },
            Spec { fps: Fps { num: 25, den: 1 }, ..same.clone() },
            Spec { src_in: 1.01, hold: true, ..same.clone() },
        ] {
            let mut pool = Pool::default();
            // past the end the real decoder holds the last frame at the rate of the project, which can be the one before
            for k in (0..58).step_by(3).filter(|k| s.src_in + s.fps.secs(*k) * s.speed < same.fps.secs(99)) {
                let real = number(&pool.get(1, &s, k, true).0.unwrap());
                let (p, i) = small.find(&s, k).unwrap();
                let n = small_number(&p.picture(i).unwrap());
                // with a changing rate the proxy has its own steps, one of them is 1/24 s here at most
                let off = if vfr { 2 } else { 0 };
                let held = vfr && (real >= 38 || n >= 38);
                assert!((n - real).abs() <= if held { 10 } else { off }, "{} frame {k}: {n} instead of {real}, {s:?}", m.name);
            }
        }
        // the last frame stays, a file that is there already is used again
        assert_eq!(small.find(&same, 5000).map(|(p, i)| small_number(&p.picture(i).unwrap())), Some(if vfr { 90 } else { 99 }));
        let made = std::fs::metadata(proxy_file(m)).unwrap().len();
        let again = Proxy::new(m);
        assert!(again.load(&proxy_file(m)).is_some());
        assert_eq!(std::fs::metadata(proxy_file(m)).unwrap().len(), made);
        assert_eq!(small_number(&again.picture(7).unwrap()), 7);
        std::fs::remove_file(proxy_file(m)).unwrap();
    }
    // nothing for sound, pictures and see-through videos
    let m = &files[0].0;
    let no = [Media { still: true, ..m.clone() }, Media { alpha: true, ..m.clone() }, Media { video: false, ..m.clone() }];
    let none = Proxies::default();
    assert!(!none.keep(&no, u64::MAX) && none.0.list.lock().unwrap().is_empty());
    clear(&d);
}

#[test]
fn converted_colours_are_exact() {
    let d = dir("matrix");
    let grey = counted(&d, "grey.mp4", "30", &[]);
    let red = d.join("red.mp4");
    make(&["-f", "lavfi", "-i", "color=red:s=320x180:r=30:d=1,format=yuv420p", "-c:v", "libx264", "-qp", "4"], &red);
    let red = Media { id: 2, ..probe(&red).unwrap() };
    // brightness and both colours in the middle
    let look = |m: &Media, matrix: &str, k: i64| {
        let s = Spec { matrix: matrix.into(), ..spec(m, Fps { num: 30, den: 1 }) };
        let f = Pool::default().get(1, &s, k, true).0.unwrap();
        let (w, h) = (f.w as usize, f.h as usize);
        let uv = w * h + h / 4 * w + w / 4 * 2;
        [f.data[h / 2 * w + w / 2], f.data[uv], f.data[uv + 1]].map(i32::from)
    };
    let near = |a: [i32; 3], b: [i32; 3], off: i32| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= off);
    for matrix in ["bt709", "bt601", "bt2020"] {
        for k in [0, 7, 50, 99] {
            let got = look(&grey, matrix, k);
            assert!(near(got, [16 + 2 * k as i32, 128, 128], 1), "{matrix} frame {k}: {got:?}");
        }
    }
    let got = look(&red, "bt601", 5);
    assert!(near(got, [63, 102, 240], 2), "{got:?}");
    clear(&d);
}

#[test]
fn scrubbing_shows_the_proxy_and_waits_for_the_mouse() {
    let d = dir("proxypool");
    let m = counted(&d, "a.mp4", "30", &[]);
    let s = spec(&m, Fps { num: 30, den: 1 });
    let small = proxies(std::slice::from_ref(&m));
    let mut pool = Pool::default();
    pool.keep = 1 << 24;
    pool.use_proxies(&small, false);
    let nap = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));

    // To and fro all over the file and from clip to clip, only the first jump starts a decoder. It has to be quick, so it
    // gets another chance when the computer was busy with something else.
    let mut rights = vec![];
    while rights.last().is_none_or(|r| *r < 40) {
        assert!(rights.len() < 4, "only {rights:?} of 60 were right");
        pool.streams.clear();
        nap(400);
        let (mut opened, mut right) = (HashSet::new(), 0);
        for i in 0..60 {
            let k = i * 37 % 97;
            let (f, _) = pool.get(i as u64 / 8, &s, k, false);
            right += f.is_some_and(|f| if f.rgba { small_number(&f) } else { number(&f) } == k) as i64;
            opened.extend(pool.streams.values().map(|s| s.opened));
            nap(10);
        }
        assert!(opened.len() <= 1 || right < 40, "{} decoders", opened.len());
        rights.push(right);
    }
    // resting brings the real one
    let until = |pool: &mut Pool, k: i64| {
        let start = std::time::Instant::now();
        loop {
            let (f, right) = pool.get(1, &s, k, false);
            if right {
                return f.unwrap();
            }
            assert!(start.elapsed().as_secs() < 20);
            nap(3);
        }
    };
    let f = until(&mut pool, 64);
    assert!(!f.rgba && number(&f) == 64);
    // also far behind the end of the file
    assert_eq!(number(&until(&mut pool, 160)), 99);

    // backwards and fast there is no decoder at all
    for step in [-1, 4, -8] {
        pool.step = step;
        for k in [70, 33, 2] {
            let f = until(&mut pool, k);
            assert!(f.rgba && small_number(&f) == k && !pool.streams.contains_key(&1), "at {step}x");
        }
    }
    // at normal speed the real frames come, or the proxy when that was asked for
    pool.step = 0;
    until(&mut pool, 10);
    pool.step = 1;
    assert!(!until(&mut pool, 10).rgba);
    pool.use_proxies(&small, true);
    assert!(until(&mut pool, 11).rgba);
    // whoever waits gets the real one whatever is set
    for step in [0, 1, -1, 4] {
        pool.step = step;
        let (f, right) = pool.get(1, &s, 48, true);
        assert!(right && f.is_some_and(|f| !f.rgba && number(&f) == 48));
    }

    drop(pool);
    // a decoder that is always late gives way to the proxy
    let mut pool = Pool::default();
    pool.step = 1;
    pool.use_proxies(&small, false);
    assert!(!pool.enough(&s));
    pool.late.insert(s.path.clone(), (0.0, Some(std::time::Instant::now())));
    assert!(pool.enough(&s) && until(&mut pool, 5).rgba);

    drop((pool, small));
    std::fs::remove_file(proxy_file(&m)).unwrap();
    clear(&d);
}

#[test]
fn proxies_while_they_are_made() {
    let d = dir("proxymake");
    let m = counted(&d, "a.mp4", "30", &[]);
    let s = spec(&m, Fps { num: 30, den: 1 });
    let small = Proxies::default();
    small.slow_down(true); // a second and a half for these
    let media = std::slice::from_ref(&m);
    let nap = || std::thread::sleep(std::time::Duration::from_millis(2));
    let mut early = 0;
    while small.keep(media, u64::MAX) {
        nap();
        let part = small.progress(&m.path).unwrap_or(0.0);
        let k = (part * 100.0) as i64 - 3;
        if k > 0 && small.find(&s, 99).is_none() {
            let (p, i) = small.find(&s, k).unwrap();
            assert_eq!(small_number(&p.picture(i).unwrap()), k);
            early += 1;
        }
    }
    assert!(early > 5 && small.progress(&m.path).is_none());
    assert_eq!(small.find(&s, 99).unwrap().1, 99);
    drop(small);
    std::fs::remove_file(proxy_file(&m)).unwrap();

    let left = || {
        let me = format!("{}.part", std::process::id());
        let mine = proxy_file(&m).with_extension(me);
        mine.exists() || proxy_file(&m).exists()
    };
    // taken out of the project halfway
    let small = Proxies::default();
    small.slow_down(true);
    while small.progress(&m.path).is_none_or(|p| p < 0.2) {
        small.keep(media, u64::MAX);
        nap();
    }
    assert!(!small.keep(&[], u64::MAX) && small.find(&s, 0).is_none());
    for _ in 0..1000 {
        if left() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    assert!(!left(), "something is left in the cache");
    // the cache is full
    let small = Proxies::default();
    while small.keep(media, 5000) {
        nap();
    }
    assert!(!left() && small.find(&s, 0).is_none());

    // the source is cut short or goes away meanwhile, and it is not tried over and over
    let file = proxy_file(&m);
    // Windows does not let anybody delete a file that is being read
    for gone in [false, true].into_iter().filter(|gone| !(*gone && cfg!(windows))) {
        let small = Proxies::default();
        small.slow_down(true);
        while small.progress(&m.path).is_none_or(|p| p < 0.2) {
            small.keep(media, u64::MAX);
            nap();
        }
        if gone {
            std::fs::remove_file(&m.path).unwrap();
        } else {
            File::options().write(true).open(&m.path).unwrap().set_len(20_000).unwrap();
        }
        wait_for(&small, media);
        assert!(small.find(&s, 0).is_none() && !file.exists());
        assert!(!small.keep(media, u64::MAX));
    }
    clear(&d);
}

#[test]
fn broken_proxies_are_given_up() {
    let d = dir("proxybad");
    let m = counted(&d, "a.mp4", "30", &[]);
    let s = spec(&m, Fps { num: 30, den: 1 });
    drop(proxies(std::slice::from_ref(&m)));
    let good = std::fs::read(proxy_file(&m)).unwrap();
    let n = good.len();
    let with = |at: usize, v: u64| {
        let mut b = good.clone();
        b[at..at + 8].copy_from_slice(&v.to_le_bytes());
        b
    };
    let bad = d.join("bad.proxy");
    for b in [
        vec![],
        vec![7; 11],
        vec![0; 5000],
        good[..n / 2].to_vec(),
        good[..n - 1].to_vec(),
        with(n - 16, 0),
        with(n - 16, u64::MAX),
        with(n - 16, 101),
        with(n - 16 - 800, 5),
        with(n - 16 - 400, 0),
        with(n - 24, u64::MAX),
    ] {
        std::fs::write(&bad, &b).unwrap();
        let p = Proxy::new(&m);
        assert!(p.load(&bad).is_none() && p.index(0.0).is_none());
    }

    // cleaning the cache leaves one that is open
    let (d2, open) = (dir("proxyopen"), Proxy::new(&m));
    let file = d2.join("a.proxy");
    std::fs::write(&file, &good).unwrap();
    assert!(open.load(&file).is_some());
    clean(&d2, 0);
    assert!(open.picture(50).is_some_and(|f| small_number(&f) == 50) && file.exists());
    drop(open);
    // another test that starts a process right now holds a copy of the lock for a moment
    for _ in 0..400 {
        clean(&d2, 0);
        std::thread::sleep(std::time::Duration::from_millis(5 * file.exists() as u64));
    }
    assert!(!file.exists());
    std::fs::remove_dir_all(d2).unwrap();

    // the list is fine and a picture is not: that one brings the pictures of ffmpeg back
    let at = u64::from_le_bytes(good[n - 16 - 800 + 40 * 8..][..8].try_into().unwrap()) as usize;
    std::fs::write(proxy_file(&m), with(at, 0)).unwrap();
    let small = proxies(std::slice::from_ref(&m));
    let mut pool = Pool::default();
    pool.use_proxies(&small, false);
    let start = std::time::Instant::now();
    while !pool.get(1, &s, 40, false).1 {
        assert!(start.elapsed().as_secs() < 20);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(small.find(&s, 3).is_none() && !proxy_file(&m).exists());
    drop(pool);

    // cut short while it is open, which the lock keeps from happening on Windows
    if cfg!(not(windows)) {
        let small = proxies(std::slice::from_ref(&m));
        File::options().write(true).open(proxy_file(&m)).unwrap().set_len(3000).unwrap();
        let (p, i) = small.find(&s, 90).unwrap();
        assert!(p.picture(i).is_none() && small.find(&s, 0).is_none());
    }
    clear(&d);
}

#[test]
fn a_graphics_card_that_fails_is_replaced_by_the_processor() {
    let d = dir("nocard");
    let m = counted(&d, "a.mp4", "30", &[]);
    // compared and found good, and then it breaks
    hardware::trust(&m.path);
    // nobody has all of these, and asking for one that is not there ends ffmpeg with an error
    for kind in ["cuda", "qsv"] {
        hardware::FAKE.lock().unwrap().insert(m.path.clone(), (kind, ""));
        let s = Spec { vcodec: kind.into(), ..spec(&m, Fps { num: 30, den: 1 }) };
        let mut pool = Pool::default();
        for k in [0, 1, 50, 99] {
            assert_eq!(number(&pool.get(1, &s, k, true).0.unwrap()), k, "{kind}");
        }
        assert!(hardware::lost(kind));
    }
    clear(&d);
}

/// A film whose card does this to its pictures, called so that no other test shares what is found out about it.
fn on_card(d: &Path, name: &str, film: &str, card: &'static str) -> (Media, Spec) {
    let f = d.join(format!("{name}.mp4"));
    make(&["-f", "lavfi", "-i", film, "-c:v", "libx264", "-qp", "8", "-g", "15", "-pix_fmt", "yuv420p"], &f);
    hardware::FAKE.lock().unwrap().insert(f.clone(), ("auto", card));
    let m = Media { id: 1, vcodec: name.into(), ..probe(&f).unwrap() };
    let s = spec(&m, Fps { num: 30, den: 1 });
    (m, s)
}
/// brightness and both colours, on average
fn means(f: &Frame) -> [f64; 3] {
    let (y, c) = f.data.split_at((f.w * f.h) as usize);
    let mean = |v: &mut dyn Iterator<Item = &u8>, n: usize| v.map(|v| *v as f64).sum::<f64>() / n as f64;
    [mean(&mut y.iter(), y.len()), mean(&mut c.iter().step_by(2), c.len() / 2), mean(&mut c.iter().skip(1).step_by(2), c.len() / 2)]
}
const FILM: &str = "testsrc2=s=320x180:r=30:d=3";
const GREEN: &str = "geq=lum='lum(X,Y)':cb=0:cr=0,";
/// right enough for the check, and one can tell that it was the card
const MARKED: &str = "geq=lum='lum(X,Y)+2':cb='cb(X,Y)':cr='cr(X,Y)',";

/// Mesa on an AMD card in December 2026: every video was green, in the player and in the exported file, and ffmpeg was happy.
#[test]
fn a_card_that_loses_the_colours_is_never_seen() {
    let d = dir("green");
    let grey = format!("{FILM},format=gray");
    for (name, film) in [("green", FILM), ("greygreen", &*grey)] {
        let (m, s) = on_card(&d, name, film, GREEN);
        let good = |f: &Frame| means(f)[1..].iter().all(|c| (*c - 128.0).abs() < 40.0);
        // the player, from the first moment on
        let mut pool = Pool::default();
        pool.keep = 1 << 24;
        pool.use_proxies(&Proxies::default(), false);
        let start = Instant::now();
        let mut k = 0;
        while k < 80 || hardware::usable(&s, false).is_none() {
            assert!(start.elapsed().as_secs() < 40);
            let (f, right) = pool.get(1, &s, k.min(80), false);
            assert!(f.is_none_or(|f| good(&f)), "{name} {k}");
            k += right as i64;
        }
        assert_eq!(hardware::usable(&s, false), Some(false));
        assert!(hardware::lost(name), "{name} is not asked again");
        // small copies
        let small = proxies(std::slice::from_ref(&m));
        let (p, i) = small.find(&s, 40).unwrap();
        let f = p.picture(i).unwrap();
        let sum = |c: usize| f.data.iter().skip(c).step_by(4).map(|v| *v as i64).sum::<i64>() / (f.w * f.h) as i64;
        assert!((sum(1) - sum(0)).abs() < 60, "{name}: red {}, green {}", sum(0), sum(1));
        std::fs::remove_file(proxy_file(&m)).unwrap();
    }
    // an export that is the first to ask, and does not begin before it knows. This card has only greys, which a black beginning
    // does not tell.
    let film = format!("{FILM},geq=lum='if(lt(T,1),16,lum(X,Y))':cb='if(lt(T,1),128,cb(X,Y))':cr='if(lt(T,1),128,cr(X,Y))'");
    let (_, s) = on_card(&d, "greys", &film, "geq=lum='lum(X,Y)':cb=128:cr=128,");
    let (f, right) = Pool::default().get(1, &s, 60, true);
    let f = f.unwrap();
    assert!(right && f.data[(f.w * f.h) as usize..].iter().any(|c| c.abs_diff(128) > 60));
    assert!(hardware::lost("greys"));
    clear(&d);
}

#[test]
fn a_good_card_reads_once_it_was_compared() {
    let d = dir("goodcard");
    let (_, s) = on_card(&d, "good", FILM, MARKED);
    let plain = d.join("plain.mp4");
    std::fs::copy(&s.path, &plain).unwrap();
    let plain = Spec { path: plain, ..s.clone() };
    let light = |s: &Spec, k: i64| means(&Pool::default().get(1, s, k, true).0.unwrap())[0];
    let want: Vec<f64> = (0..60).step_by(5).map(|k| light(&plain, k)).collect();
    let card = |f: &Frame, k: usize| means(f)[0] - want[k / 5] > 1.0;

    // the second file of a kind needs no check, this one has the pictures of the card at once
    assert_eq!(hardware::usable(&s, false), Some(true));
    assert!(card(&Pool::default().get(1, &s, 20, true).0.unwrap(), 20));

    // the player begins with the processor, and goes on with the card once it stood still
    let (_, s) = on_card(&d, "goodlater", FILM, MARKED);
    let mut pool = Pool::default();
    pool.keep = 1 << 24;
    pool.use_proxies(&Proxies::default(), false);
    let mut show = |k: i64, step: i64| {
        pool.step = step;
        let start = Instant::now();
        loop {
            assert!(start.elapsed().as_secs() < 20);
            if let (Some(f), true) = pool.get(1, &s, k, false) {
                return f;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
    };
    assert!(!card(&show(0, 0), 0));
    assert_eq!(hardware::usable(&s, true), Some(true));
    show(0, 0);
    assert!(card(&show(5, 1), 5) && card(&show(40, 0), 40));

    // a film without colours is only good for itself
    let (_, s) = on_card(&d, "grey", &format!("{FILM},format=gray"), MARKED);
    assert_eq!(hardware::usable(&s, true), Some(true));
    let other = Spec { path: plain.path.clone(), ..s.clone() };
    assert_eq!(hardware::usable(&other, false), None);
    // one place that differs while the beginning is right is no reason to give up the card, but this file stays away from it
    let (_, s) = on_card(&d, "place", FILM, "geq=lum='lum(X,Y)':cb='if(lt(T,0.5),cb(X,Y),0)':cr='cr(X,Y)',");
    assert_eq!(hardware::usable(&Spec { src_in: 1.0, ..s }, true), Some(false));
    assert!(!hardware::lost("place"));
    clear(&d);
}

#[test]
fn a_damaged_place_does_not_end_a_video() {
    let d = dir("damaged");
    let m = counted(&d, "a.mp4", "30", &["-g", "10"]);
    // where the 46th picture lies in the file, behind the four bytes of its length
    let mut c = tool("ffprobe");
    c.args(["-v", "error", "-select_streams", "v", "-show_entries", "packet=pos", "-of", "csv=p=0"]).arg(&m.path);
    let out = String::from_utf8(c.stdout(Stdio::piped()).output().unwrap().stdout).unwrap();
    let at: usize = out.lines().nth(45).unwrap().trim_end_matches(',').parse().unwrap();
    let mut bytes = std::fs::read(&m.path).unwrap();
    bytes[at + 4..at + 10].fill(0x55);
    std::fs::write(&m.path, bytes).unwrap();
    let s = spec(&m, Fps { num: 30, den: 1 });
    let mut pool = Pool::default();
    // the encoder is off by one grey now and then
    let mut good = |id: u64, k: i64| (number(&pool.get(id, &s, k, true).0.unwrap()) - k).abs() <= 1;
    assert!([0, 1, 30, 80, 99].into_iter().all(|k| good(1, k)));
    // read through in one go, only pictures up to the next key frame may be wrong
    let wrong: Vec<i64> = (0..100).filter(|&k| !good(2, k)).collect();
    assert!(!wrong.is_empty() && wrong.iter().all(|k| (40..50).contains(k)), "{wrong:?}");
    clear(&d);
}

#[test]
fn going_around_has_the_first_picture_ready() {
    let d = dir("round");
    let m = counted(&d, "a.mp4", "30", &["-g", "300"]);
    let s = spec(&m, Fps { num: 30, den: 1 });
    let mut pool = Pool::default();
    pool.keep = 1 << 24;
    // played before with another clip, so what is there does not come from the recent frames of the first round
    assert_eq!(number(&pool.get(1, &s, 60, true).0.unwrap()), 60);
    pool.step = 1;
    pool.prepare_again(1, &s, 40);
    assert_eq!(pool.streams.len(), 2);
    pool.get(1 | 1 << 63, &s, 40, true); // until its first picture is there
    for k in 40..44 {
        // the first at once, the next follow from the same decoder
        let (f, right) = pool.get(1, &s, k, k > 40);
        assert!(right, "{k} is there");
        assert_eq!(number(&f.unwrap()), k);
    }
    assert_eq!(pool.streams.len(), 1);
    drop(pool);
    clear(&d);
}

/// A computer with too much to do may not start one more program. The picture has to come a moment later, and when it never
/// comes an export has to know, or there are black frames in a finished video and nobody is told.
#[test]
fn a_decoder_that_does_not_start_is_tried_again() {
    let d = dir("again");
    let m = counted(&d, "a.mp4", "30", &[]);
    let s = spec(&m, Fps { num: 30, den: 1 });
    let away = d.join("away.mp4");
    std::fs::rename(&m.path, &away).unwrap();
    let back = (away.clone(), m.path.clone());
    let later = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(350));
        std::fs::rename(back.0, back.1).unwrap();
    });
    let (f, right) = Pool::default().get(1, &s, 7, true);
    assert!(right && number(&f.unwrap()) == 7);
    later.join().unwrap();
    let s = Spec { path: d.join("never.mp4"), ..s };
    let (f, right) = Pool::default().get(1, &s, 7, true);
    assert!(f.is_none() && !right, "nothing came, and that is not the right picture");
    clear(&d);
}

#[test]
fn a_picture_with_a_percent_sign_is_no_sequence() {
    let d = dir("percent");
    let picture = |name: &str, colour: &str| {
        make(&["-f", "lavfi", "-i", &format!("color={colour}:s=64x36"), "-frames:v", "1"], &d.join(name));
    };
    picture("blue.png", "blue");
    picture("1001.png", "red");
    std::fs::rename(d.join("blue.png"), d.join("100%d.png")).unwrap();
    let m = probe(&d.join("100%d.png")).unwrap();
    let all = reel(&m, 0.0, 12.0);
    assert_eq!(all.len(), 1);
    let c = &all[0].data[..3];
    assert!(c[0] < 10 && c[2] > 240, "blue is {c:?}");
    clear(&d);
}

#[test]
fn a_mouse_over_many_clips_leaves_no_decoders_behind() {
    let d = dir("many");
    let m = counted(&d, "a.mp4", "30", &[]);
    let s = spec(&m, Fps { num: 30, den: 1 });
    let mut pool = Pool::default();
    pool.keep = 1 << 24;
    // one clip after the other, never long enough for a picture
    for clip in 1..=12 {
        pool.turn_page();
        pool.get(clip, &s, 60, false);
        pool.thin_out();
        assert_eq!(pool.streams.keys().collect::<Vec<_>>(), [&clip]);
    }
    // each shown for a while: a few stay, the newest ones
    for clip in 1..=12 {
        pool.turn_page();
        let start = Instant::now();
        while !pool.get(clip, &s, clip as i64 * 7, false).1 {
            assert!(start.elapsed().as_secs() < 20);
            std::thread::sleep(Duration::from_millis(3));
        }
        pool.thin_out();
    }
    let mut left: Vec<u64> = pool.streams.keys().copied().collect();
    left.sort_unstable();
    assert_eq!(left, [9, 10, 11, 12]);
    // two on screen and a third that is prepared, all of them slow: nobody of these goes
    pool.turn_page();
    (21..=22).for_each(|clip| _ = pool.get(clip, &s, 80, false));
    pool.prepare(23, &s, 0);
    pool.thin_out();
    assert!([21, 22, 23].iter().all(|c| pool.streams.contains_key(c)) && pool.streams.len() == 6);
    clear(&d);
}

#[test]
fn the_copy_somebody_waits_for_is_made_first() {
    let d = dir("first");
    let all: Vec<Media> = (1..=4).map(|i| Media { id: i, ..counted(&d, &format!("{i}.mp4"), "30", &[]) }).collect();
    all.iter().for_each(|m| _ = std::fs::remove_file(proxy_file(m)));
    let p = Proxies::default();
    let there = |n: usize| p.find(&spec(&all[n], Fps { num: 30, den: 1 }), 0).is_some();
    {
        let _turn = p.0.turn.lock().unwrap();
        p.keep(&all, u64::MAX);
        assert!(!there(1) && !there(2));
    }
    let start = Instant::now();
    let stage = |n: usize| p.0.list.lock().unwrap()[&all[n].path].index(0.0).is_some();
    let mut order: Vec<usize> = vec![];
    while order.len() < 4 {
        assert!(start.elapsed().as_secs() < 60);
        (0..4).filter(|n| !order.contains(n) && stage(*n)).collect::<Vec<_>>().into_iter().for_each(|n| order.push(n));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(order, [2, 1, 0, 3], "the last one asked for, then the others, the rest as they come");
    drop(p);
    all.iter().for_each(|m| _ = std::fs::remove_file(proxy_file(m)));
    clear(&d);
}

#[test]
fn what_is_taken_in_can_be_opened_again() {
    let d = dir("limits");
    for (h, fine) in [(32768, true), (32770, false)] {
        let f = d.join(format!("{h}.png"));
        make(&["-f", "lavfi", "-i", &format!("color=gray:s=16x{h}"), "-frames:v", "1", "-pix_fmt", "gray"], &f);
        let r = probe(&f);
        assert_eq!(r.is_ok(), fine, "{r:?}");
        let m = r.unwrap_or(Media { id: 1, path: f, video: true, still: true, w: 1080, h: 40000, ..Default::default() });
        let p = Project { media: vec![Media { id: 1, ..m.clone() }], next_id: 2, ..Default::default() };
        p.save(&d.join("p.rustcut")).unwrap();
        assert_eq!(Project::load(&d.join("p.rustcut")).unwrap().media[0].h, m.h);
    }
    let f = d.join("clock.mkv");
    let late = ["-vf", "setpts='if(eq(N,29),2e7/TB,PTS)'", "-fps_mode", "passthrough", "-pix_fmt", "yuv420p"];
    make(&["-f", "lavfi", "-i", "color=gray:s=64x36:r=30:d=1"].into_iter().chain(late).collect::<Vec<_>>(), &f);
    let m = Media { id: 1, ..probe(&f).unwrap() };
    assert!(m.dur > 0.0 && m.dur <= MOST_SECONDS, "{}", m.dur);
    let mut p = Project { media: vec![Media { dur: 2e7, ..m }], next_id: 2, ..Default::default() };
    p.check().unwrap();
    assert_eq!(p.media[0].dur, MOST_SECONDS);
    clear(&d);
}

/// ends every ffmpeg that has this file open
#[cfg(target_os = "linux")]
pub fn kill(path: &Path) {
    let _ = std::process::Command::new("pkill").args(["-KILL", "-f"]).arg(path).status();
}

#[test]
#[cfg(target_os = "linux")]
fn an_ffmpeg_that_dies_is_not_the_end_of_the_file() {
    let d = dir("dies");
    let f = d.join("long.mp4");
    make(&["-f", "lavfi", "-i", "testsrc=s=64x36:r=30:d=60", "-pix_fmt", "yuv420p"], &f);
    let m = probe(&f).unwrap();
    // it is started again a few times, so every one of them has to die
    let on = std::sync::atomic::AtomicBool::new(true);
    std::thread::scope(|s| {
        s.spawn(|| {
            while on.load(std::sync::atomic::Ordering::Relaxed) {
                kill(&f);
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let mut s = Stream::open(Spec { w: 640, h: 360, ..spec(&m, Fps { num: 30, den: 1 }) }, 0, 0, 1, true);
        let right = (0..1800).take_while(|k| s.get(*k, true, |_, _| {}).1).count();
        on.store(false, std::sync::atomic::Ordering::Relaxed);
        assert!(right < 1800, "the last picture stood still, and nobody said so");
    });
    // half a way is none, and nothing of it is kept
    let once = std::cell::Cell::new(false);
    let r = super::steady::look(&m, |_| (!once.replace(true)).then(|| kill(&f)).unwrap_or_default());
    assert!(r.is_none() && super::steady::load(&m).is_none());
    assert!(super::steady::look(&m, |_| ()).is_some());
    clear(&d);
}

#[test]
fn a_failed_look_into_a_file_is_not_remembered() {
    let d = dir("nolook");
    let f = d.join("a.ts");
    make(&["-f", "lavfi", "-i", "testsrc=s=64x36:r=30:d=1", "-pix_fmt", "yuv420p"], &f);
    // what is left when ffprobe did not start
    assert_eq!(super::inside::note(&f, &serde_json::Value::Null).start, 0.0);
    assert!(inside(&f).start > 1.0);
    clear(&d);
}

#[test]
fn unknown_colours_are_read_as_rec_709() {
    let of = |matrix| scaled(Path::new("a.mp4"), Some(matrix), false, (64, 36), "area", Some("bt709"), "");
    assert_eq!(of("ycgco"), of("bt709"));
    assert_ne!(of("bt601"), of("bt709"));
}
