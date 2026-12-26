use super::*;
use crate::audio::{Bank, By};
use crate::media::tests::{clear, counter, dir, make, proxies, proxy_file};
use crate::media::{ffmpeg, probe, tool};
use crate::model::*;
use crate::render::{Gpu, Renderer};
use std::path::{Path, PathBuf};
use std::process::Stdio;

pub fn decode(path: &Path, args: &[&str]) -> Vec<u8> {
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
fn settings(p: &Project) -> Settings {
    Settings { replace: true, encoder: "libx264".into(), quality: 95, ..Settings::new(p, PathBuf::new(), Format::H264) }
}
pub fn go(p: &Project, out: &Path, change: impl FnOnce(&mut Settings)) -> Result<PathBuf, String> {
    let mut s = Settings { path: out.into(), ..settings(p) };
    change(&mut s);
    let prog = Progress::default();
    run(p, &s, Gpu::headless().unwrap(), &Bank::default(), &prog);
    prog.end.lock().unwrap().take().unwrap()
}

/// one beep of 0.1 s at each full second, frame numbers in the picture
fn beeps(src: &Path) {
    let mut c = counter("30", 100);
    c.extend(["-f", "lavfi", "-i", "aevalsrc='0.5*sin(6283*t)*lt(mod(t,1),0.1)':d=3.34:s=48000"].map(String::from));
    let at = c.iter().position(|a| a == "-frames:v").unwrap();
    let n: Vec<_> = c.drain(at..at + 2).collect();
    c.extend(n);
    c.extend(
        ["-c:v", "libx264", "-qp", "4", "-pix_fmt", "yuv420p", "-color_range", "tv", "-c:a", "pcm_s16le", "-f", "mov"].map(String::from),
    );
    make(&c.iter().map(|s| s.as_str()).collect::<Vec<_>>(), src);
}

#[test]
fn every_frame_and_sample_lands_right() {
    let d = dir("export");
    let src = d.join("a.mp4");
    beeps(&src);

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
    assert!(go(&p, &old, |s| s.encoder = "libnonsense".into()).is_err());
    assert_eq!(std::fs::read(&old).unwrap(), b"precious");
    assert!(std::fs::read_dir(&d).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().contains("part")));
    crate::media::tests::clear(&d);
}

#[test]
fn music_that_is_longer_ends_with_the_last_picture() {
    let d = dir("ends");
    let (film, song) = (d.join("film.mp4"), d.join("song.wav"));
    let mut c = counter("30", 60);
    c.extend(["-c:v", "libx264", "-qp", "4", "-pix_fmt", "yuv420p", "-color_range", "tv"].map(String::from));
    make(&c.iter().map(|s| s.as_str()).collect::<Vec<_>>(), &film);
    make(&["-f", "lavfi", "-i", "aevalsrc='0.5*sin(6283.185*t)|0.5*sin(6283.185*t)':d=4:s=48000"], &song);
    let mut p = Project { w: 320, h: 180, magnetic: false, ..Default::default() };
    put(&mut p, 0, &film, 0, 60, 0);
    put(&mut p, 1, &song, 0, 105, 0);
    // on a locked track too
    p.tracks[1].lock = true;

    // the greys of all pictures in it, and the loudest sample in each half of a frame
    let look = |p: &Project, range: Option<(i64, i64)>| {
        let (video, sound) = (d.join("o.mp4"), d.join("o.wav"));
        go(p, &video, |s| s.range = range).unwrap();
        go(p, &sound, |s| (s.format, s.range) = (Format::Wav, range)).unwrap();
        let grey = decode(&video, &["-f", "rawvideo", "-pix_fmt", "yuv420p"]);
        let size = 320 * 180 * 3 / 2;
        let grey: Vec<u8> = grey.chunks(size).map(|f| f[320 * 90 + 160]).collect();
        let long = probe(&video).unwrap().dur;
        assert!((long - grey.len() as f64 / 30.0).abs() < 0.03, "sound and picture are as long: {long} s, {} pictures", grey.len());
        let pcm = decode(&sound, &["-f", "s16le"]);
        let pcm: Vec<i16> = bytemuck::cast_slice(&pcm).to_vec();
        let top = |c: &[i16]| c.iter().map(|v| v.unsigned_abs()).max().unwrap() as f32 / 32768.0;
        (grey, pcm.len() / 2, pcm.chunks(1600).map(top).collect::<Vec<_>>())
    };
    let near = |v: f32, want: f32| assert!((v - want).abs() < 0.02, "{v} instead of {want}");
    let whole = p.clone();
    let (grey, samples, top) = look(&p, None);
    assert_eq!((grey.len(), samples), (60, 96_000), "two seconds, to the sample");
    assert!((grey[59] as i32 - (16 + 2 * 59)).abs() <= 1, "the last picture is the last of the film: {}", grey[59]);
    // half a second before the end it is half as loud, and silent at last
    near(top[50], 0.5);
    near(top[89], 0.25);
    assert!(top[119] < 0.01, "{}", top[119]);
    assert_eq!(p, whole, "nothing in the project is changed");

    // all of the music: black to its end, and no fade
    p.sound_end = true;
    let (grey, samples, top) = look(&p, None);
    assert_eq!((grey.len(), samples), (105, 168_000));
    assert!((grey[59] as i32 - (16 + 2 * 59)).abs() <= 1 && grey[60..].iter().all(|y| *y <= 17), "{:?}", &grey[58..62]);
    near(top[119], 0.5);
    near(top[209], 0.5);

    // An end that somebody marked is theirs, also behind the last picture. One that is only there does not count.
    p.sound_end = false;
    p.range = Some((30, 90));
    let (grey, samples, top) = look(&p, p.range);
    assert_eq!((grey.len(), samples), (60, 96_000));
    assert!(grey[29] > 100 && grey[30] <= 17);
    near(top[59], 0.5);
    near(top[119], 0.5);
    near(look(&p, None).2[89], 0.25);
    // at another frame rate
    go(&p, &d.join("half.mp4"), |s| s.fps = Fps { num: 15, den: 1 }).unwrap();
    assert_eq!(probe(&d.join("half.mp4")).unwrap().dur, 2.0);
    // without a picture the sound is all there is
    p.tracks[0].clips.clear();
    p.range = None;
    let sound = d.join("alone.wav");
    go(&p, &sound, |s| s.format = Format::Wav).unwrap();
    assert_eq!(decode(&sound, &["-f", "s16le"]).len() / 4, 168_000);
    clear(&d);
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
    drop((r, small)); // Windows does not delete what they have open
    std::fs::remove_file(proxy_file(&p.media[0])).unwrap();
    clear(&d);
}

