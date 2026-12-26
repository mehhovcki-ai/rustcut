//! Time and plain text only. Formatting in an input file belongs to its player.
//! Images and the video export use RustCut text styles instead.
use crate::model::{Fps, Kind, Project};
use std::fmt::Write;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Format {
    Srt,
    Vtt,
    Ass,
}
use Format::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cue {
    pub start: i64,
    pub end: i64,
    pub text: String,
}

impl Format {
    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "srt" => Some(Srt),
            "vtt" => Some(Vtt),
            "ass" => Some(Ass),
            _ => None,
        }
    }

    fn timestamp(self, time: &str) -> Option<i64> {
        let number = |x: &str| x.bytes().all(|c| c.is_ascii_digit()).then(|| x.parse::<i64>().ok()).flatten();
        let (whole, part) = time.trim().split_once([',', '.'])?;
        let mut clock = whole.rsplit(':');
        let s = number(clock.next()?)?;
        let m = number(clock.next()?)?;
        let h = match clock.next() {
            None if self == Vtt => 0,
            Some(x) => number(x)?,
            None => return None,
        };
        if clock.next().is_some() || s >= 60 || m >= 60 || !(1..=3).contains(&part.len()) {
            return None;
        }
        let ms = number(part)? * 10i64.pow(3 - part.len() as u32);
        h.checked_mul(3_600_000)?.checked_add((m * 60 + s) * 1000 + ms)
    }

    pub fn parse(self, input: &str, fps: Fps) -> Result<Vec<Cue>, String> {
        let input = input.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
        if input.contains('\0') {
            return Err("Save the captions as UTF-8 first".into());
        }
        let mut cues = vec![];
        let mut add = |line: usize, a: &str, b: &str, words: String| -> Result<(), String> {
            let time = |s: &str| self.timestamp(s).ok_or_else(|| format!("Invalid time on line {line}"));
            let (a, b) = (time(a)?, time(b)?);
            if b <= a {
                return Err(format!("A caption must end after it starts on line {line}"));
            }
            if words.trim().is_empty() {
                return Err(format!("No text for the caption on line {line}"));
            }
            let frame = |ms| (ms as f64 * fps.f64() / 1000.0).round() as i64;
            let start = frame(a);
            let end = frame(b).max(start + 1);
            cues.push(Cue { start, end, text: words });
            Ok(())
        };
        let mut lines = input.lines().enumerate().map(|(i, s)| (i + 1, s));
        if self == Ass {
            let mut events = false;
            let mut fields = (1, 2, 10);
            for (line, s) in lines {
                let s = s.trim();
                if s.starts_with('[') {
                    events = s.eq_ignore_ascii_case("[events]");
                    continue;
                }
                if !events || s.starts_with(';') || s.is_empty() {
                    continue;
                }
                let err = || format!("Invalid ASS event on line {line}");
                let (key, values) = s.split_once(':').ok_or_else(err)?;
                if key.eq_ignore_ascii_case("format") {
                    let names: Vec<_> = values.split(',').map(str::trim).collect();
                    let index = |name| names.iter().position(|v| v.eq_ignore_ascii_case(name)).ok_or_else(err);
                    if index("Text")? + 1 != names.len() {
                        return Err("ASS Text must be the last field".into());
                    }
                    fields = (index("Start")?, index("End")?, names.len());
                } else if key.eq_ignore_ascii_case("dialogue") {
                    let (a, b, count) = fields;
                    let v: Vec<_> = values.splitn(count, ',').collect();
                    if v.len() != count {
                        return Err(err());
                    }
                    let words = plain(v[count - 1], Ass).replace("\\N", "\n").replace("\\n", "\n").replace("\\h", "\u{a0}");
                    add(line, v[a], v[b], words)?;
                }
            }
        } else {
            if self == Vtt {
                if lines.next().and_then(|(_, s)| s.split_whitespace().next()) != Some("WEBVTT") {
                    return Err("Missing WEBVTT header".into());
                }
                for (line, s) in lines.by_ref() {
                    if s.trim().is_empty() {
                        break;
                    }
                    if s.contains("-->") {
                        return Err(format!("Expected a blank line before line {line}"));
                    }
                }
            }
            while let Some((mut line, mut s)) = lines.next() {
                if s.trim().is_empty() {
                    continue;
                }
                if self == Vtt && matches!(s.split_whitespace().next(), Some("NOTE" | "STYLE" | "REGION")) {
                    for (_, comment) in lines.by_ref() {
                        if comment.trim().is_empty() {
                            break;
                        }
                    }
                    continue;
                }
                if !s.contains("-->") {
                    (line, s) = lines.next().ok_or_else(|| format!("Missing times after line {line}"))?;
                }
                let (a, b) = s.split_once("-->").ok_or_else(|| format!("Missing times on line {line}"))?;
                let mut words = vec![];
                for (n, text) in lines.by_ref() {
                    if text.trim().is_empty() {
                        break;
                    }
                    if text.contains("-->") {
                        return Err(format!("Expected a blank line before line {n}"));
                    }
                    words.push(text);
                }
                add(line, a, b.split_whitespace().next().unwrap_or(""), plain(&words.join("\n"), self))?;
            }
        }
        if cues.is_empty() {
            return Err("This file has no captions".into());
        }
        cues.sort_by_key(|c| c.start);
        Ok(cues)
    }

    pub fn write(self, cues: &[Cue], fps: Fps) -> Result<String, String> {
        let mut out = match self {
            Srt => String::new(),
            Vtt => "WEBVTT\n\n".into(),
            Ass => ASS.into(),
        };
        let units = |f| (fps.secs(f) * if self == Ass { 100.0 } else { 1000.0 }).round() as i64;
        for (i, c) in cues.iter().enumerate() {
            let start = units(c.start);
            let end = units(c.end).max(start + 1);
            let (a, b) = (self.clock(start), self.clock(end));
            let n = i + 1;
            let text = c.text.trim();
            if text.is_empty() || text.contains(['\0', '\r']) {
                return Err(format!("Check the text of caption {n}"));
            }
            if self == Ass {
                // ASS interprets these sequences even in plain dialogue. Never turn user text into drawing commands.
                if text.contains(['{', '}']) || ["\\n", "\\N", "\\h"].iter().any(|s| text.contains(s)) {
                    return Err(format!("Caption {n} contains ASS commands. Use SRT or VTT to keep the literal text"));
                }
                writeln!(out, "Dialogue: 0,{a},{b},Default,,0,0,0,,{}", text.replace('\n', "\\N")).unwrap();
            } else {
                if text.lines().any(|s| s.trim().is_empty()) {
                    return Err(format!("Remove the blank line in caption {n}"));
                }
                let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
                if self == Srt {
                    writeln!(out, "{n}").unwrap();
                }
                writeln!(out, "{a} --> {b}\n{text}\n").unwrap();
            }
        }
        Ok(out)
    }

    fn clock(self, time: i64) -> String {
        let s = time / if self == Ass { 100 } else { 1000 };
        let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
        match self {
            Srt => format!("{h:02}:{m:02}:{s:02},{:03}", time % 1000),
            Vtt => format!("{h:02}:{m:02}:{s:02}.{:03}", time % 1000),
            Ass => format!("{h}:{m:02}:{s:02}.{:02}", time % 100),
        }
    }
}

