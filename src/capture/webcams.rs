//! Webcams: which there are, and the best picture each of them gives.
use crate::capture::film::list;
use crate::media::{tool, within};
use std::time::Duration;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Webcam {
    /// for the system, the same after a restart
    pub id: String,
    pub name: String,
}

/// One way in which a camera sends its pictures. `packed` as JPEG or H.264, only so a USB cable holds large ones.
#[derive(Clone, PartialEq, Debug)]
struct Mode {
    kind: String,
    packed: bool,
    size: [u32; 2],
    fps: f64,
}

/// what ffmpeg says about its devices, that is always on stderr and always ends with an error
fn asked(args: &[&str]) -> String {
    let mut c = tool("ffmpeg");
    c.args(["-hide_banner", "-nostdin"]).args(args);
    within(c, Duration::from_secs(10)).map(|o| String::from_utf8_lossy(&o.stderr).into_owned()).unwrap_or_default()
}

/// Takes a moment, do not ask on the ui thread.
pub fn webcams() -> Vec<Webcam> {
    if test_cam() && std::env::var("RUSTCUT_TEST_CAM").is_ok_and(|v| v == "none") {
        return vec![];
    }
    if test_cam() {
        return vec![Webcam { id: TEST.into(), name: "Test signal".into() }];
    }
    if cfg!(windows) {
        return dshow_names(&asked(&["-list_devices", "true", "-f", "dshow", "-i", "dummy"]));
    }
    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap_or_default().trim().to_string();
    let all = std::fs::read_dir("/sys/class/video4linux").into_iter().flatten().flatten().map(|e| e.path());
    // a camera has more than one entry, only the first gives pictures
    let mut all: Vec<Webcam> = all
        .filter(|p| read(p.join("index")) == "0")
        .filter_map(|p| Some(Webcam { id: format!("/dev/{}", p.file_name()?.to_str()?), name: read(p.join("name")) }))
        .collect();
    all.sort_by(|a, b| a.id.cmp(&b.id));
    all
}

/// a camera for machines without one, to try the window: RUSTCUT_TEST_CAM=1 in a debug build. "none" and "broken" are
/// for what the panel says then
const TEST: &str = "test";
fn test_cam() -> bool {
    cfg!(debug_assertions) && std::env::var_os("RUSTCUT_TEST_CAM").is_some()
}