/// a second of moving colours, and of sound when asked for
fn clip(d: &Path, name: &str, secs: &str, sound: bool) -> PathBuf {
    let f = d.join(name);
    let mut a = vec!["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30"];
    if sound {
        a.extend(["-f", "lavfi", "-i", "sine=r=48000"]);
    }
    make(&[&a[..], &["-t", secs, "-c:v", "libx264", "-pix_fmt", "yuv420p"]].concat(), &f);
    f
}
fn leftovers(d: &Path) -> Vec<String> {
    let all = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
    all.filter(|n| n.contains(".part")).collect()
}

#[test]
fn odd_sizes_rates_and_encoders() {
    let d = dir("odd");
    let src = clip(&d, "a.mp4", "1", false);
    let mut p = Project { w: 641, h: 359, ..Default::default() };
    put(&mut p, 0, &src, 0, 30, 0);
    let ntsc = Fps { num: 24000, den: 1001 };
    for (format, enc, w, h, fps, frames) in [
        (Format::H264, "libx264", 641, 359, ntsc, 24),
        (Format::Hevc, "libx265", 333, 187, ntsc, 24),
        (Format::Av1, "libsvtav1", 1366, 767, ntsc, 24),
        (Format::H264, "libx264", 3840, 2160, p.fps, 30),
        (Format::Hevc, "libx265", 16, 1000, p.fps, 30),
        (Format::Av1, "libsvtav1", 70, 65, p.fps, 30),
        (Format::Gif, "", 101, 77, p.fps, 30),
    ] {
        let out = d.join(format!("{enc}{w}.{}", format.ext()));
        let r = go(&p, &out, |s| (s.format, s.encoder, s.w, s.h, s.fps, s.quality) = (format, enc.into(), w, h, fps, 50));
        r.unwrap_or_else(|e| panic!("{enc} {w}x{h}: {e}"));
        let m = probe(&out).unwrap();
        assert_eq!((m.w, m.h, m.audio), (w / 2 * 2, h / 2 * 2, false), "{enc}");
        let n = decode(&out, &["-vf", "scale=2:2,format=gray", "-f", "rawvideo"]).len() / 4;
        assert_eq!(n, frames, "{enc} {w}x{h}");
        assert!(format == Format::Gif || (m.fps - fps.f64()).abs() < 0.001, "{enc}: {}", m.fps);
    }
    let r = go(&p, &d.join("big.mp4"), |s| s.w = 1 << 20);
    assert!(r.unwrap_err().contains("not possible"));
    crate::media::tests::clear(&d);
}

#[test]
fn sound_longer_than_the_picture() {
    let d = dir("longer");
    let src = clip(&d, "a.mp4", "2", true);
    let mut p = Project { w: 320, h: 180, ..Default::default() };
    put(&mut p, 0, &src, 0, 15, 0);
    put(&mut p, 1, &src, 0, 60, 0);
    let out = d.join("o.mp4");
    // the range reaches past the end
    go(&p, &out, |s| s.range = Some((0, 500))).unwrap();
    assert_eq!(decode(&out, &["-vf", "scale=2:2,format=gray", "-f", "rawvideo"]).len() / 4, 60);
    let samples = decode(&out, &["-f", "s16le", "-ac", "1"]).len() / 2;
    assert!(samples.abs_diff(96000) < 1200, "{samples}");
    crate::media::tests::clear(&d);
}

