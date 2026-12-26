use crate::audio::*;
use crate::model::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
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
        let got = self.start(p, m, Heard::by(c), &c.repairs);
        if !wait || got.is_some() {
            return got;
        }
        let key = (m.path.clone(), Heard::by(c));
        let slots = self.0.1.wait_while(self.0.0.lock().unwrap(), |s| s.get(&key).is_some_and(|s| s.got.is_none())).unwrap();
        slots.get(&key)?.got.as_ref()?.as_ref().ok().cloned()
    }

    /// The sound of a file as `how` says, `repairs` are those `how` was made with. `p` has the files of a timeline.
    pub(super) fn start(&self, p: &Project, m: &Media, how: Heard, repairs: &[Repair]) -> Option<Arc<Pcm>> {
        let key = (m.path.clone(), how);
        let mut slots = self.0.0.lock().unwrap();
        if let Some(s) = slots.get(&key) {
            return s.got.as_ref()?.as_ref().ok().cloned();
        }
        let n = slots.values().map(|s| s.n + 1).max().unwrap_or(0);
        slots.insert(key.clone(), Slot { n, got: None });
        drop(slots);
        let (bank, inside) = (self.clone(), p.inside(m));
        let channels = m.sounds.get(how.sound as usize).map_or(2, |s| s.channels);
        let channels = if how.wide || channels == 1 { channels } else { 2 };
        let repairs = repairs.to_vec();
        std::thread::spawn(move || {
            let r = match &inside {
                Some(q) => mixed(&bank, q, &key.0, how, channels, &repairs),
                None => decode(&key.0, how, channels, &repairs),
            };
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
            slots.insert(key, Slot { n, got: Some(r.map(Arc::new)) });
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

    /// Block until every sound the project uses is there. As long as somebody holds them they stay.
    pub fn wait_all(&self, p: &Project, stop: &AtomicBool) -> Result<Vec<Arc<Pcm>>, String> {
        let mut all = vec![];
        for t in p.tracks.iter().filter(|t| p.hears(t)) {
            for c in t.clips.iter().filter(|c| p.sounds(c)) {
                let Some(m) = p.media_of(c).filter(|m| m.audio) else { continue };
                let how = Heard::mixed(p, m, c);
                let key = (m.path.clone(), how);
                all.push(self.wait_for(&key, &m.name, stop, || self.start(p, m, how, &c.repairs))?);
            }
        }
        Ok(all)
    }

    fn wait_for(&self, key: &Key, name: &str, stop: &AtomicBool, mut start: impl FnMut() -> Option<Arc<Pcm>>) -> Result<Arc<Pcm>, String> {
        let mut slots = self.0.0.lock().unwrap();
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            match slots.get(key) {
                Some(Slot { got: Some(got), .. }) => return got.clone().map_err(|e| format!("sound of {name}: {e}")),
                Some(_) => slots = self.0.1.wait_timeout(slots, Duration::from_millis(200)).unwrap().0,
                None => {
                    // A newer mix of the same timeline can finish and evict this one before
                    // the waiter wakes up. An absent slot has no decoder left to notify us.
                    drop(slots);
                    if let Some(pcm) = start() {
                        return Ok(pcm);
                    }
                    slots = self.0.0.lock().unwrap();
                }
            }
        }
    }

    pub fn error(&self, m: &Media, how: Heard) -> Option<String> {
        self.0.0.lock().unwrap().get(&(m.path.clone(), how))?.got.as_ref()?.as_ref().err().cloned()
    }
}

#[test]
fn wait_for_a_compound_mix_restarts_an_evicted_slot_and_holds_the_result() {
    let dir = crate::media::tests::dir("wait-evicted-compound");
    let file = dir.join("mix.pcm");
    std::fs::write(&file, [1, 0, 2, 0]).unwrap();
    let bank = Bank::default();
    let key = (file.clone(), Heard::plain());
    let mut starts = 0;
    let pcm = bank
        .wait_for(&key, "nested", &AtomicBool::new(false), || {
            starts += 1;
            assert!(starts <= 2);
            let got = Some(Ok(Arc::new(Pcm::load(&file, 2).unwrap())));
            let mut slots = bank.0.0.lock().unwrap();
            slots.insert(key.clone(), Slot { n: starts, got });
            if starts == 1 {
                // Complete and evict it before the waiter reacquires the lock.
                slots.remove(&key);
            }
            None
        })
        .unwrap();
    assert_eq!(starts, 2);
    assert_eq!(pcm.samples().len(), 1);
    assert_eq!(Arc::strong_count(&pcm), 2);
    drop((pcm, bank));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn wait_for_a_compound_mix_returns_failure_and_cancellation_without_restarting() {
    let bank = Bank::default();
    let key = (PathBuf::from("compound"), Heard::plain());
    let stop = AtomicBool::new(false);
    let result = bank.wait_for(&key, "nested", &stop, || {
        assert!(bank.0.0.lock().unwrap().insert(key.clone(), Slot { n: 1, got: Some(Err("decode failed".into())) }).is_none());
        None
    });
    assert_eq!(result.err().as_deref(), Some("sound of nested: decode failed"));
    bank.0.0.lock().unwrap().clear();
    let result = bank.wait_for(&key, "nested", &stop, || {
        assert!(!stop.swap(true, Ordering::Relaxed));
        None
    });
    assert_eq!(result.err().as_deref(), Some("cancelled"));
    assert!(bank.wait_for(&key, "nested", &stop, || panic!("already cancelled")).is_err());
}
