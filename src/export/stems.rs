//! The sound of a project in several files: one for each track, or for each group of the mixer.
use crate::audio::{Bank, By, Splitter, bent, matched, stems};
use crate::export::*;
use crate::media::{ffmpeg, input};
use crate::model::*;
use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::Ordering;

/// what a file system does not take out of a name
fn tame(name: &str) -> String {
    let bad = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
    name.chars().take(60).map(|c| if bad(c) { '_' } else { c }).collect::<String>().trim_matches([' ', '.']).into()
}

pub(super) fn write(
    p: &Project,
    (by, format): (By, Format),
    (from, to): (i64, i64),
    speakers: Speakers,
    bank: &Bank,
    prog: &Progress,
    folder: &Path,
) -> Result<(), String> {
    let stopped = || prog.stop.load(Ordering::Relaxed);
    let all = stems(p, by);
    if all.is_empty() {
        return Err(t!("there is no sound to export").into());
    }
    *prog.stage.lock().unwrap() = "Preparing the sound";
    let _all = bank.wait_all(p, &prog.stop)?;
    let (mut at, end) = (p.fps.sample(from), p.fps.sample(to));
    let boost = matched(p, bank, (at, end), &prog.stop);
    let mut split = Splitter::new(p, &all, by, boost);
    let mut files = vec![];
    for (n, s) in all.iter().enumerate() {
        let path = folder.join(format!("{:02} {}.{}", n + 1, tame(&s.name), format.ext()).replace(" .", "."));
        let mut c = ffmpeg();
        c.args(["-f", "f32le", "-ar", &SR.to_string(), "-ch_layout", speakers.code(), "-i", "pipe:0"]);
        match format {
            Format::Flac => c.args(["-c:a", "flac", "-sample_fmt", "s32", "-bits_per_raw_sample", "24"]),
            // Nothing holds a part down, so it may be louder than a whole number can say. Three hours are more than a WAV takes.
            _ => c.args(["-c:a", "pcm_f32le", "-rf64", "auto"]),
        };
        let child = c.arg(input(&path)).stdin(Stdio::piped()).stderr(Stdio::piped()).spawn();
        files.push((child.map_err(|e| tf!("could not start ffmpeg, it should sit next to rustcut: {e}"))?, path, 0f32));
    }
    *prog.stage.lock().unwrap() = "";
    let channels = speakers.channels();
    let mut out = vec![vec![]; all.len()];
    'all: while at < end && !stopped() {
        let n = (end - at).min(48000) as usize;
        out.iter_mut().for_each(|o| o.resize(n * channels, 0.0));
        split.mix(p, bank, at, &mut out, channels);
        for ((child, _, top), out) in files.iter_mut().zip(&out) {
            *top = out.iter().fold(*top, |t, v| t.max(v.abs()));
            if child.stdin.as_mut().unwrap().write_all(bytemuck::cast_slice(out)).is_err() {
                break 'all; // ffmpeg quit, its own message says why
            }
        }
        at += n as i64;
        prog.done.store(p.fps.frame_of_sample(at) - from, Ordering::Relaxed);
    }
    let (mut silent, mut loud, mut failed) = (vec![], vec![], None);
    let count = files.len();
    for ((mut child, path, top), s) in files.into_iter().zip(&all) {
        if stopped() {
            _ = child.kill();
        }
        let r = child.wait_with_output().map_err(|e| e.to_string())?;
        if !r.status.success() {
            failed = failed.or(Some(explain(String::from_utf8_lossy(&r.stderr).trim())));
        }
        if top < 1e-5 {
            std::fs::remove_file(&path).map_err(|e| plain(&e))?;
            silent.push(s.name.as_str());
        } else if top > 1.0 && format == Format::Flac {
            loud.push(s.name.as_str());
        }
    }
    if stopped() {
        return Err(CANCELLED.into());
    }
    if let Some(e) = failed {
        return Err(e);
    }
    if silent.len() == count {
        return Err(t!("there is no sound in this part").into());
    }
    let mut note = match by {
        By::Track => t!("Each file is one track with its effects, fader, ducking and the volume of the master."),
        By::Group => {
            t!("Each file is what a group, a shared effect or a track without a group gives to the mix, with the volume of the master.")
        }
    }
    .to_string();
    note += if p.master.limiter || boost != 1.0 {
        t!(" Together they are the mix before its limiter.")
    } else {
        t!(" Together they are the mix.")
    };
    let list = |names: &[&str]| names.join(", ");
    let bent = if by == By::Track { bent(p, &all) } else { vec![] };
    if !bent.is_empty() {
        let names = bent.join(", ");
        note += &tf!(" Only nearly for {names}: an effect there listens to all of its tracks. One file for each group is exact.");
    }
    if !silent.is_empty() {
        note += &tf!(" Nothing is heard of {} here, so there is no file.", list(&silent));
    }
    if !loud.is_empty() {
        note += &tf!(" Too loud for FLAC and cut off: {}. WAV has room for it.", list(&loud));
    }
    *prog.note.lock().unwrap() = Some(note);
    Ok(())
}
