use crate::media::{cache_dir, ffmpeg, input};
use crate::project::{Media, Param, Project, SR, TrackKind};
use memmap2::Mmap;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// A decoded sound: 48 kHz stereo i16, mapped from a cache file so length does not cost memory.
/// ponytail: i16 clips sources louder than 0 dB, switch the cache to f32 if that is ever heard
pub struct Pcm {
    map: Option<Mmap>,
    /// loudest sample of every 10 ms, 0..255
    pub peaks: Vec<u8>,
}

pub const PEAK: i64 = SR / 100;

impl Pcm {
    fn load(path: &Path) -> std::io::Result<Pcm> {
        let f = std::fs::File::open(path)?;
        // an empty file can not be mapped
        let map = if f.metadata()?.len() >= 4 { Some(unsafe { Mmap::map(&f)? }) } else { None };
        let mut pcm = Pcm { map, peaks: vec![] };
        pcm.peaks = pcm.samples().chunks(PEAK as usize).map(|c| (c.iter().map(|s| s[0].unsigned_abs().max(s[1].unsigned_abs())).max().unwrap() >> 7).min(255) as u8).collect();
        Ok(pcm)
    }
    pub fn samples(&self) -> &[[i16; 2]] {
        self.map.as_ref().map_or(&[], |m| bytemuck::cast_slice(&m[..m.len() / 4 * 4]))
    }
}

type Slots = HashMap<(PathBuf, u64), Option<Result<Arc<Pcm>, String>>>;

/// decoded sounds by file and speed, made in the background
#[derive(Clone, Default)]
pub struct Bank(Arc<(Mutex<Slots>, Condvar)>);

impl Bank {
    /// None while it is being decoded or when it failed
    pub fn get(&self, m: &Media, speed: f64) -> Option<Arc<Pcm>> {
        let key = (m.path.clone(), speed.to_bits());
        let mut slots = self.0.0.lock().unwrap();
        if let Some(s) = slots.get(&key) {
            return s.as_ref()?.as_ref().ok().cloned();
        }
        slots.insert(key.clone(), None);
        drop(slots);
        let bank = self.clone();
        std::thread::spawn(move || {
            let r = decode(&key.0, speed).map(Arc::new);
            bank.0.0.lock().unwrap().insert(key, Some(r));
            bank.0.1.notify_all();
        });
        None
    }

    /// block until every sound the project uses is there
    pub fn wait_all(&self, p: &Project, stop: &AtomicBool) -> Result<(), String> {
        for t in p.tracks.iter().filter(|t| !t.mute) {
            for c in t.clips.iter().filter(|c| !c.muted && !c.freeze) {
                let Some(m) = p.media_of(c).filter(|m| m.audio) else { continue };
                self.get(m, c.speed);
                let key = (m.path.clone(), c.speed.to_bits());
                let mut slots = self.0.0.lock().unwrap();
                loop {
                    if stop.load(Ordering::Relaxed) {
                        return Err("cancelled".into());
                    }
                    match slots.get(&key) {
                        Some(Some(Ok(_))) => break,
                        Some(Some(Err(e))) => return Err(format!("sound of {}: {e}", m.name)),
                        _ => slots = self.0.1.wait_timeout(slots, Duration::from_millis(200)).unwrap().0,
                    }
                }
            }
        }
        Ok(())
    }

    pub fn error(&self, m: &Media, speed: f64) -> Option<String> {
        self.0.0.lock().unwrap().get(&(m.path.clone(), speed.to_bits()))?.as_ref()?.as_ref().err().cloned()
    }
    pub fn forget(&self, path: &Path) {
        self.0.0.lock().unwrap().retain(|k, _| k.0 != path);
    }
}

