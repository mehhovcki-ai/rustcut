//! Finds the people in a video, picture by picture in the background, so that "No background" knows what to leave.
//! What was found belongs to the file and stays in the cache. So a clip can be cut, moved, sped up or used again, and only
//! pictures that nobody has looked at yet are looked at. The part at the playhead comes first and is shown as soon as it is there.
use crate::fetch::PEOPLE;
use crate::media::*;
use crate::model::*;
use net::Net;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

mod net;
#[cfg(test)]
pub mod tests;

/// begins every file, change it when anything about them changes
const MAGIC: u64 = u64::from_le_bytes(*b"rcpeopl1");
/// So many places are looked at in a picture, that is 768 x 432. With a quarter of it loose hair was lost.
const PLACES: f64 = 768.0 * 432.0;
/// The first look at a shot is not as sure as later ones, so it looks at the picture before it begins this often
const LOOKS: usize = 4;
/// and when it begins in the middle of a shot, it begins so many pictures earlier.
const EARLIER: usize = 8;
/// Going on over pictures that are known already is quicker than to begin somewhere else, up to this many.
const AHEAD: usize = 24;
/// Less than this part of a picture is nobody, but something that looks a little like somebody
const SOMEBODY: f32 = 0.003;

/// where a picture is in the file, `len` 0 for one that nobody has looked at
#[derive(Clone, Copy, Default)]
struct Place {
    from: u64,
    len: u32,
    /// which part of the picture is people
    much: f32,
}

struct Film {
    spec: Spec,
    file: Option<File>,
    end: u64,
    at: Vec<Place>,
    /// how many pictures there are, known once somebody came to the end
    count: usize,
    /// the last one that was asked for
    shown: Option<(usize, Arc<People>)>,
    stopped: bool,
    failed: Option<String>,
    /// what is known from earlier is still being read
    opening: bool,
}

/// These pictures of a file are wanted, from `now` on first.
#[derive(Clone, PartialEq)]
struct Wish {
    path: PathBuf,
    part: (usize, usize),
    now: Option<usize>,
}

struct Shop {
    films: Option<HashMap<PathBuf, Film>>,
    /// what somebody waits for goes first, then the open project
    waiting: Vec<Wish>,
    wishes: Vec<Wish>,
    running: bool,
    leaving: bool,
    /// the file with the model is not what it should be
    broken: bool,
}
static SHOP: Mutex<Shop> = Mutex::new(Shop { films: None, waiting: vec![], wishes: vec![], running: false, leaving: false, broken: false });
/// whenever a picture is there, or none will come any more
static NEWS: Condvar = Condvar::new();

fn shop() -> MutexGuard<'static, Shop> {
    SHOP.lock().unwrap_or_else(|e| e.into_inner())
}

pub enum Seen {
    Here(Arc<People>),
    /// it was not looked at yet, or can not be
    NotYet,
    /// in none of the pictures of this part so far
    Nobody,
}

/// How far looking at a part of a file is.
#[derive(Clone, PartialEq, Debug)]
pub struct Going {
    pub done: usize,
    pub all: usize,
    pub nobody: bool,
    pub stopped: bool,
    pub failed: Option<String>,
}

impl Film {
    fn new(m: &Media) -> Film {
        // both sides are multiples of 16, that bends the picture by less than one sees
        // tests are built without what makes it quick
        let places = if cfg!(test) && std::env::var_os("RUSTCUT_PEOPLE").is_none() { 160.0 * 96.0 } else { PLACES };
        let k = (places / (m.w.max(1) as f64 * m.h.max(1) as f64)).sqrt().min(1.0);
        let side = |x: u32| ((x as f64 * k / 16.0).round() as u32 * 16).clamp(32, 2048);
        let spec = Spec {
            path: m.path.clone(),
            src_in: 0.0,
            speed: 1.0,
            fps: if m.still { Fps { num: 1, den: 1 } } else { Fps::nearest(m.fps) },
            reverse: None,
            hold: m.still,
            still: m.still,
            w: side(m.w),
            h: side(m.h),
            alpha: false,
            hdr: m.hdr,
            matrix: m.matrix.clone(),
            vcodec: m.vcodec.clone(),
            dur: m.dur,
        };
        let count = if m.still { 1 } else { usize::MAX };
        Film { spec, file: None, end: 0, at: vec![], count, shown: None, stopped: false, failed: None, opening: true }
    }

