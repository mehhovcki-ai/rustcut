use crate::model::{Project, VERSION, replace_file};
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
    pub trouble: Option<String>,
    /// what had to be left out of it
    pub told: Vec<String>,
}

/// Gives the draft in a file and what had to be left out of it, or the path of its project as far as it can be read, and why it can not be opened.
fn read(file: &Path) -> Result<(Work, Vec<String>), (Option<PathBuf>, String)> {
    let bytes = std::fs::read(file).map_err(|e| (None, e.to_string()))?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
    let path = v["path"].as_str().map(PathBuf::from);
    let newer = v["project"]["version"].as_u64().is_some_and(|n| n > VERSION as u64);
    let why = if newer { t!("this project was made with a newer rustcut") } else { t!("it is damaged") };
    let work = serde_json::from_slice::<Work>(&bytes).ok();
    let checked = |mut w: Work| Arc::make_mut(&mut w.project).check_and_tell().ok().map(|told| (w, told));
    work.and_then(checked).ok_or((path, why.into()))
}

#[cfg(test)]
impl Lost {
    pub fn slot_name(&self) -> PathBuf {
        self.slot.file.clone()
    }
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
        let (work, told, trouble) = match read(&slot.file) {
            Ok((w, told)) => (w, told, None),
            Err((path, why)) => (Work { path, project: Default::default() }, vec![], Some(why)),
        };
        let age = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
        out.push(Lost { slot, work, age: age.unwrap_or_default(), number: 0, trouble, told });
    }
    out.sort_by_key(|l: &Lost| l.age);
    out.iter_mut().enumerate().for_each(|(i, l)| l.number = i);
    out
}

fn hash(path: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let dir = path.parent().and_then(|d| d.canonicalize().ok()).unwrap_or_default();
    let mut h = std::hash::DefaultHasher::new();
    dir.join(path.file_name().unwrap_or_default()).hash(&mut h);
    h.finish()
}

/// Projects save themselves, so two windows must not have the same one open. None when another one does.
pub fn claim(dir: &Path, project: &Path) -> Option<File> {
    let _ = std::fs::create_dir_all(dir);
    lock(&dir.join(format!("open-{:016x}.lock", hash(project)))).ok()
}

/// Keep a copy of a project file, and the last ten of them. A folder per project name, and the place of
/// the project in the file name, as two projects can have the same name.
pub fn backup(dir: &Path, project: &Path) {
    const KEEP: usize = 10;
    let Ok(now) = std::fs::read(project) else { return };
    let name = project.file_stem().unwrap_or_default().to_string_lossy();
    let dir = dir.join(&*name);
    let _ = std::fs::create_dir_all(&dir);
    let mine = format!("{name} {:08x} ", hash(project) as u32);
    let mut old: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    old.retain(|p| p.extension().is_some_and(|x| x == "rustcut") && p.file_name().unwrap_or_default().to_string_lossy().starts_with(&mine));
    old.sort(); // the time in the name always has 13 digits
    if old.last().and_then(|p| std::fs::read(p).ok()).is_some_and(|b| b == now) {
        return;
    }
    let ms = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis();
    if replace_file(&dir.join(format!("{mine}{ms}.rustcut")), &now).is_ok() {
        for p in old.iter().rev().skip(KEEP - 1) {
            let _ = std::fs::remove_file(p);
        }
    }
}
