use crate::audio::By;
use crate::export::*;
use crate::lock::Mutex;
use crate::model::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64};

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub path: PathBuf,
    /// whether a file with this name may be overwritten, without it the new one gets a number
    pub replace: bool,
    pub format: Format,
    pub w: u32,
    pub h: u32,
    pub fps: Fps,
    /// empty picks the first that works
    pub encoder: String,
    /// 0 worst, 100 best
    pub quality: u32,
    /// kbit/s, used instead of quality when set
    pub bitrate: Option<u32>,
    /// one of `PROFILES`, for the formats that have some
    pub profile: String,
    /// kbit/s of the sound next to a picture and in mp3
    pub sound_bitrate: u32,
    /// fold a surround project down to two speakers
    pub stereo: bool,
    /// frames of the project, end not included
    pub range: Option<(i64, i64)>,
    /// markers become chapters of the video
    pub chapters: bool,
    /// Names of caption tracks that players can switch on and off. They are not in the picture then.
    pub captions: Vec<String>,
    /// Sound alone, in several files: `path` is a new folder for them then.
    pub stems: Option<By>,
}

impl Settings {
    /// as good as nearly everyone wants it: the size and rate of the project, all of it
    pub fn new(p: &Project, path: PathBuf, format: Format) -> Settings {
        Settings {
            path,
            replace: false,
            format,
            w: p.w,
            h: p.h,
            fps: p.fps,
            encoder: String::new(),
            quality: 70,
            bitrate: None,
            profile: String::new(),
            sound_bitrate: 256,
            stereo: false,
            range: None,
            chapters: false,
            captions: vec![],
            stems: None,
        }
    }
    /// Does it make a folder of files? That one is always new, nothing is put into one that is there.
    pub fn folder(&self) -> bool {
        self.format == Format::Frames || matches!(self.format, Format::Wav | Format::Flac) && self.stems.is_some()
    }
}

impl Progress {
    pub fn note(&self, text: impl Into<String>) {
        self.notes.lock().unwrap().push(text.into());
    }
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicI64,
    pub total: AtomicI64,
    pub stop: AtomicBool,
    pub encoder: Mutex<String>,
    /// what ffmpeg said when it gave up
    pub said: Mutex<String>,
    /// what the user should know although it went well
    pub notes: Mutex<Vec<String>>,
    /// the unfinished file is still there
    pub left: AtomicBool,
    /// what it is doing while no pictures are written
    pub stage: Mutex<&'static str>,
    /// the finished file, or what went wrong
    pub end: Mutex<Option<Result<PathBuf, String>>>,
}
