use super::*;
use crate::audio::Bank;
use crate::media::tests::{counter, dir, make, proxies, proxy_file};
use crate::media::{ffmpeg, probe};
use crate::model::*;
use crate::render::{Gpu, Renderer};
use std::path::{Path, PathBuf};
use std::process::Stdio;

fn decode(path: &Path, args: &[&str]) -> Vec<u8> {
    let o = ffmpeg().arg("-i").arg(path).args(args).arg("-").stdout(Stdio::piped()).output().unwrap();
    o.stdout
}
pub fn put(p: &mut Project, track: usize, file: &Path, start: i64, len: i64, src: i64) -> Id {
    let id = p.id();
    let id = if let Some(m) = p.media.iter().find(|m| m.path == file) {
        m.id
    } else {
        p.media.push(Media { id, ..probe(file).unwrap() });
        id
    };
    let clip = p.id();
    let c = Clip { src_in: p.fps.secs(src), ..Clip::new(clip, Kind::Media(id), start, len) };
    p.tracks[track].clips.push(c);
    clip
}
fn go(p: &Project, out: &Path, change: impl FnOnce(&mut Settings)) -> Result<PathBuf, String> {
    let mut s = Settings {
        path: out.into(),
        format: Format::H264,
        w: p.w,
        h: p.h,
        fps: p.fps,
        encoder: "libx264".into(),
        quality: 95,
        bitrate: None,
        range: None,
    };
    change(&mut s);
    let prog = Progress::default();
    run(p, &s, Gpu::headless().unwrap(), &Bank::default(), &prog);
    prog.end.lock().unwrap().take().unwrap()
}

#[test]
fn every_frame_and_sample_lands_right() {
    let d = dir("export");
    let src = d.join("a.mp4");
    // sound: one beep of 0.1 s at each full second, frame numbers in the picture
    let mut c = counter("30", 100);
    c.extend(["-f", "lavfi", "-i", "aevalsrc='0.5*sin(6283*t)*lt(mod(t,1),0.1)':d=3.34:s=48000"].map(String::from));
    let at = c.iter().position(|a| a == "-frames:v").unwrap();
    let n: Vec<_> = c.drain(at..at + 2).collect();
    c.extend(n);
    c.extend(
        ["-c:v", "libx264", "-qp", "4", "-pix_fmt", "yuv420p", "-color_range", "tv", "-c:a", "pcm_s16le", "-f", "mov"].map(String::from),
    );
    make(&c.iter().map(|s| s.as_str()).collect::<Vec<_>>(), &src);

    let mut p = Project { w: 320, h: 180, magnetic: false, ..Default::default() };
    put(&mut p, 0, &src, 0, 20, 50); // beep at source frame 60 -> 10
    let back = put(&mut p, 0, &src, 20, 10, 5);
    p.clip_mut(back).unwrap().reverse = true;
    put(&mut p, 0, &src, 45, 30, 25); // gap before it, beep at source frame 30 -> 50
    let out = d.join("o.mp4");
    go(&p, &out, |_| {}).unwrap();
    let grey = decode(&out, &["-f", "rawvideo", "-pix_fmt", "yuv420p"]);
    let size = 320 * 180 * 3 / 2;
    assert_eq!(grey.len() / size, 75);
    for f in 0..75 {
        let y = grey[f * size + 320 * 90 + 160] as f64;
        let n = match f {
            0..20 => 50 + f as i64,
            20..30 => 14 - (f as i64 - 20),
            30..45 => 0,
            _ => 25 + f as i64 - 45,
        };
        assert!((y - (16 + 2 * n) as f64).abs() <= 1.0, "frame {f}: {y} instead of {}", 16 + 2 * n);
    }
    let pcm = decode(&out, &["-f", "s16le", "-ac", "1", "-ar", "48000"]);
    let pcm: Vec<i16> = bytemuck::cast_slice(&pcm).to_vec();
    let loud = |from: usize| (from..pcm.len()).find(|&i| pcm[i].unsigned_abs() > 2000).unwrap() as f64 / 1600.0;
    assert!((loud(0) - 10.0).abs() < 0.1, "first beep at frame {}", loud(0));
    assert!((loud(30 * 1600) - 50.0).abs() < 0.1, "second beep at frame {}", loud(30 * 1600));

    // other frame rate, other container, only a part
    let out = d.join("half.mkv");
    go(&p, &out, |s| (s.fps, s.range) = (Fps { num: 15, den: 1 }, Some((0, 20)))).unwrap();
    assert_eq!(decode(&out, &["-f", "rawvideo", "-pix_fmt", "yuv420p"]).len() / size, 10);
    for ext in ["gif", "png", "wav", "mp3"] {
        let f = Format::ALL.iter().find(|f| f.2 == ext).unwrap().0;
        let out = d.join(format!("o.{ext}"));
        go(&p, &out, |s| s.format = f).unwrap();
        assert!(std::fs::metadata(out).unwrap().len() > 100);
    }

    // a failed export leaves the old file and no leftovers
    let old = d.join("old.mp4");
    std::fs::write(&old, "precious").unwrap();
    assert!(go(&p, &old, |s| s.encoder = "nonsense".into()).is_err());
    assert_eq!(std::fs::read(&old).unwrap(), b"precious");
    assert!(std::fs::read_dir(&d).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().contains("part")));
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn exports_never_use_proxies() {
    let d = dir("noproxy");
    let (src, other) = (d.join("grey.mp4"), d.join("red.mp4"));
    for (color, f) in [("gray", &src), ("red", &other)] {
        make(&["-f", "lavfi", "-i", &format!("color={color}:s=320x180:r=30:d=1"), "-c:v", "libx264", "-pix_fmt", "yuv420p"], f);
    }
    let mut p = Project { w: 320, h: 180, ..Default::default() };
    put(&mut p, 0, &src, 0, 30, 0);
    // a proxy with the wrong picture in it, so it shows when one is used
    let wrong = probe(&other).unwrap();
    drop(proxies(std::slice::from_ref(&wrong)));
    std::fs::rename(proxy_file(&wrong), proxy_file(&p.media[0])).unwrap();
    let small = proxies(&p.media);

    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    r.pool.use_proxies(&small, true);
    let mut middle = |wait: bool| {
        r.pool.step = if wait { 0 } else { -1 };
        while !r.draw(&p, 10, (320, 180), wait) {}
        let px = r.grab(false).read(&gpu).unwrap();
        [0, 1, 2].map(|i| px[(90 * 320 + 160) * 4 + i])
    };
    let red = middle(false);
    assert!(red[0] > 200 && red[1] < 40, "the wrong proxy is not used: {red:?}");
    // what an export asks for is always the real one, even from a pool that has proxies
    let grey = middle(true);
    assert!(grey.iter().all(|v| v.abs_diff(128) < 4), "{grey:?}");
    for name in ["o.mp4", "o.png"] {
        let out = d.join(name);
        go(&p, &out, |s| s.format = if name.ends_with("png") { Format::Png } else { Format::H264 }).unwrap();
        let px = decode(&out, &["-f", "rawvideo", "-pix_fmt", "rgb24"]);
        assert!(!px.is_empty() && px.iter().all(|v| v.abs_diff(128) < 6), "{name}");
    }
    std::fs::remove_file(proxy_file(&p.media[0])).unwrap();
    std::fs::remove_dir_all(d).unwrap();
}
