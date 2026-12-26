use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

// Set once before any worker starts. Changing paths during a write would strand
// open files or make cleanup race the proxy reader in a different directory.
static CHOSEN: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
const PRIVATE: &str = "rustcut-cache";
const MARKER: &str = ".rustcut-cache";

fn direct(path: &Path) -> Option<fs::FileType> {
    let m = path.symlink_metadata().ok()?;
    // Also reject directory junctions, which can redirect a Windows cache
    // even when a file system does not report them as a symbolic link.
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if m.file_attributes() & REPARSE_POINT != 0 {
            return None;
        }
    }
    Some(m.file_type())
}

fn owned(dir: &Path) -> bool {
    direct(dir).is_some_and(|t| t.is_dir()) && direct(&dir.join(MARKER)).is_some_and(|t| t.is_file())
}

fn prepare(dir: &Path) -> io::Result<()> {
    // Never recreate a missing mount point or claim existing user files.
    match fs::create_dir(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && direct(dir).is_some_and(|t| t.is_dir()) => {}
        Err(e) => return Err(e),
    }
    if !owned(dir) {
        if fs::read_dir(dir)?.next().is_some() {
            return Err(io::Error::other("This folder contains other files. Choose another location."));
        }
        File::create_new(dir.join(MARKER))?;
    }
    // Creating an empty file can still succeed on a full disk.
    let probe = dir.join(format!(".write-test-{}", std::process::id()));
    let mut file = File::create_new(&probe)?;
    let result = file.write_all(b"1");
    drop(file);
    fs::remove_file(probe)?;
    result
}

pub fn chosen_cache(parent: &Path) -> Result<PathBuf, String> {
    if !parent.is_absolute() || parent.components().any(|c| c == Component::ParentDir) || parent.to_str().is_none() {
        return Err("Choose a full folder path that can be saved in settings".into());
    }
    // Never scan or clean the directory the user picked. It can contain camera originals.
    let dir = parent.join(PRIVATE);
    prepare(&dir).map_err(|e| format!("Cannot use {} for the cache. {e}", dir.display()))?;
    Ok(dir)
}

pub fn use_cache(parent: &Path) -> Result<(), String> {
    let dir = chosen_cache(parent)?;
    CHOSEN.set(dir).map_err(|_| "The cache location is already set".into())
}

pub fn cache_dir() -> PathBuf {
    if let Some(dir) = CHOSEN.get() {
        return dir.clone();
    }
    let base = if cfg!(windows) { std::env::var_os("LOCALAPPDATA") } else { std::env::var_os("XDG_CACHE_HOME") };
    let base = base.map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")));
    let dir = base.unwrap_or_else(std::env::temp_dir).join("rustcut");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn cached(dir: &Path) -> Vec<(SystemTime, u64, PathBuf)> {
    // A removable disk or the directory itself may have been replaced.
    // The original system cache is named "rustcut" and predates the marker.
    if dir.ends_with(PRIVATE) && !owned(dir) {
        return vec![];
    }
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    files
        .filter(|e| e.path().extension().is_some_and(|x| x == "pcm" || x == "proxy" || x == "steady" || x == "part"))
        .filter_map(|e| {
            e.metadata().ok().filter(|m| m.is_file()).map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len(), e.path()))
        })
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

#[test]
fn choosing_cache_never_cleans_the_parent() {
    let d = crate::media::tests::dir("chosen-cache");
    std::fs::write(d.join("keep.pcm"), "original").unwrap();
    let dir = chosen_cache(&d).unwrap();
    assert_eq!(dir, d.join("rustcut-cache"));
    assert!(owned(&dir));
    assert!(chosen_cache(&d.join("keep.pcm")).is_err());
    std::fs::write(dir.join("discard.proxy"), "cached").unwrap();
    assert_eq!(chosen_cache(&d).unwrap(), dir);
    clean(&dir, 0);
    assert!(!dir.join("discard.proxy").exists());
    assert!(owned(&dir));
    assert_eq!(std::fs::read(d.join("keep.pcm")).unwrap(), b"original");
    crate::media::tests::clear(&d);
}

#[test]
fn cache_refuses_an_offline_parent_and_unmarked_user_directories() {
    let d = crate::media::tests::dir("cache-refuse");
    let missing = d.join("offline");
    assert!(chosen_cache(&missing).unwrap_err().contains("offline"));
    assert!(!missing.exists());
    assert!(chosen_cache(Path::new("relative")).is_err());
    assert!(chosen_cache(&d.join("..")).is_err());
    let dir = d.join(PRIVATE);
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("project.part"), b"keep").unwrap();
    fs::write(dir.join("song.pcm"), b"original").unwrap();
    assert!(chosen_cache(&d).unwrap_err().contains("other files"));
    clean(&dir, 0);
    assert_eq!(fs::read(dir.join("song.pcm")).unwrap(), b"original");
    assert_eq!(fs::read(dir.join("project.part")).unwrap(), b"keep");
    assert!(!owned(&dir));
    crate::media::tests::clear(&d);
}

#[test]
fn cleanup_rechecks_ownership_after_the_folder_was_chosen() {
    let d = crate::media::tests::dir("cache-recheck");
    let parent = d.join("Klipy Łódź");
    fs::create_dir(&parent).unwrap();
    let dir = chosen_cache(&parent).unwrap();
    fs::remove_file(dir.join(MARKER)).unwrap();
    fs::write(dir.join("original.pcm"), b"keep").unwrap();
    clean(&dir, 0);
    assert_eq!(fs::read(dir.join("original.pcm")).unwrap(), b"keep");
    crate::media::tests::clear(&d);
}

#[cfg(unix)]
#[test]
fn cache_rejects_redirected_folder_and_marker() {
    use std::os::unix::fs::symlink;
    let d = crate::media::tests::dir("cache-link");
    let other = d.join("other");
    fs::create_dir(&other).unwrap();
    let dir = d.join(PRIVATE);
    symlink(&other, &dir).unwrap();
    assert!(chosen_cache(&d).is_err());
    assert!(fs::read_dir(&other).unwrap().next().is_none());
    fs::remove_file(&dir).unwrap();
    fs::create_dir(&dir).unwrap();
    fs::write(other.join("marker"), b"").unwrap();
    symlink(other.join("marker"), dir.join(MARKER)).unwrap();
    assert!(chosen_cache(&d).is_err());
    assert!(!owned(&dir));
    crate::media::tests::clear(&d);
}