#[test]
fn trouble_is_named_and_cleaned_up() {
    let d = dir("trouble");
    let src = clip(&d, "a.mp4", "2", true);
    let mut p = Project { w: 320, h: 180, ..Default::default() };
    let id = put(&mut p, 0, &src, 0, 60, 0);
    let e = go(&p, &d.join("nowhere/o.mp4"), |_| {}).unwrap_err();
    assert!(e.contains("could not write to"), "{e}");
    // never over the footage itself
    let before = std::fs::read(&src).unwrap();
    assert!(go(&p, &src, |_| {}).unwrap_err().contains("replace a.mp4"));
    assert_eq!(std::fs::read(&src).unwrap(), before);
    // a folder in the way stands for a file that a player keeps open
    let taken = d.join("taken.mp4");
    std::fs::create_dir_all(taken.join("x")).unwrap();
    assert_eq!(go(&p, &taken, |_| {}).unwrap(), d.join("taken 2.mp4"));

    // cancel in the middle: quick, nothing left, no ffmpeg running
    p.clip_mut(id).unwrap().len = 100_000;
    let out = d.join("cancel me.mp4");
    let s = Settings { path: out.clone(), w: 1920, h: 1080, quality: 50, ..settings(&p) };
    let (prog, bank) = (Progress::default(), Bank::default());
    std::thread::scope(|t| {
        t.spawn(|| run(&p, &s, Gpu::headless().unwrap(), &bank, &prog));
        while prog.done.load(std::sync::atomic::Ordering::Relaxed) < 5 {
            assert!(prog.end.lock().unwrap().is_none());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // the hard case: an encoder that hangs, and everything before it waits
        // the number in its folder is ours: other checkouts may be running the same test
        #[cfg(target_os = "linux")]
        let mine = format!("{}.*cancel me", std::process::id());
        #[cfg(target_os = "linux")]
        let signal = |name: &str| std::process::Command::new("pkill").args([name, "-f", &mine]).status().unwrap();
        #[cfg(target_os = "linux")]
        {
            assert!(signal("-STOP").success());
            std::thread::sleep(std::time::Duration::from_millis(700));
        }
        prog.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        #[cfg(target_os = "linux")]
        {
            let t = std::time::Instant::now();
            while prog.end.lock().unwrap().is_none() && t.elapsed().as_secs() < 15 {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let quick = prog.end.lock().unwrap().is_some();
            signal("-KILL"); // or a failure would hang the tests too
            assert!(quick, "cancel waits for an encoder that hangs");
        }
    });
    assert_eq!(prog.end.lock().unwrap().take().unwrap(), Err(CANCELLED.into()));
    assert!(!out.exists());
    #[cfg(target_os = "linux")]
    for e in std::fs::read_dir("/proc").unwrap().flatten() {
        let c = std::fs::read(e.path().join("cmdline")).unwrap_or_default();
        let c = String::from_utf8_lossy(&c);
        assert!(!(c.contains(&std::process::id().to_string()) && c.contains("cancel me")), "ffmpeg still runs");
    }

    std::fs::remove_file(&src).unwrap();
    assert!(go(&p, &out, |_| {}).unwrap_err().contains("a.mp4 is missing"));
    assert_eq!(leftovers(&d), Vec::<String>::new());
    crate::media::tests::clear(&d);
}

#[test]
fn estimates_and_explanations() {
    let p = Project { w: 1920, h: 1080, ..Default::default() };
    let s = |format, quality, bitrate| Settings { quality, bitrate, ..Settings::new(&p, PathBuf::new(), format) };
    assert_eq!(estimate(&s(Format::H264, 0, Some(8000)), 300), 10_320_000);
    assert!(estimate(&s(Format::H264, 80, None), 300) > 2 * estimate(&s(Format::H264, 40, None), 300));
    assert!(explain("av_write: No space left on device").starts_with("The disk is full"));
    assert_eq!(explain("Svt[info]: hello"), "ffmpeg could not write the file.");
}

#[test]
fn other_files_are_only_replaced_when_allowed() {
    let d = dir("taken");
    let mut p = Project { w: 64, h: 36, ..Default::default() };
    let id = p.id();
    p.insert(0, Clip::new(id, Kind::Text(TextStyle::default()), 0, 3));
    let out = d.join("mine.mp4");
    std::fs::write(&out, "precious").unwrap();
    std::fs::write(d.join("mine 2.mp4"), "also").unwrap();
    assert_eq!(go(&p, &out, |s| s.replace = false).unwrap(), d.join("mine 3.mp4"));
    assert_eq!(std::fs::read(&out).unwrap(), b"precious");
    assert_eq!(go(&p, &out, |s| s.replace = true).unwrap(), out);
    assert!(std::fs::metadata(&out).unwrap().len() > 100);
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3, "nothing else is left");
    // what another rustcut is just writing
    let other = d.join("mine.part.mp4");
    std::fs::write(&other, "half").unwrap();
    assert_eq!(go(&p, &out, |s| s.replace = false).unwrap(), d.join("mine 4.mp4"));
    assert_eq!((std::fs::read(&other).unwrap(), std::fs::read_dir(&d).unwrap().count()), (b"half".to_vec(), 5));
    crate::media::tests::clear(&d);
}

#[test]
fn an_encoder_that_gives_up_is_replaced() {
    let d = dir("giveup");
    let f = d.join("a.png");
    make(&["-f", "lavfi", "-i", "color=red:s=320x180", "-frames:v", "1"], &f);
    let mut p = Project { w: 320, h: 180, ..Default::default() };
    put(&mut p, 0, &f, 0, 60, 0);
    // the first of these that is not in this PC, somebody might have a card
    let has = working(Format::H264);
    let missing = ["h264_nvenc", "h264_amf", "h264_qsv"].into_iter().find(|e| !has.contains(e)).unwrap();
    let mut set = Settings { encoder: missing.into(), path: d.join("o.mp4"), ..settings(&p) };
    let prog = Progress::default();
    let gpu = Gpu::headless().unwrap();
    run(&p, &set, gpu.clone(), &Bank::default(), &prog);
    prog.end.lock().unwrap().take().unwrap().unwrap();
    assert_eq!((prog.encoder.lock().unwrap().as_str(), prog.done.load(std::sync::atomic::Ordering::Relaxed)), ("libx264", 60));
    assert!(prog.note.lock().unwrap().as_ref().unwrap().contains("processor"));
    assert_eq!(probe(&set.path).unwrap().dur, 2.0);
    // what has nothing to do with the encoder is not tried twice
    set.path = d.join("not here/o.mp4");
    let prog = Progress::default();
    run(&p, &set, gpu, &Bank::default(), &prog);
    assert!(prog.end.lock().unwrap().take().unwrap().is_err() && prog.note.lock().unwrap().is_none());
    clear(&d);
}

#[test]
fn markers_are_chapters_of_the_file() {
    let d = dir("chapters");
    let f = d.join("a.png");
    make(&["-f", "lavfi", "-i", "color=red:s=320x180", "-frames:v", "1"], &f);
    let mut p = Project { w: 320, h: 180, ..Default::default() };
    put(&mut p, 0, &f, 0, 150, 0);
    for (t, name) in [(30, "Ферма; a=b #1"), (90, "back\\slash")] {
        p.markers.push(Marker { t, name: name.into(), ..Default::default() });
    }
    let read = |path: &Path| {
        let out = tool("ffprobe").args(["-v", "error", "-show_chapters", "-of", "json"]).arg(path).stdout(Stdio::piped()).output().unwrap();
        let j: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let all = j["chapters"].as_array().unwrap().clone();
        let secs = |v: &serde_json::Value| v.as_str().unwrap().parse::<f64>().unwrap();
        all.iter()
            .map(|c| (secs(&c["start_time"]), secs(&c["end_time"]), c["tags"]["title"].as_str().unwrap().to_string()))
            .collect::<Vec<_>>()
    };
    let out = go(&p, &d.join("o.mp4"), |s| s.chapters = true).unwrap();
    let name = |s: &str| s.to_string();
    assert_eq!(read(&out), [(0.0, 1.0, name("Start")), (1.0, 3.0, name("Ферма; a=b #1")), (3.0, 5.0, name("back\\slash"))]);
    // only a part of it, at another frame rate
    let out = go(&p, &d.join("part.mp4"), |s| (s.chapters, s.range, s.fps) = (true, Some((60, 120)), Fps { num: 60, den: 1 })).unwrap();
    assert_eq!(read(&out), [(0.0, 1.0, name("Start")), (1.0, 2.0, name("back\\slash"))]);
    assert_eq!(read(&go(&p, &d.join("none.mp4"), |_| {}).unwrap()), []);
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 4, "nothing is left behind");
    clear(&d);
}

