use crate::audio::repair::repair;
use crate::audio::{Bands, Bank, Heard, Mixer, bands};
use crate::media::{cache_dir, ffmpeg, inside, no_start, open};
use crate::model::*;
use memmap2::{Mmap, MmapMut};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

/// A decoded sound: 48 kHz i16, stereo unless all channels were asked for, mapped from a cache file so length does not cost memory.
/// ponytail: i16 clips sources louder than 0 dB, switch the cache to f32 if that is ever heard
pub struct Pcm {
    map: Option<Mmap>,
    pub channels: usize,
    /// How much louder it is than its samples. Above 1 only for the mix of a timeline that would not fit into them.
    pub gain: f32,
    /// loudest sample of every 10 ms, 0..255
    pub peaks: Vec<u8>,
    bands: OnceLock<Bands>,
    looking: AtomicBool,
    looked: AtomicUsize,
    path: PathBuf,
    /// a shared lock on the cache file tells every rustcut that it is in use
    _file: std::fs::File,
}

pub const PEAK: i64 = SR / 100;

impl Pcm {
    pub(super) fn load(path: &Path, channels: usize) -> std::io::Result<Pcm> {
        // Windows only lets a writable file get a new date
        let f = std::fs::File::options().read(true).write(true).open(path).or_else(|_| std::fs::File::open(path))?;
        let _ = f.try_lock_shared();
        let _ = f.set_modified(std::time::SystemTime::now()); // the cache drops what was not used for longest
        // an empty file can not be mapped
        let map = if f.metadata()?.len() >= 4 { Some(unsafe { Mmap::map(&f)? }) } else { None };
        let gain = std::fs::read(path.with_extension("gain")).ok().and_then(|b| Some(f32::from_le_bytes(b.try_into().ok()?)));
        let gain = gain.unwrap_or(1.0);
        let mut pcm = Pcm {
            map,
            channels,
            gain,
            peaks: vec![],
            bands: OnceLock::new(),
            looking: AtomicBool::new(false),
            looked: AtomicUsize::new(0),
            path: path.into(),
            _file: f,
        };
        pcm.peaks = pcm
            .all()
            .chunks(PEAK as usize * channels)
            .map(|c| ((c.iter().map(|s| s.unsigned_abs()).max().unwrap() >> 7) as f32 * gain).min(255.0) as u8)
            .collect();
        Ok(pcm)
    }
    /// nobody will ask for this one again
    pub(super) fn forget(&self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_file(self.path.with_extension("gain"));
    }
    /// a stereo sound
    pub fn samples(&self) -> &[[i16; 2]] {
        let all = self.all();
        bytemuck::cast_slice(&all[..all.len() / 2 * 2])
    }
    /// channel after channel, moment after moment
    pub fn all(&self) -> &[i16] {
        self.map.as_ref().map_or(&[], |m| bytemuck::cast_slice(&m[..m.len() / 2 * 2]))
    }
    /// how much of its spectrum is made, 0 to 1
    pub fn looked(&self) -> f32 {
        self.looked.load(Ordering::Relaxed) as f32 / self.peaks.len().max(1) as f32
    }
    /// its spectrum over time. Without `wait` it is made in the background, and there is none until then
    pub fn bands(self: &Arc<Self>, wait: bool) -> Option<&Bands> {
        if wait {
            return Some(self.bands.get_or_init(|| bands(self.samples(), &self.looked)));
        }
        if self.bands.get().is_none() && !self.looking.swap(true, Ordering::Relaxed) {
            let me = self.clone();
            std::thread::spawn(move || _ = me.bands(true));
        }
        self.bands.get()
    }
}

/// The sound of a file, decoded and repaired. Every step is a file in the cache. From one channel two are made.
pub fn decode(path: &Path, how: Heard, channels: u8, repairs: &[Repair]) -> Result<Pcm, String> {
    let of = stamp(path)?;
    if how.repairs != 0 {
        return repaired((path, &[of]), how, channels, repairs, &|| decode(path, Heard { repairs: 0, ..how }, channels, &[]));
    }
    cached((path, &[of]), how, channels, |part, count| {
        // the clock of the file and not the one of this sound, which may start later than the picture
        let mut af = format!("asetpts=PTS-({:.6})/TB,aresample=48000:async=1:first_pts=0", inside(path).start);
        if channels == 1 {
            // ffmpeg would make it 3 dB quieter on its way to two speakers
            af += ",pan=stereo|c0=c0|c1=c0";
        }
        let sound = format!("0:a:{}", how.sound);
        let mut c = ffmpeg();
        c.arg("-copyts");
        open(&mut c, path);
        convert(c.args(["-map", &sound]), &af, count, part).map(|_| 1.0)
    })
}

