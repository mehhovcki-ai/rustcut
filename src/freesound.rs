//! Sounds of freesound.org: looking for them, and fetching one. Nothing here happens by itself, somebody has pressed Enter or
//! clicked on a sound before (ui/library/freesound.rs).
//!
//! Every answer comes from strangers. What is said about a sound becomes a `Found` with short names and known licences, or it is
//! left out, files are called by the number of their sound, and no address but those of Freesound is ever asked.
use crate::lock::{Condvar, Mutex, caught};
use crate::media::{cache_dir, probe};
use crate::model::*;
use crate::update;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const HOME: &str = "https://freesound.org";
/// where everybody gets a key of their own
pub const APPLY: &str = "https://freesound.org/apiv2/apply";
/// what one answer has at most, they allow 150
const PAGE: usize = 30;
/// more than half an hour, their previews have about 190 kbit/s
const MOST: u64 = 100_000_000;
/// how many bars the small wave of a sound has
pub const BARS: usize = 28;

pub const LENGTHS: [&str; 5] = ["Any length", "Up to 2 s", "2 to 10 s", "10 s to 1 min", "Over 1 min"];
pub const KINDS: [&str; 6] = ["All kinds", "Effects", "Places", "Music", "Instruments", "Speech"];
/// The same as Freesound writes it, in the same order.
// stays English
const THEIR_LENGTHS: [&str; 5] = ["", "[0 TO 2]", "[2 TO 10]", "[10 TO 60]", "[60 TO *]"];
// stays English
const THEIR_KINDS: [&str; 6] = ["", "Sound effects", "Soundscapes", "Music", "Instrument samples", "Speech"];

