use crate::audio::{Bank, mix};
use crate::media::{ffmpeg, tool};
use crate::project::{Fps, Project, SR};
use crate::render::{Gpu, Renderer};
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::sync_channel;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Format {
    H264,
    Hevc,
    Av1,
    Gif,
    Wav,
    Mp3,
    Png,
}

impl Format {
    pub const ALL: [(Format, &'static str, &'static str); 7] = [
        (Format::H264, "H.264, plays everywhere", "mp4"),
        (Format::Hevc, "HEVC, smaller files", "mp4"),
        (Format::Av1, "AV1, smallest files", "mp4"),
        (Format::Gif, "GIF", "gif"),
        (Format::Mp3, "MP3, sound only", "mp3"),
        (Format::Wav, "WAV, sound only", "wav"),
        (Format::Png, "PNG, this frame", "png"),
    ];
    pub fn ext(self) -> &'static str {
        Format::ALL.iter().find(|f| f.0 == self).unwrap().2
    }
    pub fn video(self) -> bool {
        matches!(self, Format::H264 | Format::Hevc | Format::Av1)
    }
    fn encoders(self) -> &'static [&'static str] {
        // hardware first, the last one runs on any processor
        match self {
            Format::H264 => &["h264_nvenc", "h264_amf", "h264_qsv", "libx264"],
            Format::Hevc => &["hevc_nvenc", "hevc_amf", "hevc_qsv", "libx265"],
            Format::Av1 => &["av1_nvenc", "av1_amf", "av1_qsv", "libsvtav1"],
            _ => &[],
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub path: PathBuf,
    pub format: Format,
    pub w: u32,
    pub h: u32,
    pub fps: Fps,
    /// empty picks the first that works
    pub encoder: String,
    /// 0 worst, 100 best
    pub quality: u32,
    /// kbit/s, used instead of quality when set
    pub bitrate: Option<u32>,
    /// frames of the project, end not included
    pub range: Option<(i64, i64)>,
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicI64,
    pub total: AtomicI64,
    pub stop: AtomicBool,
    pub encoder: Mutex<String>,
    /// the finished file, or what went wrong
    pub end: Mutex<Option<Result<PathBuf, String>>>,
}

/// Encoders that really work on this PC. Being listed by ffmpeg says nothing, so each one encodes a few frames.
pub fn working(format: Format) -> Vec<&'static str> {
    std::thread::scope(|s| {
        let tests: Vec<_> = format
            .encoders()
            .iter()
            .map(|e| {
                s.spawn(move || {
                    let mut c = ffmpeg();
                    c.args(["-f", "lavfi", "-i", "color=black:s=640x360:r=30", "-frames:v", "5", "-pix_fmt", "nv12", "-c:v", e, "-f", "null", "-"]);
                    c.status().is_ok_and(|r| r.success()).then_some(*e)
                })
            })
            .collect();
        tests.into_iter().filter_map(|t| t.join().ok()?).collect()
    })
}

fn rate_args(encoder: &str, quality: u32, bitrate: Option<u32>) -> Vec<String> {
    let q = quality.min(100) as f32 / 100.0;
    let scale = |worst: f32, best: f32| (worst + (best - worst) * q).round().to_string();
    let mut a: Vec<String> = vec![];
    let mut add = |s: &[&str]| a.extend(s.iter().map(|s| s.to_string()));
    let family = encoder.rsplit('_').next().unwrap();
    match family {
        "nvenc" => add(&["-preset", "p5", "-tune", "hq", "-spatial-aq", "1"]),
        "qsv" => add(&["-preset", "medium"]),
        "amf" => add(&["-quality", "quality"]),
        "libsvtav1" => add(&["-preset", "8"]),
        "libx265" => add(&["-preset", "fast", "-x265-params", "log-level=error"]),
        _ => add(&["-preset", "fast"]),
    }
    if let Some(b) = bitrate {
        let (b, max) = (format!("{b}k"), format!("{}k", b as u64 * 3 / 2));
        add(&["-b:v", &b]);
        if family != "libsvtav1" {
            add(&["-maxrate", &max, "-bufsize", &format!("{}k", bitrate.unwrap() as u64 * 2)]);
        }
        return a;
    }
    let cq = if encoder.starts_with("av1") || encoder == "libsvtav1" { scale(50.0, 18.0) } else { scale(38.0, 14.0) };
    match family {
        "nvenc" => add(&["-rc", "vbr", "-cq", &cq, "-b:v", "0"]),
        "qsv" => add(&["-global_quality", &cq]),
        "amf" if encoder.starts_with("av1") => add(&["-rc", "cqp", "-qp_i", &scale(200.0, 60.0), "-qp_p", &scale(200.0, 60.0)]),
        "amf" => add(&["-rc", "cqp", "-qp_i", &cq, "-qp_p", &cq]),
        _ => add(&["-crf", &cq]),
    }
    a
}

