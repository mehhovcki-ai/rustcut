use crate::export::*;
use crate::media::{ffmpeg, within};
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

/// what a small test said about an encoder
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Does {
    Works,
    Fails,
    /// it writes other pictures than it was given, and calls that a success
    Wrong,
}

/// How each VA-API encoder has to be asked here: its card and its mode. Found by `does`.
static CARDS: Mutex<BTreeMap<&str, Vec<String>>> = Mutex::new(BTreeMap::new());
static WRONG: Mutex<BTreeSet<&str>> = Mutex::new(BTreeSet::new());

/// An encoder of this format that was found to write wrong pictures.
pub(super) fn wrong(format: Format) -> Option<&'static str> {
    format.encoders().iter().find(|e| WRONG.lock().unwrap().contains(*e)).copied()
}

/// Encoders that really work on this computer, the best first. Being listed by ffmpeg says nothing.
pub fn working(format: Format) -> Vec<&'static str> {
    std::thread::scope(|s| {
        let good = |e: &'static str| does(format, e) == Does::Works;
        let tests: Vec<_> = format.encoders().iter().map(|e| s.spawn(move || good(e).then_some(*e))).collect();
        tests.into_iter().filter_map(|t| t.join().ok()?).collect()
    })
}

/// Encodes a few pictures and compares what comes out with what went in.
pub fn does(format: Format, encoder: &'static str) -> Does {
    let said = look(format, encoder);
    if said == Does::Wrong {
        WRONG.lock().unwrap().insert(encoder);
    }
    said
}

fn look(format: Format, encoder: &'static str) -> Does {
    let args = |ask: Vec<String>| [ask, vec!["-c:v".into(), encoder.into()], rate_args(encoder, 90, None)].concat();
    if let Some(p) = format.profile("") {
        return proves(&p.args().iter().map(|a| a.to_string()).collect::<Vec<_>>(), false);
    }
    if !encoder.ends_with("_vaapi") {
        return proves(&args(feed(encoder)), !encoder.starts_with("lib"));
    }
    let mut said = Does::Fails;
    for card in cards() {
        for low in ["0", "1"] {
            let ask = ["-vaapi_device", &card, "-vf", "format=nv12,hwupload", "-low_power", low].map(String::from).to_vec();
            match proves(&args(ask.clone()), true) {
                Does::Works => {
                    CARDS.lock().unwrap().insert(encoder, ask);
                    return Does::Works;
                }
                Does::Wrong => said = Does::Wrong,
                Does::Fails => {}
            }
        }
    }
    said
}

/// the graphics cards of Linux
fn cards() -> Vec<String> {
    let all = std::fs::read_dir("/dev/dri").into_iter().flatten().flatten().map(|f| f.path().to_string_lossy().into_owned());
    let mut all: Vec<_> = all.filter(|f| f.contains("/renderD")).collect();
    all.sort();
    all
}

/// Tries these arguments between a source and an output. `compare` also reads the pictures back.
pub(super) fn proves(args: &[String], compare: bool) -> Does {
    const SOURCE: [&str; 6] = ["-f", "lavfi", "-i", "testsrc2=s=640x360:r=30", "-frames:v", "5"];
    const PLAIN: [&str; 7] = ["-fps_mode", "passthrough", "-pix_fmt", "yuv420p", "-f", "rawvideo", "pipe:1"];
    /// steps of 255 between two pictures, on average
    const APART: f64 = 10.0;
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let run = |add: &dyn Fn(&mut Command)| {
        let mut c = ffmpeg();
        add(&mut c);
        within(c, Duration::from_secs(20)).ok().filter(|o| o.status.success()).map(|o| o.stdout)
    };
    if !compare {
        let done = run(&|c| _ = c.args(SOURCE).args(args).args(["-f", "null", "-"]));
        return if done.is_some() { Does::Works } else { Does::Fails };
    }
    let file = std::env::temp_dir().join(format!("rustcut-encoder-{}-{}.mkv", std::process::id(), COUNT.fetch_add(1, Relaxed)));
    let done = run(&|c| _ = c.args(SOURCE).args(args).arg(&file));
    let got = done.as_ref().and_then(|_| run(&|c| _ = c.arg("-i").arg(&file).args(PLAIN)));
    let _ = std::fs::remove_file(&file);
    let want = done.and_then(|_| run(&|c| _ = c.args(SOURCE).args(PLAIN)));
    let Some(want) = want else { return Does::Fails };
    let Some(got) = got.filter(|g| g.len() == want.len()) else { return Does::Fails };
    let light = 640 * 360;
    let planes = [0..light, light..light * 5 / 4, light * 5 / 4..light * 3 / 2];
    let apart = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / a.len() as f64;
    let same = |(a, b): (&[u8], &[u8])| planes.iter().all(|r| apart(&a[r.clone()], &b[r.clone()]) < APART);
    let mut pictures = got.chunks(light * 3 / 2).zip(want.chunks(light * 3 / 2));
    if pictures.all(same) { Does::Works } else { Does::Wrong }
}

/// Arguments that hand an encoder pictures as it wants them.
pub fn feed(encoder: &str) -> Vec<String> {
    if encoder.ends_with("_vaapi") {
        let card = || cards().into_iter().next().unwrap_or("/dev/dri/renderD128".into());
        let usual = || ["-vaapi_device".into(), card(), "-vf".into(), "format=nv12,hwupload".into()].to_vec();
        return CARDS.lock().unwrap().get(encoder).cloned().unwrap_or_else(usual);
    }
    ["-pix_fmt", pixels(encoder)].map(String::from).to_vec()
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
        "vaapi" => "AMD or Intel graphics",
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
        "videotoolbox" | "vaapi" => {}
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
        "vaapi" if encoder.starts_with("av1") => add(&["-rc_mode", "CQP", "-global_quality", &scale(200.0, 60.0)]),
        "vaapi" => add(&["-rc_mode", "CQP", "-global_quality", &cq]),
        "amf" if encoder.starts_with("av1") => add(&["-rc", "cqp", "-qp_i", &scale(200.0, 60.0), "-qp_p", &scale(200.0, 60.0)]),
        "amf" => add(&["-rc", "cqp", "-qp_i", &cq, "-qp_p", &cq]),
        _ => add(&["-crf", &cq]),
    }
    a
}
