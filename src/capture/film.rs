//! One picture that is recorded: an ffmpeg that writes a file, and shows us small pictures of what it sees.
use crate::capture::{Screen, together};
use crate::media::{input, no_start, tool, within};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// the small pictures, always this large with black around it, in RGB
pub const SMALL: [usize; 2] = [320, 180];

#[derive(Clone, PartialEq, Debug)]
pub enum Lens {
    Screen(Screen),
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

/// how a picture becomes a small one
fn small() -> String {
    let [w, h] = SMALL;
    format!("scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:-1:-1,format=rgb24")
}

impl Shoot {
    /// The ways to get at the picture with their names, the best one first. All of them give plain pixels in memory.
    pub(super) fn ways(&self) -> Vec<(&'static str, Vec<String>)> {
        let list = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (fps, mouse) = (self.fps.to_string(), if self.cursor { "1" } else { "0" });
        match &self.lens {
            Lens::Screen(s) => {
                let size = format!("{}x{}", s.size[0] & !1, s.size[1] & !1);
                if cfg!(windows) {
                    let card = format!(
                        "gfxcapture=hmonitor={}:max_framerate={fps}:capture_cursor={mouse}:width=-2:height=-2,hwdownload,format=bgra",
                        s.handle
                    );
                    let (x, y) = (s.at[0].to_string(), s.at[1].to_string());
                    let old = ["-f", "gdigrab", "-framerate", &fps, "-draw_mouse", mouse, "-offset_x", &x, "-offset_y", &y];
                    let old = list(&[&old[..], &["-video_size", &size, "-i", "desktop"]].concat());
                    vec![("Windows Graphics Capture", list(&["-f", "lavfi", "-i", &card])), ("GDI", old)]
                } else {
                    let at = format!("{}+{},{}", std::env::var("DISPLAY").unwrap_or_default(), s.at[0], s.at[1]);
                    let grab = ["-f", "x11grab", "-framerate", &fps, "-draw_mouse", mouse, "-video_size", &size, "-i", &at];
                    vec![("X11", list(&grab))]
                }
            }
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

    /// What a screen shows now, as a small picture. Empty when that does not work. It is written nowhere.
    pub fn peek(screen: &Screen, cursor: bool) -> Vec<u8> {
        let shoot = Shoot { lens: Lens::Screen(screen.clone()), fps: 30, cursor, encode: vec![], pixels: "" };
        for (_, way) in shoot.ways() {
            let mut c = tool("ffmpeg");
            c.args(["-hide_banner", "-loglevel", "error", "-nostdin"]).args(way).args(["-frames:v", "1", "-vf", &small()]);
            c.args(["-f", "rawvideo", "pipe:1"]);
            let picture = within(c, Duration::from_secs(8)).map(|o| o.stdout).unwrap_or_default();
            if picture.len() == SMALL[0] * SMALL[1] * 3 {
                return picture;
            }
        }
        vec![]
    }

    /// Start, and come back when the first picture is there. `go` says false when nobody wants it any more.
    pub fn film(&self, path: &Path, zero: f64, go: &dyn Fn() -> bool) -> Result<Film, String> {
        let mut why = String::new();
        for (_, way) in self.ways() {
            match self.start(&way, path, zero, go) {
                Ok(f) => return Ok(f),
                Err(e) => why = e,
            }
            if !go() {
                break;
            }
        }
        Err(why)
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
        let said = film.said();
        Err(if said.is_empty() { t!("no picture came").into() } else { said })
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