#[test]
fn surround_and_echoes_get_into_the_file() {
    let d = dir("wide");
    let src = d.join("t.wav");
    // a tone of its own for every speaker of 7.1, aac keeps only bass for the subwoofer
    let freq = |i: usize| if i == 4 { 60 } else { i * 300 };
    let tones = |n: usize| (1..=n).map(|i| format!("0.1*sin(2*PI*{}*t)", freq(i))).collect::<Vec<_>>().join("|");
    make(&["-f", "lavfi", "-i", &format!("aevalsrc={}:d=2:s=48000:c=7.1", tones(8)), "-c:a", "pcm_s16le"], &src);
    let power = |v: &[f32], freq: f32| {
        let (s, c) = v.iter().enumerate().fold((0f32, 0f32), |(s, c), (i, x)| {
            let a = std::f32::consts::TAU * freq * (i % 48000) as f32 / 48000.0;
            (s + x * a.sin(), c + x * a.cos())
        });
        2.0 * s.hypot(c) / v.len() as f32
    };
    let mut p = Project { w: 64, h: 36, ..Default::default() };
    put(&mut p, 1, &src, 0, 60, 0);
    for (speakers, n) in [(Speakers::Seven, 8usize), (Speakers::Five, 6), (Speakers::Stereo, 2), (Speakers::Mono, 1)] {
        p.speakers = speakers;
        for (format, ext) in [(Format::Wav, "wav"), (Format::Flac, "flac"), (Format::H264, "mp4"), (Format::Mp3, "mp3")] {
            let out = d.join(format!("{n}.{ext}"));
            go(&p, &out, |s| s.format = format).unwrap();
            let n = if format == Format::Mp3 { n.min(2) } else { n };
            let m = probe(&out).unwrap();
            assert_eq!(m.sounds[0].channels as usize, n, "{out:?}");
            let raw = decode(&out, &["-f", "f32le", "-c:a", "pcm_f32le"]);
            let all: &[f32] = &raw.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect::<Vec<_>>();
            for c in 0..n.max(6) {
                let one: Vec<f32> = all.iter().skip(c + 24000 * n).step_by(n).take(48000).copied().collect();
                let heard: Vec<usize> = (1..=8).filter(|k| power(&one, freq(*k) as f32) > 0.03).collect();
                match n {
                    8 => assert_eq!(heard, [c + 1], "{out:?}"),
                    // sides and back come out of the same two
                    6 if c >= 4 => assert_eq!(heard, [c + 1, c + 3], "{out:?}"),
                    6 => assert_eq!(heard, [c + 1], "{out:?}"),
                    _ => {}
                }
            }
        }
    }
    // folded down on request, and the echo of the last clip is part of the file
    p.speakers = Speakers::Five;
    let c = p.tracks[1].clips.last_mut().unwrap();
    slowed().into_iter().for_each(|e| _ = c.add_sound_effect(e));
    let out = d.join("two.flac");
    go(&p, &out, |s| (s.format, s.stereo) = (Format::Flac, true)).unwrap();
    let m = probe(&out).unwrap();
    assert_eq!(m.sounds[0].channels, 2);
    assert!((m.dur - 6.5).abs() < 0.05, "2 s of clip and 4.5 s of echo, not {}", m.dur);
    clear(&d);
}

#[test]
fn sound_and_picture_stay_together_in_ramps() {
    let d = dir("rampsync");
    let src = d.join("a.mp4");
    beeps(&src);
    let ready = Ramp::ready();
    let shape = |name: &str| ready.iter().find(|r| r.0 == name).unwrap().1.clone();
    for name in ["Montage", "Hero", "Ramp up", "Ramp down", "steady", "keys"] {
        for (tape, reverse) in [(true, false), (false, false), (false, true)] {
            let mut p = Project { w: 320, h: 180, magnetic: false, ..Default::default() };
            let id = put(&mut p, 0, &src, 0, 90, 5);
            match name {
                "steady" => p.set_speed(id, 0.6),
                _ => {
                    let part = p.clip(id).unwrap().part(p.fps);
                    let shape = shape(if name == "keys" { "Hero" } else { name });
                    p.set_ramp(id, Some(Ramp::new(&shape, part, false)));
                }
            }
            if name == "keys" {
                p.remap(id);
            }
            let c = p.clip_mut(id).unwrap();
            c.tape = tape;
            if reverse {
                c.turn_around();
            }
            let c = c.clone();
            let out = d.join("o.mp4");
            go(&p, &out, |_| {}).unwrap();
            let grey = decode(&out, &["-f", "rawvideo", "-pix_fmt", "yuv420p"]);
            let number = |f: i64| (grey[f.min(c.len - 1) as usize * 86400 + 320 * 90 + 160] as f64 - 16.0) / 2.0;
            // before the first frame as if it went on
            let shows = |f: i64| if f < 0 { 2.0 * number(0) - number(-f) } else { number(f) };
            let pcm: Vec<i16> = bytemuck::pod_collect_to_vec(&decode(&out, &["-f", "s16le", "-ac", "1", "-ar", "48000"]));
            let loud: Vec<usize> = (0..pcm.len()).filter(|&i| pcm[i].unsigned_abs() > 3000).collect();
            // where it gets loud after 40 ms of silence
            let starts = loud.iter().enumerate().filter(|(i, at)| *i == 0 || *at - loud[i - 1] > 1920).map(|(_, at)| *at as f64 / 1600.0);
            let starts: Vec<f64> = starts.collect();
            assert_eq!(starts.len(), 3, "{name} tape {tape} reverse {reverse}: {starts:?}");
            for (n, at) in starts.into_iter().enumerate() {
                // backwards the end of a beep comes first, it lies in the third frame
                let beep = if reverse { (3 - n) as f64 * 30.0 + 2.5 } else { (n + 1) as f64 * 30.0 };
                let (a, b) = (shows(at.floor() as i64 - 1), shows(at.floor() as i64 + 1));
                let (a, b) = (a.min(b) - 0.6, a.max(b) + 0.6);
                assert!((a..=b).contains(&beep), "{name} tape {tape} reverse {reverse}: frame {beep} is heard at {at}, seen is {a} to {b}");
            }
        }
    }
    crate::media::tests::clear(&d);
}

