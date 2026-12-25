use crate::export::*;
use crate::media::ffmpeg;

/// Encoders that really work on this PC. Being listed by ffmpeg says nothing, so each one encodes a few frames.
pub fn working(format: Format) -> Vec<&'static str> {
    std::thread::scope(|s| {
        let tests: Vec<_> = format
            .encoders()
            .iter()
            .map(|e| {
                s.spawn(move || {
                    let mut c = ffmpeg();
                    c.args([
                        "-f",
                        "lavfi",
                        "-i",
                        "color=black:s=640x360:r=30",
                        "-frames:v",
                        "5",
                        "-pix_fmt",
                        "nv12",
                        "-c:v",
                        e,
                        "-f",
                        "null",
                        "-",
                    ]);
                    c.status().is_ok_and(|r| r.success()).then_some(*e)
                })
            })
            .collect();
        tests.into_iter().filter_map(|t| t.join().ok()?).collect()
    })
}

pub(super) fn rate_args(encoder: &str, quality: u32, bitrate: Option<u32>) -> Vec<String> {
    let q = quality.min(100) as f32 / 100.0;
    let scale = |worst: f32, best: f32| (worst + (best - worst) * q).round().to_string();
    let mut a: Vec<String> = vec![];
    let mut add = |s: &[&str]| a.extend(s.iter().map(|s| s.to_string()));
    let family = encoder.rsplit('_').next().unwrap();
    match family {
        "nvenc" => add(&["-preset", "p5", "-tune", "hq", "-spatial-aq", "1"]),
        "qsv" => add(&["-preset", "medium"]),
        "amf" => add(&["-quality", "quality"]),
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
        "amf" if encoder.starts_with("av1") => add(&["-rc", "cqp", "-qp_i", &scale(200.0, 60.0), "-qp_p", &scale(200.0, 60.0)]),
        "amf" => add(&["-rc", "cqp", "-qp_i", &cq, "-qp_p", &cq]),
        _ => add(&["-crf", &cq]),
    }
    a
}
