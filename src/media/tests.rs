use super::*;
use crate::model::*;
use std::path::{Path, PathBuf};
use std::process::Stdio;

pub fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rustcut-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
pub fn make(args: &[&str], out: &Path) {
    let r = ffmpeg().args(args).arg(out).stderr(Stdio::piped()).output().unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
}
/// frame n is a flat grey of 16 + n * 2, so a decoded frame tells its own number
pub fn counter(fps: &str, n: u32) -> Vec<String> {
    let src = format!("color=black:s=320x180:r={fps}:d=1000,format=yuv420p,geq=lum='16+2*N':cb=128:cr=128");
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
    std::fs::remove_dir_all(d).unwrap();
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
    // what was seen is kept, and counted once
    until(&mut pool, 66);
    assert_eq!(pool.bytes, pool.recent.values().map(|f| f.data.len()).sum::<usize>());
    std::fs::remove_dir_all(d).unwrap();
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
    std::fs::remove_dir_all(d).unwrap();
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
    std::fs::remove_dir_all(d).unwrap();
}
