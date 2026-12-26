use crate::audio::repair::repair;
use crate::audio::{Bands, Bank, Heard, Mixer, bands};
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
    /// How much louder it is than its samples. Above 1 only for the mix of a timeline that would not fit into them.
    pub gain: f32,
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
        let gain = std::fs::read(path.with_extension("gain")).ok().and_then(|b| Some(f32::from_le_bytes(b.try_into().ok()?)));
        let gain = gain.unwrap_or(1.0);
        let mut pcm = Pcm {
            map,
            channels,
            gain,
            peaks: vec![],
            bands: OnceLock::new(),
            looking: AtomicBool::new(false),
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
        convert(ffmpeg().args(["-copyts", "-i"]).arg(input(path)).args(["-map", &sound]), &af, count, part).map(|_| 1.0)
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
        let _all = bank.wait_all(q, &AtomicBool::new(false))?;
        let say = |e: std::io::Error| crate::model::plain(&e);
        let mut gain = 1f32;
        loop {
            let mut f = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(part).map_err(say)?);
            let (mut mixer, mut top) = (Mixer::new(None), 0f32);
            let (mut at, end) = (0, q.fps.sample(q.duration()));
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
    cache_file(&file, channels.max(2) as usize, make)
}

fn cache_file(file: &Path, count: usize, make: impl FnOnce(&Path, usize) -> Result<f32, String>) -> Result<Pcm, String> {
    use std::sync::Mutex;
    use std::sync::atomic::AtomicU64;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    static PUBLISH: Mutex<()> = Mutex::new(());

    if let Ok(p) = Pcm::load(file, count) {
        return Ok(p);
    }
    // A repair may request the original sound at the same time as another decoder in this process.
    let part = loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let part = file.with_extension(format!("{}-{n}.part", std::process::id()));
        match std::fs::File::create_new(&part) {
            Ok(_) => break part,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    };
    let made = make(&part, count).and_then(|gain| {
        // Only serialize publication. Making a repair or a compound mix can itself need the cache.
        let _lock = PUBLISH.lock().unwrap_or_else(|e| e.into_inner());
        if file.try_exists().map_err(|e| e.to_string())? {
            // Another worker's complete samples and their gain belong together.
            return std::fs::remove_file(&part).map_err(|e| e.to_string());
        }
        let level = file.with_extension("gain");
        // An interrupted earlier publication can leave its level behind without a sound.
        if gain != 1.0 || level.try_exists().map_err(|e| e.to_string())? {
            replace_file(&level, &gain.to_le_bytes()).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&part, file).map_err(|e| e.to_string())
    });
    if let Err(e) = made {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    Pcm::load(file, count).map_err(|e| e.to_string())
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
        .map_err(|e| format!("could not start ffmpeg: {e}"))?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

#[test]
fn concurrent_pcm_writers_keep_the_first_complete_samples_and_gain() {
    let dir = crate::media::tests::dir("pcm-publication");
    let file = dir.join("mix.pcm");
    let old = file.with_extension(format!("{}.part", std::process::id()));
    std::fs::write(&old, b"keep").unwrap();
    // Force the second decode to finish after the first has written its samples but before it publishes them.
    let pcm = cache_file(&file, 2, |part, _| {
        std::fs::write(part, [1; 4]).unwrap();
        let other = std::thread::scope(|s| {
            s.spawn(|| {
                cache_file(&file, 2, |second, _| {
                    assert_ne!(part, second);
                    std::fs::write(second, [2; 4]).unwrap();
                    Ok(2.0)
                })
            })
            .join()
            .unwrap()
            .unwrap()
        });
        assert_eq!(other.samples(), &[[514, 514]]);
        assert_eq!(other.gain, 2.0);
        assert_eq!(std::fs::read(part).unwrap(), [1; 4]);
        Ok(3.0)
    })
    .unwrap();
    assert_eq!(pcm.samples(), &[[514, 514]]);
    assert_eq!(pcm.gain, 2.0);
    assert_eq!(std::fs::read(&old).unwrap(), b"keep");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
    drop(pcm);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_failed_pcm_decode_only_removes_its_own_work_file() {
    let dir = crate::media::tests::dir("pcm-work-failure");
    let file = dir.join("mix.pcm");
    std::fs::write(file.with_extension("gain"), 4.0f32.to_le_bytes()).unwrap();
    let pcm = cache_file(&file, 2, |part, _| {
        std::fs::write(part, [3; 4]).unwrap();
        let failed = cache_file(&file, 2, |second, _| {
            assert_ne!(part, second);
            std::fs::write(second, [4; 4]).unwrap();
            Err("interrupted".to_owned())
        });
        assert_eq!(failed.err().as_deref(), Some("interrupted"));
        assert!(!file.exists());
        assert_eq!(std::fs::read(part).unwrap(), [3; 4]);
        Ok(1.0)
    })
    .unwrap();
    assert_eq!(pcm.samples(), &[[771, 771]]);
    assert_eq!(pcm.gain, 1.0);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    drop(pcm);
    std::fs::remove_dir_all(dir).unwrap();
}
