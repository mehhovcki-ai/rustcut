use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// files of the cache that are open right now and must stay
pub(super) static IN_USE: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

pub fn cache_dir() -> PathBuf {
    let base = if cfg!(windows) { std::env::var_os("LOCALAPPDATA") } else { std::env::var_os("XDG_CACHE_HOME") };
    let base = base.map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")));
    let dir = base.unwrap_or_else(std::env::temp_dir).join("rustcut");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// drop the oldest cached files once the cache is over `max` bytes
pub fn clean_cache(max: u64) {
    clean(&cache_dir(), max);
}

pub(super) fn clean(dir: &Path, max: u64) {
    let Ok(dir) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<_> = dir
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "pcm" || x == "proxy" || x == "part"))
        .filter_map(|e| e.metadata().ok().map(|m| (m.modified().ok(), m.len(), e.path())))
        .collect();
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (time, len, path) in files {
        let age = time.and_then(|t| t.elapsed().ok()).unwrap_or_default();
        let part = path.extension().is_some_and(|x| x == "part");
        // what a crash left behind. A young one may belong to another window that is still writing it.
        let left = part && age > Duration::from_secs(24 * 3600);
        if (total <= max && !left) || (part && age < Duration::from_secs(600)) {
            continue;
        }
        if IN_USE.lock().unwrap().as_ref().is_some_and(|used| used.contains(&path)) {
            continue;
        }
        // fails for a file that is still mapped on Windows, that one is in use anyway
        if std::fs::remove_file(path).is_ok() {
            total -= len;
        }
    }
}
