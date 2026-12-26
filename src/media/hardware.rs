//! Decoding on the graphics card, and doing without where it does not work.
//! Some drivers hand over pictures without their colours and say nothing, so nobody uses the card before one picture was
//! read both ways and compared. The processor reads until then.
use crate::media::*;
use crate::model::Media;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// the user wants it
pub static HWACCEL: AtomicBool = AtomicBool::new(true);

struct Lost {
    codecs: BTreeSet<String>,
    news: Option<String>,
}

static LOST: Mutex<Lost> = Mutex::new(Lost { codecs: BTreeSet::new(), news: None });

/// the cards of tests, each for one file: what ffmpeg is asked for, and what happens to the pictures on it, as filters
#[cfg(test)]
pub(super) static FAKE: Mutex<BTreeMap<PathBuf, (&str, &str)>> = Mutex::new(BTreeMap::new());

/// which card ffmpeg is asked for, and filters for its pictures
pub(super) fn card(_file: &Path) -> (&'static str, &'static str) {
    #[cfg(test)]
    if let Some(f) = FAKE.lock().unwrap().get(_file) {
        return *f;
    }
    ("auto", "")
}

/// What comparing said, for a file or for all of its kind. None while somebody is at it.
/// Only for this run of the program: the next one may have another driver, and it takes half a second.
static SEEN: Mutex<BTreeMap<Whose, Option<bool>>> = Mutex::new(BTreeMap::new());

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Whose {
    File(PathBuf),
    Kind(String, u64),
}

