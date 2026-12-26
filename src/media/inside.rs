use crate::lock::Mutex;
use crate::media::*;
use serde_json::Value;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::LazyLock;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, SystemTime};

/// What a decoder has to know about a file, and a project does not. ffmpeg can move the clock of a file to 0 by
/// itself, but gets it wrong after a seek in transport streams, so it is told to leave it alone.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Inside {
    /// where the file begins, for its sound
    pub start: f64,
    /// Where its pictures begin. Encoders let the sound start a few milliseconds before the picture, that is
    /// evened out: this is whole frames away from the first picture, and at most half a frame from `start`.
    pub video: f64,
    /// seconds to seek further back, for files without a list of their key frames
    pub early: f64,
    /// which of the two kinds of HDR it is, when it is
    pub hlg: bool,
    pub grid: Option<Grid>,
    /// the same for all files that a graphics card reads in the same way
    pub kind: u64,
}

/// phones cut a picture into tiles, every one a stream, ffmpeg puts them together as this group
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Grid {
    pub group: usize,
    pub w: f64,
    pub h: f64,
    pub turn: Option<f64>,
}

fn grid(j: &Value) -> Option<Grid> {
    j["stream_groups"].as_array()?.iter().enumerate().find_map(|(group, g)| {
        let c = &g["components"][0];
        let on = g["disposition"]["default"] == 1 && number(&c["nb_tiles"])? > 1.0;
        on.then_some(Grid { group, w: number(&c["width"])?, h: number(&c["height"])?, turn: turned(g) })
    })
}

/// which way is up, in degrees
pub(super) fn turned(v: &Value) -> Option<f64> {
    v["side_data_list"].as_array()?.iter().find_map(|d| number(&d["rotation"]))
}

/// It shows everything around the camera, in the usual way with the poles above and below. ffprobe reads both kinds of notes that
/// say so, those of cameras and those of YouTube.
pub(super) fn around(v: &Value) -> bool {
    let of = |d: &Value| d["side_data_type"] == "Spherical Mapping" && d["projection"] == "equirectangular";
    v["side_data_list"].as_array().is_some_and(|all| all.iter().any(of))
}

/// one picture in the clothes of a video
pub(super) fn is_heif(j: &Value) -> bool {
    let brand = j["format"]["tags"]["major_brand"].as_str().unwrap_or("");
    ["avif", "heic", "heix", "heim", "heis", "mif1"].contains(&brand)
}

type Seen = HashMap<PathBuf, (Option<SystemTime>, Inside)>;
static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(Default::default);

fn changed(path: &Path) -> Option<SystemTime> {
    path.metadata().and_then(|m| m.modified()).ok()
}

/// asks ffprobe when the file was not looked at yet, so not for the ui thread
pub fn inside(path: &Path) -> Inside {
    let now = changed(path);
    if let Some(t) = SEEN.lock().unwrap().get(path).filter(|t| t.0 == now) {
        return t.1;
    }
    let j = ask(path, &["-show_format", "-show_streams"]).map(|r| r.0).unwrap_or_default();
    note(path, &j)
}

pub(super) fn note(path: &Path, j: &Value) -> Inside {
    let start = number(&j["format"]["start_time"]).unwrap_or(0.0);
    let v = j["streams"].as_array().and_then(|s| s.iter().find(|s| is_video(s)));
    // a busy computer may have had no room for ffprobe, the next one who asks tries again
    let mut sure = j["format"].is_object();
    let mut t = Inside { start, video: start, early: 0.0, hlg: false, grid: None, kind: 0 };
    if let Some(v) = v {
        if is_heif(j) {
            let groups = ask(path, &["-show_stream_groups"]).map(|r| r.0).unwrap_or_default();
            sure &= groups.is_object();
            t.grid = grid(&groups);
        }
        let mut h = std::hash::DefaultHasher::new();
        ["codec_name", "pix_fmt", "width", "height", "field_order"].map(|k| v[k].to_string()).hash(&mut h);
        t.kind = h.finish();
        t.hlg = v["color_transfer"] == "arib-std-b67";
        let fps = ratio(&v["avg_frame_rate"]).or(ratio(&v["r_frame_rate"])).unwrap_or(30.0);
        let first = number(&v["start_time"]).unwrap_or(start);
        t.video = first - ((first - start) * fps).round() / fps;
        if ["mpegts", "mpeg"].contains(&j["format"]["format_name"].as_str().unwrap_or("")) {
            t.early = key_gap(path) * 1.5 + 0.5;
        }
    }
    if sure {
        SEEN.lock().unwrap().insert(path.to_path_buf(), (changed(path), t));
    }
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

/// `output()` for a program that may hang: it is stopped after `most`, what it said until then counts
pub fn within(mut c: Command, most: Duration) -> std::io::Result<Output> {
    let mut child = c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let (mut out, mut err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let guard = std::thread::spawn(move || {
        if wait.recv_timeout(most) == Err(RecvTimeoutError::Timeout) {
            let _ = child.kill();
        }
        child.wait()
    });
    let words = std::thread::spawn(move || {
        let mut s = vec![];
        let _ = err.read_to_end(&mut s);
        s
    });
    let mut stdout = vec![];
    let _ = out.read_to_end(&mut stdout);
    let stderr = words.join().unwrap_or_default();
    drop(done);
    Ok(Output { status: guard.join().unwrap()?, stdout, stderr })
}

#[test]
fn a_program_that_hangs_is_stopped() {
    let start = std::time::Instant::now();
    let mut c = ffmpeg();
    c.args(["-re", "-f", "lavfi", "-i", "color=black:s=16x16:d=60", "-f", "rawvideo", "pipe:1"]);
    assert!(!within(c, Duration::from_millis(1500)).unwrap().stdout.is_empty());
    assert!(start.elapsed().as_secs() < 30);
}

/// what ffprobe finds, and what it complains about
pub(super) fn ask(path: &Path, what: &[&str]) -> Result<(Value, String), String> {
    let mut c = tool("ffprobe");
    c.args(["-v", "error", "-of", "json"]).args(what);
    open(&mut c, path);
    let out = within(c, Duration::from_secs(60)).map_err(|e| no_start("ffprobe", e))?;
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