fn decode(path: &Path, speed: f64) -> Result<Pcm, String> {
    use std::hash::{Hash, Hasher};
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let mut h = std::hash::DefaultHasher::new();
    (path, meta.len(), meta.modified().ok(), speed.to_bits()).hash(&mut h);
    let file = cache_dir().join(format!("{:016x}.pcm", h.finish()));
    if let Ok(p) = Pcm::load(&file) {
        return Ok(p);
    }
    let part = file.with_extension(format!("{}.part", std::process::id()));
    let mut af = String::from("aresample=48000:async=1:first_pts=0");
    let mut s = speed;
    while s < 0.5 {
        af += ",atempo=0.5";
        s *= 2.0;
    }
    if s != 1.0 {
        af += &format!(",atempo={s}");
    }
    let out = ffmpeg()
        .arg("-i")
        .arg(input(path))
        .args(["-map", "0:a:0", "-af", &af, "-ac", "2", "-f", "s16le"])
        .arg(&part)
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| format!("could not start ffmpeg: {e}"))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&part);
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    std::fs::rename(&part, &file).map_err(|e| e.to_string())?;
    Pcm::load(&file).map_err(|e| e.to_string())
}

/// Mix the project from sample `at` into `out`. False when a sound was not decoded yet.
pub fn mix(p: &Project, bank: &Bank, at: i64, out: &mut [[f32; 2]]) -> bool {
    out.fill([0.0; 2]);
    let to = at + out.len() as i64;
    let mut ready = true;
    for track in p.tracks.iter().filter(|t| !t.mute) {
        for (i, c) in track.clips.iter().enumerate() {
            // a transition keeps the clip before it playing underneath
            let next = track.clips.get(i + 1).filter(|n| n.start == c.end()).and_then(|n| n.trans.map(|t| t.len.min(n.len)));
            let (from, end) = (p.fps.sample(c.start), p.fps.sample(c.end()));
            let last = p.fps.sample(c.end() + next.unwrap_or(0));
            if last <= at || from >= to || c.muted || c.freeze {
                continue;
            }
            let Some(m) = p.media_of(c).filter(|m| m.audio) else { continue };
            if track.kind == TrackKind::Audio || m.video || !m.still {
                let Some(pcm) = bank.get(m, c.speed) else {
                    ready &= bank.error(m, c.speed).is_some();
                    continue;
                };
                let pcm = pcm.samples();
                let first = (c.src_in * SR as f64 / c.speed).round() as i64;
                let lead = if track.before(i).is_some() { c.trans.map_or(0, |t| t.len) } else { 0 };
                let gain = |s: i64| {
                    let t = (s - from) as f64 / SR as f64 * p.fps.f64();
                    let mut g = c.get(Param::Volume, t);
                    if t < c.len as f64 {
                        g *= c.fade(t);
                    }
                    if t < lead as f64 {
                        g *= (t as f32 / lead as f32 * std::f32::consts::FRAC_PI_2).sin();
                    }
                    if let Some(n) = next.filter(|_| s >= end) {
                        g *= ((t - c.len as f64) as f32 / n as f32 * std::f32::consts::FRAC_PI_2).cos().max(0.0);
                    }
                    let pan = c.get(Param::Pan, t);
                    [g * (1.0 - pan).min(1.0) / 32768.0, g * (1.0 + pan).min(1.0) / 32768.0]
                };
                let (a, b) = (from.max(at), last.min(to));
                let mut s = a;
                while s < b {
                    // gain once per short step, straight lines between
                    let n = (b - s).min(64);
                    let (g0, g1) = (gain(s), gain(s + n));
                    for j in 0..n {
                        let k = s + j - from;
                        let k = first + if c.reverse { end - from - 1 - k } else { k };
                        let Some(v) = usize::try_from(k).ok().and_then(|k| pcm.get(k)) else { continue };
                        let x = j as f32 / n as f32;
                        let o = &mut out[(s + j - at) as usize];
                        o[0] += v[0] as f32 * (g0[0] + (g1[0] - g0[0]) * x);
                        o[1] += v[1] as f32 * (g0[1] + (g1[1] - g0[1]) * x);
                    }
                    s += n;
                }
            }
        }
    }
    ready
}

struct Play {
    project: Arc<Project>,
    playing: bool,
    /// next sample to mix
    next: i64,
    ring: VecDeque<[f32; 2]>,
    /// when the sound card last took samples
    taken: Instant,
    /// changes on every seek, so a mix that was under way is thrown out
    turn: u64,
    level: [f32; 2],
}