fn plain(mut input: &str, format: Format) -> String {
    let (open, close) = if format == Ass { ('{', '}') } else { ('<', '>') };
    let mut out = String::new();
    while let Some((before, after)) = input.split_once(open) {
        out.push_str(before);
        let Some((tag, rest)) = after.split_once(close) else {
            out.push(open);
            input = after;
            break;
        };
        let skip = if format == Ass {
            tag.starts_with('\\')
        } else {
            let name = tag.trim_start_matches('/').split([' ', '.']).next().unwrap_or("");
            matches!(name.to_ascii_lowercase().as_str(), "b" | "i" | "u" | "s" | "font" | "c" | "v" | "lang" | "ruby" | "rt")
                || format == Vtt && Vtt.timestamp(tag).is_some()
        };
        if !skip {
            out.push(open);
            out.push_str(tag);
            out.push(close);
        }
        input = rest;
    }
    out.push_str(input);
    if format == Ass { out } else { out.replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", "\u{a0}").replace("&amp;", "&") }
}

const ASS: &str = "[Script Info]
ScriptType: v4.00+
PlayResX: 1920
PlayResY: 1080

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,Arial,54,&H00FFFFFF,&H000000FF,&H00000000,&H70000000,0,0,0,0,100,100,0,0,1,3,0,2,40,40,80,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
";

/// Make the range start at zero and clip both sides before passing subtitles to the muxer.
pub fn stream(p: &Project, index: usize, from: i64, to: i64) -> Result<String, String> {
    let track = p.tracks.get(index).ok_or("Subtitle track not found")?;
    let cues: Vec<_> = track
        .clips
        .iter()
        .filter_map(|c| {
            let Kind::Text(style) = &c.kind else { return None };
            if c.off || c.start >= to || c.end() <= from {
                return None;
            }
            Some(Cue { start: c.start.max(from) - from, end: c.end().min(to) - from, text: style.text.clone() })
        })
        .collect();
    if cues.is_empty() {
        return Err(format!("No captions on {} in the export range", track.name));
    }
    Format::Srt.write(&cues, p.fps)
}

/// The preview and the export hide only the clips moved into separate streams.
/// Other clips on the same tracks still belong to the picture.
pub fn separate(p: &mut Project, tracks: &[usize]) {
    for &t in tracks {
        if let Some(track) = p.tracks.get_mut(t) {
            for c in &mut track.clips {
                if matches!(c.kind, Kind::Text(_)) {
                    c.off = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Bank;
    use crate::export::{self, Progress, Settings};
    use crate::media::{
        self,
        tests::{clear, dir, make},
    };
    use crate::model::{Clip, Marker, TextStyle, TrackKind};
    use crate::render::Gpu;
    use std::process::Stdio;

    fn story() -> Project {
        let mut p = Project { w: 320, h: 180, ..Default::default() };
        for name in ["Polski", "English"] {
            let t = p.add_track(TrackKind::Video);
            p.tracks[t].name = name.into();
            p.tracks[t].hide = t == 3;
            for (start, len, word) in [(0, 15, "A"), (18, 22, "B"), (44, 12, "C")] {
                let id = p.id();
                let style = TextStyle { text: format!("{word} {name}"), ..Default::default() };
                p.tracks[t].clips.push(Clip::new(id, Kind::Text(style), start, len));
            }
        }
        p.markers.push(Marker { t: 12, name: "Middle".into(), ..Default::default() });
        p
    }

    fn settings(path: &Path) -> Settings {
        Settings {
            replace: true,
            path: path.into(),
            format: export::Format::H264,
            w: 320,
            h: 180,
            fps: Fps { num: 60, den: 1 },
            encoder: "libx264".into(),
            quality: 70,
            bitrate: None,
            sound_bitrate: 128,
            stereo: false,
            range: Some((6, 30)),
            chapters: true,
            captions: vec![2, 3],
        }
    }

    fn render(p: &Project, set: &Settings, gpu: &Gpu) -> Result<(), String> {
        let progress = Progress::default();
        export::run(p, set, gpu.clone(), &Bank::default(), &progress);
        progress.end.lock().unwrap().take().unwrap().map(|_| ())
    }

    fn decode(path: &Path, args: &[&str]) -> Vec<u8> {
        let mut cmd = media::ffmpeg();
        media::open(&mut cmd, path);
        let output = cmd.args(args).arg("-").stdout(Stdio::piped()).stderr(Stdio::piped()).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        output.stdout
    }

    #[test]
    fn captions_streams_and_chapters_survive_a_range_and_rate_change() {
        let gpu = Gpu::headless().unwrap();
        let d = dir("caption-streams");
        let mut p = story();
        for ext in ["mp4", "mkv", "mov"] {
            if ext == "mkv" {
                let wav = d.join("a.wav");
                make(&["-f", "lavfi", "-i", "sine=440:r=48000:d=2"], &wav);
                export::tests::put(&mut p, 1, &wav, 0, 60, 0);
            }
            let out = d.join(format!("movie.{ext}"));
            render(&p, &settings(&out), &gpu).unwrap();
            let mut probe = media::tool("ffprobe");
            probe.args(["-v", "error", "-show_streams", "-show_chapters", "-of", "json"]);
            media::open(&mut probe, &out);
            let output = probe.stdout(Stdio::piped()).output().unwrap();
            let info: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            let tracks = info["streams"].as_array().unwrap();
            assert_eq!(tracks.iter().filter(|s| s["codec_type"] == "video").count(), 1);
            assert_eq!(tracks.iter().filter(|s| s["codec_type"] == "audio").count(), usize::from(ext != "mp4"));
            let subs: Vec<_> = tracks.iter().filter(|s| s["codec_type"] == "subtitle").collect();
            assert_eq!(subs.len(), 2, "{info}");
            assert!(subs.iter().all(|s| s["codec_name"] == if ext == "mkv" { "subrip" } else { "mov_text" }));
            assert_eq!(info["chapters"][1]["tags"]["title"], "Middle", "{info}");
            let pixels = decode(&out, &["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo"]);
            assert!(!pixels.is_empty() && pixels.iter().all(|&x| x < 10), "captions burned in again");
            for (n, name) in ["Polski", "English"].iter().enumerate() {
                let data = decode(&out, &["-map", &format!("0:s:{n}"), "-f", "srt"]);
                let text = String::from_utf8(data).unwrap();
                let cues = Srt.parse(&text, p.fps).unwrap();
                assert_eq!(cues.len(), 2, "{text}");
                assert_eq!(cues[0].text, format!("A {name}"));
                assert_eq!(cues[1].text, format!("B {name}"));
                // AAC in Matroska may shift the clock by a priming packet.
                assert!(
                    cues[0].start <= 1 && cues[0].end.abs_diff(9) <= 1 && cues[1].start.abs_diff(12) <= 1 && cues[1].end.abs_diff(24) <= 1,
                    "{text}"
                );
            }
        }
        assert!(!p.tracks[2].clips[0].off);
        clear(&d);
    }

    #[test]
    fn captions_export_never_touches_existing_work_files() {
        let gpu = Gpu::headless().unwrap();
        let d = dir("caption-temp");
        let p = story();
        let out = d.join("movie.mp4");
        let neighbours = ["movie.part.mp4", "movie.part.sound", "movie.part.chapters", "movie.part.srt"];
        for file in neighbours {
            std::fs::write(d.join(file), b"preserve").unwrap();
        }
        let mut set = settings(&out);
        set.captions.clear();
        render(&p, &set, &gpu).unwrap();
        let pixels = decode(&out, &["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo"]);
        assert!(pixels.iter().filter(|&&v| v > 180).count() > 60, "default burn-in");
        let old = std::fs::read(&out).unwrap();
        for file in neighbours {
            assert_eq!(std::fs::read(d.join(file)).unwrap(), b"preserve");
        }
        set.captions = vec![2, 3];
        set.encoder = "libnotreal".into();
        assert!(render(&p, &set, &gpu).is_err());
        assert_eq!(std::fs::read(&out).unwrap(), old);
        for file in neighbours {
            assert_eq!(std::fs::read(d.join(file)).unwrap(), b"preserve");
        }
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 5);
        clear(&d);
    }
}
