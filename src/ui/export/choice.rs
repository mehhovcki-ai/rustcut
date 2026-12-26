use crate::audio::{By, stems};
use crate::export::{Format, Settings};
use crate::model::{Fps, Project};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Size {
    Project,
    /// the shorter side, the other one follows the shape of the project
    Short(u32),
    Exact(u32, u32),
}

/// What the export window shows, kept for the next time. The defaults have to be right for nearly everyone.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub format: Format,
    pub size: Size,
    /// None: as the project
    pub fps: Option<Fps>,
    pub quality: u32,
    pub kbit: u32,
    /// use `kbit` and not `quality`
    pub by_rate: bool,
    pub sound_kbit: u32,
    /// two speakers from a surround project
    pub stereo: bool,
    /// empty: the fastest that works
    pub encoder: String,
    pub folder: PathBuf,
    pub chapters: bool,
    /// a video as MKV and not as MP4
    pub mkv: bool,
    /// sound in several files
    pub stems: Option<By>,
    /// how much a format for editing keeps, one of `PROFILES`
    pub profile: String,
    /// only the marked range, never remembered: next time it would cut off a video by surprise
    #[serde(skip)]
    pub marked: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Choice {
            format: Format::H264,
            size: Size::Project,
            fps: None,
            quality: GOOD,
            kbit: 12_000,
            by_rate: false,
            sound_kbit: 256,
            stereo: false,
            encoder: String::new(),
            folder: PathBuf::new(),
            chapters: false, // notes for oneself do not belong into a video by surprise
            mkv: false,
            stems: None,
            profile: String::new(),
            marked: false,
        }
    }
}

pub const SMALL: u32 = 45;
pub const GOOD: u32 = 70;
pub const BEST: u32 = 90;

pub fn quality_words(q: u32) -> &'static str {
    match q {
        0..25 => "blocky, tiny file",
        25..50 => "fine for chats",
        50..65 => "good for the web",
        65..80 => "very good",
        80..95 => "nearly perfect, large file",
        _ => "perfect to the eye, huge file",
    }
}

/// a frame rate typed by hand, 23.976 and its friends become the exact fractions
pub fn exact_fps(x: f64) -> Fps {
    let x = x.clamp(1.0, 480.0);
    let usual = Fps::nearest(x);
    if (usual.f64() - x).abs() < 0.006 { usual } else { Fps { num: (x * 1000.0).round() as u32, den: 1000 } }
}

impl Choice {
    /// the ending of the file
    pub fn ext(&self) -> &'static str {
        if self.mkv && self.format.video() && !self.format.editing() { "mkv" } else { self.format.ext() }
    }

    pub fn size_of(&self, (w, h): (u32, u32)) -> (u32, u32) {
        let (w, h) = match self.size {
            Size::Project => (w, h),
            Size::Exact(w, h) => (w, h),
            Size::Short(s) => {
                let k = s as f64 / w.min(h) as f64;
                ((w as f64 * k / 2.0).round() as u32 * 2, (h as f64 * k / 2.0).round() as u32 * 2)
            }
        };
        (w / 2 * 2, h / 2 * 2) // video formats only know even sizes
    }

    /// the parts the sound can be written in, None when it is one file anyway
    fn parts(&self, p: &Project) -> Option<By> {
        self.stems.filter(|by| matches!(self.format, Format::Wav | Format::Flac) && stems(p, *by).len() > 1)
    }

    /// where it goes, `name` is what somebody typed
    pub fn target(&self, p: &Project, folder: &Path, name: &str) -> PathBuf {
        if self.format == Format::Frames {
            return folder.join(format!("{name} pictures"));
        }
        if self.parts(p).is_some() {
            return folder.join(format!("{name} stems"));
        }
        let ext = self.ext();
        folder.join(format!("{}.{ext}", name.strip_suffix(&format!(".{ext}")).unwrap_or(name)))
    }

    pub fn settings(&self, p: &Project, head: i64, path: PathBuf) -> Settings {
        let (w, h) = self.size_of((p.w, p.h));
        let range = if self.format == Format::Png { Some((head, head + 1)) } else { p.range.filter(|_| self.marked) };
        Settings {
            w,
            h,
            fps: self.fps.unwrap_or(p.fps),
            encoder: self.encoder.clone(),
            quality: self.quality,
            bitrate: self.by_rate.then_some(self.kbit),
            sound_bitrate: self.sound_kbit,
            stereo: self.stereo,
            range,
            chapters: self.chapters,
            stems: self.parts(p),
            profile: self.profile.clone(),
            ..Settings::new(p, path, self.format)
        }
    }
}

#[test]
fn sizes_and_rates() {
    let c = |size| Choice { size, ..Default::default() };
    assert_eq!(c(Size::Short(720)).size_of((1080, 1920)), (720, 1280));
    assert_eq!(c(Size::Short(1080)).size_of((2560, 1097)), (2520, 1080));
    assert_eq!(c(Size::Project).size_of((1921, 1081)), (1920, 1080));
    assert_eq!(exact_fps(23.98), Fps { num: 24000, den: 1001 });
    assert_eq!(exact_fps(12.5), Fps { num: 12500, den: 1000 });
}