    /// Take what is there from an earlier time.
    fn open(&mut self) -> std::io::Result<()> {
        use std::hash::{Hash, Hasher};
        let meta = std::fs::metadata(&self.spec.path)?;
        let mut h = std::hash::DefaultHasher::new();
        (MAGIC, format!("{:?}", self.spec), meta.len(), meta.modified().ok()).hash(&mut h);
        let begin = |name: String| -> std::io::Result<Option<File>> {
            let f = File::options().read(true).write(true).create(true).truncate(false).open(cache_dir().join(name))?;
            Ok(f.try_lock().is_ok().then_some(f))
        };
        // another window that looks at the same video writes into its own
        let name = format!("{:016x}", h.finish());
        let mut file = begin(format!("{name}.people"))?;
        if file.is_none() {
            file = begin(format!("{name}-{}.people", std::process::id()))?;
        }
        let mut file = file.ok_or(std::io::ErrorKind::ResourceBusy)?;
        // the cache drops what was not used for the longest time
        let _ = file.set_modified(SystemTime::now());
        let all = file.metadata()?.len();
        let mut r = BufReader::new(&file);
        let mut head = [0; 12];
        let good = r.read_exact(&mut head[..8]).is_ok() && head[..8] == MAGIC.to_le_bytes();
        let most = self.spec.w * self.spec.h * 4;
        self.end = 8;
        while good && r.read_exact(&mut head).is_ok() {
            let [k, len] = [0, 4].map(|i| u32::from_le_bytes(head[i..i + 4].try_into().unwrap()));
            let much = f32::from_le_bytes(head[8..].try_into().unwrap());
            // rustcut was ended while it wrote the last one
            if len == 0 || len > most || k > 1 << 26 || self.end + 12 + len as u64 > all {
                break;
            }
            self.put(k as usize, Place { from: self.end + 12, len, much });
            self.end += 12 + len as u64;
            r.seek_relative(len as i64)?;
        }
        drop(r);
        if !good {
            file.set_len(0)?;
            file.seek(SeekFrom::Start(0))?;
            file.write_all(&MAGIC.to_le_bytes())?;
        }
        self.file = Some(file);
        Ok(())
    }

    fn put(&mut self, k: usize, p: Place) {
        if self.at.len() <= k {
            self.at.resize(k + 1, Place::default());
        }
        self.at[k] = p;
    }

    fn add(&mut self, k: usize, data: &[u8], much: f32) -> std::io::Result<()> {
        let file = self.file.as_mut().ok_or(std::io::ErrorKind::NotFound)?;
        file.seek(SeekFrom::Start(self.end))?;
        let head = [(k as u32).to_le_bytes(), (data.len() as u32).to_le_bytes(), much.to_le_bytes()].concat();
        file.write_all(&[&head, data].concat())?;
        let from = self.end + 12;
        self.end = from + data.len() as u64;
        self.put(k, Place { from, len: data.len() as u32, much });
        Ok(())
    }

    fn known(&self, k: usize) -> bool {
        self.at.get(k).is_some_and(|p| p.len > 0)
    }
    /// The picture that is up at a moment. It counts one millisecond early, as in `Spec`.
    fn index(&self, secs: f64) -> usize {
        (((secs + 0.001) * self.spec.fps.f64()).max(0.0) as usize).min(self.count.max(1) - 1)
    }
    fn part(&self, (from, to): (usize, usize)) -> RangeInclusive<usize> {
        let last = self.count.max(1) - 1;
        from.min(last)..=to.min(last)
    }
    fn missing(&self, part: (usize, usize)) -> bool {
        self.part(part).any(|k| !self.known(k))
    }
    fn nobody(&self, part: (usize, usize)) -> bool {
        !self.part(part).any(|k| self.at.get(k).is_some_and(|p| p.much >= SOMEBODY))
    }

    fn lines(&mut self, k: usize) -> Option<Arc<People>> {
        if let Some((_, l)) = self.shown.as_ref().filter(|s| s.0 == k) {
            return Some(l.clone());
        }
        let p = *self.at.get(k).filter(|p| p.len > 0)?;
        let mut data = vec![0; p.len as usize];
        let file = self.file.as_mut()?;
        file.seek(SeekFrom::Start(p.from)).and_then(|_| file.read_exact(&mut data)).ok()?;
        let at = unpacked(&data, (self.spec.w * self.spec.h) as usize)?;
        let lines = Arc::new(People { w: self.spec.w, h: self.spec.h, at });
        self.shown = Some((k, lines.clone()));
        Some(lines)
    }
}

