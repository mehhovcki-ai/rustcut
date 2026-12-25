use crate::audio::{Bank, Mixer, matched};
use crate::export::*;
use crate::media::ffmpeg;
use crate::model::*;
use crate::render::{Gpu, Renderer};
use std::collections::VecDeque;
use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::sync::mpsc::sync_channel;

/// Runs to the end on the calling thread. `gpu` can be shared with the window.
pub fn run(project: &Project, set: &Settings, gpu: Gpu, bank: &Bank, prog: &Progress) {
    // written next to the target and renamed at the end, so a failed export never eats an older file
    let ext = set.path.extension().map_or(set.format.ext().into(), |e| e.to_string_lossy().into_owned());
    let part = set.path.with_extension(format!("part.{ext}"));
    let sound = set.path.with_extension("part.sound");
    let job = std::panic::AssertUnwindSafe(|| work(project, set, gpu, bank, prog, &part, &sound));
    let r = std::panic::catch_unwind(job).unwrap_or_else(|_| Err("rustcut hit a bug while exporting".into()));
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
    if let Some(m) = p
        .media
        .iter()
        .find(|m| !m.path.exists() && p.tracks.iter().flat_map(|t| &t.clips).any(|c| p.media_of(c).is_some_and(|x| x.id == m.id)))
    {
        return Err(format!("{} is missing, relink it first", m.name));
    }
    prog.total.store(to - from, Ordering::Relaxed);
    let stopped = || prog.stop.load(Ordering::Relaxed);
    let file_error = |e: std::io::Error| format!("could not write to {}: {e}", part.parent().unwrap_or(part).display());

    let has_sound =
        p.tracks.iter().filter(|t| p.hears(t)).flat_map(|t| &t.clips).any(|c| p.sounds(c));
    let wants_sound = !matches!(set.format, Format::Gif | Format::Png);
    if wants_sound && has_sound {
        bank.wait_all(&p, &prog.stop)?;
        let mut f = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(sound).map_err(file_error)?);
        let (mut at, end) = (p.fps.sample(from), p.fps.sample(to));
        let mut block = vec![[0f32; 2]; 48000];
        let mut mixer = Mixer::new(None);
        mixer.boost = matched(&p, bank, (at, end), &prog.stop);
        while at < end && !stopped() {
            let n = (end - at).min(48000) as usize;
            mixer.mix(&p, bank, at, 1, &mut block[..n]);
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
            let enc = if set.encoder.is_empty() {
                working(set.format).first().copied().unwrap_or("libx264").to_string()
            } else {
                set.encoder.clone()
            };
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
    let mut child =
        c.arg(part).stderr(Stdio::piped()).spawn().map_err(|e| format!("could not start ffmpeg, it should sit next to rustcut: {e}"))?;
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
                    let keep = p
                        .tracks
                        .iter()
                        .flat_map(|t| &t.clips)
                        .filter(|c| c.start <= *near.end() && c.end() + set.fps.f64() as i64 * 10 >= f)
                        .map(|c| c.id)
                        .collect();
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
