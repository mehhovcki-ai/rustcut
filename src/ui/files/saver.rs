use super::drafts::{Slot, Work, backup};
use crate::lock::Mutex;
use crate::model::fnv;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

enum Job {
    /// newest state of the project, written soon, at the latest after this long
    Keep(Work, Duration),
    /// write what is waiting now and say when it is done
    Flush(Sender<()>),
    /// nothing is worth keeping any more
    Forget,
}

pub type Written = (Work, Result<(), String>);

/// Writes projects in the background: into their own file, or into the autosave folder until it has one or can not be written.
/// One thread does all writes, so an old state never lands on top of a newer one.
pub struct Saver {
    tx: Sender<Job>,
    pub written: Receiver<Written>,
}

/// A project file and the number of what was in it when this window read or wrote it last.
#[derive(Clone, Default)]
pub struct Known(Arc<Mutex<Option<(PathBuf, u64)>>>);

impl Known {
    /// What is in the file now is ours. None: whatever is there may be written over.
    pub fn set(&self, path: Option<&Path>) {
        *self.0.lock().unwrap() = path.and_then(|p| Some((p.into(), content(p)?)));
    }
    /// Has somebody else written into this file?
    pub fn foreign(&self, path: &Path) -> bool {
        let known = self.0.lock().unwrap().clone();
        known.is_some_and(|(p, was)| p == path && content(path).is_some_and(|now| now != was))
    }
}
fn content(path: &Path) -> Option<u64> {
    std::fs::read(path).ok().map(|b| fnv(&b))
}

pub const CHANGED: &str = "This project was changed by somebody else";

/// writes come this long after the last change
const QUIET: Duration = Duration::from_secs(1);
const RETRY: Duration = Duration::from_secs(10);
const BACKUP: Duration = Duration::from_secs(600);

impl Saver {
    pub fn new(config: PathBuf, known: Known, wake: impl Fn() + Send + 'static) -> Saver {
        let (tx, jobs) = channel();
        let (done, written) = channel();
        std::thread::spawn(move || {
            let mut slot: Option<Slot> = None;
            let mut waiting: Option<(Work, Instant, Instant)> = None; // when to write, and the latest time for it
            let mut backed: Option<(PathBuf, Instant)> = None;
            loop {
                let job = match &waiting {
                    None => jobs.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    Some((_, due, _)) => jobs.recv_timeout(due.saturating_duration_since(Instant::now())),
                };
                let reply = match job {
                    Ok(Job::Keep(w, most)) => {
                        let now = Instant::now();
                        let latest = waiting.map_or(now + most, |w| w.2);
                        waiting = Some((w, latest.min(now + QUIET), latest));
                        continue;
                    }
                    Ok(Job::Forget) => {
                        waiting = None;
                        slot.take().map(Slot::remove);
                        continue;
                    }
                    Ok(Job::Flush(reply)) => Some(reply),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                if let Some((w, ..)) = waiting.take() {
                    let mut r = Ok(());
                    if let Some(path) = &w.path {
                        if known.foreign(path) {
                            r = Err(t!(CHANGED).into());
                        } else {
                            // it overwrites by itself, so the state from before has to stay reachable
                            let new = known.0.lock().unwrap().as_ref().is_none_or(|k| k.0 != *path);
                            if new || backed.as_ref().is_none_or(|(p, t)| p != path || t.elapsed() > BACKUP) {
                                backup(&config.join("backups"), path);
                                backed = Some((path.clone(), Instant::now()));
                            }
                            r = catch_unwind(AssertUnwindSafe(|| w.project.save(path)))
                                .unwrap_or_else(|_| Err(t!("rustcut hit a bug while saving").into()));
                            if r.is_ok() {
                                known.set(Some(path));
                            }
                        }
                    }
                    if w.path.is_some() && r.is_ok() {
                        slot.take().map(Slot::remove);
                    } else {
                        if slot.is_none() {
                            match Slot::new(&config.join("autosave")) {
                                Ok(s) => slot = Some(s),
                                Err(e) => r = r.and(Err(e)),
                            }
                        }
                        if let Some(s) = &slot {
                            let draft = catch_unwind(AssertUnwindSafe(|| s.write(&w)));
                            r = r.and(draft.unwrap_or_else(|_| Err(t!("rustcut hit a bug while saving").into())));
                        }
                    }
                    if r.is_err() {
                        let again = Instant::now() + RETRY;
                        waiting = Some((w.clone(), again, again));
                    }
                    let _ = done.send((w, r));
                    wake();
                }
                if let Some(reply) = reply {
                    let _ = reply.send(());
                }
            }
        });
        Saver { tx, written }
    }

    pub fn keep(&self, w: Work, most: Duration) {
        let _ = self.tx.send(Job::Keep(w, most));
    }
    pub fn forget(&self) {
        let _ = self.tx.send(Job::Forget);
    }
    /// blocks until everything given to `keep` or `forget` has happened
    pub fn flush(&self) {
        let (tx, rx) = channel();
        let _ = self.tx.send(Job::Flush(tx));
        let _ = rx.recv();
    }
}
