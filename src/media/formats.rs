//! Every kind of file people bring, made with ffmpeg and read back. RUSTCUT_SAMPLES names a folder that keeps
//! the files, so another ffmpeg can be tried with the same ones, see docs/ARCHITECTURE.md.
use crate::audio::{Heard, decode};
use crate::media::tests::{dir, spec};
use crate::media::*;
use crate::model::*;
use std::path::{Path, PathBuf};

const FPS: Fps = Fps { num: 25, den: 1 };
const FRAMES: i64 = 48;

/// the folder, and whether it stays
fn folder(name: &str) -> (PathBuf, bool) {
    match std::env::var_os("RUSTCUT_SAMPLES") {
        Some(d) => {
            std::fs::create_dir_all(&d).unwrap();
            (d.into(), true)
        }
        None => (dir(name), false),
    }
}

/// None when it worked or the file was there already
fn made(args: &[&str], out: &Path) -> Option<String> {
    if out.exists() {
        return None;
    }
    let r = ffmpeg().args(args).arg(out).stderr(std::process::Stdio::piped()).output().unwrap();
    (!r.status.success()).then(|| {
        let _ = std::fs::remove_file(out);
        String::from_utf8_lossy(&r.stderr).lines().last().unwrap_or("no message").to_string()
    })
}

/// left half: a grey that counts the frames, right half: orange, half transparent where the format can do that
fn pattern(size: &str) -> String {
    format!(
        "color=black:s={size}:r=25:d=2,format=gbrap,geq=r='if(lt(X,W/2),16+4*N,200)':g='if(lt(X,W/2),16+4*N,100)':b='if(lt(X,W/2),16+4*N,50)':a='if(lt(X,W/2),255,128)'"
    )
}

/// red, green, blue and alpha at a place from 0 to 1
fn pixel(f: &Frame, x: f64, y: f64) -> [f64; 4] {
    let (x, y) = ((x * f.w as f64) as usize, (y * f.h as f64) as usize);
    let w = f.w as usize;
    if f.rgba {
        return std::array::from_fn(|i| f.data[(y * w + x) * 4 + i] as f64);
    }
    let l = (f.data[y * w + x] as f64 - 16.0) / 219.0;
    let c = w * f.h as usize + y / 2 * w + x / 2 * 2;
    let [u, v] = [0, 1].map(|i| (f.data[c + i] as f64 - 128.0) / 224.0);
    [l + 1.5748 * v, l - 0.1873 * u - 0.4681 * v, l + 1.8556 * u, 1.0].map(|x| x * 255.0)
}

/// what is wrong with a file made from the pattern
fn look(f: &Path, codec: &str, alpha: bool, size: (u32, u32), sound: bool) -> Result<(), String> {
    let m = probe(f)?;
    let got = format!("{} {}x{} {:.2} fps {:.2} s", m.vcodec, m.w, m.h, m.fps, m.dur);
    if m.vcodec != codec || (m.w, m.h) != size || (m.fps - 25.0).abs() > 0.01 || (m.dur - 1.92).abs() > 0.13 {
        return Err(format!("read as {got}"));
    }
    if m.alpha != alpha || m.audio != sound {
        return Err(format!("transparent {}, sound {}", m.alpha, m.audio));
    }
    let mut pool = Pool::default();
    let s = Spec { w: 176, h: 144, ..spec(&m, FPS) };
    let number = |f: &Frame| (pixel(f, 0.25, 0.5)[..3].iter().sum::<f64>() / 3.0 - 16.0) / 4.0;
    // Some formats let the sound start a moment before the picture. The grid of frames can only follow
    // that in whole frames, what counts is that sound and picture fit together.
    let late = 5 - pool.get(2, &s, 5, true).0.map_or(0, |f| number(&f).round() as i64);
    if !(0..=1).contains(&late) {
        return Err(format!("{late} pictures late"));
    }
    // from the start, a jump, on from there, back, the last one
    for k in [0, 1, 2, 30, 31, 13, FRAMES - 1] {
        let (f, right) = pool.get(1, &s, k, true);
        let Some(f) = f.filter(|_| right) else { return Err(format!("no picture {k}, came to an end: {right}")) };
        if number(&f).round() as i64 != (k - late).max(0) {
            return Err(format!("picture {k} is {:.2}, {late} late", number(&f)));
        }
        let right = pixel(&f, 0.75, 0.5);
        let want = [200.0, 100.0, 50.0, if alpha && codec != "gif" { 128.0 } else { right[3] }];
        if right.iter().zip(want).any(|(a, b)| (a - b).abs() > if codec == "gif" { 12.0 } else { 7.0 }) {
            return Err(format!("colour {:.0?} at {k}", right));
        }
    }
    let t = thumbs(&m).ok_or("no thumbnails")?;
    let at = (t.h / 2 * t.w + t.w * 3 / 4) as usize * 4;
    if (t.frames[0][at] as i32 - 200).abs() > 12 {
        return Err(format!("thumbnail {:?}", &t.frames[0][at..at + 4]));
    }
    if sound { listen(f, late as f64 / 25.0, 0.022) } else { Ok(()) }
}