/// The mix of a timeline that lies in another one. `path` says what is heard in there, `q` is that timeline.
pub(super) fn mixed(bank: &Bank, q: &Project, path: &Path, how: Heard, channels: u8, repairs: &[Repair]) -> Result<Pcm, String> {
    // the files could be others than the last time
    let files: Vec<Stamp> = q.media.iter().filter(|m| !m.is_line()).filter_map(|m| stamp(&m.path).ok()).collect();
    let plain = Heard { repairs: 0, ..how };
    if how.repairs != 0 {
        return repaired((path, &files), how, channels, repairs, &|| mixed(bank, q, path, plain, channels, &[]));
    }
    cached((path, &files), how, channels, |part, count| {
        // A file that is missing is silent, the others are heard as on the timeline. An export says so before it begins.
        let mut q = q.clone();
        let gone: Vec<Id> = q.media.iter().filter(|m| !m.is_line() && !m.path.exists()).map(|m| m.id).collect();
        let clips = q.tracks.iter_mut().flat_map(|t| &mut t.clips);
        clips.filter(|c| c.media().is_some_and(|m| gone.contains(&m))).for_each(|c| c.muted = true);
        let q = &q;
        let _all = bank.wait_all(q, &AtomicBool::new(false))?;
        let say = |e: std::io::Error| crate::model::plain(&e);
        // A picture far behind the last sound is no reason to write hours of silence. Echoes of tracks need a while to end.
        let heard = q.tracks.iter().filter(|t| q.hears(t)).flat_map(|t| &t.clips).filter(|c| q.sounds(c)).map(|c| c.end()).max();
        let end = q.fps.sample(q.length()).min(q.fps.sample(heard.unwrap_or(0)) + 60 * SR);
        if end > 24 * 3600 * SR {
            return Err(t!("this timeline is longer than a day").into());
        }
        let mut gain = 1f32;
        loop {
            let mut f = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(part).map_err(say)?);
            let (mut mixer, mut top) = (Mixer::new(None), 0f32);
            let mut at = 0;
            let mut block = vec![0f32; SR as usize / 2 * count];
            while at < end {
                let n = (end - at).min(SR / 2) as usize;
                let now = &mut block[..n * count];
                mixer.mix_to(q, bank, at, 1, now, count);
                top = now.iter().fold(top, |a, v| a.max(v.abs()));
                let out: Vec<i16> = now.iter().map(|v| (v / gain * 32768.0).round() as i16).collect();
                std::io::Write::write_all(&mut f, bytemuck::cast_slice(&out)).map_err(say)?;
                at += n as i64;
            }
            std::io::Write::flush(&mut f).map_err(say)?;
            // too loud for the samples: once more with room for it
            if top <= gain * 32767.0 / 32768.0 {
                return Ok(gain);
            }
            gain = top * 1.0001;
        }
    })
}

/// when a file was made and how long it is
type Stamp = (u64, Option<std::time::SystemTime>);

fn stamp(path: &Path) -> Result<Stamp, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    Ok((meta.len(), meta.modified().ok()))
}

/// A sound from the cache, `make` writes it there when it is missing and says its gain.
fn cached(of: (&Path, &[Stamp]), how: Heard, channels: u8, make: impl FnOnce(&Path, usize) -> Result<f32, String>) -> Result<Pcm, String> {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    // the first number changes when sounds are decoded in another way
    match of.1 {
        [(len, when)] => (2, of.0, len, when, how, channels).hash(&mut h),
        all => (2, of.0, all, how, channels).hash(&mut h),
    }
    let file = cache_dir().join(format!("{:016x}.pcm", h.finish()));
    let count = channels.max(2) as usize;
    if let Ok(p) = Pcm::load(&file, count) {
        return Ok(p);
    }
    // A clip with repairs needs the sound without them, which another thread can be making right now.
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let part = file.with_extension(format!("{}-{}.part", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let made = make(&part, count).and_then(|gain| {
        if gain != 1.0 {
            std::fs::write(file.with_extension("gain"), gain.to_le_bytes()).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&part, &file).map_err(|e| e.to_string())
    });
    if let Err(e) = made {
        let _ = std::fs::remove_file(&part);
        // Windows does not replace the one that somebody else has made and opened meanwhile, it is just as good
        return Pcm::load(&file, count).map_err(|_| e);
    }
    Pcm::load(&file, count).map_err(|e| e.to_string())
}

fn repaired(
    of: (&Path, &[Stamp]),
    how: Heard,
    channels: u8,
    repairs: &[Repair],
    whole: &dyn Fn() -> Result<Pcm, String>,
) -> Result<Pcm, String> {
    cached(of, how, channels, |part, _| {
        let p = whole()?;
        patch(&p.path, part, repairs).map_err(|e| plain(&e)).map(|_| p.gain)
    })
}

/// a copy with everything that was painted on the spectrogram done to it
fn patch(from: &Path, to: &Path, repairs: &[Repair]) -> std::io::Result<()> {
    std::io::copy(&mut std::fs::File::open(from)?, &mut std::fs::File::create(to)?)?;
    let f = std::fs::File::options().read(true).write(true).open(to)?;
    if f.metadata()?.len() < 4 {
        return Ok(());
    }
    let mut map = unsafe { MmapMut::map_mut(&f)? };
    let whole = map.len() / 4 * 4;
    repairs.iter().for_each(|r| repair(bytemuck::cast_slice_mut(&mut map[..whole]), r));
    map.flush()
}

fn convert(c: &mut std::process::Command, af: &str, count: usize, to: &Path) -> Result<(), String> {
    let out = c
        .args(["-af", af, "-ac", &count.to_string(), "-f", "s16le"])
        .arg(to)
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| no_start("ffmpeg", e))?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}
