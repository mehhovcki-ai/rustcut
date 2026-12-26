//! Recording the screen and sounds, all at once and exactly together. Every picture is an ffmpeg with a file of its own
//! (film), every sound a WAV (audio/record). All of them begin at the same second on the clock of the system, `zero`.
mod film;
mod screens;
#[cfg(test)]
mod tests;
mod webcams;

pub use film::*;
pub use screens::*;
pub use webcams::*;

use crate::audio::{COMPUTER, Player, Recording, Tape, finished, free_names, listen, wall};
use crate::checkup::{Line, State as Good};
use crate::export::{Awake, Format, pixels, rate_args, working};
use crate::lock::Mutex;
use crate::media::{ffmpeg, input, open, probe};
pub use crate::model::Role;
use crate::model::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// what somebody wants to have recorded
pub struct Plan {
    pub dir: PathBuf,
    pub screen: Option<Screen>,
    pub webcam: Option<Webcam>,
    /// a microphone that is open
    pub mic: Option<Tape>,
    pub computer: bool,
    pub fps: u32,
    pub cursor: bool,
    pub countdown: Duration,
    /// ends it while another program is in front
    pub key: Option<Combo>,
}

/// how it goes, for the window
#[derive(Default, Clone)]
pub struct State {
    /// the end of the countdown, or since when it records
    pub until: Option<Instant>,
    pub since: Option<Instant>,
    /// it has ended and the files are being closed
    pub ending: bool,
    /// the last small pictures of all there are
    pub pictures: Vec<(Role, Arc<Vec<u8>>)>,
    /// size of all files so far, and what is free on the disk
    pub bytes: u64,
    pub free: Option<u64>,
    /// somebody else listens to this key
    pub deaf: bool,
    /// what stopped on the way while the rest goes on, and why
    pub trouble: Vec<(Role, String)>,
}

/// one file of a finished recording
#[derive(Clone, Debug)]
pub struct Part {
    pub role: Role,
    pub media: Media,
    /// the second of it at which the recording begins
    pub src: f64,
    pub side: Channel,
}

/// a finished recording
#[derive(Clone, Debug, Default)]
pub struct Taken {
    pub parts: Vec<Part>,
    pub secs: f64,
    /// what went wrong on the way, the rest is there
    pub trouble: Vec<String>,
}

/// A recording that goes on by itself, whatever the window does.
#[derive(Clone, Default)]
pub struct Session {
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
}

/// the files stop before the disk is full, so that they can be closed
const SPARE: u64 = 300 << 20;

impl Session {
    /// Goes on until somebody stops it. None when that was in the countdown. `news` is called when something changes.
    pub fn run(&self, plan: Plan, player: &Player, news: &dyn Fn()) -> Result<Option<Taken>, String> {
        let lenses = [(Role::Screen, plan.screen.clone().map(Lens::Screen)), (Role::Webcam, plan.webcam.clone().map(Lens::Webcam))];
        let shoots = lenses.into_iter().filter_map(|(r, l)| Some((r, shoot(l?, plan.fps, plan.cursor)))).collect();
        record(plan, shoots, player, &self.state, &self.stop, news)
    }
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }
    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }
}

/// What writes the pictures, the first one that works here. Finding out takes a second or more, once.
pub fn encoder() -> &'static str {
    static BEST: OnceLock<&str> = OnceLock::new();
    BEST.get_or_init(|| working(Format::H264).first().copied().unwrap_or("libx264"))
}

/// how a picture is recorded, in a quality that survives being edited
pub fn shoot(lens: Lens, fps: u32, cursor: bool) -> Shoot {
    let encoder = encoder();
    let mut encode = vec!["-c:v:0".to_string(), encoder.into()];
    encode.extend(rate_args(encoder, 70, None));
    if encoder == "libx264" {
        // it has to keep up while a game runs beside it
        encode.extend(["-preset", "superfast"].map(String::from));
    }
    Shoot { lens, fps, cursor, encode, pixels: pixels(encoder) }
}

type Sounds = Vec<(Role, Recording)>;
type Films = Vec<(Role, Film)>;