/// May the card read this? None while that is not known, the first question finds it out in the background.
/// `wait` stays until then, but not longer than a picture may take. Not for the ui thread, it can ask ffprobe.
pub(super) fn usable(s: &Spec, wait: bool) -> Option<bool> {
    let start = Instant::now();
    let (file, kind) = (Whose::File(s.path.clone()), Whose::Kind(s.vcodec.clone(), inside(&s.path).kind));
    loop {
        if !HWACCEL.load(Ordering::Relaxed) || LOST.lock().unwrap().codecs.contains(&s.vcodec) {
            return Some(false);
        }
        {
            let mut seen = SEEN.lock().unwrap();
            match seen.get(&file).or(seen.get(&kind)) {
                Some(Some(good)) => return Some(*good),
                Some(None) => {}
                None => {
                    seen.insert(kind.clone(), None);
                    let (s, file, kind) = (s.clone(), file.clone(), kind.clone());
                    std::thread::spawn(move || {
                        let says = std::panic::catch_unwind(|| compare(&s)).unwrap_or(Says::Nothing);
                        if matches!(says, Says::Wrong | Says::Broken) {
                            give_up(&s.vcodec, matches!(says, Says::Wrong));
                        }
                        let mut seen = SEEN.lock().unwrap();
                        seen.remove(&kind);
                        match says {
                            Says::Good => seen.insert(kind, Some(true)),
                            Says::GoodHere => seen.insert(file, Some(true)),
                            Says::Nothing | Says::Wrong | Says::Broken => seen.insert(file, Some(false)),
                        };
                    });
                }
            }
        }
        if !wait || start.elapsed() > Duration::from_secs(20) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// Does ffmpeg bring the pictures of this file from the card as they are, when it is asked like while editing? None when nobody
/// can tell. For the check in the settings, so it counts for nothing else.
pub fn card_reads(m: &Media) -> Option<bool> {
    match compare(&Proxy::new(m).spec) {
        Says::Good | Says::GoodHere => Some(true),
        Says::Wrong => Some(false),
        Says::Nothing | Says::Broken => None,
    }
}

/// somebody is finding out whether the card can be trusted
pub fn comparing() -> bool {
    SEEN.lock().unwrap().values().any(|v| v.is_none())
}

enum Says {
    /// the card reads this kind of video as it should
    Good,
    /// This file. A film without colours says nothing about others.
    GoodHere,
    /// nothing to tell by, so the processor keeps this file
    Nothing,
    /// other pictures than those of the processor
    Wrong,
    /// none at all
    Broken,
}

/// size of the pictures that are compared
const SMALL: (u32, u32) = (128, 72);
/// Steps of 255 between two pictures, on average. Decoders agree to the bit, only scaling rounds.
const APART: f64 = 3.0;

/// a small picture of the file, made just like those of the player
fn picture(s: &Spec, at: f64, card: bool, until: Instant) -> Option<Vec<u8>> {
    let one = Spec { src_in: at, speed: 1.0, reverse: None, hold: true, w: SMALL.0, h: SMALL.1, ..s.clone() };
    let left = until.saturating_duration_since(Instant::now());
    let data = within(gentle(one.command(0, Some(1), card, false)), left).ok()?.stdout;
    (data.len() == one.frame_bytes()).then_some(data)
}

/// how far brightness and colours are away from other ones
fn apart(a: &[u8], b: impl Fn(usize) -> u8) -> [f64; 2] {
    let y = (SMALL.0 * SMALL.1) as usize;
    [0..y, y..a.len()].map(|r| r.clone().map(|i| a[i].abs_diff(b(i)) as f64).sum::<f64>() / r.len() as f64)
}

/// Reads one picture both ways, and another one when they differ: a damaged place or a busy computer can do that too.
fn compare(s: &Spec) -> Says {
    let until = Instant::now() + Duration::from_secs(15);
    let mut wrong = false;
    let mut look = |at: f64, want: &[u8], good: Says| {
        let got = picture(s, at, true, until);
        let same = got.as_ref().is_some_and(|got| apart(got, |i| want[i]).iter().all(|d| *d <= APART));
        match (same, std::mem::replace(&mut wrong, !same)) {
            (true, false) => Some(good),
            (false, false) => None,
            (false, true) if got.is_some() => Some(Says::Wrong),
            (false, true) if Instant::now() < until => Some(Says::Broken),
            _ => Some(Says::Nothing),
        }
    };
    let mut plain = vec![];
    // where somebody looks right now, the first picture, which needs nothing from before it, and others in case these are black
    for at in [s.src_in.max(0.0), 0.0, s.dur * 0.5, s.dur * 0.2, s.dur * 0.8] {
        let Some(p) = picture(s, at, false, until) else { continue };
        let y = (SMALL.0 * SMALL.1) as usize;
        let mean = (p[..y].iter().map(|v| *v as usize).sum::<usize>() / y) as u8;
        let [light, colour] = apart(&p, |i| if i < y { mean } else { 128 });
        if light > APART && colour > APART * 1.5 {
            if let Some(says) = look(at, &p, Says::Good) {
                return says;
            }
            plain.clear();
        } else if light > APART {
            plain.push((at, p));
        }
    }
    plain.iter().find_map(|(at, p)| look(*at, p, Says::GoodHere)).unwrap_or(Says::Nothing)
}

/// The card failed where the processor did not, or its pictures were `wrong`. It is not asked again for this codec until the
/// next start.
pub(super) fn give_up(codec: &str, wrong: bool) {
    let mut l = LOST.lock().unwrap();
    if l.codecs.insert(codec.into()) {
        let name = codec.to_uppercase();
        // ffprobe has no name for every codec
        l.news = Some(if wrong {
            tf!(
                "Your graphics card gets the colours or pictures of {name} videos wrong, so the processor reads them now. Settings > Check this computer tells more"
            )
        } else if name.is_empty() {
            t!("Your graphics card could not read a video, the processor does it now. Settings > Check this computer tells more").into()
        } else {
            tf!("Your graphics card could not read a {name} video, the processor does it now. Settings > Check this computer tells more")
        });
    }
}

#[cfg(test)]
pub(super) fn trust(file: &Path) {
    SEEN.lock().unwrap().insert(Whose::File(file.into()), Some(true));
}
#[cfg(test)]
pub(super) fn lost(codec: &str) -> bool {
    LOST.lock().unwrap().codecs.contains(codec)
}

/// said once
pub fn hardware_news() -> Option<String> {
    LOST.lock().unwrap().news.take()
}
