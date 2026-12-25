use crate::audio::repair::repair;
use crate::audio::{Bands, Heard, bands};
use crate::media::{cache_dir, ffmpeg, input, inside};
use crate::model::*;
use memmap2::{Mmap, MmapMut};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

/// A decoded sound: 48 kHz i16, stereo unless all channels were asked for, mapped from a cache file so length does not cost memory.
/// ponytail: i16 clips sources louder than 0 dB, switch the cache to f32 if that is ever heard
pub struct Pcm {
    map: Option<Mmap>,
    pub channels: usize,
    /// loudest sample of every 10 ms, 0..255
    pub peaks: Vec<u8>,
    bands: OnceLock<Bands>,
    looking: AtomicBool,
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
        let mut pcm =
            Pcm { map, channels, peaks: vec![], bands: OnceLock::new(), looking: AtomicBool::new(false), path: path.into(), _file: f };
        pcm.peaks = pcm
            .all()
            .chunks(PEAK as usize * channels)
            .map(|c| (c.iter().map(|s| s.unsigned_abs()).max().unwrap() >> 7).min(255) as u8)
            .collect();
        Ok(pcm)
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
    /// its spectrum over time. Without `wait` it is made in the background, and there is none until then
    pub fn bands(self: &Arc<Self>, wait: bool) -> Option<&Bands> {
        if wait {
            return Some(self.bands.get_or_init(|| bands(self.samples())));
        }
        if self.bands.get().is_none() && !self.looking.swap(true, Ordering::Relaxed) {
            let me = self.clone();
            std::thread::spawn(move || _ = me.bands(true));
        }
        self.bands.get()
    }
}

/// The sound of a file, decoded, repaired and at its speed. Every step is a file in the cache. From one channel two are made.
pub fn decode(path: &Path, how: Heard, channels: u8, repairs: &[Repair]) -> Result<Pcm, String> {
    use std::hash::{Hash, Hasher};
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let mut h = std::hash::DefaultHasher::new();
    // the first number changes when sounds are decoded in another way
    (2, path, meta.len(), meta.modified().ok(), how, channels).hash(&mut h);
    let file = cache_dir().join(format!("{:016x}.pcm", h.finish()));
    let count = channels.max(2) as usize;
    if let Ok(p) = Pcm::load(&file, count) {
        return Ok(p);
    }
    let speed = f64::from_bits(how.speed);
    let part = file.with_extension(format!("{}.part", std::process::id()));
    // The clock of another device: nobody hears a pitch that is off by 1/20 of a semitone, but they would hear the
    // seams of atempo.
    let clock = !how.tape && speed != 1.0 && (speed - 1.0).abs() < 0.003;
    let made = if how.repairs == 0 && !clock {
        // the clock of the file and not the one of this sound, which may start later than the picture
        let mut af = format!("asetpts=PTS-({:.6})/TB,aresample=48000:async=1:first_pts=0", inside(path).start);
        if channels == 1 {
            // ffmpeg would make it 3 dB quieter on its way to two speakers
            af += ",pan=stereo|c0=c0|c1=c0";
        }
        af += &tempo(speed, how.tape);
        convert(ffmpeg().args(["-copyts", "-i"]).arg(input(path)).args(["-map", &format!("0:a:{}", how.sound)]), &af, count, &part)
    } else if speed != 1.0 {
        // repairs are in seconds of the file, so they come before the speed
        decode(path, Heard { speed: 1f64.to_bits(), tape: false, ..how }, channels, repairs).and_then(|p| {
            // Rates are whole numbers, so look for the pair that comes closest. The result has no header, whatever
            // its rate was made for, it is played at 48000.
            let error = |to: u32| ((to as f64 * speed).round() / to as f64 - speed).abs();
            let to = (40_000..60_000).min_by(|a, b| error(*a).total_cmp(&error(*b))).unwrap();
            let (from, af) = match clock {
                true => ((to as f64 * speed).round() as i64, format!("aresample={to}")),
                false => (SR, format!("anull{}", tempo(speed, how.tape))),
            };
            convert(
                ffmpeg().args(["-f", "s16le", "-ar", &from.to_string(), "-ac", &count.to_string(), "-i"]).arg(input(&p.path)),
                &af,
                count,
                &part,
            )
        })
    } else {
        decode(path, Heard { repairs: 0, ..how }, channels, &[]).and_then(|p| patch(&p.path, &part, repairs).map_err(|e| plain(&e)))
    };
    let made = made.and_then(|_| std::fs::rename(&part, &file).map_err(|e| e.to_string()));
    if let Err(e) = made {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    Pcm::load(&file, count).map_err(|e| e.to_string())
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

/// the filters for another speed
fn tempo(speed: f64, tape: bool) -> String {
    // the file has no header: with more samples than it says it plays slower and lower, like a tape
    let mut af = if tape { format!(",aresample={}", (SR as f64 / speed).round()) } else { String::new() };
    // otherwise the pitch stays, at the price of small seams
    let mut s = if tape { 1.0 } else { speed };
    while s < 0.5 {
        af += ",atempo=0.5";
        s *= 2.0;
    }
    if s != 1.0 {
        af += &format!(",atempo={s}");
    }
    af
}

fn convert(c: &mut std::process::Command, af: &str, count: usize, to: &Path) -> Result<(), String> {
    let out = c
        .args(["-af", af, "-ac", &count.to_string(), "-f", "s16le"])
        .arg(to)
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| format!("could not start ffmpeg: {e}"))?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}
