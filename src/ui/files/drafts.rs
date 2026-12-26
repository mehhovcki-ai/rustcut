use crate::model::{Project, fnv, replace_file};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// A project and the file it belongs to, None before it got a name.
#[derive(Clone, Serialize, Deserialize)]
pub struct Work {
    pub path: Option<PathBuf>,
    pub project: Arc<Project>,
}

/// One draft in the autosave folder. The lock next to it is held as long as its window lives, the system
/// lets go of it however the window ends. A draft whose lock is free was left behind by a crash.
pub struct Slot {
    file: PathBuf,
    _lock: File,
}

fn lock(path: &Path) -> std::io::Result<File> {
    // Windows refuses to lock a file that was opened for appending only
    let f = File::options().read(true).write(true).create(true).truncate(false).open(path)?;
    f.try_lock()?;
    Ok(f)
}

impl Slot {
    pub fn new(dir: &Path) -> Result<Slot, String> {
        std::fs::create_dir_all(dir).map_err(|e| tf!("could not write to {}: {e}", dir.display()))?;
        let name = |n: u32| dir.join(format!("{}-{n}", std::process::id()));
        // the number of a dead process can come back, never touch what it left
        let free = (0..1000).map(name).find(|p| !p.with_extension("json").exists() && !p.with_extension("lock").exists());
        let file = free.ok_or(t!("too many drafts"))?.with_extension("json");
        let _lock = lock(&file.with_extension("lock")).map_err(|e| tf!("could not write to {}: {e}", dir.display()))?;
        Ok(Slot { file, _lock })
    }
    pub fn write(&self, w: &Work) -> Result<(), String> {
        let w = Work { project: Arc::new(w.project.packed()), ..w.clone() };
        let text = serde_json::to_vec(&w).map_err(|e| e.to_string())?;
        replace_file(&self.file, &text).map_err(|e| tf!("could not write {}: {e}", self.file.display()))
    }
    pub fn remove(self) {
        let _ = std::fs::remove_file(&self.file);
        let _ = std::fs::remove_file(self.file.with_extension("lock"));
    }
}

/// A draft of a window that did not end well
pub struct Lost {
    pub slot: Slot,
    pub work: Work,
    pub age: Duration,
    /// its place in the list when that was made
    pub number: usize,
}

pub fn lost(dir: &Path) -> Vec<Lost> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let file = e.path();
        // locks of projects that nobody has open any more
        let old = || e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t.as_secs() > 86400);
        if file.extension().is_some_and(|x| x == "lock") && !file.with_extension("json").exists() && old() && lock(&file).is_ok() {
            let _ = std::fs::remove_file(&file);
        }
        if file.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let Ok(_lock) = lock(&file.with_extension("lock")) else { continue };
        let slot = Slot { file, _lock };
        let work = std::fs::read(&slot.file).ok().and_then(|b| serde_json::from_slice::<Work>(&b).ok());
        let Some(mut work) = work else { continue };
        if Arc::make_mut(&mut work.project).check().is_ok() {
            let age = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
            out.push(Lost { slot, work, age: age.unwrap_or_default(), number: 0 });
        }
    }
    out.sort_by_key(|l: &Lost| l.age);
    out.iter_mut().enumerate().for_each(|(i, l)| l.number = i);
    out
}

/// The file a path leads to, also when it is not there yet.
fn real(path: &Path) -> PathBuf {
    let dir = || path.parent().and_then(|d| d.canonicalize().ok()).unwrap_or_default().join(path.file_name().unwrap_or_default());
    path.canonicalize().unwrap_or_else(|_| dir())
}

/// Two numbers of a project file: ours, and the one that versions before 0.3.0 gave it.
fn hashes(path: &Path) -> [u64; 2] {
    use std::hash::{Hash, Hasher};
    let mut old = std::hash::DefaultHasher::new();
    let dir = path.parent().and_then(|d| d.canonicalize().ok()).unwrap_or_default();
    dir.join(path.file_name().unwrap_or_default()).hash(&mut old);
    [fnv(real(path).as_os_str().as_encoded_bytes()), old.finish()]
}

/// Projects save themselves, so two windows must not have the same one open. None when another one does, also one of an
/// older version.
pub fn claim(dir: &Path, project: &Path) -> Option<[File; 2]> {
    let _ = std::fs::create_dir_all(dir);
    let [a, b] = hashes(project).map(|h| lock(&dir.join(format!("open-{h:016x}.lock"))).ok());
    Some([a?, b?])
}

/// Keep a copy of a project file, and the last ten of them. A folder per project name, and the place of
/// the project in the file name, as two projects can have the same name.
pub fn backup(dir: &Path, project: &Path) {
    const KEEP: usize = 10;
    let Ok(now) = std::fs::read(project) else { return };
    let whole = project.file_stem().unwrap_or_default().to_string_lossy();
    // with our numbers behind it a long one would be too long for a file
    let cut = (0..=whole.len().min(120)).rev().find(|i| whole.is_char_boundary(*i)).unwrap_or(0);
    let name = whole[..cut].trim_end();
    let dir = dir.join(name);
    let _ = std::fs::create_dir_all(&dir);
    let mine = hashes(project).map(|h| format!("{name} {:08x} ", h as u32));
    let time = |p: &Path| p.file_stem()?.to_str()?.rsplit(' ').next()?.parse::<u128>().ok();
    let ours = |p: &Path| p.file_name().is_some_and(|n| mine.iter().any(|m| n.to_string_lossy().starts_with(m)));
    let all = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path());
    let mut old: Vec<(u128, PathBuf)> =
        all.filter(|p| p.extension().is_some_and(|x| x == "rustcut") && ours(p)).filter_map(|p| Some((time(&p)?, p))).collect();
    old.sort();
    if old.last().and_then(|p| std::fs::read(&p.1).ok()).is_some_and(|b| b == now) {
        return;
    }
    let ms = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis();
    // a clock that was wrong and is right again must not make the new one the oldest
    let ms = old.last().map_or(ms, |l| ms.max(l.0 + 1));
    if replace_file(&dir.join(format!("{}{ms:013}.rustcut", mine[0])), &now).is_ok() {
        for (_, p) in old.iter().rev().skip(KEEP - 1) {
            let _ = std::fs::remove_file(p);
        }
    }
}