/// Plays the project. The position comes from what the sound card has taken, and the picture follows it.
#[derive(Clone)]
pub struct Player(Arc<Mutex<Play>>);

impl Player {
    pub fn new(bank: Bank) -> Player {
        let play = Play {
            project: Arc::default(),
            playing: false,
            next: 0,
            ring: VecDeque::new(),
            taken: Instant::now(),
            turn: 0,
            level: [0.0; 2],
        };
        let p = Player(Arc::new(Mutex::new(play)));
        let me = p.clone();
        std::thread::spawn(move || {
            let broken = Arc::new(AtomicBool::new(false));
            let mut device = me.open(&broken);
            let mut tried = Instant::now();
            let mut block = vec![[0f32; 2]; 1024];
            loop {
                if broken.swap(false, Ordering::Relaxed) {
                    device = None;
                }
                if device.is_none() && tried.elapsed() > Duration::from_secs(3) {
                    // headphones unplugged, or no sound card yet
                    device = me.open(&broken);
                    tried = Instant::now();
                }
                let job = {
                    let mut s = me.0.lock().unwrap();
                    if s.playing && device.is_none() {
                        // no sound card: use up samples by the clock
                        let n = (s.taken.elapsed().as_secs_f64() * SR as f64) as usize;
                        let n = n.min(s.ring.len());
                        s.ring.drain(..n);
                        s.taken += Duration::from_secs_f64(n as f64 / SR as f64);
                    }
                    (s.playing && s.ring.len() < SR as usize / 8).then(|| (s.project.clone(), s.next, s.turn))
                };
                let Some((project, at, turn)) = job else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                mix(&project, &bank, at, &mut block);
                let mut s = me.0.lock().unwrap();
                if s.turn == turn {
                    s.ring.extend(block.iter().map(|v| v.map(|x| x.clamp(-1.0, 1.0))));
                    s.next += block.len() as i64;
                }
            }
        });
        p
    }

    fn open(&self, broken: &Arc<AtomicBool>) -> Option<cpal::Stream> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let device = cpal::default_host().default_output_device()?;
        // Windows converts to whatever the device runs at
        let config = cpal::StreamConfig { channels: 2, sample_rate: SR as u32, buffer_size: cpal::BufferSize::Default };
        let (me, broken) = (self.clone(), broken.clone());
        let fill = move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
            let mut s = me.0.lock().unwrap();
            let mut level = s.level.map(|l| l * 0.9);
            for o in out.chunks_exact_mut(2) {
                let v = if s.playing { s.ring.pop_front().unwrap_or_default() } else { [0.0; 2] };
                o.copy_from_slice(&v);
                level = [level[0].max(v[0].abs()), level[1].max(v[1].abs())];
            }
            s.level = level;
            s.taken = Instant::now();
        };
        let stream = device.build_output_stream(config, fill, move |_| broken.store(true, Ordering::Relaxed), None).ok()?;
        stream.play().ok()?;
        Some(stream)
    }

    pub fn play(&self, project: Arc<Project>, frame: i64) {
        let mut s = self.0.lock().unwrap();
        s.next = project.fps.sample(frame);
        s.project = project;
        s.ring.clear();
        s.turn += 1;
        s.playing = true;
        s.taken = Instant::now();
    }
    pub fn pause(&self) {
        let mut s = self.0.lock().unwrap();
        s.playing = false;
        s.ring.clear();
        s.turn += 1;
        s.level = [0.0; 2];
    }
    /// edits made while playing
    pub fn update(&self, project: &Arc<Project>) {
        let mut s = self.0.lock().unwrap();
        if !Arc::ptr_eq(&s.project, project) {
            s.project = project.clone();
        }
    }
    pub fn frame(&self) -> i64 {
        let s = self.0.lock().unwrap();
        let played = s.next - s.ring.len() as i64;
        // the card takes samples in lumps, glide between them
        let since = (s.taken.elapsed().as_secs_f64().min(0.03) * SR as f64) as i64;
        s.project.fps.frame_of_sample(played + since.min(s.ring.len() as i64))
    }
    pub fn level(&self) -> [f32; 2] {
        self.0.lock().unwrap().level
    }
}
