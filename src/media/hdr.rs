use crate::media::cache_dir;
use crate::model::replace_file;
use std::path::PathBuf;
use std::sync::LazyLock;

/// HDR white, paper in the sun is brighter. SDR white stands for the same (ITU-R BT.2408).
const WHITE: f64 = 203.0;
/// points along each side of the table: 33 are 12 steps off in dark reds, 65 take 0.1 s longer to read
const SIDE: usize = 49;

/// A table for ffmpeg's lut3d filter that turns BT.2020 pictures in PQ or HLG into Rec.709. ffmpeg's own filters
/// do the same slower, and make the colours of HLG too strong, as they do not know its curve works on brightness.
pub(super) fn table(hlg: bool) -> &'static str {
    static FILES: [LazyLock<String>; 2] = [LazyLock::new(|| write(false)), LazyLock::new(|| write(true))];
    &FILES[hlg as usize]
}

fn write(hlg: bool) -> String {
    let path = cache_dir().join(if hlg { "hlg-1.cube" } else { "pq-1.cube" });
    if !path.is_file() {
        let mut text = format!("LUT_3D_SIZE {SIDE}\n");
        for i in 0..SIDE * SIDE * SIDE {
            let at = |n: usize| (i / n % SIDE) as f64 / (SIDE - 1) as f64;
            let [r, g, b] = convert([at(1), at(SIDE), at(SIDE * SIDE)], hlg);
            text += &format!("{r:.5} {g:.5} {b:.5}\n");
        }
        let _ = replace_file(&path, text.as_bytes());
    }
    escape(&path)
}

/// a path inside a filter: first for the option, then for the list of filters around it
fn escape(path: &PathBuf) -> String {
    let mut s = path.to_string_lossy().replace('\\', "/");
    for special in ["\\':", "\\'[],;"] {
        s = s.chars().flat_map(|c| special.contains(c).then_some('\\').into_iter().chain([c])).collect();
    }
    s
}

fn convert(v: [f64; 3], hlg: bool) -> [f64; 3] {
    // light of the screen, 1 is SDR white
    let light = if hlg {
        let scene = v.map(|v| if v <= 0.5 { v * v / 3.0 } else { (((v - 0.559_910_73) / 0.178_832_77).exp() + 0.284_668_92) / 12.0 });
        let y = 0.2627 * scene[0] + 0.678 * scene[1] + 0.0593 * scene[2];
        scene.map(|v| v * y.powf(0.2) * 1000.0 / WHITE)
    } else {
        v.map(|v| {
            let p = v.powf(1.0 / 78.84375);
            ((p - 0.8359375).max(0.0) / (18.8515625 - 18.6875 * p)).powf(1.0 / 0.1593017578125) * 10000.0 / WHITE
        })
    };
    let [r, g, b] = light;
    let rgb = [
        1.660_491 * r - 0.587_641 * g - 0.072_850 * b,
        -0.124_550 * r + 1.132_900 * g - 0.008_349 * b,
        -0.018_151 * r - 0.100_579 * g + 1.118_730 * b,
    ];
    // The brightest of the three decides, so colours keep their tone.
    let top = rgb.iter().copied().fold(1e-9, f64::max);
    rgb.map(|v| (v * roll(top) / top).clamp(0.0, 1.0).powf(1.0 / 2.4))
}

/// Leaves dark and middle tones alone, and bends everything above them into what is left (Möbius curve).
fn roll(v: f64) -> f64 {
    const KEEP: f64 = 0.3;
    const TOP: f64 = 1000.0 / WHITE;
    if v <= KEEP {
        return v;
    }
    let a = -KEEP * KEEP * (TOP - 1.0) / (KEEP * KEEP - 2.0 * KEEP + TOP);
    let b = (KEEP * KEEP - 2.0 * KEEP * TOP + TOP) / (TOP - 1.0);
    (b * b + 2.0 * b * KEEP + KEEP * KEEP) / (b - a) * (v + a) / (v + b)
}

#[test]
fn a_folder_can_have_any_name() {
    use crate::media::{ffmpeg, tests::dir};
    let d = dir("cube").join("Анна's [x], b; 50%"); // more is not possible on Windows
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("t.cube"), "LUT_3D_SIZE 2\n".to_string() + &"1 0 0\n".repeat(8)).unwrap();
    let filter = format!("lut3d={},format=rgb24", escape(&d.join("t.cube")));
    let out = ffmpeg()
        .args(["-f", "lavfi", "-i", "color=blue:s=16x16,format=gbrp", "-vf", &filter, "-frames:v", "1", "-f", "rawvideo", "-"])
        .stdout(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(out.stdout.get(..3), Some(&[255, 0, 0][..]));
    std::fs::remove_dir_all(d.parent().unwrap()).unwrap();
}
