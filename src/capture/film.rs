//! One picture that is recorded: an ffmpeg that writes a file, and shows us small pictures of what it sees.
use crate::capture::{Screen, Webcam, together, webcam_args, webcam_words};
use crate::lock::Mutex;
use crate::media::{input, no_start, tool, within};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// the small pictures, always this large with black around it, in RGB
pub const SMALL: [usize; 2] = [320, 180];

#[derive(Clone, PartialEq, Debug)]
pub enum Lens {
    Screen(Screen),
    Webcam(Webcam),
    /// Its brightness is the time on the clock of the system, once around in a second. For tests
    #[cfg(test)]
    Clock,
    #[cfg(test)]
    Broken,
}

/// what to record, and how to write it down
#[derive(Clone, PartialEq, Debug)]
pub struct Shoot {
    pub lens: Lens,
    pub fps: u32,
    pub cursor: bool,
    /// the encoder with its settings, and the kind of pixels it wants
    pub encode: Vec<String>,
    pub pixels: &'static str,
}

/// what the thread that reads the small pictures knows
#[derive(Default)]
struct Seen {
    count: usize,
    last: Arc<Vec<u8>>,
    over: bool,
    said: String,
}

pub struct Film {
    pub path: PathBuf,
    child: Child,
    keys: Option<ChildStdin>,
    seen: Arc<Mutex<Seen>>,
}