/// what somebody wants to find
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Ask {
    pub words: String,
    /// sounds like this one instead of words
    pub like: Option<u64>,
    /// also those that may not be where money is earned
    pub all_licences: bool,
    pub length: usize,
    pub kind: usize,
    /// counts from 0
    pub page: usize,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Found {
    pub credit: Credit,
    pub secs: f64,
    /// addresses of the sound and of a picture of its wave
    sound: String,
    #[serde(default)]
    wave: String,
}

#[derive(PartialEq, Debug)]
pub struct Page {
    /// how many there are in all
    pub count: u64,
    pub sounds: Vec<Found>,
    pub more: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Trouble {
    /// there is none, or it is wrong
    Key(&'static str),
    Said(String),
}

impl From<&str> for Trouble {
    fn from(s: &str) -> Trouble {
        Trouble::Said(s.into())
    }
}

/// Who is asked, and with which key. No `Debug`, so the key gets into no message.
#[derive(Clone)]
pub struct Freesound {
    home: String,
    key: String,
}

/// The key that counts: the one from the settings, or one that was given when this program was built.
fn key(typed: &str) -> &str {
    Some(typed.trim()).filter(|k| !k.is_empty()).or(option_env!("RUSTCUT_FREESOUND_KEY")).unwrap_or("").trim()
}
pub fn has_key(typed: &str) -> bool {
    !key(typed).is_empty()
}

impl Freesound {
    pub fn new(typed: &str) -> Freesound {
        // builds for development can ask a server of their own
        Freesound { home: update::setting("RUSTCUT_FREESOUND", HOME), key: key(typed).into() }
    }

    fn address(&self, a: &Ask) -> String {
        let mut filter = vec![];
        if !a.all_licences {
            filter.push(r#"license:("Creative Commons 0" OR "Attribution")"#.to_string());
        }
        if let Some(l) = THEIR_LENGTHS.get(a.length).filter(|l| !l.is_empty()) {
            filter.push(format!("duration:{l}"));
        }
        if let Some(k) = THEIR_KINDS.get(a.kind).filter(|k| !k.is_empty()) {
            filter.push(format!("category:\"{k}\""));
        }
        let what = match a.like {
            Some(id) => format!("similar_to={id}"),
            None => format!("query={}", escaped(&a.words.chars().take(200).collect::<String>())),
        };
        format!(
            "{}/apiv2/search/?{what}&filter={}&fields=id,name,username,license,duration,previews,images&page_size={PAGE}&page={}",
            self.home,
            escaped(&filter.join(" ")),
            a.page + 1
        )
    }

    pub fn search(&self, a: &Ask) -> Result<Page, Trouble> {
        if self.key.is_empty() {
            return Err(Trouble::Key(""));
        }
        // it goes into a header, and what is no key does not have to be sent to find that out
        if self.key.len() > 200 || !self.key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(Trouble::Key(WRONG));
        }
        // stays English
        let header = format!("Authorization: Token {}", self.key);
        let answer = update::ask(&self.address(a), &header, 4_000_000).map_err(|e| words(&e))?;
        let odd = "Freesound said something that rustcut does not understand. There may be a newer version of rustcut";
        let answer: Value = serde_json::from_slice(&answer).map_err(|_| odd)?;
        let all = answer["results"].as_array().ok_or(odd)?;
        let sounds = all.iter().take(PAGE).filter_map(|v| self.read(v)).filter(|f| a.all_licences || f.credit.licence.sells()).collect();
        Ok(Page { count: answer["count"].as_u64().unwrap_or(0), sounds, more: answer["next"].is_string() })
    }

    /// one sound of an answer, None when something about it is not as it should be
    fn read(&self, v: &Value) -> Option<Found> {
        let id = v["id"].as_u64()?;
        let (licence, version) = Licence::read(v["license"].as_str()?)?;
        let name = Some(one_line(v["name"].as_str().unwrap_or(""), 200)).filter(|n| !n.is_empty()).unwrap_or(format!("Sound {id}"));
        // without a name nobody could be credited
        let by = Some(one_line(v["username"].as_str()?, 100)).filter(|b| !b.is_empty())?;
        let secs = v["duration"].as_f64().filter(|s| (0.0..1e6).contains(s))?;
        let address = |v: &Value| v.as_str().filter(|u| self.is_theirs(u)).map(str::to_string);
        let sound = address(&v["previews"]["preview-hq-ogg"]).or_else(|| address(&v["previews"]["preview-hq-mp3"]))?;
        let wave = address(&v["images"]["waveform_m"]).unwrap_or_default();
        Some(Found { credit: Credit { id, name, by, licence, version }, secs, sound, wave })
    }

    /// Only Freesound itself and its file servers, with nothing in it that curl or anybody else could read in another way.
    fn is_theirs(&self, url: &str) -> bool {
        if self.home != HOME && url.starts_with(&format!("{}/", self.home)) {
            return true; // the server of a test
        }
        let Some((host, path)) = url.strip_prefix("https://").and_then(|u| u.split_once('/')) else { return false };
        let plain = |s: &str, more: &str| s.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(c));
        url.len() < 500 && plain(host, "-.") && (host == "freesound.org" || host.ends_with(".freesound.org")) && plain(path, "-._~/%")
    }

    /// Pictures of the waves, all in one go, as `BARS` heights each. Who has none is missing, it is only for looking.
    pub fn waves(&self, sounds: &[Found]) -> Vec<(u64, Vec<u8>)> {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let part = |id: u64| cache_dir().join(format!("wave-{id}-{}-{n}.part", std::process::id()));
        let files: Vec<_> =
            sounds.iter().filter(|f| self.is_theirs(&f.wave)).map(|f| (f.credit.id, f.wave.clone(), part(f.credit.id))).collect();
        if files.is_empty() {
            return vec![];
        }
        let _ = update::get(&files.iter().map(|f| (f.1.clone(), f.2.clone())).collect::<Vec<_>>(), 500_000);
        let look = |(id, _, file): (u64, String, PathBuf)| {
            let png = std::fs::read(&file).ok()?;
            let _ = std::fs::remove_file(file);
            Some((id, bars(&png)?))
        };
        files.into_iter().filter_map(look).collect()
    }

    /// The file of a sound in the cache, fetched when it is not there yet.
    fn cached(&self, f: &Found, cache: &Path) -> Result<PathBuf, String> {
        let id = f.credit.id;
        alone(id, || self.fetch(f, &cache.join(format!("freesound-{id}.heard"))))
    }
    fn fetch(&self, f: &Found, at: &Path) -> Result<PathBuf, String> {
        if at.exists() {
            // the cache drops what was not used for longest
            let _ = std::fs::File::options().append(true).open(at).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            return Ok(at.into());
        }
        // it may be from a settings file
        if !self.is_theirs(&f.sound) {
            return Err(t!("This sound has no address at Freesound any more").into());
        }
        let part = at.with_extension(format!("{}.part", std::process::id()));
        let r = update::get(&[(f.sound.clone(), part.clone())], MOST)
            .map_err(|e| match words(&e) {
                Trouble::Said(s) => s,
                Trouble::Key(_) => "Freesound does not hand out this sound".into(),
            })
            .and_then(|_| probe(&part).ok().filter(|m| m.audio && !m.video).ok_or(t!("What came from Freesound is not a sound").into()))
            .and_then(|_| std::fs::rename(&part, at).map_err(|e| plain(&e)));
        if r.is_err() {
            let _ = std::fs::remove_file(part);
        }
        r.map(|_| at.into())
    }

    /// The sound to listen to, only in the cache.
    pub fn listen(&self, f: &Found, cache: &Path) -> Result<Media, String> {
        f.media(&self.cached(f, cache)?)
    }

    /// The sound for a project: its file goes into `dir`, where it stays, and is fetched only when it is nowhere yet.
    pub fn bring(&self, f: &Found, cache: &Path, dir: &Path) -> Result<Media, String> {
        // numbers only, a name of a stranger is no path
        let at = dir.join(format!("freesound-{}.{}", f.credit.id, if f.sound.ends_with(".mp3") { "mp3" } else { "ogg" }));
        if let Some(m) = Some(f.media(&at)).filter(|_| at.exists()).and_then(Result::ok) {
            return Ok(m);
        }
        let from = self.cached(f, cache)?;
        let bad = |e: std::io::Error| tf!("Could not write into {}: {}", dir.display(), plain(&e));
        static N: AtomicUsize = AtomicUsize::new(0);
        let part = at.with_extension(format!("{}-{}.part", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(dir).map_err(bad)?;
        let r = std::fs::copy(from, &part).and_then(|_| std::fs::rename(&part, &at)).map_err(bad);
        if r.is_err() {
            let _ = std::fs::remove_file(part);
        }
        r.and_then(|_| f.media(&at))
    }
}

impl Found {
    fn media(&self, file: &Path) -> Result<Media, String> {
        let m = probe(file).map_err(|_| t!("This sound can not be read"))?;
        Ok(Media { name: self.credit.name.clone(), credit: Some(self.credit.clone()), ..m })
    }
    /// what it will be in a project, to show where it goes before it is fetched
    pub fn soon(&self, id: Id) -> Media {
        // stays English
        let path = format!("freesound-{} on its way", self.credit.id).into();
        let sounds = vec![Sound { name: String::new(), channels: 2 }];
        Media { id, path, name: self.credit.name.clone(), dur: self.secs.max(0.05), audio: true, sounds, ..Default::default() }
    }
}

/// Two who want the same sound at once: the second one waits and takes what the first one has fetched.
fn alone(id: u64, fetch: impl FnOnce() -> Result<PathBuf, String>) -> Result<PathBuf, String> {
    static COMING: (Mutex<BTreeSet<u64>>, Condvar) = (Mutex::new(BTreeSet::new()), Condvar::new());
    COMING.1.wait_while(COMING.0.lock().unwrap(), |all| all.contains(&id)).unwrap().insert(id);
    let r = caught(fetch);
    COMING.0.lock().unwrap().remove(&id);
    COMING.1.notify_all();
    r.unwrap_or_else(|| Err(t!("rustcut hit a bug with this file").into()))
}

const WRONG: &str = "Freesound does not know this key. Is all of it there?";

/// What curl said, for people. Its own words stay out: they may have anything in them.
fn words(e: &str) -> Trouble {
    let number = |after: &str| {
        let rest = e.split(after).nth(1)?;
        rest.trim_start().split(|c: char| !c.is_ascii_digit()).next()?.parse::<u32>().ok()
    };
    // stays English, curl does not know our language
    let said = (number("curl: ("), number("returned error:"));
    match said {
        (Some(22), Some(401)) => Trouble::Key(WRONG),
        (Some(22), Some(403)) => "Freesound does not let you in. That can be your network, a proxy in the settings may help".into(),
        (Some(22), Some(404)) => "Freesound does not have this any more".into(),
        (Some(22), Some(429)) => {
            "That was a lot for one key: Freesound allows 60 questions a minute and 2000 a day. Try again in a minute".into()
        }
        (Some(22), Some(500..)) => "Freesound has trouble of its own right now. Try again later".into(),
        (Some(5 | 97), _) => "The proxy can not be reached. It is in the settings, or in those of your system".into(),
        (Some(6 | 7 | 28), _) => {
            "Freesound can not be reached. Are you online? If it is blocked where you are, a proxy in the settings helps".into()
        }
        (Some(35 | 52 | 56 | 60), _) => {
            "The connection to Freesound was cut off. If it is blocked where you are, a proxy in the settings helps".into()
        }
        (Some(23), _) => "The sound could not be written to the disk. Is it full?".into(),
        (Some(63), _) => "This sound is too large".into(),
        (Some(n), _) => Trouble::Said(tf!("Freesound could not be asked (curl {n})")),
        (None, _) => "Freesound could not be asked: the program curl did not start".into(),
    }
}

/// as a part of an address
fn escaped(s: &str) -> String {
    let one = |b: u8| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") };
    s.bytes().map(one).collect()
}

/// How high the wave in a picture is, 0 to 255 for each of `BARS`: whatever is not as the ground in its first line. The colours of
/// theirs are not ours.
fn bars(png: &[u8]) -> Option<Vec<u8>> {
    // its size stands at the start, look at that before anybody makes room for it
    let side = |at: usize| Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?) as usize);
    let (w, h) = (side(16)?, side(20)?);
    if !png.starts_with(b"\x89PNG") || !(BARS..=2000).contains(&w) || !(8..=1000).contains(&h) {
        return None;
    }
    let image = eframe::icon_data::from_png_bytes(png).ok().filter(|i| i.rgba.len() == w * h * 4)?;
    let dot = |x: usize, y: usize| -> [u8; 4] { image.rgba[(y * w + x) * 4..][..4].try_into().unwrap() };
    let mut first: Vec<_> = (0..w).map(|x| dot(x, 0)).collect();
    first.sort();
    let ground = first.chunk_by(|a, b| a == b).max_by_key(|c| c.len())?[0];
    let drawn = |x: usize, y: usize| dot(x, y).iter().zip(ground).map(|(a, b)| a.abs_diff(b) as u32).sum::<u32>() > 60;
    let high = |x: usize| (0..h).filter(|y| drawn(x, *y)).count();
    Some((0..BARS).map(|i| (i * w / BARS..(i + 1) * w / BARS).map(high).max().unwrap_or(0) * 255 / h).map(|v| v as u8).collect())
}

#[cfg(test)]
pub mod tests;
