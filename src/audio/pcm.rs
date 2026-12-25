use crate::audio::repair::repair;
use crate::audio::{Bands, bands};
use crate::media::{cache_dir, ffmpeg, input};
use crate::model::*;
use memmap2::{Mmap, MmapMut};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

/// A decoded sound: 48 kHz stereo i16, mapped from a cache file so length does not cost memory.
/// ponytail: i16 clips sources louder than 0 dB, switch the cache to f32 if that is ever heard
pub struct Pcm {
    map: Option<Mmap>,
    /// loudest sample of every 10 ms, 0..255
    pub peaks: Vec<u8>,
    bands: OnceLock<Bands>,
    looking: AtomicBool,
    /// a shared lock on the cache file tells every rustcut that it is in use
    _file: std::fs::File,
}

pub const PEAK: i64 = SR / 100;

impl Pcm {
    pub(super) fn load(path: &Path) -> std::io::Result<Pcm> {
        // Windows only lets a writable file get a new date
        let f = std::fs::File::options().read(true).write(true).open(path).or_else(|_| std::fs::File::open(path))?;
        let _ = f.try_lock_shared();
        let _ = f.set_modified(std::time::SystemTime::now()); // the cache drops what was not used for longest
        // an empty file can not be mapped
        let map = if f.metadata()?.len() >= 4 { Some(unsafe { Mmap::map(&f)? }) } else { None };
        let mut pcm = Pcm { map, peaks: vec![], bands: OnceLock::new(), looking: AtomicBool::new(false), _file: f };
        pcm.peaks = pcm
            .samples()
            .chunks(PEAK as usize)
            .map(|c| (c.iter().map(|s| s[0].unsigned_abs().max(s[1].unsigned_abs())).max().unwrap() >> 7).min(255) as u8)
            .collect();
        Ok(pcm)
    }
    pub fn samples(&self) -> &[[i16; 2]] {
        self.map.as_ref().map_or(&[], |m| bytemuck::cast_slice(&m[..m.len() / 4 * 4]))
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

/// where the decoded sound of a file is kept
fn place(path: &Path, sound: u8, mono: bool, speed: f64, repairs: u64) -> Result<PathBuf, String> {
    use std::hash::{Hash, Hasher};
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let mut h = std::hash::DefaultHasher::new();
    (path, meta.len(), meta.modified().ok(), speed.to_bits(), sound, mono).hash(&mut h);
    if repairs != 0 {
        repairs.hash(&mut h);
    }
    Ok(cache_dir().join(format!("{:016x}.pcm", h.finish())))
}

/// the sound with everything that was painted on its spectrogram done to it
pub(super) fn repaired(path: &Path, sound: u8, mono: bool, speed: f64, c: &Clip) -> Result<Pcm, String> {
    let file = place(path, sound, mono, speed, c.repairs_key())?;
    if let Ok(p) = Pcm::load(&file) {
        return Ok(p);
    }
    let part = file.with_extension(format!("{}.part", std::process::id()));
    let work = || -> std::io::Result<()> {
        drop(decode(path, sound, mono, 1.0).map_err(std::io::Error::other)?);
        let plain = place(path, sound, mono, 1.0, 0).map_err(std::io::Error::other)?;
        std::fs::write(&part, [])?;
        std::io::copy(&mut std::fs::File::open(plain)?, &mut std::fs::File::create(&part)?)?;
        let f = std::fs::File::options().read(true).write(true).open(&part)?;
        if f.metadata()?.len() < 4 {
            return Ok(());
        }
        let mut map = unsafe { MmapMut::map_mut(&f)? };
        let whole = map.len() / 4 * 4;
        c.repairs.iter().for_each(|r| repair(bytemuck::cast_slice_mut(&mut map[..whole]), r));
        map.flush()
    };
    if let Err(e) = work() {
        let _ = std::fs::remove_file(&part);
        return Err(plain(&e));
    }
    if speed != 1.0 {
        let slow = file.with_extension(format!("{}s.part", std::process::id()));
        let r = convert(ffmpeg().args(["-f", "s16le", "-ar", "48000", "-ac", "2", "-i"]).arg(input(&part)), &tempo(speed), &slow);
        let _ = std::fs::remove_file(&part);
        r?;
        std::fs::rename(&slow, &file).map_err(|e| e.to_string())?;
    } else {
        std::fs::rename(&part, &file).map_err(|e| e.to_string())?;
    }
    Pcm::load(&file).map_err(|e| e.to_string())
}

pub(super) fn decode(path: &Path, sound: u8, mono: bool, speed: f64) -> Result<Pcm, String> {
    let file = place(path, sound, mono, speed, 0)?;
    if let Ok(p) = Pcm::load(&file) {
        return Ok(p);
    }
    let part = file.with_extension(format!("{}.part", std::process::id()));
    let mut af = String::from("aresample=48000:async=1:first_pts=0");
    if mono {
        // ffmpeg would make it 3 dB quieter on its way to two speakers
        af += ",pan=stereo|c0=c0|c1=c0";
    }
    if speed != 1.0 {
        af += &format!(",{}", tempo(speed));
    }
    convert(ffmpeg().arg("-i").arg(input(path)).args(["-map", &format!("0:a:{sound}")]), &af, &part)?;
    std::fs::rename(&part, &file).map_err(|e| e.to_string())?;
    Pcm::load(&file).map_err(|e| e.to_string())
}

/// the filters for another speed
fn tempo(speed: f64) -> String {
    if (speed - 1.0).abs() < 0.003 {
        // the clock of another device: nobody hears a pitch that is off by 1/20 of a semitone, but they would
        // hear the seams of atempo. Rates are whole numbers, so look for the best pair.
        let error = |out: u32| ((out as f64 * speed).round() / out as f64 - speed).abs();
        let out = (40_000..60_000).min_by(|a, b| error(*a).total_cmp(&error(*b))).unwrap();
        return format!("asetrate={},aresample={out},asetrate=48000", (out as f64 * speed).round());
    }
    let mut s = speed;
    let mut af = String::new();
    while s < 0.5 {
        af += "atempo=0.5,";
        s *= 2.0;
    }
    af + &format!("atempo={s}")
}

fn convert(c: &mut std::process::Command, af: &str, to: &Path) -> Result<(), String> {
    let out = c
        .args(["-af", af, "-ac", "2", "-f", "s16le"])
        .arg(to)
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| format!("could not start ffmpeg: {e}"))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(to);
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(())
}
