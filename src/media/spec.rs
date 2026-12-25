use crate::media::*;
use crate::model::*;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;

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
    pub(super) fn frame_bytes(&self) -> usize {
        let n = self.w as usize * self.h as usize;
        if self.alpha { n * 4 } else { n * 3 / 2 }
    }

    /// the first frame number that is still inside the source, below zero when the clip starts later in it
    pub(super) fn floor(&self) -> i64 {
        -(self.src_in * self.fps.f64() / self.speed + 0.01).floor() as i64
    }

    /// ffmpeg that writes frames `first..` of the clip, always going forward in the source
    pub(super) fn command(&self, first: i64, count: Option<usize>) -> Command {
        let mut c = ffmpeg();
        let mut vf = String::new();
        if !self.still {
            // -noaccurate_seek starts at the key frame before `at` and gives what comes earlier a
            // negative time. fps then holds the last frame shown at or before each output time.
            // That is exact for variable frame rates too, where dropping early frames is not.
            // Times stay as they are in the file, `zero` is the one that belongs to `at`.
            let at = (self.src_in + self.fps.secs(first) * self.speed).max(0.0);
            let clock = timing(&self.path);
            let zero = clock.video + at;
            let seek = zero - clock.start - clock.early;
            if HWACCEL.load(Ordering::Relaxed) && !self.alpha {
                c.args(["-hwaccel", "auto"]);
            }
            if self.alpha && (self.vcodec == "vp8" || self.vcodec == "vp9") {
                c.args(["-c:v", if self.vcodec == "vp8" { "libvpx" } else { "libvpx-vp9" }]); // the native decoders drop alpha
            }
            c.arg("-copyts");
            if seek > 0.1 {
                c.args(["-noaccurate_seek", "-ss", &format!("{seek:.6}")]);
            }
            let Fps { num, den } = self.fps;
            vf = format!("settb=AVTB,setpts=(PTS-{:.0})/{},fps={num}/{den}:start_time=0:round=up,", zero * 1e6 + 1500.0, self.speed);
        }
        open(&mut c, &self.path);
        let out = if self.alpha { ",format=rgba" } else { ":out_color_matrix=bt709:out_range=tv,format=nv12" };
        vf += &scaled(&self.path, (!self.hdr).then_some(self.matrix.as_str()), self.alpha, (self.w, self.h), "bicubic", out);
        if !self.still {
            c.args(["-map", "0:V:0"]); // a picture from a phone is many streams, ffmpeg knows how they go together
        }
        c.args(["-vf", &vf, "-fps_mode", "passthrough"]);
        if let Some(n) = count {
            c.args(["-frames:v", &n.to_string()]);
        }
        c.args(["-f", "rawvideo", "pipe:1"]).stdout(Stdio::piped());
        c
    }
}

/// Filters for the size and Rec.709 colours. HDR has no `matrix` here, it is always BT.2020. `out` ends the last
/// filter and says what the pictures come out as.
pub(super) fn scaled(path: &Path, matrix: Option<&str>, alpha: bool, (w, h): (u32, u32), flags: &str, out: &str) -> String {
    let size = format!("scale={w}:{h}:flags={flags}");
    let Some(matrix) = matrix else {
        let deep = if alpha { "gbrap10le" } else { "gbrp10le" };
        let table = hdr::table(timing(path).hlg);
        return format!("{size}:in_color_matrix=bt2020,format={deep},lut3d={table}:interp=tetrahedral,scale=flags={flags}{out}");
    };
    format!("{size}:in_color_matrix={matrix}{out}")
}
