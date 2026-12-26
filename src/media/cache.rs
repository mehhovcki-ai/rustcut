use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub fn cache_dir() -> PathBuf {
    our_dir("LOCALAPPDATA", "Library/Caches", ("XDG_CACHE_HOME", ".cache"))
}

/// Where a system wants a program to keep things: Windows says it in a variable, a Mac has a fixed place in the home
/// folder, Linux has both.
pub fn our_dir(windows: &str, mac: &str, linux: (&str, &str)) -> PathBuf {
    let (told, usual) = if cfg!(windows) {
        (std::env::var_os(windows), linux.1)
    } else if cfg!(target_os = "macos") {
        (None, mac)
    } else {
        (std::env::var_os(linux.0), linux.1)
    };
    let base = told.map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(usual)));
    let dir = base.unwrap_or_else(std::env::temp_dir).join("rustcut");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn cached(dir: &Path) -> Vec<(SystemTime, u64, PathBuf)> {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    files
        .filter(|e| e.path().extension().is_some_and(|x| ["pcm", "proxy", "steady", "people", "heard", "part"].iter().any(|k| x == *k)))
        .filter_map(|e| e.metadata().ok().map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len(), e.path())))
        .collect()
}

pub fn cache_size() -> u64 {
    cached(&cache_dir()).iter().map(|f| f.1).sum()
}

/// Drop what was not used for longest until the cache is at most `max` bytes. Files that a rustcut window
/// has open are locked and stay, and so do those still being written.
pub fn clean_cache(max: u64) {
    clean(&cache_dir(), max);
}

pub(super) fn clean(dir: &Path, max: u64) {
    let mut files = cached(dir);
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (when, len, path) in files {
        if total <= max {
            break;
        }
        let writing = path.extension().is_some_and(|x| x == "part") && when.elapsed().unwrap_or_default() < Duration::from_secs(600);
        let free = || std::fs::File::open(&path).is_ok_and(|f| f.try_lock().is_ok());
        if !writing && free() && std::fs::remove_file(&path).is_ok() {
            let _ = std::fs::remove_file(path.with_extension("gain"));
            total -= len;
        }
    }
}

#[test]
fn cleaning_leaves_what_is_in_use() {
    let d = crate::media::tests::dir("cache");
    let old = SystemTime::now() - Duration::from_secs(5000);
    for (i, name) in ["a.pcm", "b.proxy", "c.pcm", "new.part", "old.part", "note.txt"].iter().enumerate() {
        std::fs::write(d.join(name), [0; 100]).unwrap();
        let f = std::fs::File::options().append(true).open(d.join(name)).unwrap();
        f.set_modified(if *name == "new.part" { SystemTime::now() } else { old + Duration::from_secs(i as u64) }).unwrap();
    }
    let left = || {
        let mut n: Vec<_> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        n.sort();
        n.join(" ")
    };
    let used = std::fs::File::open(d.join("a.pcm")).unwrap();
    used.try_lock_shared().unwrap();
    clean(&d, 400); // the oldest is in use, so the next one goes
    assert_eq!(left(), "a.pcm c.pcm new.part note.txt old.part");
    clean(&d, 0);
    assert_eq!(left(), "a.pcm new.part note.txt");
    used.unlock().unwrap(); // closing it is not enough while another test starts a process and that still holds a copy
    clean(&d, 0);
    assert_eq!(left(), "new.part note.txt");
    crate::media::tests::clear(&d);
}
