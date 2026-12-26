use crate::audio::*;
use crate::lock::{Condvar, Mutex, caught};
use crate::model::*;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Which sound of a file, and what is done to it before anything plays it. The speed is not: the mixer does that.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Heard {
    pub(super) sound: u8,
    /// with all channels of the file, not put together for two speakers
    pub(super) wide: bool,
    /// `Clip::repairs_key`
    pub(super) repairs: u64,
}

impl Heard {
    /// the first sound track as it is
    pub fn plain() -> Heard {
        Heard { sound: 0, wide: false, repairs: 0 }
    }
    pub fn by(c: &Clip) -> Heard {
        Heard { sound: c.sound, wide: false, repairs: c.repairs_key() }
    }
    /// as the mixer needs it for this project
    /// ponytail: a repaired surround sound is heard in stereo, let `patch` go through all channels if anybody needs more
    pub fn mixed(p: &Project, m: &Media, c: &Clip) -> Heard {
        let many = m.sounds.get(c.sound as usize).is_some_and(|s| s.channels > 2) && c.repairs.is_empty();
        Heard { wide: many && c.side == Channel::Both && (p.speakers.wide() || !c.route.is_empty()), ..Heard::by(c) }
    }
}

type Key = (PathBuf, Heard);

struct Slot {
    /// counts up, a later one knows more
    n: usize,
    /// None while it is made
    got: Option<Result<Arc<Pcm>, String>>,
    /// it is the mix of a timeline
    line: bool,
    told: bool,
}

/// Decoded sounds by file and what was done to them, made in the background. The sound of a compound clip is the mix of its
/// timeline. Its path changes with everything one can hear in there, so an export never gets an older one.
#[derive(Clone, Default)]
pub struct Bank(Arc<(Mutex<HashMap<Key, Slot>>, Condvar)>);

impl Bank {
    /// None while it is being decoded or when it failed. Without repairs, for a clip ask `sound`.
    pub fn get(&self, p: &Project, m: &Media, how: Heard) -> Option<Arc<Pcm>> {
        self.start(p, m, Heard { repairs: 0, ..how }, &[])
    }

    /// The sound a clip plays, with its repairs, at the speed of the file. With `wait` only a failed one is None.
    pub fn sound(&self, p: &Project, m: &Media, c: &Clip, wait: bool) -> Option<Arc<Pcm>> {
        if wait {
            return self.wait(p, m, Heard::by(c), &c.repairs, &AtomicBool::new(false)).ok();
        }
        self.start(p, m, Heard::by(c), &c.repairs)
    }

    /// The sound of a file as `how` says, `repairs` are those `how` was made with. `p` has the files of a timeline.
    pub(super) fn start(&self, p: &Project, m: &Media, how: Heard, repairs: &[Repair]) -> Option<Arc<Pcm>> {
        let key = (m.path.clone(), how);
        let mut slots = self.0.0.lock().unwrap();
        if let Some(s) = slots.get(&key) {
            return s.got.as_ref()?.as_ref().ok().cloned();
        }
        let n = slots.values().map(|s| s.n + 1).max().unwrap_or(0);
        let line = m.is_line();
        slots.insert(key.clone(), Slot { n, got: None, line, told: false });
        drop(slots);
        let (bank, inside) = (self.clone(), p.inside(m));
        let channels = m.sounds.get(how.sound as usize).map_or(2, |s| s.channels);
        let channels = if how.wide || channels == 1 { channels } else { 2 };
        let repairs = repairs.to_vec();
        std::thread::spawn(move || {
            let made = caught(|| match &inside {
                Some(q) => mixed(&bank, q, &key.0, how, channels, &repairs),
                None => decode(&key.0, how, channels, &repairs),
            });
            let r = made.unwrap_or_else(|| Err(t!("rustcut hit a bug with this file").into()));
            let mut slots = bank.0.0.lock().unwrap();
            if r.is_ok() && inside.is_some() {
                // Nobody asks for what it sounded like before, unless something still plays or exports that.
                slots.retain(|k, s| {
                    let old = k.0.parent() == key.0.parent() && k.1 == key.1 && s.n < n;
                    let keep = !old || s.got.as_ref().is_none_or(|g| g.as_ref().is_ok_and(|p| Arc::strong_count(p) > 1));
                    if let (false, Some(Ok(pcm))) = (keep, &s.got) {
                        pcm.forget();
                    }
                    keep
                });
            }
            slots.insert(key, Slot { n, got: Some(r.map(Arc::new)), line, told: false });
            bank.0.1.notify_all();
        });
        None
    }

