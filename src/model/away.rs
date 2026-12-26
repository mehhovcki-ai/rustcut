//! Files on other computers. A project may name them, but nobody goes there before the person has said yes to that computer.
//! Until then their paths begin with a character that no system takes, so whoever tries to open one only gets an error.
use crate::lock::Mutex;
use crate::model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

const HELD: char = '\0';
static ALLOWED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

#[derive(PartialEq, Debug)]
enum Where {
    Here,
    /// the name of the computer
    There(String),
    /// a device, or written so that nobody can say whose it is
    Odd,
}

// stays English
/// Where a path leads on Windows. `strict`: two slashes at the start are another computer, elsewhere they are a folder.
fn lies(path: &str, strict: bool) -> Where {
    let slash = |c: char| c == '\\' || c == '/';
    let after =
        |s: &str, word: &str| s.get(..word.len()).is_some_and(|w| w.eq_ignore_ascii_case(word)).then(|| s[word.len()..].to_string());
    let host = |s: &str| match s.trim_start_matches(slash).split(slash).next().unwrap_or("").to_lowercase() {
        h if h.is_empty() || h.contains(HELD) => Where::Odd,
        h => Where::There(h),
    };
    let path = path.trim_start();
    let path = &after(path, "file:").map_or(path.to_string(), |rest| match rest.trim_start_matches(slash) {
        local if local.get(1..2) == Some(":") => local.into(),
        _ => rest,
    });
    let plain = path.replace('/', "\\");
    if plain.starts_with(r"\??\") || plain.starts_with(r"\\?\") || plain.starts_with(r"\\.\") {
        let rest = &plain[4..];
        return match after(rest, "UNC\\") {
            Some(share) => host(&share),
            None if rest.get(1..3) == Some(":\\") && rest.starts_with(|c: char| c.is_ascii_alphabetic()) => Where::Here,
            None if plain.starts_with(r"\\?\") && after(rest, "Volume{").is_some() => Where::Here,
            None => Where::Odd,
        };
    }
    let far = plain.starts_with(r"\\") && (strict || !path.starts_with("//"));
    if far { host(&plain) } else { Where::Here }
}

fn place(path: &Path) -> Where {
    lies(&shown(path).to_string_lossy(), cfg!(windows))
}

/// The computer this file lies on, when that is another one.
pub fn computer(path: &Path) -> Option<String> {
    match place(path) {
        Where::There(host) => Some(host),
        _ => None,
    }
}

/// From now on files on this computer are opened like others.
pub fn allow(computer: &str) {
    ALLOWED.lock().unwrap().insert(computer.to_lowercase());
}

/// Is this one that nobody may open yet?
pub fn held(path: &Path) -> bool {
    path.to_string_lossy().starts_with(HELD)
}

/// The path as it stands in the project file.
pub fn shown(path: &Path) -> PathBuf {
    path.to_str().filter(|p| p.starts_with(HELD)).map_or(path.into(), |p| p.trim_start_matches(HELD).into())
}

/// Which of these files are not there. A computer that sleeps can take a minute to say so, whoever is not done after `wait` counts as there.
pub fn gone(paths: Vec<PathBuf>, wait: Duration) -> BTreeSet<PathBuf> {
    gone_by(paths, wait, |p| p.exists())
}
fn gone_by(paths: Vec<PathBuf>, wait: Duration, exists: fn(&Path) -> bool) -> BTreeSet<PathBuf> {
    each(paths, wait, exists).into_iter().filter(|f| !f.1).map(|f| f.0).collect()
}
/// Ask about every file. Those that did not answer after `wait` are left out.
pub fn each<T: Send + 'static>(paths: Vec<PathBuf>, wait: Duration, ask: fn(&Path) -> T) -> BTreeMap<PathBuf, T> {
    let mut places: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for p in paths {
        places.entry(p.components().take(3).collect()).or_default().push(p);
    }
    let (tx, rx) = channel();
    for all in places.into_values() {
        let tx = tx.clone();
        std::thread::spawn(move || all.into_iter().try_for_each(|p| tx.send((p.clone(), ask(&p)))));
    }
    drop(tx);
    let end = Instant::now() + wait;
    std::iter::from_fn(|| rx.recv_timeout(end.saturating_duration_since(Instant::now())).ok()).collect()
}
/// how long a window may stand still for that
pub const PATIENCE: Duration = Duration::from_millis(1500);

impl Project {
    /// Take the files of other computers out of reach, and let go of those that are allowed.
    pub fn hold(&mut self) {
        for m in self.media.iter_mut().filter(|m| !m.is_line()) {
            let path = shown(&m.path);
            let free = match place(&path) {
                Where::Here => true,
                Where::There(host) => ALLOWED.lock().unwrap().contains(&host),
                Where::Odd => false,
            };
            m.path = if free { path } else { format!("{HELD}{}", path.to_string_lossy()).into() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_a_path_leads() {
        let there = |h: &str| Where::There(h.into());
        for far in [
            r"\\NAS\films\a.mp4",
            "//nas/films/a.mp4",
            r"\/nas\films\a.mp4",
            r"/\nas/films/a.mp4",
            r"\\?\UNC\nas\films\a.mp4",
            r"\\?\unc\nas\films\a.mp4",
            r"\\.\UNC\nas\films\a.mp4",
            r"\??\UNC\nas\films\a.mp4",
            "//?/UNC/nas/films/a.mp4",
            "file://nas/films/a.mp4",
            "FILE:////nas/films/a.mp4",
            r"file:\\nas\films\a.mp4",
            r" \\nas\films\a.mp4",
        ] {
            assert_eq!(lies(far, true), there("nas"), "{far}");
        }
        for here in [
            r"C:\films\a.mp4",
            r"\\?\C:\films\a.mp4",
            "/home/a.mp4",
            r"\films\a.mp4",
            "a.mp4",
            "",
            "file:///C:/a.mp4",
            r"\\?\Volume{1}\a.mp4",
        ] {
            assert_eq!(lies(here, true), Where::Here, "{here}");
        }
        for odd in [r"\\.\pipe\a", r"\\?\GLOBALROOT\Device\Mup\nas\a.mp4", r"\\.\PhysicalDrive0", r"\\", r"\??\GLOBALROOT\x"] {
            assert_eq!(lies(odd, true), Where::Odd, "{odd}");
        }
        assert_eq!((lies("//mnt/a.mp4", false), lies(r"\\nas\a.mp4", false)), (Where::Here, there("nas")));
    }

    #[test]
    fn a_computer_that_sleeps_holds_nobody_up() {
        let start = Instant::now();
        let asleep = |p: &Path| {
            if p.starts_with("/net/nas") {
                std::thread::sleep(Duration::from_secs(5));
            }
            p.ends_with("here.mp4")
        };
        let all = ["/net/nas/a.mp4", "/net/nas/b.mp4", "/films/here.mp4", "/films/gone.mp4"].map(PathBuf::from).to_vec();
        assert_eq!(gone_by(all, Duration::from_millis(300), asleep), ["/films/gone.mp4".into()].into());
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn a_file_on_another_computer_waits_for_a_yes() {
        let d = crate::media::tests::dir("away");
        let file = d.join("p.rustcut");
        let of = |path: &str| Media { path: path.into(), dur: 1.0, ..Default::default() };
        let (far, other) = (r"\\Away-One\films\a.mp4", r"\\away-two\films\b.mp4");
        let mut p = Project { media: vec![of(far), of(other), of("/films/c.mp4")], next_id: 9, ..Default::default() };
        p.media.iter_mut().zip(1..).for_each(|(m, id)| m.id = id);
        p.save(&file).unwrap();

        let written = |p: &Project| p.packed().media.iter().map(|m| m.path.to_string_lossy().into_owned()).collect::<Vec<_>>();
        let holds = |p: &Project| p.media.iter().map(|m| held(&m.path)).collect::<Vec<_>>();
        let mut p = Project::load(&file).unwrap();
        assert_eq!(holds(&p), [true, true, false]);
        let e = std::fs::metadata(&p.media[0].path).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput, "no system was asked");
        assert!(crate::media::probe(&p.media[0].path).is_err() && crate::media::thumbs(&p.media[0]).is_none());
        assert_eq!(computer(&p.media[0].path).as_deref(), Some("away-one"));

        assert_eq!(written(&p), [far, other, "/films/c.mp4"], "the file keeps what was in it");
        p.save(&file).unwrap();
        assert_eq!(holds(&Project::load(&file).unwrap()), [true, true, false]);
        allow("AWAY-ONE");
        p.hold();
        assert_eq!((holds(&p), p.media[0].path.clone()), (vec![false, true, false], far.into()));
        assert_eq!(holds(&Project::load(&file).unwrap()), [false, true, false]);
        crate::media::tests::clear(&d);
    }
}