/// how to open it, for ffmpeg
pub fn webcam_args(cam: &Webcam, fps: u32) -> Vec<String> {
    if cam.id == TEST && std::env::var("RUSTCUT_TEST_CAM").is_ok_and(|v| v == "broken") {
        return list(&["-f", "lavfi", "-i", "nothing"]);
    }
    if cam.id == TEST {
        return list(&["-re", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30,settb=1/1000000"]);
    }
    let input = format!("video={}", cam.id);
    let (kind, input, modes) = if cfg!(windows) {
        ("dshow", input.as_str(), dshow_modes(&asked(&["-list_options", "true", "-f", "dshow", "-i", &input])))
    } else {
        ("v4l2", cam.id.as_str(), v4l2_modes(&asked(&["-f", "v4l2", "-list_formats", "all", "-i", &cam.id])))
    };
    let mut a = list(&["-f", kind]);
    if cfg!(windows) {
        // a moment in which the computer is busy
        a.extend(list(&["-rtbufsize", "200M"]));
    }
    if let Some(m) = best(&modes, fps) {
        let how = match (m.packed, cfg!(windows)) {
            (true, true) => "-c:v",
            (false, true) => "-pixel_format",
            _ => "-input_format",
        };
        let size = format!("{}x{}", m.size[0], m.size[1]);
        a.extend(list(&[how, &m.kind, "-video_size", &size, "-framerate", &format!("{}", m.fps)]));
    }
    a.extend(list(&["-i", input]));
    a
}

/// Why a camera shows nothing, in one sentence.
pub fn webcam_words(said: &str) -> String {
    let low = said.to_lowercase();
    match () {
        // Linux and Windows say it in their own way
        _ if low.contains("busy") || low.contains("already in use") => {
            t!("Another program uses this webcam. Close it and look again.").into()
        }
        _ if cfg!(windows) => {
            t!("The webcam shows no picture. Is it plugged in? Windows settings, Privacy & security, Camera may block it too.").into()
        }
        _ => t!("The webcam shows no picture. Is it plugged in?").into(),
    }
}

/// Fluent before large before unpacked, up to 1080p: more is not seen in the corner of a video.
fn best(all: &[Mode], fps: u32) -> Option<&Mode> {
    let score = |m: &&Mode| {
        let area = m.size[0] as u64 * m.size[1] as u64;
        let fits = area <= 1920 * 1080;
        let fluent = m.fps >= 24.0;
        // more than is recorded is of no use
        let fast = m.fps.min(fps as f64) as u64;
        (fits, fluent, if fits { area } else { u64::MAX - area }, fast, !m.packed)
    };
    all.iter().max_by_key(score)
}

fn dshow_names(said: &str) -> Vec<Webcam> {
    let quoted = |l: &str| Some(l.split_once('"')?.1.rsplit_once('"')?.0.to_string());
    let mut all: Vec<Webcam> = vec![];
    let mut camera = false;
    for l in said.lines() {
        let Some(text) = quoted(l) else { continue };
        if l.contains("Alternative name") {
            // two cameras of one kind have the same name, but not the same id
            if let Some(w) = all.last_mut().filter(|_| camera) {
                w.id = text;
            }
        } else {
            camera = l.trim_end().ends_with("video)");
            if camera {
                all.push(Webcam { id: text.clone(), name: text });
            }
        }
    }
    all
}

fn dshow_modes(said: &str) -> Vec<Mode> {
    let one = |l: &str| {
        let l = &l[l.find("vcodec=").or(l.find("pixel_format="))?..];
        let kind = l.split(['=', ' ']).nth(1)?.to_string();
        // the largest of a range
        let most = l.split("max s=").nth(1)?;
        let (w, h) = most.split(' ').next()?.split_once('x')?;
        let fps = most.split("fps=").nth(1)?.split(' ').next()?.parse::<f64>().ok()?;
        Some(Mode { packed: l.starts_with("vcodec"), kind, size: [w.parse().ok()?, h.parse().ok()?], fps })
    };
    let mut all: Vec<Mode> = said.lines().filter_map(one).collect();
    all.dedup();
    all
}

fn v4l2_modes(said: &str) -> Vec<Mode> {
    let one = |l: &str| {
        let packed = l.contains("Compressed:");
        let l = l.split_once("Compressed:").or(l.split_once("Raw       :"))?.1;
        let parts: Vec<&str> = l.split(" : ").map(str::trim).collect();
        let (kind, sizes) = (parts.first()?.to_string(), parts.last()?);
        let size = |s: &str| s.split_once('x').and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?]));
        // It does not say how fast. Unpacked, USB 2 has room for 640 x 480 at 30 and not for more.
        let fps = |s: [u32; 2]| if packed || s[0] * s[1] <= 640 * 480 { 30.0 } else { 10.0 };
        Some(sizes.split(' ').filter_map(size).map(|s| Mode { kind: kind.clone(), packed, size: s, fps: fps(s) }).collect::<Vec<_>>())
    };
    said.lines().filter_map(one).flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cameras_of_windows_are_understood() {
        let said = r#"[in#0 @ 000001] "Integrated Camera" (video)
[in#0 @ 000001]   Alternative name "@device_pnp_\\?\usb#vid_04f2&pid_b6be#6&1#{65e8773d}\global"
[in#0 @ 000001] "OBS "Virtual" Camera" (none)
[in#0 @ 000001]   Alternative name "@device_sw_{860BB310}\{A3FCE0F5}"
[in#0 @ 000001] "Capture Card" (audio, video)
[in#0 @ 000001]   Alternative name "@device_pnp_card"
[in#0 @ 000001] "Mikrofon (Headset)" (audio)
[in#0 @ 000001]   Alternative name "@device_cm_{33D9A762}\wave_{1}"
Error opening input file dummy."#;
        let all: Vec<_> = dshow_names(said).into_iter().map(|w| (w.name, w.id)).collect();
        let want =
            [("Integrated Camera", r"@device_pnp_\\?\usb#vid_04f2&pid_b6be#6&1#{65e8773d}\global"), ("Capture Card", "@device_pnp_card")];
        assert_eq!(all, want.map(|(a, b)| (a.to_string(), b.to_string())));

        let said = "[dshow @ 01]   pixel_format=yuyv422  min s=640x480 fps=5 max s=640x480 fps=30\n\
            [dshow @ 01]   pixel_format=yuyv422  min s=1920x1080 fps=5 max s=1920x1080 fps=5 (tv, bt470bg/bt709/unknown, left)\n\
            [dshow @ 01]   vcodec=mjpeg  min s=1280x720 fps=5 max s=1280x720 fps=60.0002\n\
            [dshow @ 01]   vcodec=mjpeg  min s=1920x1080 fps=5 max s=1920x1080 fps=30.00003 (pc)\n\
            [dshow @ 01]   vcodec=mjpeg  min s=3840x2160 fps=5 max s=3840x2160 fps=30\n\
            [dshow @ 01]   unknown compression type 0x34\n";
        let modes = dshow_modes(said);
        assert_eq!(modes.len(), 5);
        let m = best(&modes, 60).unwrap();
        assert_eq!((m.kind.as_str(), m.packed, m.size), ("mjpeg", true, [1920, 1080]));
        // one that is only fluent when it is small
        let m = best(&modes[..2], 30).unwrap();
        assert_eq!((m.kind.as_str(), m.packed, m.size, m.fps), ("yuyv422", false, [640, 480], 30.0));
        assert_eq!(best(&[], 30), None);
    }

    #[test]
    fn a_camera_that_is_taken_says_so() {
        // in ffmpeg 9.1: libavdevice/dshow.c, and what v4l2 gives back
        for said in [
            "Could not run graph (sometimes caused by a device already in use by other application)",
            "ioctl(VIDIOC_STREAMON): Device or resource busy",
        ] {
            assert!(webcam_words(said).starts_with("Another program uses this webcam."), "{said}");
        }
        assert!(webcam_words("No such device").starts_with("The webcam shows no picture."));
    }

    #[test]
    fn cameras_of_linux_are_understood() {
        let said = "[video4linux2,v4l2 @ 0x55] Raw       :     yuyv422 :           YUYV 4:2:2 : 640x480 1280x720 1920x1080\n\
            [video4linux2,v4l2 @ 0x55] Compressed:       mjpeg :          Motion-JPEG : 640x480 1280x720\n\
            /dev/video0: Immediate exit requested\n";
        let modes = v4l2_modes(said);
        assert_eq!(modes.len(), 5);
        let m = best(&modes, 60).unwrap();
        assert_eq!((m.kind.as_str(), m.size, m.fps), ("mjpeg", [1280, 720], 30.0));
        assert_eq!(best(&modes[..3], 60).unwrap().size, [640, 480]);
    }
}
