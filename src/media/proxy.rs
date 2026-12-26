use crate::lock::Mutex;
use crate::media::*;
use crate::model::*;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

/// lines of a proxy picture, columns when the video is upright
const SIDE: u32 = 432;
/// Ends every finished file, change it when anything about them changes. Those with a 1 can have the wrong colours of a
/// graphics card that was not checked.
const MAGIC: u64 = u64::from_le_bytes(*b"rcproxy2");

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    Waiting,
    Making,
    Done,
    /// not tried again before the program starts the next time
    Failed,
}

struct Frames {
    /// The one handle for writing and reading, locked so that nobody cleans the file away. On Windows a
    /// lock keeps out every other handle, also our own. Not mapped: the file grows while it is used, and
    /// reading a file that somebody cut short is an error here and a crash there.
    file: Option<File>,
    /// where each picture starts, and where the last one ends
    at: Vec<u64>,
    stage: Stage,
}

/// A small copy of a video in which every frame can be shown without ffmpeg and without the frames before it.
/// The file is one JPEG after the other, then where each starts (u64), how many there are, and `MAGIC`.
pub struct Proxy {
    /// all of the source at its own usual frame rate
    pub(super) spec: Spec,
    frames: Mutex<Frames>,
    child: Mutex<Option<Child>>,
    stop: AtomicBool,
    /// counts up each time somebody looks for a picture that is not there: the last one asked for is made first
    wanted: AtomicU64,
}

impl Proxy {
    pub(super) fn new(m: &Media) -> Proxy {
        let k = (SIDE as f64 / m.w.min(m.h).max(1) as f64).min(1.0);
        let even = |x: u32| ((x as f64 * k / 2.0).round() as u32 * 2).max(2);
        let spec = Spec {
            path: m.path.clone(),
            src_in: 0.0,
            speed: 1.0,
            fps: Fps::nearest(m.fps),
            reverse: None,
            hold: false,
            still: false,
            w: even(m.w),
            h: even(m.h),
            alpha: false,
            hdr: m.hdr,
            matrix: m.matrix.clone(),
            vcodec: m.vcodec.clone(),
            dur: m.dur,
        };
        Proxy {
            spec,
            frames: Mutex::new(Frames { file: None, at: vec![], stage: Stage::Waiting }),
            child: Mutex::default(),
            stop: AtomicBool::new(false),
            wanted: AtomicU64::new(0),
        }
    }

    /// name of the file in the cache, another one as soon as the source changes
    pub(super) fn name(&self) -> Option<String> {
        use std::hash::{Hash, Hasher};
        let meta = std::fs::metadata(&self.spec.path).ok()?;
        let mut h = std::hash::DefaultHasher::new();
        (MAGIC, format!("{:?}", self.spec), meta.len(), meta.modified().ok()).hash(&mut h);
        Some(format!("{:016x}.proxy", h.finish()))
    }

    /// take a finished file from an earlier time
    pub(super) fn load(&self, file: &Path) -> Option<()> {
        // writing is only for the date
        let mut f = File::options().read(true).write(true).open(file).ok()?;
        let len = f.metadata().ok()?.len();
        let mut end = [0; 16];
        f.seek(SeekFrom::Start(len.checked_sub(16)?)).ok()?;
        f.read_exact(&mut end).ok()?;
        let [n, magic]: [u64; 2] = bytemuck::pod_read_unaligned(&end);
        let table = len.checked_sub(n.checked_mul(8)?.checked_add(16)?).filter(|_| n > 0 && magic == MAGIC)?;
        let mut at = vec![0u64; n as usize];
        f.seek(SeekFrom::Start(table)).ok()?;
        f.read_exact(bytemuck::cast_slice_mut(&mut at)).ok()?;
        at.push(table);
        if at[0] != 0 || !at.is_sorted_by(|a, b| a < b) {
            return None;
        }
        // the cache drops what was not used for the longest time
        let _ = f.set_modified(SystemTime::now());
        let _ = f.try_lock_shared();
        *self.frames.lock().unwrap() = Frames { file: Some(f), at, stage: Stage::Done };
        Some(())
    }

    /// Run ffmpeg over the whole source. The frames can be used as soon as they are written.
    pub(super) fn make(&self, file: &Path, max: u64, playing: &AtomicBool) {
        let part = file.with_extension(format!("{}.part", std::process::id()));
        let name = self.name();
        let mut done = false;
        // graphics cards refuse some files halfway, then the processor starts over
        for hwaccel in [true, false] {
            if done || self.stopped() || (hwaccel && hardware::usable(&self.spec, true) != Some(true)) {
                continue;
            }
            match self.pass(&part, hwaccel, max, playing) {
                // an error in the file does not take away what came before it
                Ok(good) => done = good || !hwaccel,
                Err(_) => break,
            }
        }
        // a source that changed meanwhile gets a new one the next time it is opened
        let same = name.is_some() && self.name() == name;
        if !done || !same || self.stopped() || self.finish(&part, file).is_err() {
            self.fail();
            let _ = std::fs::remove_file(&part);
        }
    }