/// Runs to the end on the calling thread. `gpu` can be shared with the window.
pub fn run(project: &Project, set: &Settings, gpu: Gpu, bank: &Bank, prog: &Progress) {
    // written next to the target and renamed at the end, so a failed export never eats an older file
    let ext = set.path.extension().map_or(set.format.ext().into(), |e| e.to_string_lossy().into_owned());
    let part = set.path.with_extension(format!("part.{ext}"));
    let sound = set.path.with_extension("part.sound");
    let r = work(project, set, gpu, bank, prog, &part, &sound);
    let _ = std::fs::remove_file(&sound);
    let r = r.and_then(|_| std::fs::rename(&part, &set.path).map_err(|e| format!("could not write {}: {e}", set.path.display())));
    if r.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    *prog.end.lock().unwrap() = Some(r.map(|_| set.path.clone()));
}

fn work(project: &Project, set: &Settings, gpu: Gpu, bank: &Bank, prog: &Progress, part: &Path, sound: &Path) -> Result<(), String> {
    let mut p = project.clone();
    let (mut from, mut to) = set.range.unwrap_or((0, p.duration()));
    if set.fps != p.fps && set.format != Format::Png {
        let r = set.fps.f64() / p.fps.f64();
        p.set_fps(set.fps);
        (from, to) = ((from as f64 * r).round() as i64, (to as f64 * r).round() as i64);
    }
    if set.format == Format::Png {
        to = from + 1;
    }
    if to <= from {
        return Err("there is nothing to export".into());
    }
    let p = p;
    if let Some(m) = p.media.iter().find(|m| !m.path.exists() && p.tracks.iter().flat_map(|t| &t.clips).any(|c| p.media_of(c).is_some_and(|x| x.id == m.id))) {
        return Err(format!("{} is missing, relink it first", m.name));
    }
    prog.total.store(to - from, Ordering::Relaxed);
    let stopped = || prog.stop.load(Ordering::Relaxed);
    let file_error = |e: std::io::Error| format!("could not write to {}: {e}", part.parent().unwrap_or(part).display());

    let has_sound = p.tracks.iter().filter(|t| !t.mute).flat_map(|t| &t.clips).any(|c| !c.muted && !c.freeze && p.media_of(c).is_some_and(|m| m.audio));
    let wants_sound = !matches!(set.format, Format::Gif | Format::Png);
    if wants_sound && has_sound {
        bank.wait_all(&p, &prog.stop)?;
        let mut f = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(sound).map_err(file_error)?);
        let (mut at, end) = (p.fps.sample(from), p.fps.sample(to));
        let mut block = vec![[0f32; 2]; 48000];
        while at < end && !stopped() {
            let n = (end - at).min(48000) as usize;
            mix(&p, bank, at, &mut block[..n]);
            f.write_all(bytemuck::cast_slice(&block[..n])).map_err(file_error)?;
            at += n as i64;
        }
        f.flush().map_err(file_error)?;
    }
    if stopped() {
        return Err("cancelled".into());
    }

    let rate = SR.to_string();
    let mut c = ffmpeg();
    let picture = !matches!(set.format, Format::Wav | Format::Mp3);
    let (w, h) = (set.w / 2 * 2, set.h / 2 * 2);
    if picture {
        let fmt = if set.format.video() { "nv12" } else { "rgba" };
        c.args(["-f", "rawvideo", "-pix_fmt", fmt, "-s", &format!("{w}x{h}"), "-framerate", &format!("{}/{}", set.fps.num, set.fps.den)]);
        if set.format.video() {
            c.args(["-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
        }
        c.args(["-i", "pipe:0"]).stdin(Stdio::piped());
    }
    if wants_sound && has_sound {
        c.args(["-f", "f32le", "-ar", &rate, "-ac", "2", "-i"]).arg(sound);
    } else if !picture {
        return Err("there is no sound to export".into());
    }
    match set.format {
        Format::H264 | Format::Hevc | Format::Av1 => {
            let enc = if set.encoder.is_empty() { working(set.format).first().copied().unwrap_or("libx264").to_string() } else { set.encoder.clone() };
            *prog.encoder.lock().unwrap() = enc.clone();
            c.args(["-c:v", &enc]).args(rate_args(&enc, set.quality, set.bitrate));
            c.args(["-pix_fmt", if enc.starts_with("lib") { "yuv420p" } else { "nv12" }]);
            c.args(["-g", &((set.fps.f64() * 2.0).round() as u32).to_string()]);
            c.args(["-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
            if set.format == Format::Hevc {
                c.args(["-tag:v", "hvc1"]); // apple players want this
            }
            c.args(["-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart"]);
        }
        Format::Gif => {
            c.args(["-vf", "split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4"]);
        }
        Format::Png => {
            c.args(["-frames:v", "1", "-update", "1", "-pix_fmt", "rgb24"]);
        }
        Format::Mp3 => {
            c.args(["-b:a", "320k"]);
        }
        Format::Wav => {
            c.args(["-c:a", "pcm_s16le"]);
        }
    }
    let mut child = c.arg(part).stderr(Stdio::piped()).spawn().map_err(|e| format!("could not start ffmpeg, it should sit next to rustcut: {e}"))?;
    let mut err = child.stderr.take().unwrap();
    let errors = std::thread::spawn(move || {
        let mut s = vec![];
        let _ = std::io::Read::read_to_end(&mut err, &mut s);
        String::from_utf8_lossy(&s).trim().to_string()
    });

    let mut failed = None;
    if picture {
        let mut pipe = child.stdin.take().unwrap();
        let mut r = Renderer::new(gpu.clone());
        std::thread::scope(|s| {
            // draw, read back and write overlap: three frames are on the way at any time
            let (tx, rx) = sync_channel::<Vec<u8>>(4);
            let writer = s.spawn(move || {
                for f in rx {
                    if pipe.write_all(&f).is_err() {
                        return; // ffmpeg quit, its own message says why
                    }
                    prog.done.fetch_add(1, Ordering::Relaxed);
                }
            });
            let mut grabs = VecDeque::new();
            let nv12 = set.format.video();
            for f in from..to {
                if stopped() {
                    break;
                }
                if !r.draw(&p, f, (w, h), true) {
                    failed = Some(format!("a picture at frame {f} could not be decoded in time"));
                    break;
                }
                if f % 60 == 0 {
                    let near = f..=f + set.fps.f64() as i64 * 2;
                    let keep = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.start <= *near.end() && c.end() + set.fps.f64() as i64 * 10 >= f).map(|c| c.id).collect();
                    r.pool.keep_only(&keep);
                }
                grabs.push_back(r.grab(nv12));
                if grabs.len() >= 3 {
                    match grabs.pop_front().unwrap().read(&gpu) {
                        Ok(d) => {
                            if tx.send(d).is_err() {
                                break;
                            }
                        }
                        Err(e) => {
                            failed = Some(e);
                            break;
                        }
                    }
                }
            }
            if !stopped() && failed.is_none() {
                for g in grabs {
                    match g.read(&gpu) {
                        Ok(d) => {
                            let _ = tx.send(d);
                        }
                        Err(e) => failed = Some(e),
                    }
                }
            }
            drop(tx);
            let _ = writer.join();
        });
    }
    if stopped() || failed.is_some() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(failed.unwrap_or("cancelled".into()));
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let errors = errors.join().unwrap_or_default();
    if !status.success() {
        return Err(if errors.is_empty() { "ffmpeg stopped without a reason".into() } else { errors });
    }
    Ok(())
}

pub fn has_ffmpeg() -> bool {
    tool("ffmpeg").arg("-version").status().is_ok_and(|s| s.success()) && tool("ffprobe").arg("-version").status().is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::tests::{counter, dir, make};
    use crate::media::probe;
    use crate::project::*;

    fn decode(path: &Path, args: &[&str]) -> Vec<u8> {
        let o = ffmpeg().arg("-i").arg(path).args(args).arg("-").stdout(Stdio::piped()).output().unwrap();
        o.stdout
    }
    fn put(p: &mut Project, track: usize, file: &Path, start: i64, len: i64, src: i64) -> Id {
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
        let mut s = Settings { path: out.into(), format: Format::H264, w: p.w, h: p.h, fps: p.fps, encoder: "libx264".into(), quality: 95, bitrate: None, range: None };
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
        c.extend(["-c:v", "libx264", "-qp", "4", "-pix_fmt", "yuv420p", "-color_range", "tv", "-c:a", "pcm_s16le", "-f", "mov"].map(String::from));
        make(&c.iter().map(|s| s.as_str()).collect::<Vec<_>>(), &src);

        let mut p = Project { w: 320, h: 180, ..Default::default() };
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
            make(&["-f", "lavfi", "-i", &format!("color=0xC86432:s={size}:r=30:d=1,format=gbrp"), "-vf", args, "-c:v", "libx264", "-qp", "2"], &f);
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
        let t = TextStyle { text: "Hey, привет".into(), size: 300.0, outline: 12.0, outline_color: [0, 255, 0, 255], ..Default::default() };
        let id = p.id();
        p.place(TrackKind::Video, Clip::new(id, Kind::Text(t), 0, 30));
        let s = shot(&mut r, &p, 5);
        let all: Vec<_> = (0..180).flat_map(|y| (0..320).map(move |x| (x, y))).map(|(x, y)| s(x, y)).collect();
        assert!(all.iter().filter(|c| **c == [255; 3]).count() > 300, "white letters");
        assert!(all.iter().filter(|c| **c == [0, 255, 0]).count() > 300, "green outline");
        std::fs::remove_dir_all(d).unwrap();
    }
}