/// What is seen while editing has to be what comes out: transitions on every side of a cut, some that need random numbers or a
/// second pass, and an echo, which the export has to collect from frames that are long gone.
#[test]
fn transitions_come_out_as_the_preview_shows_them() {
    let d = dir("turnout");
    let make_one = |name: &str, what: &str| {
        let f = d.join(name);
        make(&["-f", "lavfi", "-i", what, "-c:v", "libx264", "-qp", "4", "-g", "30", "-pix_fmt", "yuv420p"], &f);
        f
    };
    let a = make_one("a.mp4", "testsrc2=s=640x360:r=30:d=3");
    let b = make_one("b.mp4", "testsrc=s=640x360:r=30:d=3");
    let mut p = Project { w: 640, h: 360, ..Default::default() };
    let kinds = [("to_blur", Sits::Middle), ("to_glitch", Sits::Before), ("to_burn", Sits::After), ("to_page", Sits::Middle)];
    put(&mut p, 0, &a, 0, 30, 5);
    for (i, (key, sits)) in kinds.into_iter().enumerate() {
        // the last one begins with its file, so there the first picture stands still
        let from = if i == 3 { 0 } else { 20 };
        let id = put(&mut p, 0, if i % 2 == 0 { &b } else { &a }, 30 + 30 * i as i64, 30, from);
        p.clip_mut(id).unwrap().trans = Some(Trans { sits, ..Trans::new(key, 14) });
    }
    let last = p.tracks[0].clips[4].id;
    p.clip_mut(last).unwrap().add_effect(EffectKind::find("echo").unwrap());
    let out = go(&p, &d.join("out.mp4"), |s| s.quality = 100).unwrap();
    let film = decode(&out, &["-pix_fmt", "rgba", "-f", "rawvideo"]);
    let size = 640 * 360 * 4;
    assert_eq!(film.len() / size, 150);

    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    r.pool.keep = 64 << 20;
    // Without the codec in between nothing at all may differ. The way of an export: a new renderer, from the start, and it waits.
    let mut like_export = Renderer::new(gpu.clone());
    let exact: Vec<Vec<u8>> = (0..150)
        .map(|f| {
            assert!(like_export.draw(&p, f, (640, 360), true));
            like_export.grab(false).read(&gpu).unwrap()
        })
        .collect();
    // as when somebody clicks about in the timeline
    let mut worst = (0.0, 0);
    for f in [30, 24, 33, 55, 59, 60, 63, 90, 92, 97, 103, 113, 118, 120, 126, 140, 27, 116] {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !r.draw(&p, f, (640, 360), false) {
            assert!(std::time::Instant::now() < end, "frame {f} never gets ready");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let seen = r.grab(false).read(&gpu).unwrap();
        assert!(seen == exact[f as usize], "frame {f} is another one in the export");
        let off = crate::render::tests::far(&film[f as usize * size..][..size], &seen, 640, 1);
        // the frame next to it is what one would get when anything was off by one
        let next = crate::render::tests::far(&film[(f as usize + 1) * size..][..size], &seen, 640, 1);
        println!("frame {f}: {off:.2}, the next one {next:.2}");
        assert!(off < next, "frame {f} of the file is the one after it");
        worst = if off > worst.0 { (off, f) } else { worst };
    }
    // The file keeps a quarter of the colours, how much that costs depends on the picture. The hard edges of a glitch are worst.
    assert!(worst.0 < 10.0, "frame {} is {} off", worst.1, worst.0);
    drop((r, like_export)); // their decoders have the files open
    clear(&d);
}

#[test]
fn materials_come_out_exactly() {
    let d = dir("material-files");
    // graphics cards do not agree on the last step of a mixed colour, white and black have to be right on all
    for (name, want, off) in [("White", [235, 128, 128], 1), ("Black", [16, 128, 128], 1), ("Green screen", [129, 96, 55], 2)] {
        let preset = MATERIAL_PRESETS.iter().find(|p| p.name == name).unwrap();
        let mut p = Project { w: 160, h: 284, ..Default::default() };
        let c = Clip { len: 12, ..preset.clip(p.fps, 0) };
        p.place_ground(Clip { id: 1, ..c });
        let out = d.join("o.mp4");
        go(&p, &out, |_| {}).unwrap();
        let yuv = decode(&out, &["-f", "rawvideo", "-pix_fmt", "yuv420p"]);
        let (luma, size) = (160 * 284, 160 * 284 * 3 / 2);
        assert_eq!(yuv.len() / size, 12, "{name}");
        for picture in yuv.chunks(size) {
            let (y, rest) = picture.split_at(luma);
            let (u, v) = rest.split_at(luma / 4);
            for (plane, want) in [y, u, v].into_iter().zip(want) {
                let (low, high) = (*plane.iter().min().unwrap(), *plane.iter().max().unwrap());
                assert!(low + off >= want && high <= want + off, "{name}: {low} to {high} instead of {want}");
            }
        }
    }
    clear(&d);
}

#[test]
fn shapes_keep_their_colours() {
    let d = dir("shapes");
    let mut p = Project { w: 640, h: 360, ..Default::default() };
    let colours = [[0xff, 0x3b, 0x30], [0xc8, 0x64, 0x32], [0x0a, 0x84, 0xff]];
    // three boxes next to each other, an arrow that draws itself over them
    for (i, c) in colours.into_iter().enumerate() {
        let x = (i as f32 + 0.5) * 16.0 / 27.0;
        let mut clip = ShapePreset::find("Rectangle").unwrap().drawn(p.fps, [x - 0.25, 0.1], [x + 0.25, 0.9], false, 16.0 / 9.0);
        clip.shape_mut().unwrap().set("colour", [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0]);
        (clip.id, clip.len) = (p.id(), 30);
        p.place_above(clip);
    }
    let mut arrow = ShapePreset::find("Arrow").unwrap().drawn(p.fps, [0.0, 0.5], [16.0 / 9.0, 0.5], false, 16.0 / 9.0);
    arrow.shape_mut().unwrap().set("ink", [1.0; 4]);
    arrow.draws_itself(Some(20));
    (arrow.id, arrow.len) = (p.id(), 30);
    p.place_above(arrow);
    let out = d.join("o.mp4");
    go(&p, &out, |_| {}).unwrap();
    let all = decode(&out, &["-f", "rawvideo", "-pix_fmt", "rgb24"]);
    let at = |f: usize, x: usize, y: usize| <[u8; 3]>::try_from(&all[((f * 360 + y) * 640 + x) * 3..][..3]).unwrap();
    let near = |a: [u8; 3], b: [u8; 3]| assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3), "{a:?} instead of {b:?}");
    for f in [0, 29] {
        for (i, c) in colours.into_iter().enumerate() {
            let x = ((i as f32 + 0.5) * 16.0 / 27.0 * 360.0) as usize;
            near(at(f, x, 80), c);
            near(at(f, x, 280), c);
            near(at(f, x, 10), [0; 3]);
        }
    }
    // not there yet, half way, all of it
    near(at(0, 107, 180), colours[0]);
    near(at(10, 107, 180), [255; 3]);
    near(at(10, 533, 180), colours[2]);
    near(at(29, 533, 180), [255; 3]);
    clear(&d);
}