/// The sound is a tone that starts after half a second at half volume. Late or early sound would be out of sync.
fn listen(f: &Path, late: f64, off: f64) -> Result<(), String> {
    let m = probe(f)?;
    let pcm = decode(f, Heard::plain(), m.sounds[0].channels.min(2), &[])?;
    let s = pcm.samples();
    let from = s.iter().position(|v| v[0].abs() > 3000).ok_or("silent")? as f64 / SR as f64;
    let tone = &s[(SR * 7 / 10) as usize..(SR * 17 / 10) as usize];
    let top = (tone.iter().map(|v| (v[0] as f64 / 32768.0).powi(2)).sum::<f64>() / tone.len() as f64 * 2.0).sqrt();
    if (from - 0.5 - late).abs() > off {
        return Err(format!("sound starts at {from:.3}"));
    }
    if (s.len() as f64 / SR as f64 - 1.92).abs() > 0.15 {
        return Err(format!("sound of {:.2} s", s.len() as f64 / SR as f64));
    }
    // six speakers become two, ffmpeg makes that 7.6 dB quieter so it can never clip
    let (want, off) = if m.sounds[0].channels > 2 { (0.22, 0.03) } else { (0.5, 0.03) };
    if (top - want).abs() > off { Err(format!("volume {top:.2}")) } else { Ok(()) }
}

fn finish(table: Vec<(String, Result<(), String>)>, d: PathBuf, stays: bool) {
    // moving WebP is newer than the ffmpeg of most Linux systems
    let bad = table.iter().filter(|t| t.1.as_ref().is_err_and(|e| !e.contains("newer ffmpeg"))).count();
    for (name, r) in &table {
        println!("{name:24} {}", r.as_ref().map_or_else(|e| format!("BAD {e}"), |_| "ok".into()));
    }
    if !stays {
        std::fs::remove_dir_all(d).unwrap();
    }
    assert_eq!(bad, 0, "see the table above");
}

const TONE: &str = "aevalsrc=0.5*gte(t\\,0.5)*sin(2*PI*440*t):s=48000:d=1.92";