    /// Err when the disk or its limit is full, false when ffmpeg was not happy
    fn pass(&self, part: &Path, hwaccel: bool, max: u64, playing: &AtomicBool) -> std::io::Result<bool> {
        self.frames.lock().unwrap().file = None; // of the first try
        let out = File::options().read(true).write(true).create(true).truncate(true).open(part)?;
        let _ = out.try_lock();
        *self.frames.lock().unwrap() = Frames { file: Some(out), at: vec![0], stage: Stage::Making };
        let threads = (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2).max(1).to_string();
        let mut c = ffmpeg();
        c.args(["-threads", &threads]);
        // JPEG knows only full range BT.601
        let mut c = self.spec.filtered(c, 0, hwaccel, Some("bt601"), ":out_range=pc,format=yuvj420p");
        c.args(["-c:v", "mjpeg", "-q:v", "6", "-threads", &threads, "-f", "image2pipe", "pipe:1"]);
        let mut child = gentle(c).stdout(Stdio::piped()).spawn()?;
        let mut pipe = BufReader::with_capacity(1 << 20, child.stdout.take().unwrap());
        *self.child.lock().unwrap() = Some(child);
        let mut end = 0;
        let mut jpeg = vec![];
        let r = loop {
            // inside a picture 0xFF is never followed by 0xD9, that is its end
            match pipe.read_until(0xD9, &mut jpeg) {
                Ok(n) if n > 0 && !self.stopped() => {}
                _ => break Ok(()),
            }
            if !jpeg.ends_with(&[0xFF, 0xD9]) {
                continue;
            }
            if end + jpeg.len() as u64 > max {
                break Err(std::io::ErrorKind::StorageFull.into());
            }
            if let Err(e) = self.append(end, &jpeg) {
                break Err(e);
            }
            end += jpeg.len() as u64;
            self.frames.lock().unwrap().at.push(end);
            jpeg.clear();
            if playing.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(15)); // a full pipe slows ffmpeg down
            }
        };
        let Some(mut child) = self.child.lock().unwrap().take() else { return Ok(false) };
        if r.is_err() || self.stopped() {
            let _ = child.kill();
        }
        let status = child.wait()?;
        r.map(|_| status.success() && end > 0)
    }

    fn append(&self, end: u64, data: &[u8]) -> std::io::Result<()> {
        let mut f = self.frames.lock().unwrap();
        let file = f.file.as_mut().ok_or(std::io::ErrorKind::NotFound)?; // given up meanwhile
        file.seek(SeekFrom::Start(end))?;
        file.write_all(data)
    }

    fn finish(&self, part: &Path, file: &Path) -> std::io::Result<()> {
        let mut at = self.frames.lock().unwrap().at.clone();
        let end = at.pop().filter(|_| !at.is_empty()).ok_or(std::io::ErrorKind::InvalidData)?;
        at.extend([at.len() as u64, MAGIC]);
        self.append(end, bytemuck::cast_slice(&at))?;
        std::fs::rename(part, file)?;
        let mut f = self.frames.lock().unwrap();
        if let Some(file) = &f.file {
            // from here on another window may read it too
            let _ = file.unlock();
            let _ = file.try_lock_shared();
            f.stage = Stage::Done;
        }
        Ok(())
    }

    fn fail(&self) {
        *self.frames.lock().unwrap() = Frames { file: None, at: vec![], stage: Stage::Failed };
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
    }

    /// The picture that is up at `secs` of the source, None when it is not made yet.
    pub(super) fn index(&self, secs: f64) -> Option<usize> {
        // a frame counts one millisecond early, as in `Spec::filtered`
        let i = ((secs + 0.001) * self.spec.fps.f64()).max(0.0) as usize;
        let f = self.frames.lock().unwrap();
        let n = f.at.len().checked_sub(1).filter(|n| *n > 0)?;
        // past the end the last frame stays
        if f.stage == Stage::Done { Some(i.min(n - 1)) } else { Some(i).filter(|i| *i < n) }
    }

    /// Read and decode one picture. A file that is broken is given up, the pictures come from ffmpeg then.
    pub(super) fn picture(&self, i: usize) -> Option<Frame> {
        let jpeg = {
            let mut f = self.frames.lock().unwrap();
            let (from, to) = (*f.at.get(i)?, *f.at.get(i + 1)?);
            let mut jpeg = vec![0; (to - from) as usize];
            let file = f.file.as_mut()?;
            file.seek(SeekFrom::Start(from)).and_then(|_| file.read_exact(&mut jpeg)).map(|_| jpeg)
        };
        let (w, h) = (self.spec.w, self.spec.h);
        let decode = |jpeg: Vec<u8>| {
            let set = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA).set_max_width(8192).set_max_height(8192);
            let mut d = JpegDecoder::new_with_options(ZCursor::new(&jpeg), set);
            let data = d.decode().ok()?;
            (data.len() == (w * h * 4) as usize).then_some(Frame { w, h, rgba: true, data })
        };
        let frame = jpeg.ok().and_then(decode);
        if frame.is_none() {
            self.cancel();
            self.fail();
            // one that is still being made is taken away by `make`
            if let Some(name) = self.name() {
                let _ = std::fs::remove_file(cache_dir().join(name));
            }
        }
        frame
    }

    fn stage(&self) -> Stage {
        self.frames.lock().unwrap().stage
    }
}

