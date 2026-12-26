use crate::media::*;
use crate::model::*;
use std::process::Stdio;
use std::time::Duration;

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
    let rate = if m.still { String::new() } else { format!("fps=1/{every}:start_time=0:round=up,") };
    let colours = scaled(&m.path, (!m.hdr).then_some(&m.matrix), m.alpha, (w, h), "area", None, ",format=rgba");
    filter(&mut c, &m.path, &(rate + &colours));
    c.args(["-f", "rawvideo", "pipe:1"]);
    // ffmpeg hung here now and then, and four that hang are all the editor starts. A long video is read from end to end.
    let out = within(c, Duration::from_secs_f64(60.0 + m.dur / 8.0)).ok()?;
    let frames: Vec<_> = out.stdout.chunks_exact((w * h * 4) as usize).map(|f| f.to_vec()).collect();
    (!frames.is_empty()).then_some(Thumbs { every, w, h, frames })
}

/// A few seconds of a video from `at`, small and 16:9, to show what an effect does to it. One picture of a still.
pub fn reel(m: &Media, at: f64, rate: f64) -> Vec<Frame> {
    let (w, h) = (320, 180);
    let mut c = ffmpeg();
    if !m.still {
        c.args(["-ss", &at.to_string(), "-t", "2"]);
    }
    open(&mut c, &m.path);
    let rate = if m.still { String::new() } else { format!("fps={rate},") };
    let k = (w as f64 / m.w.max(1) as f64).max(h as f64 / m.h.max(1) as f64);
    let cover = [(m.w, w), (m.h, h)].map(|(side, least)| ((side as f64 * k).round() as u32).max(least));
    let cut = format!(",crop={w}:{h},format=rgba");
    let colours = scaled(&m.path, (!m.hdr).then_some(&m.matrix), m.alpha, cover.into(), "area", None, &cut);
    filter(&mut c, &m.path, &(rate + &colours));
    c.args(["-frames:v", if m.still { "1" } else { "48" }]);
    let Ok(out) = c.args(["-f", "rawvideo", "pipe:1"]).stdout(Stdio::piped()).output() else { return vec![] };
    out.stdout.chunks_exact((w * h * 4) as usize).map(|f| Frame { w, h, rgba: true, data: f.to_vec() }).collect()
}
