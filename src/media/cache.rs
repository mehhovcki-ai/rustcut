use std::path::PathBuf;

pub fn cache_dir() -> PathBuf {
    let base = if cfg!(windows) { std::env::var_os("LOCALAPPDATA") } else { std::env::var_os("XDG_CACHE_HOME") };
    let base = base.map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")));
    let dir = base.unwrap_or_else(std::env::temp_dir).join("rustcut");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// drop the oldest cached files once the cache is over `max` bytes
pub fn clean_cache(max: u64) {
    let Ok(dir) = std::fs::read_dir(cache_dir()) else { return };
    let mut files: Vec<_> = dir
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "pcm" || x == "part"))
        .filter_map(|e| e.metadata().ok().map(|m| (m.modified().ok(), m.len(), e.path())))
        .collect();
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (_, len, path) in files {
        if total <= max {
            break;
        }
        // fails for a file that is still mapped on Windows, that one is in use anyway
        if std::fs::remove_file(path).is_ok() {
            total -= len;
        }
    }
}
