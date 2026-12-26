use crate::export::*;
use crate::media::ffmpeg;

/// Encoders that really work on this computer. Being listed by ffmpeg says nothing, so each one encodes a few frames.
pub fn working(format: Format) -> Vec<&'static str> {
    std::thread::scope(|s| {
        let tests: Vec<_> = format
            .encoders()
            .iter()
            .map(|e| {
                s.spawn(move || {
                    let mut c = ffmpeg();
                    c.args(["-f", "lavfi", "-i", "color=black:s=640x360:r=30", "-frames:v", "5"]);
                    match format.profile("") {
                        Some(p) => c.args(p.args()),
                        None => c.args(["-pix_fmt", pixels(e), "-c:v", e]),
                    };
                    c.args(["-f", "null", "-"]);
                    c.status().is_ok_and(|r| r.success()).then_some(*e)
                })
            })
            .collect();
        tests.into_iter().filter_map(|t| t.join().ok()?).collect()
    })
}

/// Whether an export of this size has to save memory, with so many bytes `free`. An encoder of `lib` needs the most of it.
pub fn short_of_memory(encoder: &str, (w, h): (u32, u32), free: Option<u64>) -> bool {
    // measured with 1080p on four cores
    let per_pixel = match encoder {
        "libx264" => 220,
        "libx265" => 420,
        "libsvtav1" => 850,
        _ => 0,
    };
    free.is_some_and(|f| f < (3 << 29) + w as u64 * h as u64 * per_pixel)
}

/// Arguments that let an encoder take much less memory and somewhat longer, to stand after those of `rate_args`.
pub fn lean_args(encoder: &str) -> &'static [&'static str] {
    match encoder {
        "libx264" => &["-threads", "4", "-rc-lookahead", "10"],
        "libx265" => &["-x265-params", "log-level=error:frame-threads=1:rc-lookahead=10"],
        "libsvtav1" => &["-svtav1-params", "lp=2"],
        _ => &[],
    }
}

/// what an encoder wants to be fed, the ones on graphics cards all take nv12
pub fn pixels(encoder: &str) -> &'static str {
    if encoder.starts_with("lib") { "yuv420p" } else { "nv12" }
}

/// an encoder's name for people
pub fn encoder_name(encoder: &str) -> &str {
    match encoder.rsplit('_').next().unwrap_or(encoder) {
        "nvenc" => "NVIDIA graphics card",
        "amf" => "AMD graphics card",
        "qsv" => "Intel graphics",
        "videotoolbox" => "Apple video chip",
        "libx264" | "libx265" | "libsvtav1" | "ks" | "dnxhd" => "Processor",
        other => other,
    }
}

pub fn rate_args(encoder: &str, quality: u32, bitrate: Option<u32>) -> Vec<String> {
    let q = quality.min(100) as f32 / 100.0;
    let scale = |worst: f32, best: f32| (worst + (best - worst) * q).round().to_string();
    let mut a: Vec<String> = vec![];
    let mut add = |s: &[&str]| a.extend(s.iter().map(|s| s.to_string()));
    let family = encoder.rsplit('_').next().unwrap();
    match family {
        "nvenc" => add(&["-preset", "p5", "-tune", "hq", "-spatial-aq", "1"]),
        "qsv" => add(&["-preset", "medium"]),
        // the slowest one took as long as the processor on an RX 6600: the same unit of the card also reads the source
        "amf" => add(&["-quality", "balanced"]),
        "videotoolbox" => {}
        "libsvtav1" => add(&["-preset", "8"]),
        "libx265" => add(&["-preset", "fast", "-x265-params", "log-level=error"]),
        _ => add(&["-preset", "fast"]),
    }
    if let Some(b) = bitrate {
        let (b, max) = (format!("{b}k"), format!("{}k", b as u64 * 3 / 2));
        add(&["-b:v", &b]);
        if family != "libsvtav1" {
            add(&["-maxrate", &max, "-bufsize", &format!("{}k", bitrate.unwrap() as u64 * 2)]);
        }
        return a;
    }
    let cq = if encoder.starts_with("av1") || encoder == "libsvtav1" { scale(50.0, 18.0) } else { scale(38.0, 14.0) };
    match family {
        "nvenc" => add(&["-rc", "vbr", "-cq", &cq, "-b:v", "0"]),
        "qsv" => add(&["-global_quality", &cq]),
        // Its own scale from 1 to 100. On a trailer 30 looked like CRF 38, 66 like 26 and 88 like 14, compared by SSIM
        "videotoolbox" => add(&["-q:v", &scale(35.0, 90.0)]),
        "amf" if encoder.starts_with("av1") => add(&["-rc", "cqp", "-qp_i", &scale(200.0, 60.0), "-qp_p", &scale(200.0, 60.0)]),
        "amf" => add(&["-rc", "cqp", "-qp_i", &cq, "-qp_p", &cq]),
        _ => add(&["-crf", &cq]),
    }
    a
}
