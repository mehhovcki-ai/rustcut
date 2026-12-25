use crate::audio::*;
use crate::model::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// which sound of a file, and how it is played
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Heard {
    pub(super) sound: u8,
    pub(super) speed: u64,
    pub(super) tape: bool,
    /// with all channels of the file, not put together for two speakers
    pub(super) wide: bool,
    /// `Clip::repairs_key`
    pub(super) repairs: u64,
}

impl Heard {
    /// the first sound track as it is
    pub fn plain() -> Heard {
        Heard { sound: 0, speed: 1f64.to_bits(), tape: false, wide: false, repairs: 0 }
    }
    pub fn by(c: &Clip) -> Heard {
        Heard { sound: c.sound, speed: c.speed.to_bits(), tape: c.tape && c.speed != 1.0, wide: false, repairs: c.repairs_key() }
    }
    /// as the mixer needs it for this project
    /// ponytail: a repaired surround sound is heard in stereo, let `patch` go through all channels if anybody needs more
    pub fn mixed(p: &Project, m: &Media, c: &Clip) -> Heard {
        let many = m.sounds.get(c.sound as usize).is_some_and(|s| s.channels > 2) && c.repairs.is_empty();
        Heard { wide: many && c.side == Channel::Both && (p.speakers.wide() || !c.route.is_empty()), ..Heard::by(c) }
    }
}

type Key = (PathBuf, Heard);
type Slots = HashMap<Key, Option<Result<Arc<Pcm>, String>>>;

/// decoded sounds by file and way of playing it, made in the background
#[derive(Clone, Default)]
pub struct Bank(Arc<(Mutex<Slots>, Condvar)>);

impl Bank {
    /// None while it is being decoded or when it failed. Without repairs, for a clip ask `sound`.
    pub fn get(&self, m: &Media, how: Heard) -> Option<Arc<Pcm>> {
        self.start(m, Heard { repairs: 0, ..how }, &[])
    }

    /// The sound a clip plays, at its speed and with its repairs. With `wait` only a failed one is None.
    pub fn sound(&self, m: &Media, c: &Clip, wait: bool) -> Option<Arc<Pcm>> {
        let got = self.start(m, Heard::by(c), &c.repairs);
        if !wait || got.is_some() {
            return got;
        }
        let key = (m.path.clone(), Heard::by(c));
        let slots = self.0.1.wait_while(self.0.0.lock().unwrap(), |s| matches!(s.get(&key), Some(None))).unwrap();
        slots.get(&key)?.as_ref()?.as_ref().ok().cloned()
    }

    /// the sound of a file as `how` says, `repairs` are those `how` was made with
    pub(super) fn start(&self, m: &Media, how: Heard, repairs: &[Repair]) -> Option<Arc<Pcm>> {
        let key = (m.path.clone(), how);
        let mut slots = self.0.0.lock().unwrap();
        if let Some(s) = slots.get(&key) {
            return s.as_ref()?.as_ref().ok().cloned();
        }
        slots.insert(key.clone(), None);
        drop(slots);
        let bank = self.clone();
        let channels = m.sounds.get(how.sound as usize).map_or(2, |s| s.channels);
        let channels = if how.wide || channels == 1 { channels } else { 2 };
        let repairs = repairs.to_vec();
        std::thread::spawn(move || {
            let r = decode(&key.0, how, channels, &repairs).map(Arc::new);
            bank.0.0.lock().unwrap().insert(key, Some(r));
            bank.0.1.notify_all();
        });
        None
    }

    /// the sound if it is there already, without starting to decode it
    pub fn peek(&self, m: &Media, how: Heard) -> Option<Arc<Pcm>> {
        self.0.0.lock().unwrap().get(&(m.path.clone(), how))?.as_ref()?.as_ref().ok().cloned()
    }

    /// block until every sound the project uses is there
    pub fn wait_all(&self, p: &Project, stop: &AtomicBool) -> Result<(), String> {
        for t in p.tracks.iter().filter(|t| p.hears(t)) {
            for c in t.clips.iter().filter(|c| p.sounds(c)) {
                let Some(m) = p.media_of(c).filter(|m| m.audio) else { continue };
                let how = Heard::mixed(p, m, c);
                self.start(m, how, &c.repairs);
                let key = (m.path.clone(), how);
                let mut slots = self.0.0.lock().unwrap();
                loop {
                    if stop.load(Ordering::Relaxed) {
                        return Err("cancelled".into());
                    }
                    match slots.get(&key) {
                        Some(Some(Ok(_))) => break,
                        Some(Some(Err(e))) => return Err(format!("sound of {}: {e}", m.name)),
                        _ => slots = self.0.1.wait_timeout(slots, Duration::from_millis(200)).unwrap().0,
                    }
                }
            }
        }
        Ok(())
    }

    pub fn error(&self, m: &Media, how: Heard) -> Option<String> {
        self.0.0.lock().unwrap().get(&(m.path.clone(), how))?.as_ref()?.as_ref().err().cloned()
    }
    pub fn forget(&self, path: &Path) {
        self.0.0.lock().unwrap().retain(|k, _| k.0 != path);
    }
}