#[test]
fn videos_of_every_kind() {
    let (d, stays) = folder("videos");
    let x264 = "-c:v libx264 -preset veryfast -crf 12 -g 12";
    // name, codec, alpha, what makes it
    let all: Vec<(&str, &str, bool, String)> = vec![
        ("h264.mp4", "h264", false, format!("{x264} -pix_fmt yuv420p -c:a aac")),
        ("h264.mov", "h264", false, format!("{x264} -pix_fmt yuv420p -c:a pcm_s16le")),
        ("h264.mkv", "h264", false, format!("{x264} -pix_fmt yuv420p -c:a ac3 -ar 48000")),
        ("h264.avi", "h264", false, format!("{x264} -bf 0 -pix_fmt yuv420p -c:a mp3")),
        ("h264.ts", "h264", false, format!("{x264} -pix_fmt yuv420p -c:a aac")),
        ("h264.m2ts", "h264", false, format!("{x264} -pix_fmt yuv420p -c:a ac3")),
        ("h264.flv", "h264", false, format!("{x264} -pix_fmt yuv420p -c:a aac")),
        ("h264.3gp", "h264", false, format!("{x264} -pix_fmt yuv420p -c:a aac")),
        ("h264 422.mp4", "h264", false, format!("{x264} -pix_fmt yuv422p -c:a aac")),
        ("h264 444.mp4", "h264", false, format!("{x264} -pix_fmt yuv444p -c:a aac")),
        ("h264 10 bit.mkv", "h264", false, format!("{x264} -pix_fmt yuv420p10le -c:a flac")),
        ("h264 open gop.mp4", "h264", false, format!("{x264} -x264-params open-gop=1:bframes=3 -pix_fmt yuv420p -c:a aac")),
        (
            "hevc.mp4",
            "hevc",
            false,
            "-c:v libx265 -crf 12 -x265-params log-level=none:keyint=12 -pix_fmt yuv420p -tag:v hvc1 -c:a aac".into(),
        ),
        ("hevc 10 bit.mkv", "hevc", false, "-c:v libx265 -crf 12 -x265-params log-level=none -pix_fmt yuv420p10le -c:a libopus".into()),
        (
            "hevc 422 10.mov",
            "hevc",
            false,
            "-c:v libx265 -crf 12 -x265-params log-level=none -pix_fmt yuv422p10le -tag:v hvc1 -c:a aac".into(),
        ),
        ("hevc 444.mkv", "hevc", false, "-c:v libx265 -crf 12 -x265-params log-level=none -pix_fmt yuv444p -c:a libopus".into()),
        ("hevc.ts", "hevc", false, "-c:v libx265 -crf 12 -x265-params log-level=none:keyint=12 -pix_fmt yuv420p -c:a aac".into()),
        ("av1.mp4", "av1", false, "-c:v libsvtav1 -preset 8 -crf 12 -pix_fmt yuv420p -c:a aac".into()),
        ("av1 10 bit.webm", "av1", false, "-c:v libsvtav1 -preset 8 -crf 12 -pix_fmt yuv420p10le -c:a libopus".into()),
        ("vp8.webm", "vp8", false, "-c:v libvpx -b:v 4M -pix_fmt yuv420p -c:a libvorbis".into()),
        ("vp8 alpha.webm", "vp8", true, "-c:v libvpx -b:v 4M -auto-alt-ref 0 -pix_fmt yuva420p -c:a libvorbis".into()),
        ("vp9.webm", "vp9", false, "-c:v libvpx-vp9 -crf 12 -b:v 0 -cpu-used 5 -pix_fmt yuv420p -c:a libopus".into()),
        ("vp9 10 bit.webm", "vp9", false, "-c:v libvpx-vp9 -crf 12 -b:v 0 -cpu-used 5 -pix_fmt yuv420p10le -c:a libopus".into()),
        ("vp9 444.webm", "vp9", false, "-c:v libvpx-vp9 -crf 12 -b:v 0 -cpu-used 5 -pix_fmt yuv444p -c:a libopus".into()),
        ("vp9 alpha.webm", "vp9", true, "-c:v libvpx-vp9 -crf 12 -b:v 0 -cpu-used 5 -pix_fmt yuva420p -c:a libopus".into()),
        ("prores.mov", "prores", false, "-c:v prores_ks -profile:v hq -c:a pcm_s24le".into()),
        ("prores 4444.mov", "prores", true, "-c:v prores_ks -profile:v 4444 -pix_fmt yuva444p10le -c:a pcm_s24le".into()),
        ("animation.mov", "qtrle", true, "-c:v qtrle -pix_fmt argb -c:a pcm_s16le".into()),
        (
            "dnxhr hq.mov",
            "dnxhd",
            false,
            "-vf scale=out_color_matrix=bt709 -c:v dnxhd -profile:v dnxhr_hq -pix_fmt yuv422p -c:a pcm_s16le".into(),
        ),
        (
            "dnxhr hqx.mxf",
            "dnxhd",
            false,
            "-vf scale=out_color_matrix=bt709 -c:v dnxhd -profile:v dnxhr_hqx -pix_fmt yuv422p10le -c:a pcm_s16le".into(),
        ),
        ("mjpeg.avi", "mjpeg", false, "-c:v mjpeg -q:v 2 -pix_fmt yuvj422p -c:a pcm_s16le".into()),
        ("mpeg4.avi", "mpeg4", false, "-c:v mpeg4 -q:v 2 -c:a mp3".into()),
        ("msmpeg4.avi", "msmpeg4v3", false, "-c:v msmpeg4 -q:v 2 -c:a mp3".into()),
        ("huffyuv.avi", "huffyuv", false, "-c:v huffyuv -pix_fmt yuv422p -c:a pcm_s16le".into()),
        ("mpeg4.3gp", "mpeg4", false, "-c:v mpeg4 -q:v 2 -c:a aac".into()),
        ("h263.3gp", "h263", false, "-c:v h263 -q:v 2 -c:a aac".into()),
        ("mpeg1.mpg", "mpeg1video", false, "-c:v mpeg1video -q:v 2 -c:a mp2".into()),
        ("mpeg2.mpg", "mpeg2video", false, "-c:v mpeg2video -q:v 2 -bf 2 -c:a mp2".into()),
        ("mpeg2.ts", "mpeg2video", false, "-c:v mpeg2video -q:v 2 -bf 2 -c:a mp2".into()),
        ("mpeg2 422.mxf", "mpeg2video", false, "-c:v mpeg2video -q:v 2 -pix_fmt yuv422p -c:a pcm_s16le".into()),
        ("flv1.flv", "flv1", false, "-c:v flv1 -q:v 2 -c:a mp3 -ar 44100".into()),
        ("wmv2.wmv", "wmv2", false, "-c:v wmv2 -q:v 2 -c:a wmav2".into()),
        ("wmv1.asf", "wmv1", false, "-c:v wmv1 -q:v 2 -c:a wmav1".into()),
        ("ffv1.mkv", "ffv1", false, "-c:v ffv1 -pix_fmt yuv422p10le -c:a flac".into()),
        ("ffv1 alpha.mkv", "ffv1", true, "-c:v ffv1 -pix_fmt bgra -c:a flac".into()),
        ("theora.ogv", "theora", false, "-c:v libtheora -q:v 9 -c:a libvorbis".into()),
        ("anim.gif", "gif", true, "-an -vf format=rgb24,split[a][b];[a]palettegen[p];[b][p]paletteuse=dither=none".into()),
        ("anim.webp", "webp_anim", true, "-an -c:v libwebp_anim -lossless 1 -loop 0".into()),
        ("anim.apng", "apng", true, "-an -c:v apng -pix_fmt rgba -f apng".into()),
    ];
    let mut table = vec![];
    std::thread::scope(|s| {
        let mut jobs = vec![];
        for (i, (name, codec, alpha, args)) in all.iter().enumerate() {
            let f = d.join(name);
            jobs.push(s.spawn(move || {
                let video = pattern("352x288");
                let mut a = vec!["-f", "lavfi", "-i", &video, "-f", "lavfi", "-i", TONE, "-frames:v", "48"];
                a.extend(args.split(' '));
                let r = match made(&a, &f) {
                    Some(e) => Err(format!("not made: {e}")),
                    None => look(&f, codec, *alpha, (352, 288), !args.contains("-an")),
                };
                (i, name.to_string(), r)
            }));
            if jobs.len() >= 3 {
                table.extend(jobs.drain(..).map(|j| j.join().unwrap()));
            }
        }
        table.extend(jobs.drain(..).map(|j| j.join().unwrap()));
    });
    finish(table.into_iter().map(|(_, n, r)| (n, r)).collect(), d, stays);
}