#[test]
fn an_export_right_after_a_change_inside_of_a_compound_clip() {
    let d = dir("nestedexport");
    let src = d.join("src.mov");
    beeps(&src);
    let mut p = Project { w: 320, h: 180, magnetic: false, ..Default::default() };
    let a = put(&mut p, 0, &src, 0, 60, 0);
    let id = p.make_compound(&[a].into()).unwrap().0;
    let (line, main) = (p.media_of(p.clip(id).unwrap()).unwrap().id, p.open);
    // the same sounds are known already from the player, and one more use of it starts a second later
    let bank = Bank::default();
    bank.wait_all(&p, &Default::default()).unwrap();
    let mut c = Clip { id: p.id(), start: 60, len: 30, src_in: 1.0, ..p.clip(id).unwrap().clone() };
    c.muted = true;
    p.tracks[0].clips.push(c);
    p.open_line(line);
    p.slip(a, 15);
    p.clip_mut(a).unwrap().anim(Param::Volume).v = 0.5;
    p.open_line(main);
    let out = d.join("out.mp4");
    let prog = Progress::default();
    run(&p, &Settings { path: out.clone(), ..settings(&p) }, Gpu::headless().unwrap(), &bank, &prog);
    prog.end.lock().unwrap().take().unwrap().unwrap();
    let grey = decode(&out, &["-f", "rawvideo", "-pix_fmt", "yuv420p"]);
    let size = 320 * 180 * 3 / 2;
    assert_eq!(grey.len() / size, 90);
    for f in 0..90 {
        let n = if f < 60 { f + 15 } else { f - 60 + 30 + 15 };
        let v = grey[f * size + 90 * 320 + 160] as i32;
        assert!((v - (16 + 2 * n as i32)).abs() <= 2, "frame {f} shows {v}");
    }
    let pcm: Vec<i16> = bytemuck::pod_collect_to_vec(&decode(&out, &["-f", "s16le", "-ac", "1", "-ar", "48000"]));
    let loud = |from: f32| pcm[(from * 48000.0) as usize..][..2400].iter().map(|v| v.unsigned_abs()).max().unwrap() as f32 / 32768.0;
    // the beeps of the full seconds come half a second earlier now, at half their level
    assert!((loud(0.52) - 0.25).abs() < 0.03 && loud(0.1) < 0.01 && loud(1.1) < 0.01, "{} {} {}", loud(0.52), loud(0.1), loud(1.1));
    crate::media::tests::clear(&d);
}

