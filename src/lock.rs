//! `Mutex` and `Condvar` as in the standard library, but a panic while somebody holds one does not end everybody who comes after:
//! the window catches panics and goes on, and it needs the same player, the same lists. So nothing may lie in here that is wrong
//! when it is half changed. Such a thing is taken out while it is worked on, as the `Renderer` in ui/lines.rs is.
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{LockResult, MutexGuard, PoisonError, WaitTimeoutResult};
use std::time::Duration;

#[derive(Default, Debug)]
pub struct Mutex<T: ?Sized>(std::sync::Mutex<T>);

impl<T> Mutex<T> {
    pub const fn new(t: T) -> Mutex<T> {
        Mutex(std::sync::Mutex::new(t))
    }
}
impl<T: ?Sized> Mutex<T> {
    /// Never an error. It looks like the one of the standard library, so that `lock().unwrap()` stays what everybody writes.
    pub fn lock(&self) -> LockResult<MutexGuard<'_, T>> {
        Ok(self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[derive(Default, Debug)]
pub struct Condvar(std::sync::Condvar);

impl Condvar {
    pub const fn new() -> Condvar {
        Condvar(std::sync::Condvar::new())
    }
    pub fn notify_all(&self) {
        self.0.notify_all();
    }
    pub fn wait_while<'a, T>(&self, g: MutexGuard<'a, T>, more: impl FnMut(&mut T) -> bool) -> LockResult<MutexGuard<'a, T>> {
        Ok(self.0.wait_while(g, more).unwrap_or_else(PoisonError::into_inner))
    }
    pub fn wait_timeout<'a, T>(&self, g: MutexGuard<'a, T>, most: Duration) -> LockResult<(MutexGuard<'a, T>, WaitTimeoutResult)> {
        Ok(self.0.wait_timeout(g, most).unwrap_or_else(PoisonError::into_inner))
    }
    pub fn wait_timeout_while<'a, T>(
        &self,
        g: MutexGuard<'a, T>,
        most: Duration,
        more: impl FnMut(&mut T) -> bool,
    ) -> LockResult<(MutexGuard<'a, T>, WaitTimeoutResult)> {
        Ok(self.0.wait_timeout_while(g, most, more).unwrap_or_else(PoisonError::into_inner))
    }
}

/// None when `job` panicked. For work that somebody waits for: he has to hear that nothing will come.
pub fn caught<T>(job: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(job)).ok()
}

#[test]
fn a_panic_does_not_lock_the_others_out() {
    let (m, news) = (Mutex::new(1), Condvar::new());
    let bad = caught(|| {
        let mut v = m.lock().unwrap();
        *v = 2;
        panic!("on purpose");
    });
    assert!(bad.is_none());
    assert_eq!(*m.lock().unwrap(), 2);
    let v = news.wait_timeout(m.lock().unwrap(), Duration::from_millis(1)).unwrap().0;
    let v = news.wait_while(v, |_| false).unwrap();
    assert_eq!(*news.wait_timeout_while(v, Duration::from_millis(1), |_| true).unwrap().0, 2);
}

/// One habit for all of them, also for whoever comes later.
#[test]
fn nobody_uses_the_other_locks() {
    let mut dirs = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
    if !dirs[0].exists() {
        return; // tests for Windows are built on another computer
    }
    while let Some(d) = dirs.pop() {
        for f in std::fs::read_dir(d).unwrap().map(|f| f.unwrap().path()) {
            if f.is_dir() {
                dirs.push(f);
            } else if f.extension().is_some_and(|e| e == "rs") && !f.ends_with("lock.rs") {
                let text = std::fs::read_to_string(&f).unwrap();
                let words = |s: &str| s.split(|c: char| !c.is_alphanumeric()).any(|w| ["Mutex", "Condvar", "RwLock"].contains(&w));
                let own = text.split("std::sync::").skip(1).any(|s| {
                    let end = if s.starts_with('{') { s.find('}') } else { s.find(|c: char| !c.is_alphanumeric()) };
                    words(&s[..end.unwrap_or(s.len())])
                });
                assert!(!own, "{}: take Mutex and Condvar from crate::lock", f.display());
            }
        }
    }
}