/// The proxies of a project, made one at a time in the background.
#[derive(Clone, Default)]
pub struct Proxies(pub(super) Arc<Shop>);

#[derive(Default)]
pub(super) struct Shop {
    pub(super) list: Mutex<HashMap<PathBuf, Arc<Proxy>>>,
    /// held by whoever is making one
    pub(super) turn: Mutex<()>,
    playing: AtomicBool,
    asked: AtomicU64,
}

impl Proxies {
    /// Have proxies for these files and no others. `max` is how big the cache may get. True while some are not ready.
    pub fn keep(&self, media: &[Media], max: u64) -> bool {
        let media = media.iter().filter(|m| m.video && !m.still && !m.alpha);
        let paths: HashSet<&Path> = media.clone().map(|m| &*m.path).collect();
        let mut list = self.0.list.lock().unwrap();
        list.retain(|path, p| {
            let stay = paths.contains(&**path);
            if !stay {
                p.cancel();
            }
            stay
        });
        let mut new = vec![];
        for m in media {
            if !list.contains_key(&m.path) {
                let p = Arc::new(Proxy::new(m));
                list.insert(m.path.clone(), p.clone());
                new.push(p);
            }
        }
        if !new.is_empty() {
            let shop = self.0.clone();
            std::thread::spawn(move || {
                let file = |p: &Proxy| Some(cache_dir().join(p.name()?));
                // those that are there already do not wait in line
                new.retain(|p| file(p).and_then(|f| p.load(&f)).is_none());
                while !new.is_empty() {
                    let _turn = shop.turn.lock().unwrap_or_else(|e| e.into_inner());
                    // an hour of film takes minutes, so the one somebody works with goes before the others
                    let next = (0..new.len()).rev().max_by_key(|i| new[*i].wanted.load(Ordering::Relaxed)).unwrap_or(0);
                    let p = new.remove(next);
                    match file(&p) {
                        Some(f) if !p.stopped() => p.make(&f, max, &shop.playing),
                        _ => p.fail(),
                    }
                    clean_cache(max);
                }
            });
        }
        list.values().any(|p| matches!(p.stage(), Stage::Waiting | Stage::Making))
    }

    /// playback needs the computer more
    pub fn slow_down(&self, playing: bool) {
        self.0.playing.store(playing, Ordering::Relaxed);
    }

    /// how much of a proxy is made, None when nobody is working on it
    pub fn progress(&self, path: &Path) -> Option<f32> {
        let p = self.0.list.lock().unwrap().get(path)?.clone();
        let f = p.frames.lock().unwrap();
        let all = p.spec.dur * p.spec.fps.f64();
        (f.stage == Stage::Making).then(|| (f.at.len() as f64 / all.max(1.0)).min(1.0) as f32)
    }

    /// The picture of a file at `secs` in this size, None when its proxy does not have it (yet).
    pub fn thumb(&self, path: &Path, secs: f64, (w, h): (u32, u32)) -> Option<Frame> {
        let p = self.0.list.lock().unwrap().get(path)?.clone();
        Some(p.picture(p.index(secs)?)?.shrunk(w, h))
    }

    /// the proxy picture for frame `k` of a clip, None when there is none (yet)
    pub(super) fn find(&self, spec: &Spec, k: i64) -> Option<(Arc<Proxy>, usize)> {
        let p = self.0.list.lock().unwrap().get(&spec.path)?.clone();
        let k = if spec.hold { 0 } else { spec.reverse.map_or(k, |len| len - 1 - k) };
        let i = p.index(spec.src_in + spec.fps.secs(k) * spec.speed);
        if i.is_none() {
            p.wanted.store(self.0.asked.fetch_add(1, Ordering::Relaxed) + 1, Ordering::Relaxed);
        }
        Some((p, i?))
    }
}