#[test]
fn a_room_comes_out_as_the_preview_shows_it() {
    let d = dir("roomout");
    let a = d.join("a.mp4");
    make(&["-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=2", "-c:v", "libx264", "-qp", "4", "-pix_fmt", "yuv420p"], &a);
    let mut p = Project { w: 640, h: 360, ..Default::default() };
    put(&mut p, 0, &a, 0, 20, 0);
    let id = p.id();
    p.place_above(Clip::new(id, Kind::Text(TextStyle { text: "ROOM".into(), size: 300.0, ..Default::default() }), 0, 20));
    let ids = [id].into();
    for name in ["Title in a room", "Closer"] {
        let what = SPACE_PRESETS.iter().find(|w| w.name == name).unwrap();
        p.put_in_space(what, &ids, 0, 0.12).unwrap();
    }
    let cam = p.camera_at(0).unwrap().id;
    let blur = p.clip(cam).unwrap().effect(STAGE).unwrap().slot("blur", 0).unwrap();
    p.clip_mut(cam).unwrap().anim_mut(blur).unwrap().v = 0.6;
    p.shutter = 90.0;
    let out = go(&p, &d.join("out.mp4"), |s| s.quality = 100).unwrap();
    let film = decode(&out, &["-pix_fmt", "rgba", "-f", "rawvideo"]);
    let size = 640 * 360 * 4;
    assert_eq!(film.len() / size, 20);
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    // in any order, as when somebody clicks about
    for f in [12, 3, 18] {
        while !r.draw(&p, f, (640, 360), false) {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let seen = r.grab(false).read(&gpu).unwrap();
        let off = crate::render::tests::far(&film[f as usize * size..][..size], &seen, 640, 1);
        assert!(off < 6.0, "frame {f} is {off} off");
    }
    drop(r); // its decoders have the file open
    clear(&d);
}

#[test]
fn a_360_video_says_so() {
    let d = dir("export_globe");
    let film = clip(&d, "a.mp4", "1", true);
    let mut p = Project { w: 640, h: 320, ..Default::default() };
    put(&mut p, 0, &film, 0, 20, 0);
    for (format, name) in [(Format::H264, "h264"), (Format::Hevc, "hevc"), (Format::Av1, "av1")] {
        let own = |s: &mut Settings| (s.format, s.encoder) = (format, format.encoders().last().unwrap().to_string());
        let plain = d.join(format!("{name}-plain.mp4"));
        go(&p, &plain, own).unwrap();
        assert!(!probe(&plain).unwrap().globe, "{name}: an ordinary one says nothing");
        let around = Project { globe: true, ..p.clone() };
        let out = d.join(format!("{name}.mp4"));
        go(&around, &out, own).unwrap();
        // ffprobe reads it with its own code, and it still plays with its sound
        let m = probe(&out).unwrap();
        assert!(m.globe && m.audio && (m.w, m.h) == (640, 320), "{name}: {m:?}");
        let frames = |f: &Path| decode(f, &["-f", "rawvideo", "-pix_fmt", "gray"]).len() / (640 * 320);
        assert_eq!((frames(&out), frames(&plain)), (20, 20), "{name}");
        // the note of version 1 is there too
        let bytes = std::fs::read(&out).unwrap();
        let has = |what: &[u8]| bytes.windows(what.len()).filter(|w| *w == what).count();
        assert_eq!((has(b"<GSpherical:ProjectionType>equirectangular"), has(b"sv3d"), has(b"st3d")), (1, 1, 1), "{name}");
    }
    // a small planet out of such a file is an ordinary video again
    let mut q = Project { w: 320, h: 320, ..Default::default() };
    let m = q.id();
    q.media.push(Media { id: m, ..probe(&d.join("h264.mp4")).unwrap() });
    let (_, c) = q.clip_from(m, 0).unwrap();
    assert!(c.is_globe());
    q.tracks[0].clips.push(c);
    let out = d.join("planet.mp4");
    go(&q, &out, |_| {}).unwrap();
    assert!(!probe(&out).unwrap().globe);
    clear(&d);
}

/// the sound of a file as it is in there
fn samples(f: &Path) -> Vec<f32> {
    bytemuck::pod_collect_to_vec(&decode(f, &["-f", "f32le"]))
}

#[test]
fn stems_are_files_that_add_up_to_the_mix() {
    let d = dir("stem_files");
    let mut p = Project { w: 320, h: 180, range: None, ..Default::default() };
    while p.tracks.len() < 5 {
        p.add_track(TrackKind::Audio);
    }
    for (t, hz) in [(0, 300), (1, 700), (2, 1100), (3, 1500)] {
        let f = d.join(format!("{hz}.wav"));
        make(&["-f", "lavfi", "-i", &format!("sine={hz}:r=48000:d=2")], &f);
        put(&mut p, t, &f, 10 * t as i64, 20, 0);
    }
    for (t, name) in p.tracks.iter_mut().zip(["Voice", "../a\\b:*?\"<>|.", "Muted", "Later", "Empty"]) {
        t.name = name.into();
    }
    p.tracks[2].mute = true;
    p.tracks[1].volume = 0.5;
    p.master.limiter = false;
    let whole = go(&p, &d.join("mix.flac"), |s| (s.format, s.range) = (Format::Flac, Some((0, 25)))).unwrap();
    let stems = |out: &Path, format, by| {
        let mut set = Settings { path: out.into(), format, stems: Some(by), range: Some((0, 25)), ..settings(&p) };
        set.replace = true; // counts for files only
        let prog = Progress::default();
        run(&p, &set, Gpu::headless().unwrap(), &Bank::default(), &prog);
        let note = prog.note.lock().unwrap().clone();
        (prog.end.lock().unwrap().take().unwrap(), note.unwrap_or_default())
    };
    let list = |d: &Path| {
        let mut all: Vec<_> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()).collect();
        all.sort();
        all
    };
    let out = d.join("My v1.2");
    for (format, ext, by) in [(Format::Wav, "wav", By::Track), (Format::Flac, "flac", By::Group)] {
        let (r, note) = stems(&out, format, by);
        let folder = r.unwrap();
        // the second one does not touch the first
        assert_eq!(folder, if ext == "wav" { out.clone() } else { d.join("My v1.2 2") });
        let files = list(&folder);
        let names: Vec<_> = files.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, [format!("01 Voice.{ext}"), format!("02 _a_b_______.{ext}")], "{note}");
        assert!(note.contains("Together they are the mix.") && note.contains("Nothing is heard of Later"), "{note}");
        let (mix, a, b) = (samples(&whole), samples(&files[0]), samples(&files[1]));
        assert_eq!([mix.len(), a.len(), b.len()], [40000 * 2; 3]);
        let off = mix.iter().zip(a.iter().zip(&b)).map(|(m, (a, b))| (m - a - b).abs()).fold(0.0, f32::max);
        println!("{ext}: {off}");
        assert!(off < 1e-6 && a.iter().any(|v| v.abs() > 0.05), "{ext}: {off}");
    }
    assert_eq!(leftovers(&d), Vec::<String>::new());
    // nothing to hear, no folder for it, cancelled
    let (r, _) = stems(&d.join("nowhere/x"), Format::Wav, By::Track);
    assert!(r.unwrap_err().contains("could not write to"));
    p.tracks[0].mute = true;
    p.tracks[1].mute = true;
    let quiet = go(&p, &d.join("quiet"), |s| (s.format, s.stems, s.range) = (Format::Wav, Some(By::Track), Some((0, 25))));
    assert!(quiet.unwrap_err().contains("no sound in this part"));
    p.tracks[0].mute = false;
    p.tracks[0].clips[0].len = 1_000_000;
    let set = Settings { path: d.join("stop"), format: Format::Wav, stems: Some(By::Track), ..settings(&p) };
    let prog = Progress::default();
    std::thread::scope(|t| {
        t.spawn(|| run(&p, &set, Gpu::headless().unwrap(), &Bank::default(), &prog));
        while prog.done.load(std::sync::atomic::Ordering::Relaxed) < 100 {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        prog.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    assert_eq!(prog.end.lock().unwrap().take().unwrap(), Err(CANCELLED.into()));
    assert_eq!((leftovers(&d), d.join("stop").exists(), d.join("quiet").exists()), (vec![], false, false));
    clear(&d);
}

#[test]
fn formats_for_editing_keep_frames_colours_and_sound() {
    let d = dir("editing");
    let src = d.join("a.mov");
    beeps(&src);
    // colours next to each other, 40 pixels each, thin enough to show when they are smeared
    let colours = [[255u8, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0], [0, 255, 255], [255, 0, 255], [255, 255, 255], [200, 120, 60]];
    let bars: Vec<String> = colours.iter().map(|c| format!("color=0x{:02x}{:02x}{:02x}:s=40x180", c[0], c[1], c[2])).collect();
    let still = d.join("bars.png");
    let mut a: Vec<&str> = bars.iter().flat_map(|b| ["-f", "lavfi", "-i", b]).collect();
    a.extend([
        "-filter_complex",
        "xstack=inputs=8:layout=0_0|w0_0|w0+w1_0|w0+w1+w2_0|w0+w1+w2+w3_0|w0+w1+w2+w3+w4_0|w0+w1+w2+w3+w4+w5_0|w0+w1+w2+w3+w4+w5+w6_0",
    ]);
    a.extend(["-frames:v", "1", "-update", "1"]);
    make(&a, &still);
    // what ffmpeg made of them, it goes through YUV itself
    let real = decode(&still, &["-pix_fmt", "rgb24", "-f", "rawvideo"]);
    let mut p = Project { w: 320, h: 180, magnetic: false, ..Default::default() };
    put(&mut p, 0, &src, 0, 20, 50);
    put(&mut p, 0, &still, 20, 5, 0);
    for q in &PROFILES {
        let name = format!("{:?} {}", q.format, q.name);
        assert_eq!(working(q.format), q.format.encoders(), "{name}");
        let out = go(&p, &d.join(format!("{name}.mov")), |s| (s.format, s.profile, s.encoder) = (q.format, q.key.into(), String::new()));
        let out = out.unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut c = tool("ffprobe");
        c.args(["-v", "error", "-show_streams", "-of", "json"]).arg(&out);
        let j: serde_json::Value = serde_json::from_slice(&c.stdout(Stdio::piped()).output().unwrap().stdout).unwrap();
        let (v, s) = (&j["streams"][0], &j["streams"][1]);
        println!("{name}: {} {} {} {}", v["codec_name"], v["profile"], v["pix_fmt"], v["codec_tag_string"]);
        assert_eq!((v["nb_frames"].as_str(), v["color_space"].as_str()), (Some("25"), Some("bt709")), "{name}");
        assert_eq!((v["width"].as_i64(), v["height"].as_i64(), s["codec_name"].as_str()), (Some(320), Some(180), Some("pcm_s24le")));
        // The numbers in the file, with the formulas of BT.709 here: ffmpeg takes a short cut from 10 bits to RGB that is 2 off.
        let film: Vec<u16> = bytemuck::pod_collect_to_vec(&decode(&out, &["-pix_fmt", "yuv444p10le", "-f", "rawvideo"]));
        let plane = 320 * 180;
        assert_eq!(film.len(), 25 * plane * 3, "{name}");
        let rgb = |frame: usize, x: usize| {
            let [y, u, v] = [0, 1, 2].map(|k| film[(frame * 3 + k) * plane + 90 * 320 + x] as f64);
            let (y, u, v) = ((y - 64.0) / 876.0, (u - 512.0) / 896.0, (v - 512.0) / 896.0);
            [y + 1.5748 * v, y - 0.187_324 * u - 0.468_124 * v, y + 1.8556 * u].map(|c| c * 255.0)
        };
        let far = |a: [f64; 3], b: [f64; 3]| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max);
        // the number of each frame is its grey, the next one is 2.3 brighter
        let grey = (0..20).map(|f| far(rgb(f, 160), [2.0 * (50 + f) as f64 * 255.0 / 219.0; 3])).fold(0.0, f64::max);
        let bar = |i: usize| far(rgb(22, i * 40 + 20), [0, 1, 2].map(|k| real[(90 * 320 + i * 40 + 20) * 3 + k] as f64));
        let colour = (0..8).map(bar).fold(0.0, f64::max);
        println!("    grey {grey:.2} off, colours {colour:.2}");
        assert!(grey < 1.1 && colour < 2.0, "{name}: grey is {grey} off, colours {colour}");
        let pcm = samples(&out);
        let first = pcm.iter().position(|v| v.abs() > 0.06).unwrap();
        assert!((pcm.len(), first / 2 / 160) == (40000 * 2, 100), "{name}: {} samples, first beep at {first}", pcm.len());
    }
    // what can not be is said before the work
    let bad = |out: &str, format, w| go(&p, &d.join(out), |s| (s.format, s.w) = (format, w)).unwrap_err();
    assert!(bad("x.mp4", Format::ProRes, 320).contains(".mov") && bad("x.mov", Format::Dnxhr, 200).contains("256"));
    assert_eq!(leftovers(&d), Vec::<String>::new());
    clear(&d);
}

#[test]
fn what_is_empty_stays_transparent() {
    let d = dir("seethrough");
    let f = d.join("a.png");
    make(&["-f", "lavfi", "-i", "color=0xc86428:s=320x180", "-frames:v", "1", "-update", "1"], &f);
    let mut p = Project { w: 320, h: 180, ..Default::default() };
    let id = put(&mut p, 0, &f, 0, 6, 0);
    p.clip_mut(id).unwrap().anim(Param::Opacity).v = 0.5;
    p.clip_mut(id).unwrap().anim(Param::Scale).v = 0.5;
    let film = go(&p, &d.join("o.mov"), |s| (s.format, s.profile) = (Format::ProRes, "4444".into())).unwrap();
    let folder = go(&p, &d.join("100% %03d pictures"), |s| (s.format, s.replace) = (Format::Frames, true)).unwrap();
    let mut all: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.path()).collect();
    all.sort();
    let names: Vec<_> = all.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(names, (1..=6).map(|n| format!("100% %03d_00000{n}.png")).collect::<Vec<_>>());
    std::fs::copy(&all[3], d.join("four.png")).unwrap(); // ffmpeg would take the % in the name for a number
    for (file, frames) in [(film, 6), (d.join("four.png"), 1)] {
        let px = decode(&file, &["-pix_fmt", "rgba", "-f", "rawvideo"]);
        assert_eq!(px.len(), frames * 320 * 180 * 4, "{}", file.display());
        for frame in px.chunks(320 * 180 * 4) {
            let at = |x: usize, y: usize| <[u8; 4]>::try_from(&frame[(y * 320 + x) * 4..][..4]).unwrap();
            let (middle, corner) = (at(160, 90), at(10, 10));
            println!("{}: {middle:?} {corner:?}", file.display());
            assert!([200, 100, 40, 128].iter().zip(middle).all(|(a, b)| b.abs_diff(*a) <= 3), "{middle:?}");
            assert_eq!(corner[3], 0);
        }
    }
    // the same in the 422 is on black
    let film = go(&p, &d.join("b.mov"), |s| s.format = Format::ProRes).unwrap();
    let px = decode(&film, &["-pix_fmt", "rgba", "-f", "rawvideo"]);
    let middle = &px[(90 * 320 + 160) * 4..][..4];
    assert!([100, 50, 20, 255].iter().zip(middle).all(|(a, b)| b.abs_diff(*a) <= 3), "{middle:?}");
    // a folder that is there is left alone, and an old one is never mixed with new pictures
    let again = go(&p, &folder, |s| (s.format, s.replace, s.range) = (Format::Frames, true, Some((0, 2)))).unwrap();
    assert_eq!(again, d.join("100% %03d pictures 2"));
    assert_eq!([&folder, &again].map(|f| std::fs::read_dir(f).unwrap().count()), [6, 2]);
    assert_eq!(leftovers(&d), Vec::<String>::new());
    clear(&d);
}