impl Shop {
    fn film(&mut self, m: &Media) -> &mut Film {
        self.films.get_or_insert_default().entry(m.path.clone()).or_insert_with(|| {
            let mut new = Film::new(m);
            // for an hour of video that is a file of gigabytes to go through
            std::thread::spawn(move || {
                new.failed = new.open().err().map(|e| plain(&e));
                new.opening = false;
                let mut s = shop();
                if let Some(old) = s.films.as_mut().and_then(|f| f.get_mut(&new.spec.path)).filter(|f| f.opening) {
                    new.stopped = old.stopped;
                    *old = new;
                }
                if here() {
                    s.begin();
                }
                NEWS.notify_all();
            });
            Film::new(m)
        })
    }
    /// The picture to look at next.
    fn next(&self) -> Option<(PathBuf, usize)> {
        if self.leaving || self.broken {
            return None;
        }
        let waiting = self.waiting.iter().map(|w| (w, true));
        let (here, later): (Vec<_>, Vec<_>) = self.wishes.iter().map(|w| (w, false)).partition(|w| w.0.now.is_some());
        waiting.chain(here).chain(later).find_map(|(w, must)| {
            let f = self.films.as_ref()?.get(&w.path).filter(|f| f.failed.is_none() && !f.opening && (must || !f.stopped))?;
            let part = f.part(w.part);
            let now = w.now.unwrap_or(0).clamp(*part.start(), *part.end());
            (now..=*part.end()).chain(*part.start()..now).find(|k| !f.known(*k)).map(|k| (w.path.clone(), k))
        })
    }
    /// Have somebody look when there is something to look at.
    fn begin(&mut self) {
        if !self.running && self.next().is_some() {
            self.running = true;
            std::thread::spawn(|| {
                let r = std::panic::catch_unwind(work);
                let mut s = shop();
                s.running = false;
                // nobody may wait for something that never comes
                s.broken |= r.is_err();
                NEWS.notify_all();
            });
        }
    }
}

/// Is what it takes to find people on this computer?
pub fn people_ready() -> bool {
    here() && !shop().broken
}
fn here() -> bool {
    cfg!(test) || PEOPLE.path().is_some()
}

/// Stay until it is known what was found in this file earlier.
pub fn people_open(m: &Media) {
    let mut s = shop();
    while s.film(m).opening {
        s = NEWS.wait_timeout(s, Duration::from_millis(300)).unwrap_or_else(|e| e.into_inner()).0;
    }
}

/// Stay until all of a part was looked at. `on` hears how many pictures are done and says whether to go on.
pub fn people_finish(m: &Media, part: (f64, f64), on: impl Fn(usize) -> bool) {
    people_open(m);
    let ready = people_ready();
    let mut s = shop();
    let f = s.film(m);
    let part = (f.index(part.0), f.index(part.1));
    if !f.missing(part) || !ready {
        return;
    }
    let wish = Wish { path: m.path.clone(), part, now: None };
    s.waiting.push(wish.clone());
    loop {
        s.begin();
        let f = s.film(m);
        let done = f.part(part).filter(|k| f.known(*k)).count();
        if f.failed.is_some() || !f.missing(part) || s.broken || s.leaving || !here() || !on(done) {
            break;
        }
        s = NEWS.wait_timeout(s, Duration::from_millis(300)).unwrap_or_else(|e| e.into_inner()).0;
    }
    if let Some(i) = s.waiting.iter().position(|w| *w == wish) {
        s.waiting.remove(i);
    }
}

/// Who is in the picture of a file `secs` into it, as far as it was looked at. `part` is what of the file is used, in seconds.
pub fn people_at(m: &Media, secs: f64, part: (f64, f64)) -> Seen {
    let mut s = shop();
    let f = s.film(m);
    let (k, part) = (f.index(secs), (f.index(part.0), f.index(part.1)));
    match () {
        _ if !f.known(k) => Seen::NotYet,
        _ if f.nobody(part) => Seen::Nobody,
        _ => f.lines(k).map_or(Seen::NotYet, Seen::Here),
    }
}

/// What the open project needs, once for each picture of the window: a file, the part of it that is used in seconds, and which
/// moment of that is at the playhead. What is no longer in here is not looked at any more.
pub fn people_wanted(all: &[(&Media, (f64, f64), Option<f64>)]) {
    let ready = !all.is_empty() && people_ready();
    let mut s = shop();
    let wish = |(m, part, now): &(&Media, (f64, f64), Option<f64>)| {
        let f = s.film(m);
        Wish { path: m.path.clone(), part: (f.index(part.0), f.index(part.1)), now: now.map(|n| f.index(n)) }
    };
    s.wishes = all.iter().map(wish).collect();
    if ready {
        s.begin();
    }
}

