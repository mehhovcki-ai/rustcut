use crate::model::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Media {
    pub id: Id,
    pub path: PathBuf,
    pub name: String,
    pub dur: f64,
    pub w: u32,
    pub h: u32,
    pub fps: f64,
    pub video: bool,
    pub audio: bool,
    pub still: bool,
    /// a moving sticker (GIF, APNG, WebP): it begins again when it is over, for as long as its clip is
    #[serde(default)]
    pub loops: bool,
    pub alpha: bool,
    /// a 360° picture: everything around the camera, as its file says or somebody who knows
    #[serde(default, skip_serializing_if = "no")]
    pub globe: bool,
    pub hdr: bool,
    /// matrix the file was made with, in ffmpeg's words
    pub matrix: String,
    pub vcodec: String,
    /// the sound tracks in the file, a recording can have game, microphone and chat apart
    #[serde(default)]
    pub sounds: Vec<Sound>,
    /// good parts the user kept, to find them again
    #[serde(default)]
    pub parts: Vec<Part>,
    /// things in its pictures that were followed, see trace.rs
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "super::trace::sound_ones")]
    pub traces: Vec<Trace>,
    /// where its music beats
    #[serde(default)]
    pub beats: Beats,
    /// a compound clip has a timeline inside instead of a file, and `path` only is its name for those who keep things by path
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<Line>,
    /// No other timeline has this number, in no project. That is how a copied clip finds its own again: ids are used anew
    /// after an undo.
    #[serde(default, skip_serializing_if = "unborn")]
    pub born: u64,
    /// whose sound it is, for one that was fetched from a library
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credit: Option<Credit>,
}

/// The ones `probe` gives, everything else is Rec.709.
pub fn matrix(name: &str) -> &'static str {
    ["bt709", "bt601", "bt2020"].into_iter().find(|m| *m == name).unwrap_or("bt709")
}

fn no(on: &bool) -> bool {
    !on
}
fn unborn(at: &u64) -> bool {
    *at == 0
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Sound {
    pub name: String,
    pub channels: u8,
}

/// a named piece of a file, in seconds
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    pub from: f64,
    pub to: f64,
}