#[test]
fn a_small_computer_saves_memory() {
    let gb = |x: f64| Some((x * (1u64 << 30) as f64) as u64);
    let hd = (1920, 1080);
    assert!(
        short_of_memory("libx264", hd, gb(1.5)) && short_of_memory("libsvtav1", hd, gb(3.0)) && short_of_memory("h264_nvenc", hd, gb(1.2))
    );
    assert!(
        !short_of_memory("libx264", hd, gb(2.5))
            && !short_of_memory("libsvtav1", (3840, 2160), gb(10.0))
            && !short_of_memory("libx264", hd, None)
    );
    // the encoders take these words
    for e in ["libx264", "libx265", "libsvtav1"] {
        let mut c = ffmpeg();
        c.args(["-f", "lavfi", "-i", "color=red:s=320x180:r=30", "-frames:v", "20", "-pix_fmt", "yuv420p", "-c:v", e]);
        c.args(rate_args(e, 70, None)).args(lean_args(e)).args(["-f", "null", "-"]);
        let o = c.stderr(Stdio::piped()).output().unwrap();
        let said = String::from_utf8_lossy(&o.stderr);
        assert!(o.status.success() && !said.contains("Error parsing option") && !said.contains("Unknown option"), "{e}: {said}");
    }
}

#[test]
fn an_encoder_that_loses_colours_is_found_out() {
    let says = |args: &[&str]| encoders::proves(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>(), true);
    let good = ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "20"];
    assert_eq!(says(&good), Does::Works);
    for lost in ["format=gray,format=yuv420p", "vflip", "geq=lum='lum(X,Y)':cb='cb(X,Y)':cr=128"] {
        assert_eq!(says(&[&["-vf", lost], &good[..]].concat()), Does::Wrong, "{lost}");
    }
    assert_eq!(says(&["-c:v", "no_such_encoder"]), Does::Fails);
}

#[test]
fn a_card_of_linux_gets_its_pictures_uploaded() {
    let words = feed("h264_vaapi").join(" ");
    assert!(words.starts_with("-vaapi_device /dev/dri/renderD") && words.ends_with("-vf format=nv12,hwupload"), "{words}");
    assert_eq!((feed("libx264").join(" "), feed("h264_nvenc").join(" ")), ("-pix_fmt yuv420p".into(), "-pix_fmt nv12".into()));
    assert_eq!(rate_args("av1_vaapi", 100, None).join(" "), "-rc_mode CQP -global_quality 60");
    assert_eq!(Format::H264.encoders().contains(&"h264_vaapi"), cfg!(target_os = "linux"));
}
