use crate::audio::*;
use crate::model::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// file, its sound track, speed, repairs
type Key = (PathBuf, u8, u64, u64);
type Slots = HashMap<Key, Option<Result<Arc<Pcm>, String>>>;

/// decoded sounds by file, its sound track and speed, made in the background
#[derive(Clone, Default)]
pub struct Bank(Arc<(Mutex<Slots>, Condvar)>);

fn key(m: &Media, c: &Clip) -> Key {
    (m.path.clone(), c.sound, c.speed.to_bits(), c.repairs_key())
}

impl Bank {
    /// None while it is being decoded or when it failed
    pub fn get(&self, m: &Media, sound: u8, speed: f64) -> Option<Arc<Pcm>> {
        self.start(m, sound, speed, None)
    }

    /// The sound a clip plays, at its speed and with its repairs. With `wait` only a failed one is None.
    pub fn sound(&self, m: &Media, c: &Clip, wait: bool) -> Option<Arc<Pcm>> {
        let got = self.start(m, c.sound, c.speed, Some(c).filter(|c| !c.repairs.is_empty()));
        if !wait || got.is_some() {
            return got;
        }
        let key = key(m, c);
        let slots = self.0.1.wait_while(self.0.0.lock().unwrap(), |s| matches!(s.get(&key), Some(None))).unwrap();
        slots.get(&key)?.as_ref()?.as_ref().ok().cloned()
    }

    fn start(&self, m: &Media, sound: u8, speed: f64, repairs: Option<&Clip>) -> Option<Arc<Pcm>> {
        let key = (m.path.clone(), sound, speed.to_bits(), repairs.map_or(0, |c| c.repairs_key()));
        let mut slots = self.0.0.lock().unwrap();
        if let Some(s) = slots.get(&key) {
            return s.as_ref()?.as_ref().ok().cloned();
        }
        slots.insert(key.clone(), None);
        drop(slots);
        let bank = self.clone();
        let mono = m.sounds.get(sound as usize).is_some_and(|s| s.channels == 1);
        let clip = repairs.cloned();
        std::thread::spawn(move || {
            let r = match clip {
                Some(c) => repaired(&key.0, sound, mono, speed, &c),
                None => decode(&key.0, sound, mono, speed),
            };
            bank.0.0.lock().unwrap().insert(key, Some(r.map(Arc::new)));
            bank.0.1.notify_all();
        });
        None
    }

    /// the sound if it is there already, without starting to decode it
    pub fn peek(&self, m: &Media, sound: u8, speed: f64) -> Option<Arc<Pcm>> {
        self.0.0.lock().unwrap().get(&(m.path.clone(), sound, speed.to_bits(), 0))?.as_ref()?.as_ref().ok().cloned()
    }

    /// block until every sound the project uses is there
    pub fn wait_all(&self, p: &Project, stop: &AtomicBool) -> Result<(), String> {
        for t in p.tracks.iter().filter(|t| p.hears(t)) {
            for c in t.clips.iter().filter(|c| p.sounds(c)) {
                let Some(m) = p.media_of(c).filter(|m| m.audio) else { continue };
                self.sound(m, c, false);
                let key = key(m, c);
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

    pub fn error(&self, m: &Media, sound: u8, speed: f64) -> Option<String> {
        self.0.0.lock().unwrap().get(&(m.path.clone(), sound, speed.to_bits(), 0))?.as_ref()?.as_ref().err().cloned()
    }
    /// why the sound of a clip can not be played
    pub fn failed(&self, m: &Media, c: &Clip) -> Option<String> {
        self.0.0.lock().unwrap().get(&key(m, c))?.as_ref()?.as_ref().err().cloned()
    }
    pub fn forget(&self, path: &Path) {
        self.0.0.lock().unwrap().retain(|k, _| k.0 != path);
    }
}
