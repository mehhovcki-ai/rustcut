use std::path::PathBuf;
use std::time::{Duration, SystemTime};

pub fn cache_dir() -> PathBuf {
    let base = if cfg!(windows) { std::env::var_os("LOCALAPPDATA") } else { std::env::var_os("XDG_CACHE_HOME") };
    let base = base.map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")));
    let dir = base.unwrap_or_else(std::env::temp_dir).join("rustcut");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn cached() -> Vec<(SystemTime, u64, PathBuf)> {
    let files = std::fs::read_dir(cache_dir()).into_iter().flatten().flatten();
    files
        .filter(|e| e.path().extension().is_some_and(|x| x == "pcm" || x == "part"))
        .filter_map(|e| e.metadata().ok().map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len(), e.path())))
        .collect()
}

pub fn cache_size() -> u64 {
    cached().iter().map(|f| f.1).sum()
}

/// Drop what was not used for longest until the cache is at most `max` bytes. Files that a rustcut window
/// has open are locked and stay, and so do those still being written.
pub fn clean_cache(max: u64) {
    let mut files = cached();
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (when, len, path) in files {
        if total <= max {
            break;
        }
        let writing = path.extension().is_some_and(|x| x == "part") && when.elapsed().unwrap_or_default() < Duration::from_secs(600);
        let free = || std::fs::File::open(&path).is_ok_and(|f| f.try_lock().is_ok());
        if !writing && free() && std::fs::remove_file(&path).is_ok() {
            total -= len;
        }
    }
}
