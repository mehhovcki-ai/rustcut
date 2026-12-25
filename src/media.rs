use crate::project::{Fps, Media};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, sync_channel};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

pub static HWACCEL: AtomicBool = AtomicBool::new(true);

/// ffmpeg next to our exe wins over the one on PATH
pub fn tool(name: &str) -> Command {
    static DIR: LazyLock<Option<PathBuf>> = LazyLock::new(|| Some(std::env::current_exe().ok()?.parent()?.to_path_buf()));
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let near = DIR.as_ref().map(|d| d.join(&file)).filter(|p| p.is_file());
    let mut c = Command::new(near.unwrap_or_else(|| file.into()));
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no console window
    c
}

pub fn ffmpeg() -> Command {
    let mut c = tool("ffmpeg");
    c.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
    c
}

/// `file:` keeps a project from pointing ffmpeg at a url or another protocol
pub fn input(path: &Path) -> std::ffi::OsString {
    let mut s = std::ffi::OsString::from("file:");
    s.push(path);
    s
}

pub fn cache_dir() -> PathBuf {
    let base = if cfg!(windows) { std::env::var_os("LOCALAPPDATA") } else { std::env::var_os("XDG_CACHE_HOME") };
    let base = base.map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")));
    let dir = base.unwrap_or_else(std::env::temp_dir).join("rustcut");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// drop the oldest cached files once the cache is over `max` bytes
pub fn clean_cache(max: u64) {
    let Ok(dir) = std::fs::read_dir(cache_dir()) else { return };
    let mut files: Vec<_> = dir
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "pcm" || x == "part"))
        .filter_map(|e| e.metadata().ok().map(|m| (m.modified().ok(), m.len(), e.path())))
        .collect();
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (_, len, path) in files {
        if total <= max {
            break;
        }
        // fails for a file that is still mapped on Windows, that one is in use anyway
        if std::fs::remove_file(path).is_ok() {
            total -= len;
        }
    }
}

pub fn probe(path: &Path) -> Result<Media, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if !path.is_file() {
        return Err(format!("{name}: file not found"));
    }
    let out = tool("ffprobe")
        .args(["-v", "error", "-show_format", "-show_streams", "-of", "json"])
        .arg(input(path))
        .stdout(Stdio::piped())
        .output()
        .map_err(|e| format!("could not start ffprobe, it should sit next to rustcut: {e}"))?;
    let j: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let num = |v: &serde_json::Value| v.as_f64().or_else(|| v.as_str()?.parse().ok());
    let ratio = |v: &serde_json::Value| {
        let (a, b) = v.as_str()?.split_once(['/', ':'])?;
        let r = a.parse::<f64>().ok()? / b.parse::<f64>().ok()?;
        (r.is_finite() && r > 0.0).then_some(r)
    };
    let streams = j["streams"].as_array().cloned().unwrap_or_default();
    let format = j["format"]["format_name"].as_str().unwrap_or("");
    let mut m = Media { path: path.to_path_buf(), name, dur: num(&j["format"]["duration"]).unwrap_or(0.0), ..Default::default() };
    m.audio = streams.iter().any(|s| s["codec_type"] == "audio");
    // a song's cover art is a video stream too, skip it
    let video = streams.iter().find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    if let Some(v) = video {
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        m.video = true;
        m.still = format == "image2" || format.ends_with("_pipe");
        m.vcodec = text("codec_name");
        let (w, h) = (num(&v["width"]).unwrap_or(0.0), num(&v["height"]).unwrap_or(0.0));
        let w = w * ratio(&v["sample_aspect_ratio"]).unwrap_or(1.0);
        let turn = v["side_data_list"].as_array().and_then(|l| l.iter().find_map(|d| num(&d["rotation"]))).unwrap_or(0.0);
        let (w, h) = if (turn.abs() % 180.0 - 90.0).abs() < 1.0 { (h, w) } else { (w, h) };
        (m.w, m.h) = (w.round() as u32, h.round() as u32);
        m.fps = ratio(&v["avg_frame_rate"]).or(ratio(&v["r_frame_rate"])).unwrap_or(30.0);
        let fmt = text("pix_fmt");
        let tags = &v["tags"];
        m.alpha = ["rgba", "bgra", "argb", "abgr", "yuva", "gbrap", "pal8", "ya8", "ya16"].iter().any(|a| fmt.starts_with(a))
            || tags["alpha_mode"] == "1"
            || tags["ALPHA_MODE"] == "1";
        m.hdr = ["smpte2084", "arib-std-b67"].contains(&text("color_transfer").as_str());
        m.matrix = match text("color_space").as_str() {
            "bt709" => "bt709",
            "smpte170m" | "bt470bg" | "fcc" => "bt601",
            "bt2020nc" | "bt2020c" => "bt2020",
            _ if m.h >= 720 || m.w >= 1280 => "bt709",
            _ => "bt601",
        }
        .into();
        if m.dur == 0.0 {
            m.dur = num(&v["duration"]).unwrap_or(0.0);
        }
        if m.w == 0 || m.h == 0 {
            return Err(format!("{}: could not read the picture size", m.name));
        }
    }
    if !m.video && !m.audio {
        return Err(format!("{}: no picture or sound found in this file", m.name));
    }
    if !m.still && m.dur <= 0.0 {
        return Err(format!("{}: could not read its length", m.name));
    }
    Ok(m)
}