#[test]
fn sounds_of_every_kind() {
    let (d, stays) = folder("sounds");
    let all = [
        ("mp3.mp3", "-c:a libmp3lame -b:a 192k"),
        ("vbr no header.mp3", "-c:a libmp3lame -q:a 4 -write_xing 0"),
        ("aac.m4a", "-c:a aac -b:a 160k"),
        ("aac.aac", "-c:a aac -b:a 160k"),
        ("alac.m4a", "-c:a alac"),
        ("flac.flac", "-c:a flac"),
        ("flac 24.flac", "-c:a flac -sample_fmt s32 -ar 96000"),
        ("vorbis.ogg", "-c:a libvorbis"),
        ("opus.opus", "-c:a libopus"),
        ("opus.ogg", "-c:a libopus"),
        ("wma.wma", "-c:a wmav2 -b:a 192k"),
        ("ac3.ac3", "-c:a ac3"),
        ("aiff.aiff", "-c:a pcm_s16be"),
        ("aiff 24.aif", "-c:a pcm_s24be"),
        ("16.wav", "-c:a pcm_s16le"),
        ("24.wav", "-c:a pcm_s24le"),
        ("32.wav", "-c:a pcm_s32le"),
        ("float.wav", "-c:a pcm_f32le"),
        ("8 bit 8k.wav", "-c:a pcm_u8 -ar 8000"),
        ("8k.wav", "-c:a pcm_s16le -ar 8000"),
        ("44100.wav", "-c:a pcm_s16le -ar 44100"),
        ("192k.wav", "-c:a pcm_s24le -ar 192000"),
        ("adpcm.wav", "-c:a adpcm_ms"),
        ("mulaw.wav", "-c:a pcm_mulaw -ar 8000"),
        ("wavpack.wv", "-c:a wavpack"),
        ("mka.mka", "-c:a libopus"),
        ("caf.caf", "-c:a pcm_s16le"),
    ];
    let mut table = vec![];
    for (name, args) in all {
        for ch in ["1", "2"] {
            let f = d.join(format!("{ch} {name}"));
            let mut a = vec!["-f", "lavfi", "-i", TONE, "-ac", ch];
            // to both sides at full volume, ffmpeg takes 3 dB off by itself
            if ch == "2" {
                a.extend(["-af", "pan=stereo|c0=c0|c1=c0"]);
            }
            a.extend(args.split(' '));
            // these begin with silence from the encoder and do not say how much
            let late = match name {
                "vbr no header.mp3" | "aac.aac" => 0.022,
                "wma.wma" => 0.043,
                _ => 0.0,
            };
            let r = made(&a, &f).map_or_else(|| listen(&f, late, 0.012), |e| Err(format!("not made: {e}")));
            table.push((format!("{ch} {name}"), r));
        }
    }
    for (name, args) in [
        ("surround.wav", "-c:a pcm_s16le"),
        ("surround.ac3", "-c:a ac3 -b:a 640k"),
        ("surround.m4a", "-c:a aac"),
        ("surround.flac", "-c:a flac"),
    ] {
        let f = d.join(name);
        // the same tone on the front speakers
        let mut a = vec!["-f", "lavfi", "-i", TONE, "-af", "pan=5.1|FL=c0|FR=c0|FC=0*c0|LFE=0*c0|BL=0*c0|BR=0*c0"];
        a.extend(args.split(' '));
        let r = made(&a, &f).map_or_else(|| listen(&f, 0.0, 0.012), |e| Err(format!("not made: {e}")));
        table.push((name.into(), r));
    }
    finish(table, d, stays);
}

