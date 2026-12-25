use crate::media::*;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

/// How the clock inside a file relates to ours, which starts at 0. ffmpeg can move clocks by itself, but gets it
/// wrong after a seek in transport streams, so it is told to leave them alone and this is used instead.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Timing {
    /// where the file begins, for its sound
    pub start: f64,
    /// Where its pictures begin. Encoders let the sound start a few milliseconds before the picture, that is
    /// evened out: this is whole frames away from the first picture, and at most half a frame from `start`.
    pub video: f64,
    /// seconds to seek further back, for files without a list of their key frames
    pub early: f64,
    /// which of the two kinds of HDR it is, when it is
    pub hlg: bool,
}

type Seen = HashMap<PathBuf, (Option<SystemTime>, Timing)>;
static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(Default::default);

fn changed(path: &Path) -> Option<SystemTime> {
    path.metadata().and_then(|m| m.modified()).ok()
}

/// asks ffprobe when the file was not looked at yet, so not for the ui thread
pub fn timing(path: &Path) -> Timing {
    let now = changed(path);
    if let Some(t) = SEEN.lock().unwrap().get(path).filter(|t| t.0 == now) {
        return t.1;
    }
    let j = ask(path, &["-show_format", "-show_streams"]).map(|r| r.0).unwrap_or_default();
    note(path, &j)
}

pub(super) fn note(path: &Path, j: &Value) -> Timing {
    let start = number(&j["format"]["start_time"]).unwrap_or(0.0);
    let v = j["streams"].as_array().and_then(|s| s.iter().find(|s| is_video(s)));
    let mut t = Timing { start, video: start, early: 0.0, hlg: false };
    if let Some(v) = v {
        t.hlg = v["color_transfer"] == "arib-std-b67";
        let fps = ratio(&v["avg_frame_rate"]).or(ratio(&v["r_frame_rate"])).unwrap_or(30.0);
        let first = number(&v["start_time"]).unwrap_or(start);
        t.video = first - ((first - start) * fps).round() / fps;
        if ["mpegts", "mpeg"].contains(&j["format"]["format_name"].as_str().unwrap_or("")) {
            t.early = key_gap(path) * 1.5 + 0.5;
        }
    }
    SEEN.lock().unwrap().insert(path.to_path_buf(), (changed(path), t));
    t
}

/// the longest way between two key frames in the first seconds
fn key_gap(path: &Path) -> f64 {
    const LOOK: f64 = 15.0;
    let packets = packets(path, &["-read_intervals", "%+15"]);
    let keys: Vec<f64> = packets.iter().filter(|p| p.2).map(|p| p.0).collect();
    let end = packets.iter().map(|p| p.0).fold(0.0, f64::max);
    keys.windows(2).map(|w| w[1] - w[0]).chain(keys.last().map(|k| end - k)).reduce(f64::max).unwrap_or(LOOK)
}

/// time, length and whether it is a key frame, for every packet of the picture, or of the sound when there is none
pub(super) fn packets(path: &Path, more: &[&str]) -> Vec<(f64, f64, bool)> {
    for stream in ["V:0", "a:0"] {
        let mut c = tool("ffprobe");
        c.args(["-v", "quiet", "-select_streams", stream, "-show_entries", "packet=pts_time,duration_time,flags", "-of", "csv=p=0"])
            .args(more);
        open(&mut c, path);
        let out = c.stdout(Stdio::piped()).output();
        let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let line = |l: &str| {
            let mut f = l.split(',');
            let at = f.next()?.parse().ok()?;
            let len = f.next()?.parse().unwrap_or(0.0);
            Some((at, len, f.next()?.contains('K')))
        };
        let all: Vec<_> = text.lines().filter_map(line).collect();
        if !all.is_empty() {
            return all;
        }
    }
    vec![]
}

/// what ffprobe finds, and what it complains about
pub(super) fn ask(path: &Path, what: &[&str]) -> Result<(Value, String), String> {
    let mut c = tool("ffprobe");
    c.args(["-v", "error", "-of", "json"]).args(what);
    open(&mut c, path);
    let out = c
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("could not start ffprobe, it should sit next to rustcut: {e}"))?;
    Ok((serde_json::from_slice(&out.stdout).unwrap_or_default(), String::from_utf8_lossy(&out.stderr).into_owned()))
}

pub(super) fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.parse().ok())
}

pub(super) fn ratio(v: &Value) -> Option<f64> {
    let (a, b) = v.as_str()?.split_once(['/', ':'])?;
    let r = a.parse::<f64>().ok()? / b.parse::<f64>().ok()?;
    (r.is_finite() && r > 0.0).then_some(r)
}

/// a song's cover art is a video stream too, that one does not count
pub(super) fn is_video(s: &Value) -> bool {
    s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1
}