pub fn people_going(m: &Media, part: (f64, f64)) -> Going {
    let mut s = shop();
    let broken = s.broken.then(|| t!("The part of rustcut that finds people does not work here").to_string());
    let f = s.film(m);
    let part = (f.index(part.0), f.index(part.1));
    let all = f.part(part).count();
    let done = f.part(part).filter(|k| f.known(*k)).count();
    Going { done, all, nobody: done == all && f.nobody(part), stopped: f.stopped, failed: broken.or(f.failed.clone()) }
}

pub(super) fn forget_films() {
    shop().films.iter_mut().for_each(|f| f.retain(|_, f| f.failed.is_none()));
}

/// Stop looking at this file, or go on. An export that waits for it goes on in any case.
pub fn people_stop(m: &Media, stop: bool) {
    shop().film(m).stopped = stop;
}

/// rustcut is closed. When this is over no ffmpeg of ours runs any more, an update may be replacing it.
pub fn people_leave() {
    let mut s = shop();
    s.leaving = true;
    while s.running {
        let (next, late) = NEWS.wait_timeout(s, Duration::from_secs(3)).unwrap_or_else(|e| e.into_inner());
        s = next;
        if late.timed_out() {
            return;
        }
    }
}

fn work() {
    let mut net = None;
    while let Some((path, first)) = { shop().next() } {
        if net.is_none() {
            // somebody has just deleted it, the button to fetch it comes back
            let Some(file) = model() else { return };
            // Half of what the system counts are the real cores, and somebody goes on editing meanwhile
            let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 12));
            net = Net::new(&file, threads);
        }
        let Some(net) = &mut net else {
            shop().broken = true;
            return;
        };
        if let Err(e) = look(net, &path, first)
            && let Some(f) = shop().films.as_mut().and_then(|f| f.get_mut(&path))
        {
            f.failed = Some(e);
        }
        NEWS.notify_all();
    }
}
#[cfg(not(test))]
fn model() -> Option<Vec<u8>> {
    std::fs::read(PEOPLE.path()?).ok()
}
#[cfg(test)]
use tests::model;

