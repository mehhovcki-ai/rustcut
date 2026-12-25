use crate::media::{cache_dir, ffmpeg, input};
use crate::model::*;
use memmap2::Mmap;
use std::path::Path;

/// A decoded sound: 48 kHz i16, stereo unless all channels were asked for, mapped from a cache file so length does not cost memory.
/// ponytail: i16 clips sources louder than 0 dB, switch the cache to f32 if that is ever heard
pub struct Pcm {
    map: Option<Mmap>,
    pub channels: usize,
    /// loudest sample of every 10 ms, 0..255
    pub peaks: Vec<u8>,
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
        let mut pcm = Pcm { map, channels, peaks: vec![], _file: f };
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
}

pub(super) fn decode(path: &Path, sound: u8, channels: u8, speed: f64, tape: bool) -> Result<Pcm, String> {
    use std::hash::{Hash, Hasher};
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let mut h = std::hash::DefaultHasher::new();
    (path, meta.len(), meta.modified().ok(), speed.to_bits(), sound, channels, tape).hash(&mut h);
    let file = cache_dir().join(format!("{:016x}.pcm", h.finish()));
    let count = channels.max(2) as usize;
    if let Ok(p) = Pcm::load(&file, count) {
        return Ok(p);
    }
    let part = file.with_extension(format!("{}.part", std::process::id()));
    let mut af = String::from("aresample=48000:async=1:first_pts=0");
    if channels == 1 {
        // ffmpeg would make it 3 dB quieter on its way to two speakers
        af += ",pan=stereo|c0=c0|c1=c0";
    }
    // the file has no header: with more samples than it says it plays slower and lower, like a tape
    if tape {
        af += &format!(",aresample={}", (SR as f64 / speed).round());
    }
    // otherwise the pitch stays, at the price of small seams
    let mut s = if tape { 1.0 } else { speed };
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
        .args(["-map", &format!("0:a:{sound}"), "-af", &af, "-ac", &count.to_string(), "-f", "s16le"])
        .arg(&part)
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| format!("could not start ffmpeg: {e}"))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&part);
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    std::fs::rename(&part, &file).map_err(|e| e.to_string())?;
    Pcm::load(&file, count).map_err(|e| e.to_string())
}