pub struct Frame {
    pub w: u32,
    pub h: u32,
    /// rgba when set, nv12 in limited range bt709 otherwise
    pub rgba: bool,
    pub data: Vec<u8>,
}

/// Everything that decides what a decoder puts out. Frame `k` is the source at `src_in + k * step`.
#[derive(Clone, PartialEq, Debug)]
pub struct Spec {
    pub path: PathBuf,
    pub src_in: f64,
    pub speed: f64,
    pub fps: Fps,
    /// clip length, only set when playing backwards
    pub reverse: Option<i64>,
    /// one frame is enough: images and freeze frames
    pub hold: bool,
    pub still: bool,
    pub w: u32,
    pub h: u32,
    pub alpha: bool,
    pub hdr: bool,
    pub matrix: String,
    pub vcodec: String,
    pub dur: f64,
}

impl Spec {
    fn frame_bytes(&self) -> usize {
        let n = self.w as usize * self.h as usize;
        if self.alpha { n * 4 } else { n * 3 / 2 }
    }

    /// ffmpeg that writes frames `first..` of the clip, always going forward in the source
    fn command(&self, first: i64, count: Option<usize>) -> Command {
        let mut c = ffmpeg();
        let mut vf = String::new();
        if !self.still {
            // -noaccurate_seek starts at the key frame before `at` and gives what comes earlier a
            // negative time. fps then holds the last frame shown at or before each output time.
            // That is exact for variable frame rates too, where dropping early frames is not.
            let at = (self.src_in + self.fps.secs(first) * self.speed).max(0.0);
            if HWACCEL.load(Ordering::Relaxed) && !self.alpha {
                c.args(["-hwaccel", "auto"]);
            }
            if self.alpha && (self.vcodec == "vp8" || self.vcodec == "vp9") {
                c.args(["-c:v", if self.vcodec == "vp8" { "libvpx" } else { "libvpx-vp9" }]); // the native decoders drop alpha
            }
            c.args(["-noaccurate_seek", "-ss", &format!("{at:.6}")]);
            let Fps { num, den } = self.fps;
            vf = format!("settb=AVTB,setpts=(PTS-1000)/{},fps={num}/{den}:start_time=0:round=up,", self.speed);
        }
        c.arg("-i").arg(input(&self.path));
        if self.hdr {
            vf += "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p,";
        }
        let matrix = if self.hdr { "bt709" } else { &self.matrix };
        vf += &format!("scale={}:{}:flags=bicubic:in_color_matrix={matrix}", self.w, self.h);
        vf += if self.alpha { ",format=rgba" } else { ":out_color_matrix=bt709:out_range=tv,format=nv12" };
        c.args(["-map", "0:V:0", "-vf", &vf, "-fps_mode", "passthrough"]);
        if let Some(n) = count {
            c.args(["-frames:v", &n.to_string()]);
        }
        c.args(["-f", "rawvideo", "pipe:1"]).stdout(Stdio::piped());
        c
    }
}

/// Kills its ffmpeg when dropped, which also ends the thread reading from it.
struct Kill(Arc<Mutex<Option<Child>>>, Arc<AtomicBool>);