/// Look at picture `first` of a file and at those behind it, as long as they are what is wanted next.
fn look(net: &mut Net, path: &Path, first: usize) -> Result<(), String> {
    let Some(spec) = shop().films.as_ref().and_then(|f| Some(f.get(path)?.spec.clone())) else { return Ok(()) };
    let (w, h) = (spec.w as usize, spec.h as usize);
    let begin = first.saturating_sub(EARLIER);
    // without these flags greys are up to three steps darker, and the lines go by how bright a pixel is
    let mut c = spec.filtered(ffmpeg(), begin as i64, false, None, ":flags=bicubic+accurate_rnd+full_chroma_int,format=rgb24");
    c.args(["-f", "rawvideo", "pipe:1"]);
    let mut child = gentle(c).stdout(Stdio::piped()).spawn().map_err(|e| no_start("ffmpeg", e))?;
    let mut pipe = BufReader::with_capacity(1 << 20, child.stdout.take().unwrap());
    let mut before = None;
    let mut done = Ok(());
    for k in begin.. {
        let mut rgb = vec![0u8; w * h * 3];
        if pipe.read_exact(&mut rgb).is_err() {
            let whole = child.wait().is_ok_and(|s| s.success());
            done = match () {
                _ if k == 0 => Err(t!("there are no pictures in it that can be read").into()),
                _ if !whole && k > begin => Err(t!("it could not be read to its end").into()),
                _ => Ok(()),
            };
            if done.is_ok()
                && let Some(f) = shop().films.as_mut().and_then(|f| f.get_mut(path))
            {
                f.count = f.count.min(k);
            }
            break;
        }
        let small = Small::new(&rgb, w, h);
        if before.as_ref().is_none_or(|b| small.another_shot(b)) {
            net.forget();
            (0..LOOKS).for_each(|_| _ = net.look(w, h, &rgb));
        }
        before = Some(small);
        let (data, much) = packed(&net.look(w, h, &rgb), &rgb);
        let mut s = shop();
        let Some(f) = s.films.as_mut().and_then(|f| f.get_mut(path)) else { break };
        if k >= first && !f.known(k) {
            done = f.add(k, &data, much).map_err(|e| plain(&e));
        }
        NEWS.notify_all();
        let on = |(p, n): &(PathBuf, usize)| p == path && (k + 1..=k + AHEAD.max(first - begin)).contains(n);
        if done.is_err() || k >= first && !s.next().as_ref().is_some_and(on) || s.leaving {
            break;
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    done
}

/// A picture with few pixels, to see where a new shot begins.
struct Small(Vec<f32>, f32);

impl Small {
    fn new(rgb: &[u8], w: usize, h: usize) -> Small {
        const SIDE: usize = 32;
        let mut sums = vec![(0f32, 0f32); SIDE * SIDE];
        for y in (0..h).step_by(3) {
            for x in (0..w).step_by(3) {
                let (s, i) = (&mut sums[y * SIDE / h * SIDE + x * SIDE / w], (y * w + x) * 3);
                *s = (s.0 + rgb[i] as f32 + rgb[i + 1] as f32 + rgb[i + 2] as f32, s.1 + 3.0);
            }
        }
        let all: Vec<f32> = sums.iter().map(|s| s.0 / s.1.max(1.0)).collect();
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        Small(all.iter().map(|v| v - mean).collect(), mean)
    }
    /// The two have nothing to do with each other. In a film with 130 cuts those were below 0.4, a hectic shot was above 0.5.
    fn another_shot(&self, b: &Small) -> bool {
        let both = |a: &Small, b: &Small| a.0.iter().zip(&b.0).map(|(a, b)| a * b).sum::<f32>();
        let off = self.0.iter().zip(&b.0).map(|(x, y)| (x + self.1 - y - b.1).abs()).sum::<f32>() / self.0.len() as f32;
        off > 12.0 && both(self, b) < 0.4 * (both(self, self) * both(b, b)).sqrt()
    }
}

// How the lines of a picture are written: a place is three bytes, how opaque it is from LOW to HIGH, how steep its line is, and
// how bright the picture is there. Where the matte is surely all or nothing, also when a pixel is brighter or darker by SURE,
// there is only how many such places come after each other. That is nine of ten.
const LOW: f32 = -0.25;
const HIGH: f32 = 1.25;
const STEEP: f32 = 20.0;
const SURE: f32 = 0.2;
const RUNS: [(f32, u64); 2] = [(LOW, 0), (HIGH, 1)];

/// The lines as bytes, and which part of the picture is people.
fn packed(lines: &[[f32; 2]], rgb: &[u8]) -> (Vec<u8>, f32) {
    let (mut out, mut much) = (vec![], 0f64);
    let mut run = (3, 0, vec![]);
    let mut end = |(kind, n, data): &mut (u64, u64, Vec<u8>)| {
        // 7 bits at a time, the highest says that more come
        let mut v = *n << 2 | *kind;
        while *n > 0 && v > 127 {
            out.push(v as u8 | 128);
            v >>= 7;
        }
        if *n > 0 {
            out.push(v as u8);
        }
        out.append(data);
        *n = 0;
    };
    for ([a, b], c) in lines.iter().zip(rgb.as_chunks::<3>().0) {
        let grey = c.iter().map(|v| *v as f32).sum::<f32>() / 765.0;
        let m = a * grey + b;
        much += m.clamp(0.0, 1.0) as f64;
        let kind = match () {
            _ if m + a.abs() * SURE <= 0.0 => 0,
            _ if m - a.abs() * SURE >= 1.0 => 1,
            _ => 2,
        };
        if kind != run.0 {
            end(&mut run);
            run.0 = kind;
        }
        run.1 += 1;
        if kind == 2 {
            let m = (m.clamp(LOW, HIGH) - LOW) / (HIGH - LOW) * 255.0;
            run.2.extend([m.round() as u8, ((a * STEEP).round().clamp(-127.0, 127.0) + 128.0) as u8, (grey * 255.0).round() as u8]);
        }
    }
    end(&mut run);
    (out, (much / lines.len().max(1) as f64) as f32)
}

/// None when that are not `places` places.
fn unpacked(mut data: &[u8], places: usize) -> Option<Vec<[u16; 2]>> {
    let mut out = Vec::with_capacity(places);
    while out.len() < places {
        let (mut v, mut shift) = (0u64, 0);
        loop {
            let (b, rest) = data.split_first()?;
            data = rest;
            v |= ((b & 127) as u64) << shift;
            shift += 7;
            if b & 128 == 0 || shift > 35 {
                break;
            }
        }
        let n = (v >> 2) as usize;
        if n == 0 || n > places - out.len() {
            return None;
        }
        if let Some((m, _)) = RUNS.iter().find(|r| r.1 == v & 3) {
            out.resize(out.len() + n, [0, half(*m)]);
            continue;
        }
        let (now, rest) = data.split_at_checked(n * 3)?;
        data = rest;
        out.extend(now.as_chunks::<3>().0.iter().map(|[m, a, g]| {
            let (m, a) = (*m as f32 / 255.0 * (HIGH - LOW) + LOW, (*a as f32 - 128.0) / STEEP);
            [half(a), half(m - a * *g as f32 / 255.0)]
        }));
    }
    data.is_empty().then_some(out)
}
