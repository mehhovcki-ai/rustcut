//! Check the file that came out of the encoder. Deliberate fades and pauses count too.
use super::{ask, ffmpeg, is_video, number, open, ratio};
use serde::Serialize;
use serde_json::Value;
use std::io::Read;
use std::ops::Range;
use std::path::Path;
use std::process::Stdio;

#[cfg(test)]
mod tests;

#[derive(Debug, Serialize)]
pub struct Report {
    pub video: bool,
    pub audio: bool,
    pub findings: Vec<Finding>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Finding {
    pub kind: &'static str,
    pub start_ms: u64,
    pub end_ms: u64,
}

impl Report {
    fn add(&mut self, kind: &'static str, from: f64, rate: f64, ranges: Vec<Range<u64>>) {
        let ms = |n: u64| ((from + n as f64 / rate) * 1000.0).round() as u64;
        for r in ranges {
            let start_ms = ms(r.start);
            self.findings.push(Finding { kind, start_ms, end_ms: ms(r.end).max(start_ms + 1) });
        }
    }
}

pub fn check(path: &Path) -> Result<Report, String> {
    if !path.is_file() {
        return Err(format!("{}: file not found", path.display()));
    }
    // Restrict nested inputs as well as the file itself, even during the probe.
    let fields = "format=start_time,format_name:stream=codec_type,start_time,avg_frame_rate,r_frame_rate,channels,sample_rate:stream_disposition=attached_pic";
    let (info, error) = ask(path, &["-protocol_whitelist", "file", "-show_entries", fields])?;
    if !error.is_empty() {
        return Err(error.trim().to_owned());
    }
    if matches!(info["format"]["format_name"].as_str(), Some("hls" | "concat" | "dash" | "imf")) {
        return Err("give the exported file, not a playlist".into());
    }
    let streams = info["streams"].as_array().ok_or("ffprobe could not read the file")?;
    let picture = streams.iter().find(|s| is_video(s));
    let sound = streams.iter().find(|s| s["codec_type"] == "audio");
    if picture.is_none() && sound.is_none() {
        return Err("no video or audio to check".into());
    }
    let start = number(&info["format"]["start_time"]).unwrap_or(0.0);
    let offset = |s: &Value| (number(&s["start_time"]).unwrap_or(start) - start).max(0.0);
    let mut report = Report { video: picture.is_some(), audio: sound.is_some(), findings: vec![] };
    if let Some(v) = picture {
        video(path, v, offset(v), &mut report)?;
    }
    if let Some(a) = sound {
        audio(path, a, offset(a), &mut report)?;
    }
    report.findings.sort_by_key(|r| r.start_ms);
    Ok(report)
}

// Extend a range as soon as the minimum length is reached. This also keeps the last frame at EOF.
fn mark(ranges: &mut Vec<Range<u64>>, span: Range<u64>, gap: u64) {
    if let Some(last) = ranges.last_mut().filter(|last| span.start <= last.end + gap) {
        last.end = span.end;
    } else {
        ranges.push(span);
    }
}

fn video(path: &Path, stream: &Value, from: f64, report: &mut Report) -> Result<(), String> {
    let fps = ratio(&stream["avg_frame_rate"])
        .or_else(|| ratio(&stream["r_frame_rate"]))
        .filter(|f| (1.0..=480.0).contains(f))
        .ok_or("could not read the frame rate")?;
    let vf = format!("setpts=PTS-STARTPTS,fps={fps:.9}:start_time=0,scale=128:72:flags=area:out_range=pc,format=gray");
    let mut black = vec![];
    decode(path, &["-map", "0:V:0", "-vf", &vf, "-fps_mode", "passthrough", "-f", "rawvideo"], 128 * 72, |n, frame| {
        // Full-range luma. Stop as soon as more than 2% of the picture is bright.
        let limit = frame.len() / 50;
        if frame.iter().filter(|&&v| v > 25).nth(limit).is_none() {
            mark(&mut black, n..n + 1, 0);
        }
        Ok(())
    })?;
    report.add("black", from, fps, black);
    Ok(())
}

fn audio(path: &Path, stream: &Value, from: f64, report: &mut Report) -> Result<(), String> {
    let rate = number(&stream["sample_rate"]).unwrap_or(0.0) as u64;
    let channels = stream["channels"].as_u64().unwrap_or(0) as usize;
    if rate == 0 || !(1..=64).contains(&channels) {
        return Err("could not read the audio sample rate or channels".into());
    }
    // Preserve the original sample rate and channels. Downmixing can hide clipping or cancel opposite signals.
    let af = format!("asetpts=PTS-STARTPTS,aresample={rate}:async=1:first_pts=0");
    let mut peaks = vec![0u8; channels];
    let mut quiet = 0;
    let (mut silence, mut clipping) = (vec![], vec![]);
    decode(path, &["-map", "0:a:0", "-af", &af, "-f", "f32le"], channels * 4, |n, frame| {
        let mut silent = true;
        for (peak, sample) in peaks.iter_mut().zip(frame.chunks_exact(4)) {
            let level = f32::from_le_bytes(sample.try_into().unwrap()).abs();
            if !level.is_finite() {
                return Err("invalid audio sample".into());
            }
            silent &= level <= 0.001;
            *peak = if level >= 32767.0 / 32768.0 { peak.saturating_add(1) } else { 0 };
        }
        quiet = if silent { quiet + 1 } else { 0 };
        if quiet >= rate {
            mark(&mut silence, n + 1 - rate..n + 1, 0);
        }
        if peaks.iter().any(|&p| p >= 3) {
            // Group nearby peaks, so an overloaded tone does not print a line for every cycle.
            mark(&mut clipping, n - 2..n + 1, rate / 10);
        }
        Ok(())
    })?;
    report.add("silence", from, rate as f64, silence);
    report.add("possible_clipping", from, rate as f64, clipping);
    Ok(())
}

/// Read whole frames in batches. A short read, an empty stream or a decoder error must never give a clean report.
fn decode(path: &Path, args: &[&str], size: usize, mut visit: impl FnMut(u64, &[u8]) -> Result<(), String>) -> Result<(), String> {
    let mut c = ffmpeg();
    c.args(["-xerror", "-protocol_whitelist", "file", "-copyts"]);
    open(&mut c, path);
    let mut child = c
        .args(args)
        .args(["-threads", "1", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("could not start ffmpeg: {e}"))?;
    let result: Result<(), String> = (|| {
        let mut pipe = child.stdout.take().unwrap();
        let batch = 65536 / size * size;
        let mut data = Vec::with_capacity(batch);
        let mut n = 0;
        loop {
            data.clear();
            pipe.by_ref().take(batch as u64).read_to_end(&mut data).map_err(|e| e.to_string())?;
            if data.is_empty() {
                return if n == 0 { Err("ffmpeg produced no frames".into()) } else { Ok(()) };
            }
            if !data.len().is_multiple_of(size) {
                return Err("ffmpeg returned an incomplete frame".into());
            }
            for frame in data.chunks_exact(size) {
                visit(n, frame)?;
                n += 1;
            }
        }
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    result?;
    if !status.success() {
        return Err(format!("ffmpeg could not finish checking {} ({status})", path.display()));
    }
    Ok(())
}