/// red, green over blue, white
const CORNERS: &str = "color=black:s=96x64:r=1:d=1,format=gbrap,geq=r='255*(lt(X,W/2)*lt(Y,H/2)+gte(X,W/2)*gte(Y,H/2))':g='255*gte(X,W/2)':b='255*gte(Y,H/2)':a='if(lt(Y,H/2),255,128)'";

/// the four corners are where they belong
fn corners(f: &Frame, alpha: bool) -> Result<(), String> {
    for (x, y, want) in [(0.2, 0.2, [255, 0, 0]), (0.8, 0.2, [0, 255, 0]), (0.2, 0.8, [0, 0, 255]), (0.8, 0.8, [255, 255, 255])] {
        let got = pixel(f, x, y);
        let a = if alpha && y > 0.5 { 128.0 } else { 255.0 };
        if got.iter().zip(want).any(|(a, b)| (a - b as f64).abs() > 9.0) || (got[3] - a).abs() > 3.0 {
            return Err(format!("{got:.0?} at {x} {y}"));
        }
    }
    Ok(())
}

fn picture(f: &Path, alpha: bool) -> Result<(), String> {
    let m = probe(f)?;
    if (m.w, m.h, m.still, m.alpha) != (96, 64, true, alpha || m.vcodec == "gif") {
        return Err(format!("read as {}x{}, still {}, transparent {}", m.w, m.h, m.still, m.alpha));
    }
    let s = Spec { w: 96, h: 64, ..spec(&m, FPS) };
    corners(&*Pool::default().get(1, &s, 70, true).0.ok_or("no picture")?, alpha)?;
    let t = thumbs(&m).ok_or("no thumbnail")?;
    corners(&Frame { w: t.w, h: t.h, rgba: true, data: t.frames[0].clone() }, alpha)
}