    /// What a timeline sounded like before its last change, to be heard until the new mix is there.
    pub fn before(&self, m: &Media, how: Heard) -> Option<Arc<Pcm>> {
        let slots = self.0.0.lock().unwrap();
        let mine = slots.iter().filter(|(k, _)| m.is_line() && k.0.parent() == m.path.parent() && k.1 == how);
        mine.filter_map(|(_, s)| Some((s.n, s.got.as_ref()?.as_ref().ok()?))).max_by_key(|s| s.0).map(|s| s.1.clone())
    }

    /// the sound if it is there already, without starting to decode it
    pub fn peek(&self, m: &Media, how: Heard) -> Option<Arc<Pcm>> {
        self.0.0.lock().unwrap().get(&(m.path.clone(), how))?.got.as_ref()?.as_ref().ok().cloned()
    }

    /// Forget the sound of all other files, except what is being made and what an export still holds. It stays in the cache on
    /// the disk.
    pub fn keep_only(&self, files: &BTreeSet<&Path>) {
        self.0.0.lock().unwrap().retain(|k, s| {
            files.contains(k.0.as_path()) || s.got.as_ref().is_none_or(|g| g.as_ref().is_ok_and(|p| Arc::strong_count(p) > 1))
        });
    }

    /// Try again what did not work. `lines`: also make the mixes of timelines anew, one of their files is back that was silent.
    pub fn forget_failures(&self, lines: bool) {
        self.0.0.lock().unwrap().retain(|_, s| s.got.as_ref().is_none_or(|g| g.is_ok() && !(lines && s.line)));
    }

    /// Sounds that failed since the last time, by the path of their file, and why.
    pub fn news(&self) -> Vec<(PathBuf, String)> {
        let mut slots = self.0.0.lock().unwrap();
        let new = slots.iter_mut().filter(|(_, s)| !s.told).filter_map(|(k, s)| {
            let e = s.got.as_ref()?.as_ref().err()?.clone();
            s.told = true;
            Some((k.0.clone(), e))
        });
        new.collect()
    }

    /// Block until every sound the project uses is there. As long as somebody holds them they stay.
    pub fn wait_all(&self, p: &Project, stop: &AtomicBool) -> Result<Vec<Arc<Pcm>>, String> {
        let mut all = vec![];
        let mut lines = vec![];
        for t in p.tracks.iter().filter(|t| p.hears(t)) {
            for c in t.clips.iter().filter(|c| p.sounds(c)) {
                let Some(m) = p.media_of(c).filter(|m| m.audio) else { continue };
                all.push(self.wait(p, m, Heard::mixed(p, m, c), &c.repairs, stop)?);
                if m.is_line() && !lines.iter().any(|l: &&Media| l.id == m.id) {
                    lines.push(m);
                }
            }
        }
        // who is lowered listens to the voices in compound clips alone
        let mut by: Vec<&Vec<Id>> = p.strips().map(|t| &t.duck.by).filter(|by| !by.is_empty()).collect();
        by.dedup();
        for (m, by) in lines.iter().flat_map(|m| by.iter().map(move |by| (m, by))) {
            if let Some((q, m)) = p.voices(m, by) {
                all.push(self.wait(&q, &m, Heard::plain(), &[], stop)?);
            }
        }
        Ok(all)
    }

    fn wait(&self, p: &Project, m: &Media, how: Heard, repairs: &[Repair], stop: &AtomicBool) -> Result<Arc<Pcm>, String> {
        let key = (m.path.clone(), how);
        while !stop.load(Ordering::Relaxed) {
            // Again every time: one that nobody holds yet can be forgotten before we see that it is there.
            if let Some(pcm) = self.start(p, m, how, repairs) {
                return Ok(pcm);
            }
            let slots = self.0.0.lock().unwrap();
            match slots.get(&key).map(|s| &s.got) {
                Some(Some(Err(e))) => return Err(tf!("sound of {}: {e}", m.name)),
                Some(None) => _ = self.0.1.wait_timeout(slots, Duration::from_millis(200)).unwrap(),
                _ => {}
            }
        }
        Err("cancelled".into())
    }

    pub fn error(&self, m: &Media, how: Heard) -> Option<String> {
        self.0.0.lock().unwrap().get(&(m.path.clone(), how))?.got.as_ref()?.as_ref().err().cloned()
    }
}