pub(super) fn list(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

/// how a picture becomes a small one
fn small() -> String {
    let [w, h] = SMALL;
    format!("scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:-1:-1,format=rgb24")
}

impl Shoot {
    /// The ways to get at the picture with their names, the best one first. All of them give plain pixels in memory.
    pub(super) fn ways(&self) -> Vec<(&'static str, Vec<String>)> {
        let (fps, mouse) = (self.fps.to_string(), if self.cursor { "1" } else { "0" });
        match &self.lens {
            Lens::Screen(s) => {
                let [w, h] = s.seen();
                let [left, top, right, bottom] = s.crop;
                let size = format!("{w}x{h}");
                let (x, y) = ((s.at[0] + left as i32).to_string(), (s.at[1] + top as i32).to_string());
                if cfg!(windows) {
                    // a window that changes its size keeps the one of the video
                    let what = if s.window { "resize_mode=scale_aspect:hwnd" } else { "hmonitor" };
                    let card = format!(
                        "gfxcapture={what}={}:max_framerate={fps}:capture_cursor={mouse}:width=-2:height=-2:\
                         crop_left={left}:crop_top={top}:crop_right={right}:crop_bottom={bottom},hwdownload,format=bgra",
                        s.handle
                    );
                    let old = ["-f", "gdigrab", "-framerate", &fps, "-draw_mouse", mouse];
                    let window = format!("hwnd={}", s.handle);
                    let rest = ["-offset_x", &x, "-offset_y", &y, "-video_size", &size, "-i", "desktop"];
                    let rest = if s.window { &["-i", &window][..] } else { &rest };
                    let old = list(&[&old[..], rest].concat());
                    vec![("Windows Graphics Capture", list(&["-f", "lavfi", "-i", &card])), ("GDI", old)]
                } else {
                    let display = std::env::var("DISPLAY").unwrap_or_default();
                    let grab = ["-f", "x11grab", "-framerate", &fps, "-draw_mouse", mouse];
                    let (at, window) = (format!("{display}+{x},{y}"), s.handle.to_string());
                    let whole = ["-window_id", &window, "-i", &display];
                    let rest = if s.window { &whole } else { &["-video_size", &size, "-i", &at] };
                    vec![("X11", list(&[&grab[..], rest].concat()))]
                }
            }
            Lens::Webcam(w) => vec![("webcam", webcam_args(w, self.fps))],
            #[cfg(test)]
            Lens::Clock => {
                // Real devices count time in millionths of a second, a made up picture in whole frames: that was up to 33 ms off
                let grey = format!("color=black:s=320x180:r={fps},format=gray,geq=lum='16+200*mod(time(0),1)',format=bgra,settb=1/1000000");
                vec![("clock", list(&["-re", "-f", "lavfi", "-i", &grey]))]
            }
            #[cfg(test)]
            Lens::Broken => vec![("nothing", list(&["-f", "lavfi", "-i", "nothing"])); 2],
        }
    }

    /// `zero` is the second on the clock of the system that is the first of the file.
    fn command(&self, way: &[String], path: &Path, zero: f64) -> Command {
        let mut c = tool("ffmpeg");
        let fps = self.fps.to_string();
        c.args(["-hide_banner", "-loglevel", "error", "-y"]);
        // Every picture gets the time of its arrival. So all files of a recording have the same clock, whatever made them.
        c.args(["-use_wallclock_as_timestamps", "1", "-itsoffset", &format!("{:.6}", -zero)]).args(way);
        // the even part of it, in the colours of HD video
        // A picture stays until the next one comes, and the first one from second 0 on, so the frame rate never changes. The
        // filter does that: -fps_mode cfr waits until it is more than a frame off, all was 90 ms late.
        let film = format!(
            "fps={fps}:start_time=0,crop=trunc(iw/2)*2:trunc(ih/2)*2,scale=out_color_matrix=bt709:out_range=tv,format={}",
            self.pixels
        );
        c.args(["-filter_complex", &format!("[0:v]split[a][b];[a]{film}[film];[b]fps=5,{}[small]", small())]);
        c.args(["-copyts", "-map", "[film]", "-fps_mode:v:0", "passthrough"]).args(&self.encode);
        // one key frame a second, for moving the playhead
        c.args(["-g", &fps, "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"]);
        // after a crash all but the last second can be read
        c.args(["-f", "matroska", "-cluster_time_limit", "1000", "-flush_packets", "1"]).arg(input(path));
        c.args(["-map", "[small]", "-f", "rawvideo", "pipe:1"]);
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        c
    }

    /// What is seen now, as a small picture, or why nothing is. It is written nowhere.
    pub fn peek(lens: Lens, cursor: bool) -> Result<Vec<u8>, String> {
        let shoot = Shoot { lens, fps: 30, cursor, encode: vec![], pixels: "" };
        let mut why = String::new();
        for (_, way) in shoot.ways() {
            let mut c = tool("ffmpeg");
            c.args(["-hide_banner", "-loglevel", "error", "-nostdin"]).args(way).args(["-frames:v", "1", "-vf", &small()]);
            if matches!(shoot.lens, Lens::Webcam(_)) {
                // the first ones are dark, it has to get used to the light
                c.args(["-ss", "1"]);
            }
            c.args(["-f", "rawvideo", "pipe:1"]);
            match within(c, Duration::from_secs(8)) {
                Ok(o) if o.stdout.len() == SMALL[0] * SMALL[1] * 3 => return Ok(o.stdout),
                Ok(o) => why = crate::checkup::tidy(&String::from_utf8_lossy(&o.stderr)),
                Err(e) => why = no_start("ffmpeg", e),
            }
        }
        Err(shoot.words(&why))
    }

    /// what went wrong, for people. `said` is what ffmpeg said
    fn words(&self, said: &str) -> String {
        match &self.lens {
            Lens::Webcam(_) => webcam_words(said),
            _ if said.is_empty() => t!("The screen could not be recorded: no picture came").into(),
            _ => tf!("The screen could not be recorded: {said}"),
        }
    }

    /// Start, and come back when the first picture is there. `go` says false when nobody wants it any more.
    pub fn film(&self, path: &Path, zero: f64, go: &dyn Fn() -> bool) -> Result<Film, String> {
        let mut why = String::new();
        let begin = Instant::now();
        let ways = self.ways();
        let mut n = 0;
        while let Some((_, way)) = ways.get(n) {
            match self.start(way, path, zero, go) {
                Ok(f) => return Ok(f),
                Err(e) => why = e,
            }
            if !go() {
                break;
            }
            // the picture for the panel may still have it, a camera shows itself to one program at a time
            if matches!(self.lens, Lens::Webcam(_)) && begin.elapsed() < Duration::from_secs(4) {
                std::thread::sleep(Duration::from_millis(300));
            } else {
                n += 1;
            }
        }
        Err(self.words(&why))
    }

    pub(super) fn start(&self, way: &[String], path: &Path, zero: f64, go: &dyn Fn() -> bool) -> Result<Film, String> {
        let mut child = self.command(way, path, zero).spawn().map_err(|e| no_start("ffmpeg", e))?;
        together(&child);
        let seen = Arc::<Mutex<Seen>>::default();
        let (mut out, mut err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        let (a, b) = (seen.clone(), seen.clone());
        std::thread::spawn(move || {
            let mut buf = vec![0; SMALL[0] * SMALL[1] * 3];
            while out.read_exact(&mut buf).is_ok() {
                let mut s = a.lock().unwrap();
                s.count += 1;
                s.last = Arc::new(buf.clone());
            }
            a.lock().unwrap().over = true;
        });
        std::thread::spawn(move || {
            let mut buf = [0; 1024];
            while let Ok(n @ 1..) = err.read(&mut buf) {
                let mut s = b.lock().unwrap();
                if s.said.len() < 4000 {
                    s.said += &String::from_utf8_lossy(&buf[..n]);
                }
            }
        });
        let mut film = Film { path: path.to_path_buf(), keys: child.stdin.take(), child, seen };
        let begin = Instant::now();
        while go() && begin.elapsed() < Duration::from_secs(8) && !film.over() {
            if film.pictures() > 0 {
                return Ok(film);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        film.end();
        let _ = std::fs::remove_file(path);
        Err(film.said())
    }
}

impl Film {
    pub fn pictures(&self) -> usize {
        self.seen.lock().unwrap().count
    }
    /// the last small picture
    pub fn picture(&self) -> Arc<Vec<u8>> {
        self.seen.lock().unwrap().last.clone()
    }
    /// it has ended by itself: the disk is full, the camera is gone
    pub fn over(&self) -> bool {
        self.seen.lock().unwrap().over
    }
    /// as if the computer had lost its power
    #[cfg(test)]
    pub(super) fn crash(mut self) {
        let _ = self.child.kill();
    }
    pub fn said(&self) -> String {
        crate::checkup::tidy(&self.seen.lock().unwrap().said)
    }

    /// Write the rest and close the file.
    pub fn end(&mut self) {
        if let Some(mut k) = self.keys.take() {
            let _ = k.write_all(b"q");
            let begin = Instant::now();
            // the encoder may still have a second of pictures in it, on a slow disk
            while begin.elapsed() < Duration::from_secs(20) {
                if !matches!(self.child.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        self.end();
    }
}