/// JPEG with a note from the camera which way is up
fn with_exif(jpeg: &[u8], turn: u8) -> Vec<u8> {
    let tiff = [b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".as_slice(), &[turn, 0, 0, 0, 0, 0, 0, 0]].concat();
    let len = (tiff.len() + 8) as u16;
    [&jpeg[..2], &[0xFF, 0xE1], &len.to_be_bytes(), b"Exif\0\0", &tiff, &jpeg[2..]].concat()
}

#[test]
fn pictures_of_every_kind() {
    let (d, stays) = folder("pictures");
    let mut table = vec![];
    for (name, alpha, args) in [
        ("jpg.jpg", false, "-q:v 1 -pix_fmt yuvj444p"),
        ("jpg 420.jpeg", false, "-q:v 1 -pix_fmt yuvj420p"),
        ("png.png", false, "-pix_fmt rgb24"),
        ("png alpha.png", true, "-pix_fmt rgba"),
        ("png 16.png", false, "-pix_fmt rgb48be"),
        ("png 16 alpha.png", true, "-pix_fmt rgba64be"),
        ("100%d.png", false, "-pix_fmt rgb24"),
        ("50% off #1.jpg", false, "-q:v 1 -pix_fmt yuvj444p"),
        ("webp.webp", false, "-c:v libwebp -quality 100 -pix_fmt yuv420p"),
        ("webp alpha.webp", true, "-c:v libwebp -lossless 1 -pix_fmt bgra"),
        ("bmp.bmp", false, "-pix_fmt bgr24"),
        ("tiff.tiff", false, "-pix_fmt rgb24"),
        ("tiff 16.tif", false, "-pix_fmt rgb48le"),
        ("tiff alpha.tif", true, "-pix_fmt rgba"),
        ("avif.avif", false, "-c:v libaom-av1 -still-picture 1 -crf 2 -cpu-used 6 -pix_fmt yuv444p"),
        ("avif 10.avif", false, "-c:v libaom-av1 -still-picture 1 -crf 2 -cpu-used 6 -pix_fmt yuv420p10le"),
        ("one.gif", true, "-vf format=rgb24"),
        ("tga.tga", false, "-pix_fmt bgr24"),
    ] {
        let f = d.join(name);
        let mut a = vec!["-f", "lavfi", "-i", CORNERS, "-frames:v", "1"];
        if !name.ends_with("gif") && !name.ends_with("webp") && !name.ends_with("avif") {
            a.extend(["-f", "image2", "-update", "1"]);
        }
        a.extend(args.split(' '));
        let r = made(&a, &f).map_or_else(|| picture(&f, alpha && !name.ends_with("gif")), |e| Err(format!("not made: {e}")));
        table.push((name.to_string(), r));
    }
    // what each number means: how the picture has to be stored to come out upright
    let stored = ["null", "hflip", "hflip,vflip", "vflip", "transpose=0", "transpose=2", "transpose=3", "transpose=1"];
    for (i, filter) in stored.iter().enumerate() {
        let f = d.join(format!("exif {}.jpg", i + 1));
        let r = made(&["-f", "lavfi", "-i", CORNERS, "-frames:v", "1", "-vf", filter, "-q:v", "1", "-pix_fmt", "yuvj444p"], &f);
        let r = r.map_or_else(
            || {
                let plain = std::fs::read(&f).unwrap();
                if !plain.windows(4).any(|w| w == b"Exif") {
                    std::fs::write(&f, with_exif(&plain, i as u8 + 1)).unwrap();
                }
                picture(&f, false)
            },
            |e| Err(format!("not made: {e}")),
        );
        table.push((format!("exif {}.jpg", i + 1), r));
    }
    finish(table, d, stays);
}

#[test]
fn bad_files_say_what_is_wrong() {
    let d = dir("bad");
    let start = std::time::Instant::now();
    let good = d.join("good.mp4");
    let video = pattern("352x288");
    let args =
        ["-f", "lavfi", "-i", &video, "-f", "lavfi", "-i", TONE, "-frames:v", "48", "-c:v", "libx264", "-g", "12", "-pix_fmt", "yuv420p"];
    assert_eq!(made(&args, &good), None);
    let whole = std::fs::read(&good).unwrap();
    let write = |name: &str, bytes: &[u8]| {
        let f = d.join(name);
        std::fs::write(&f, bytes).unwrap();
        f
    };
    for (name, bytes, says) in [
        ("empty.mp4", &b""[..], "empty"),
        ("text.mp4", b"hello, this is no video\n", "not a video"),
        ("notes.txt", b"hello, this is no video\n", "not a video"),
        ("drawing.svg", b"<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'><rect width='9' height='9'/></svg>", "SVG"),
        ("list.m3u8", b"#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2,\ngood.mp4\n#EXT-X-ENDLIST\n", "text file"),
        ("list.mp4", b"ffconcat version 1.0\nfile good.mp4\n", "text file"),
        ("cut.mp4", &whole[..whole.len() / 2], "cut off"),
        ("zeros.mov", &[0; 5000], "not a video"),
        ("noise.mp3", &(0..9000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect::<Vec<_>>(), "not a video"),
        ("head.png", b"\x89PNG\r\n\x1a\n", "damaged"),
    ] {
        let e = probe(&write(name, bytes)).map(|m| format!("{m:?}")).unwrap_err();
        assert!(e.starts_with(name) && e.contains(says), "{name}: {e}");
        assert!(!e.contains(d.to_str().unwrap()), "{e}");
    }
    // the ending does not matter
    for name in ["movie.png", "movie.txt", "movie", "movie.mp3", "Film ü 100%d [1] 'x'.mkv"] {
        look(&write(name, &whole), "h264", false, (352, 288), true).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    // half of a file that can be read from the front shows what is there, holds the last picture and ends
    let mkv = d.join("whole.mkv");
    assert_eq!(made(&["-i", good.to_str().unwrap(), "-c", "copy"], &mkv), None);
    let bytes = std::fs::read(&mkv).unwrap();
    let half = write("half.mkv", &bytes[..bytes.len() / 2]);
    let m = probe(&half).unwrap();
    let mut pool = Pool::default();
    let s = spec(&m, FPS);
    assert!(pool.get(1, &s, 3, true).0.is_some());
    for k in [40, 47] {
        assert!(pool.get(1, &s, k, true).1, "picture {k} of half a file");
    }
    assert!(decode(&half, Heard::plain(), 1, &[]).is_ok());
    // a video as browsers record it, without its length
    let live = d.join("live.webm");
    let args = ["-f", "lavfi", "-i", &video, "-frames:v", "48", "-c:v", "libvpx", "-b:v", "4M", "-pix_fmt", "yuv420p", "-live", "1"];
    if made(&args, &live).is_none() {
        look(&live, "vp8", false, (352, 288), false).unwrap();
    }
    assert!(start.elapsed().as_secs() < 100);
    std::fs::remove_dir_all(d).unwrap();
}
