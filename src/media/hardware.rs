//! Decoding on the graphics card, and doing without where it does not work.
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// the user wants it
pub static HWACCEL: AtomicBool = AtomicBool::new(true);

struct Lost {
    codecs: BTreeSet<String>,
    news: Option<String>,
}

static LOST: Mutex<Lost> = Mutex::new(Lost { codecs: BTreeSet::new(), news: None });
/// what ffmpeg is asked for, a test wants one that is not there
pub(super) static KIND: Mutex<&str> = Mutex::new("auto");

pub(super) fn usable(codec: &str) -> bool {
    HWACCEL.load(Ordering::Relaxed) && !LOST.lock().unwrap().codecs.contains(codec)
}

/// The card began and failed where the processor did not. It is not asked again for this codec until the next start.
pub(super) fn give_up(codec: &str) {
    let mut l = LOST.lock().unwrap();
    if l.codecs.insert(codec.into()) {
        let name = codec.to_uppercase();
        // ffprobe has no name for every codec
        l.news = Some(if name.is_empty() {
            t!("Your graphics card could not read a video, the processor does it now. Settings > Check this computer tells more").into()
        } else {
            tf!("Your graphics card could not read a {name} video, the processor does it now. Settings > Check this computer tells more")
        });
    }
}

/// said once
pub fn hardware_news() -> Option<String> {
    LOST.lock().unwrap().news.take()
}
