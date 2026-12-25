use crate::audio::*;
use crate::model::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

type Slots = HashMap<(PathBuf, u64), Option<Result<Arc<Pcm>, String>>>;

/// decoded sounds by file and speed, made in the background
#[derive(Clone, Default)]
pub struct Bank(Arc<(Mutex<Slots>, Condvar)>);

impl Bank {
    /// None while it is being decoded or when it failed
    pub fn get(&self, m: &Media, speed: f64) -> Option<Arc<Pcm>> {
        let key = (m.path.clone(), speed.to_bits());
        let mut slots = self.0.0.lock().unwrap();
        if let Some(s) = slots.get(&key) {
            return s.as_ref()?.as_ref().ok().cloned();
        }
        slots.insert(key.clone(), None);
        drop(slots);
        let bank = self.clone();
        std::thread::spawn(move || {
            let r = decode(&key.0, speed).map(Arc::new);
            bank.0.0.lock().unwrap().insert(key, Some(r));
            bank.0.1.notify_all();
        });
        None
    }

    /// the sound if it is there already, without starting to decode it
    pub fn peek(&self, m: &Media, speed: f64) -> Option<Arc<Pcm>> {
        self.0.0.lock().unwrap().get(&(m.path.clone(), speed.to_bits()))?.as_ref()?.as_ref().ok().cloned()
    }

    /// block until every sound the project uses is there
    pub fn wait_all(&self, p: &Project, stop: &AtomicBool) -> Result<(), String> {
        for t in p.tracks.iter().filter(|t| !t.mute) {
            for c in t.clips.iter().filter(|c| !c.muted && !c.freeze) {
                let Some(m) = p.media_of(c).filter(|m| m.audio) else { continue };
                self.get(m, c.speed);
                let key = (m.path.clone(), c.speed.to_bits());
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

    pub fn error(&self, m: &Media, speed: f64) -> Option<String> {
        self.0.0.lock().unwrap().get(&(m.path.clone(), speed.to_bits()))?.as_ref()?.as_ref().err().cloned()
    }
    pub fn forget(&self, path: &Path) {
        self.0.0.lock().unwrap().retain(|k, _| k.0 != path);
    }
}