impl Drop for Kill {
    fn drop(&mut self) {
        self.1.store(true, Ordering::Relaxed);
        if let Some(mut c) = self.0.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// One clip being decoded, read ahead by a few frames.
pub struct Stream {
    pub spec: Spec,
    rx: Receiver<Arc<Frame>>,
    _kill: Kill,
    cur: Option<(i64, Arc<Frame>)>,
    next: i64,
    first: i64,
    ended: bool,
    opened: Instant,
    pub used: Instant,
}

impl Stream {
    pub fn open(spec: Spec, first: i64, ahead: usize) -> Stream {
        let (tx, rx) = sync_channel(ahead);
        let child = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let (slot, stopped, s) = (child.clone(), stop.clone(), spec.clone());
        std::thread::spawn(move || {
            let bytes = s.frame_bytes();
            let pass = |first: i64, count: Option<usize>, out: &mut dyn FnMut(Arc<Frame>) -> bool| {
                let Ok(mut c) = s.command(first, count).spawn() else { return };
                let mut pipe = BufReader::with_capacity(1 << 20, c.stdout.take().unwrap());
                {
                    let mut slot = slot.lock().unwrap();
                    if stopped.load(Ordering::Relaxed) {
                        let _ = c.kill();
                    }
                    *slot = Some(c);
                }
                loop {
                    let mut data = Vec::with_capacity(bytes);
                    match pipe.by_ref().take(bytes as u64).read_to_end(&mut data) {
                        Ok(n) if n == bytes => {}
                        _ => break,
                    }
                    if !out(Arc::new(Frame { w: s.w, h: s.h, rgba: s.alpha, data })) {
                        break;
                    }
                }
                if let Some(mut c) = slot.lock().unwrap().take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            };
            match s.reverse {
                Some(len) if !s.hold => {
                    // decode a piece forward, hand it out backwards, step to the piece before it
                    let most = (256 << 20) / bytes.max(1);
                    let piece = (s.fps.f64().ceil() as usize).min(most).max(1) as i64;
                    let mut top = len - 1 - first;
                    let floor = -(s.src_in * s.fps.f64() / s.speed + 0.01).floor() as i64;
                    while top >= floor && !stopped.load(Ordering::Relaxed) {
                        let low = (top - piece + 1).max(floor);
                        let mut frames = vec![];
                        pass(low, Some((top - low + 1) as usize), &mut |f| {
                            frames.push(f);
                            true
                        });
                        let Some(last) = frames.last().cloned() else { return };
                        // the source can end a little early
                        frames.resize((top - low + 1) as usize, last);
                        if frames.into_iter().rev().any(|f| tx.send(f).is_err()) {
                            return;
                        }
                        top = low - 1;
                    }
                }
                _ => pass(first, s.hold.then_some(1), &mut |f| tx.send(f).is_ok()),
            }
        });
        let now = Instant::now();
        Stream { spec, rx, _kill: Kill(child, stop), cur: None, next: first, first, ended: false, opened: now, used: now }
    }

    /// The frame for `k`, or the closest one so far while it is still being decoded.
    /// The bool says whether it is the right one. `wait` blocks until it is.
    fn get(&mut self, k: i64, wait: bool, mut seen: impl FnMut(i64, &Arc<Frame>)) -> (Option<Arc<Frame>>, bool) {
        self.used = Instant::now();
        while !self.ended && self.cur.as_ref().is_none_or(|(i, _)| *i < k) {
            let got = if wait {
                self.rx.recv_timeout(Duration::from_secs(30)).map_err(|e| e == RecvTimeoutError::Disconnected)
            } else {
                self.rx.try_recv().map_err(|e| e == TryRecvError::Disconnected)
            };
            match got {
                Ok(f) => {
                    seen(self.next, &f);
                    self.cur = Some((self.next, f));
                    self.next += 1;
                }
                Err(true) => self.ended = true,
                Err(false) => break,
            }
        }
        let right = self.ended || self.cur.as_ref().is_some_and(|(i, _)| *i >= k);
        (self.cur.as_ref().map(|c| c.1.clone()), right)
    }
}

/// All open decoders, by the clip they belong to, plus recent frames so scrubbing back is instant.
#[derive(Default)]
pub struct Pool {
    streams: HashMap<u64, Stream>,
    recent: HashMap<(u64, i64), Arc<Frame>>,
    order: VecDeque<(u64, i64)>,
    bytes: usize,
    /// bytes of recent frames to keep, 0 for exports
    pub keep: usize,
    pub ahead: usize,
}

impl Pool {
    pub fn get(&mut self, clip: u64, spec: &Spec, k: i64, wait: bool) -> (Option<Arc<Frame>>, bool) {
        let k = if spec.hold { 0 } else { k };
        let hash = {
            use std::hash::{Hash, Hasher};
            let mut h = std::hash::DefaultHasher::new();
            format!("{spec:?}").hash(&mut h);
            h.finish()
        };
        let recent = self.recent.get(&(hash, k)).cloned();
        let ahead = if self.ahead == 0 { 8 } else { self.ahead };

        // jumping a little forward is quicker by reading on than by starting over
        let skip = (spec.fps.f64() * 0.8) as i64;
        let old = self.streams.get(&clip);
        let usable = old.is_some_and(|s| s.spec == *spec && k >= s.cur.as_ref().map_or(s.first, |c| c.0) && (k <= s.next + skip || s.ended));
        if !usable {
            if let Some(f) = recent {
                return (Some(f), true);
            }
            // while scrubbing let the running seek show something before starting the next one
            let busy = old.is_some_and(|s| s.cur.is_none() && !s.ended && s.opened.elapsed() < Duration::from_secs(2));
            if wait || !busy {
                let last = self.streams.remove(&clip).filter(|s| s.spec.w == spec.w && s.spec.alpha == spec.alpha).and_then(|s| s.cur);
                let mut s = Stream::open(spec.clone(), k, ahead);
                if !wait {
                    s.cur = last.map(|(_, f)| (i64::MIN, f)); // keep the old picture up until the new one is there
                }
                self.streams.insert(clip, s);
            }
        }

        let mut seen = vec![];
        let s = self.streams.get_mut(&clip).unwrap();
        let (mut frame, mut right) = s.get(k, wait, |i, f| seen.push((i, f.clone())));
        if s.ended && s.next == s.first && !spec.hold && k > 0 {
            // past the end of the source, hold its last frame
            let back = s.first - (spec.fps.f64() / 2.0).ceil() as i64;
            if back > k - 4 * spec.fps.f64() as i64 && s.first > 0 {
                *s = Stream::open(spec.clone(), back.max(0), ahead);
                (frame, right) = s.get(k, wait, |_, _| {});
            }
        }
        if self.keep > 0 {
            for (i, f) in seen {
                self.bytes += f.data.len();
                if self.recent.insert((hash, i), f).is_none() {
                    self.order.push_back((hash, i));
                }
            }
            while self.bytes > self.keep && let Some(old) = self.order.pop_front() {
                self.bytes -= self.recent.remove(&old).map_or(0, |f| f.data.len());
            }
            if !right && recent.is_some() {
                return (recent, true);
            }
        }
        (frame, right)
    }

    /// start a decoder before its clip is on screen
    pub fn prepare(&mut self, clip: u64, spec: &Spec, k: i64) {
        let ahead = if self.ahead == 0 { 8 } else { self.ahead };
        if self.streams.get(&clip).is_none_or(|s| s.spec != *spec || (s.first != k && s.cur.is_some())) {
            self.streams.insert(clip, Stream::open(spec.clone(), k, ahead));
        }
        self.streams.get_mut(&clip).unwrap().used = Instant::now();
    }

    pub fn close_unused(&mut self, after: Duration) {
        self.streams.retain(|_, s| s.used.elapsed() < after);
    }
    pub fn keep_only(&mut self, clips: &HashSet<u64>) {
        self.streams.retain(|id, _| clips.contains(id));
    }
}

/// small pictures spread evenly over a file, for the timeline and the media bin
pub struct Thumbs {
    pub every: f64,
    pub w: u32,
    pub h: u32,
    pub frames: Vec<Vec<u8>>,
}

pub fn thumbs(m: &Media) -> Option<Thumbs> {
    let every = (m.dur / 150.0).max(1.0);
    let h = 54;
    let w = ((m.w as f64 / m.h as f64 * h as f64) as u32).clamp(8, 400);
    let mut c = ffmpeg();
    if !m.still {
        c.args(["-skip_frame", "nokey"]);
    }
    c.arg("-i").arg(input(&m.path));
    let rate = if m.still { String::new() } else { format!("fps=1/{every}:start_time=0:round=up,") };
    c.args(["-map", "0:V:0", "-vf", &format!("{rate}scale={w}:{h}:flags=area,format=rgba"), "-fps_mode", "passthrough"]);
    let out = c.args(["-f", "rawvideo", "pipe:1"]).stdout(Stdio::piped()).output().ok()?;
    let frames: Vec<_> = out.stdout.chunks_exact((w * h * 4) as usize).map(|f| f.to_vec()).collect();
    (!frames.is_empty()).then_some(Thumbs { every, w, h, frames })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rustcut-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    pub fn make(args: &[&str], out: &Path) {
        let r = ffmpeg().args(args).arg(out).stderr(Stdio::piped()).output().unwrap();
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    }
    /// frame n is a flat grey of 16 + n * 2, so a decoded frame tells its own number
    pub fn counter(fps: &str, n: u32) -> Vec<String> {
        let src = format!("color=black:s=320x180:r={fps}:d=1000,format=yuv420p,geq=lum='16+2*N':cb=128:cr=128");
        ["-f", "lavfi", "-i", &src, "-frames:v", &n.to_string()].iter().map(|s| s.to_string()).collect()
    }
    pub fn spec(m: &Media, fps: Fps) -> Spec {
        Spec {
            path: m.path.clone(),
            src_in: 0.0,
            speed: 1.0,
            fps,
            reverse: None,
            hold: m.still,
            still: m.still,
            w: 64,
            h: 36,
            alpha: m.alpha,
            hdr: m.hdr,
            matrix: m.matrix.clone(),
            vcodec: m.vcodec.clone(),
            dur: m.dur,
        }
    }
    fn number(f: &Frame) -> i64 {
        (f.data[(f.w * f.h / 2 + f.w / 2) as usize] as f64 / 2.0 - 8.0).round() as i64
    }

    #[test]
    fn frames_are_exact() {
        let d = dir("exact");
        let x264 = ["-c:v", "libx264", "-qp", "4", "-bf", "3", "-g", "30", "-pix_fmt", "yuv420p", "-color_range", "tv"];
        for (rate, num, den) in [("30", 30, 1), ("30000/1001", 30000, 1001), ("60", 60, 1)] {
            let f = d.join(format!("c{num}.mp4"));
            let c = counter(rate, 100);
            make(&c.iter().map(|s| s.as_str()).chain(x264).collect::<Vec<_>>(), &f);
            let m = probe(&f).unwrap();
            assert_eq!((m.w, m.h, m.audio, m.still), (320, 180, false, false));
            let s = spec(&m, Fps { num, den });
            let mut pool = Pool { keep: 1 << 24, ..Default::default() };
            for k in [0, 1, 2, 50, 51, 29, 30, 31, 3, 99, 98, 60] {
                let (f, right) = pool.get(1, &s, k, true);
                assert!(right);
                assert_eq!(number(&f.unwrap()), k, "at {rate}");
            }
            // held past the end, and cut in the middle of the source
            assert_eq!(number(&pool.get(1, &s, 108, true).0.unwrap()), 99);
            let cut = Spec { src_in: s.fps.secs(37), ..s.clone() };
            assert_eq!(number(&pool.get(2, &cut, 5, true).0.unwrap()), 42);
            let fast = Spec { speed: 2.0, ..cut.clone() };
            assert_eq!(number(&pool.get(3, &fast, 10, true).0.unwrap()), 57);
            let back = Spec { reverse: Some(50), ..cut.clone() };
            for k in [0, 1, 40, 49] {
                assert_eq!(number(&pool.get(4, &back, k, true).0.unwrap()), 37 + 49 - k, "backwards at {rate}");
            }
            let hold = Spec { hold: true, ..cut };
            assert_eq!(number(&pool.get(5, &hold, 77, true).0.unwrap()), 37);
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn variable_rate_holds_the_last_frame() {
        let d = dir("vfr");
        let f = d.join("v.mkv");
        // frames 0..40 at 30 fps, then only every tenth
        let mut c = counter("30", 1000);
        c.truncate(4);
        c.extend(["-vf", "select='lt(n,40)+not(mod(n,10))'", "-frames:v", "46", "-fps_mode", "vfr", "-c:v", "libx264", "-qp", "4", "-g", "300"].map(String::from));
        make(&c.iter().map(|s| s.as_str()).collect::<Vec<_>>(), &f);
        let s = spec(&probe(&f).unwrap(), Fps { num: 30, den: 1 });
        for k in [55, 39, 40, 47, 49, 50, 68] {
            let want = if k < 40 { k } else { k / 10 * 10 };
            assert_eq!(number(&Pool::default().get(1, &s, k, true).0.unwrap()), want, "seek to {k}");
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn pictures_alpha_and_bad_files() {
        let d = dir("still");
        let f = d.join("ein bild ü.png");
        make(&["-f", "lavfi", "-i", "color=red@0.5:s=64x36,format=rgba", "-frames:v", "1"], &f);
        let m = probe(&f).unwrap();
        assert!(m.still && m.alpha);
        let (p, _) = Pool::default().get(1, &spec(&m, Fps { num: 30, den: 1 }), 500, true);
        let px = p.unwrap().data[..4].to_vec();
        assert!(px[0] > 250 && px[1] < 5 && (126..=129).contains(&px[3]), "{px:?}");
        assert_eq!(thumbs(&m).unwrap().frames.len(), 1);
        std::fs::write(d.join("bad.mp4"), "nope").unwrap();
        assert!(probe(&d.join("bad.mp4")).is_err());
        assert!(probe(&d.join("gone.mp4")).unwrap_err().contains("not found"));
        std::fs::remove_dir_all(d).unwrap();
    }
}
