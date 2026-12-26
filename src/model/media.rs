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
    /// where its music beats
    #[serde(default)]
    pub beats: Beats,
    #[serde(default, skip_serializing_if = "Catalogue::empty")]
    pub catalogue: Catalogue,
    /// a compound clip has a timeline inside instead of a file, and `path` only is its name for those who keep things by path
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<Line>,
    /// No other timeline has this number, in no project. That is how a copied clip finds its own again: ids are used anew
    /// after an undo.
    #[serde(default, skip_serializing_if = "unborn")]
    pub born: u64,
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

/// Kept in the project only. Importing a file never changes its embedded metadata.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Catalogue {
    pub bin: String,
    pub tags: String,
    pub notes: String,
    pub rating: u8,
}

impl Catalogue {
    pub fn empty(&self) -> bool {
        self == &Self::default()
    }

    pub(super) fn tidy(&mut self) {
        self.rating = self.rating.min(5);
        for (text, max) in [(&mut self.bin, 100), (&mut self.tags, 500), (&mut self.notes, 4096)] {
            if let Some((at, _)) = text.char_indices().nth(max) {
                text.truncate(at);
            }
        }
    }
}

#[test]
fn catalogue_is_optional_and_bounded() {
    let mut m = Media::default();
    let old = serde_json::to_string(&m).unwrap();
    assert!(!old.contains("catalogue"));
    assert_eq!(serde_json::from_str::<Media>(&old).unwrap(), m);
    m.catalogue = Catalogue { bin: "A".into(), tags: "Wide, night".into(), notes: "🎥".repeat(5000), rating: 42 };
    let mut p = Project::default();
    p.media.push(m);
    p.check().unwrap();
    assert_eq!(p.media[0].catalogue.rating, 5);
    assert_eq!(p.media[0].catalogue.notes.chars().count(), 4096);
    assert_eq!(serde_json::from_str::<Project>(&serde_json::to_string(&p).unwrap()).unwrap(), p);
}