fn record(
    plan: Plan,
    shoots: Vec<(Role, Shoot)>,
    player: &Player,
    state: &Mutex<State>,
    stop: &AtomicBool,
    news: &dyn Fn(),
) -> Result<Option<Taken>, String> {
    let begin = Instant::now();
    state.lock().unwrap().until = Some(begin + plan.countdown);
    let mut key = plan.key.map(Listener::new);
    state.lock().unwrap().deaf = key.as_ref().is_some_and(|k| !k.works());
    let _awake = Awake::new(true);
    // The key that began it may still be held, and comes again and again then: only one after a rest counts.
    let mut last = begin;
    let mut pressed = || {
        let hit = key.as_mut().is_some_and(|k| k.pressed());
        let rest = last.elapsed();
        if hit {
            last = Instant::now();
        }
        hit && rest > Duration::from_millis(700) || stop.load(Relaxed)
    };

    let zero = wall();
    let paths = free_names(&plan.dir, Role::ALL.map(|r| (r.file(), r.ending())))?;
    let path = |role: Role| paths[Role::ALL.iter().position(|r| *r == role).unwrap()].clone();
    let mut sounds: Sounds = vec![];
    // whatever goes wrong from here on, nothing of it stays
    let forget = |sounds: Sounds, films: Films| {
        for (_, s) in sounds {
            let _ = s.stop(None).map(|f| std::fs::remove_file(f.path));
        }
        for (_, mut f) in films {
            f.end();
            let _ = std::fs::remove_file(&f.path);
        }
    };
    if let Some(tape) = &plan.mic {
        sounds.push((Role::Voice, tape.record_into(path(Role::Voice), Some(zero))?));
    }
    // it is closed at the end of this function
    let mut _computer = None;
    if plan.computer {
        let tape = Tape::default();
        let open = listen(COMPUTER, &tape, player).and_then(|o| Ok((o, tape.record_into(path(Role::Computer), Some(zero))?)));
        match open {
            Ok((open, rec)) => {
                _computer = Some(open);
                sounds.push((Role::Computer, rec));
            }
            Err(e) => {
                forget(sounds, vec![]);
                return Err(e);
            }
        }
    }
    // all at once, a camera can take seconds to wake up
    let off = AtomicBool::new(false);
    let started: Vec<_> = std::thread::scope(|s| {
        let start = |(role, shoot): &(Role, Shoot)| {
            let (role, shoot, path, off) = (*role, shoot.clone(), path(*role), &off);
            s.spawn(move || (role, shoot.film(&path, zero, &|| !off.load(Relaxed))))
        };
        let all: Vec<_> = shoots.iter().map(start).collect();
        while all.iter().any(|t| !t.is_finished()) {
            if pressed() {
                off.store(true, Relaxed);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        all.into_iter().filter_map(|t| t.join().ok()).collect()
    });
    let (mut films, mut why): (Films, Option<String>) = (vec![], None);
    for (role, f) in started {
        match f {
            Ok(f) => films.push((role, f)),
            Err(e) => why = Some(e),
        }
    }
    if off.load(Relaxed) || why.is_some() {
        forget(sounds, films);
        return why.filter(|_| !off.load(Relaxed)).map_or(Ok(None), Err);
    }
    // not before everything runs, however short the countdown is
    let show = |films: &Films, s: &mut State| s.pictures = films.iter().map(|(r, f)| (*r, f.picture())).collect();
    while begin.elapsed() < plan.countdown {
        if pressed() {
            forget(sounds, films);
            return Ok(None);
        }
        show(&films, &mut state.lock().unwrap());
        std::thread::sleep(Duration::from_millis(10));
    }
    {
        let mut s = state.lock().unwrap();
        (s.until, s.since) = (None, Some(Instant::now()));
    }
    news();
    // the last number of the countdown is still on the screen
    std::thread::sleep(Duration::from_millis(200));
    let from = wall();

    let size = |sounds: &Sounds, films: &Films| {
        let all = sounds.iter().map(|s| &s.1.path).chain(films.iter().map(|f| &f.1.path));
        all.filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum()
    };
    let mut trouble: Vec<String> = vec![];
    let mut looked: Option<Instant> = None;
    while !pressed() {
        std::thread::sleep(Duration::from_millis(20));
        let mut lost = |role: Role, e: String| {
            if !trouble.contains(&e) {
                state.lock().unwrap().trouble.push((role, e.clone()));
                news();
                trouble.push(e);
            }
        };
        // the others go on, half of it is better than nothing
        sounds.iter_mut().for_each(|(role, s)| s.trouble().into_iter().for_each(|e| lost(*role, e)));
        for (role, f) in films.iter().filter(|f| f.1.over()) {
            let e = match role {
                Role::Webcam => tf!("The picture of the webcam has stopped: {}", f.said()),
                _ => tf!("The picture of the screen has stopped: {}", f.said()),
            };
            lost(*role, e);
        }
        // a camera that falls out is no reason to lose the rest
        if !films.is_empty() && films.iter().all(|f| f.1.over()) {
            break;
        }
        if looked.is_none_or(|l| l.elapsed() > Duration::from_secs(1)) {
            looked = Some(Instant::now());
            let free = free_space(&plan.dir);
            let mut s = state.lock().unwrap();
            (s.bytes, s.free) = (size(&sounds, &films), free);
            drop(s);
            news();
            if free.is_some_and(|f| f < SPARE) {
                trouble.push(t!("The disk is nearly full, so the recording has ended.").into());
                break;
            }
        }
        show(&films, &mut state.lock().unwrap());
    }
    let to = wall();
    state.lock().unwrap().ending = true;
    news();
    // the last pictures and sounds are still on their way
    std::thread::sleep(Duration::from_millis(300));
    let mut parts = vec![];
    std::thread::scope(|s| films.iter_mut().for_each(|f| _ = s.spawn(|| f.1.end())));
    for (role, f) in films {
        let path = f.path.clone();
        drop(f);
        match finished(&path).and_then(|p| probe(&p)) {
            Ok(media) => parts.push(Part { role, media, src: from - zero, side: Channel::Both }),
            Err(e) => trouble.push(e),
        }
    }
    for (role, s) in sounds {
        match s.stop(None).and_then(|f| Ok((probe(&f.path)?, f))) {
            Ok((media, f)) => parts.push(Part { role, media, src: from - zero - f.first, side: f.side }),
            Err(e) => trouble.push(e),
        }
    }
    if parts.is_empty() {
        return Err(trouble.join(" "));
    }
    Ok(Some(Taken { parts, secs: to - from, trouble }))
}

/// Has a copy all that is in the file it was made from?
fn as_long(copy: &Path, from: &Path) -> bool {
    probe(copy).is_ok_and(|c| probe(from).is_ok_and(|f| c.dur + 0.2 >= f.dur && c.audio == f.audio))
}

/// What a crash left of one recording: the files with the same number. They get their names, and a picture gets what the end
/// of its file would have said. All of them begin at the same moment.
pub fn rescue(files: &[PathBuf]) -> Result<Taken, String> {
    let mut t = Taken::default();
    for path in files {
        let film = path.extension().is_some_and(|e| e == "mkv");
        if film {
            // without that nobody knows how long it is, and moving in it takes for ever
            let whole = path.with_extension("tmp");
            let mut c = ffmpeg();
            open(&mut c, path);
            let done = c.args(["-map", "0", "-c", "copy", "-f", "matroska"]).arg(input(&whole)).status().is_ok_and(|s| s.success());
            let done = done && as_long(&whole, path) && std::fs::rename(&whole, path).is_ok();
            if !done {
                let _ = std::fs::remove_file(&whole);
            }
        }
        match finished(path).and_then(|p| probe(&p)) {
            Ok(media) => {
                let name = media.name.clone();
                let role = Role::ALL.into_iter().find(|r| name.starts_with(r.file()));
                t.secs = t.secs.max(media.dur);
                t.parts.push(Part { role: role.unwrap_or(Role::Voice), media, src: 0.0, side: Channel::Both });
            }
            Err(e) => t.trouble.push(e),
        }
    }
    if t.parts.is_empty() { Err(t.trouble.join(" ")) } else { Ok(t) }
}

/// For "Check this computer": every way to get at the main screen, and the sound of the computer.
pub fn check(dir: &Path) -> Vec<Line> {
    let line = |what: &str, r: Result<String, String>| {
        let (state, result, said) = match r {
            Ok(result) => (Good::Good, result, String::new()),
            Err(said) => (Good::Bad, t!("Does not work").into(), said),
        };
        Line { what: what.into(), state, result, said }
    };
    let mut all = vec![];
    match screens() {
        Err(e) => all.push(Line { what: t!("The screen").into(), state: Good::NotHere, result: e, said: String::new() }),
        Ok(s) => {
            let shoot = shoot(Lens::Screen(s[0].clone()), 60, true);
            for (name, way) in shoot.ways() {
                let begin = Instant::now();
                let r = shoot.start(&way, &dir.join("screen.mkv"), wall(), &|| true).and_then(|mut f| {
                    let first = begin.elapsed().as_secs_f64();
                    std::thread::sleep(Duration::from_secs(1));
                    let count = f.pictures();
                    f.end();
                    let m = probe(&f.path)?;
                    let _ = std::fs::remove_file(&f.path);
                    // the small ones come five times a second, also when nothing moves
                    if count < 3 || m.dur < 0.8 {
                        return Err(tf!("{count} pictures in {:.1} s", m.dur));
                    }
                    Ok(tf!("Works, the first picture after {first:.1} s"))
                });
                all.push(line(&tf!("The screen, {}", t!(name)), r));
            }
        }
    }
    let tape = Tape::default();
    // without it the rest of rustcut works as well as ever
    let (state, result) = match listen(COMPUTER, &tape, &Player::new(Default::default())) {
        Ok(_) => (Good::Good, t!("Works").into()),
        Err(e) => (Good::NotHere, e),
    };
    all.push(Line { what: t!("The sound of the computer").into(), state, result, said: String::new() });
    all
}

/// bytes that are free where this folder is, or will be
pub fn free_space(dir: &Path) -> Option<u64> {
    let dir = dir.ancestors().find(|d| d.is_dir())?;
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetDiskFreeSpaceExW(dir: *const u16, free: *mut u64, all: *mut u64, empty: *mut u64) -> i32;
        }
        let name: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(dir.as_os_str()).chain([0]).collect();
        let mut free = 0;
        let ok = unsafe { GetDiskFreeSpaceExW(name.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
        (ok != 0).then_some(free)
    }
    #[cfg(not(windows))]
    {
        let out = std::process::Command::new("df").arg("-Pk").arg(dir).stderr(std::process::Stdio::null()).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        // from the back, the name of a disk can have spaces
        let words: Vec<&str> = text.lines().nth(1)?.split_whitespace().collect();
        let used = words.iter().position(|w| w.ends_with('%'))?;
        words.get(used.checked_sub(1)?)?.parse::<u64>().ok().map(|k| k * 1024)
    }
}
