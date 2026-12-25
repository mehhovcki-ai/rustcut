use crate::media::*;
use crate::model::*;
use std::process::Stdio;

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
    open(&mut c, &m.path);
    if !m.still {
        c.args(["-map", "0:V:0"]);
    }
    let rate = if m.still { String::new() } else { format!("fps=1/{every}:start_time=0:round=up,") };
    let colours = scaled(&m.path, (!m.hdr).then_some(&m.matrix), m.alpha, (w, h), "area", ",format=rgba");
    c.args(["-vf", &(rate + &colours), "-fps_mode", "passthrough"]);
    let out = c.args(["-f", "rawvideo", "pipe:1"]).stdout(Stdio::piped()).output().ok()?;
    let frames: Vec<_> = out.stdout.chunks_exact((w * h * 4) as usize).map(|f| f.to_vec()).collect();
    (!frames.is_empty()).then_some(Thumbs { every, w, h, frames })
}
