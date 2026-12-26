//! From the microphone into a file, and where on the timeline that belongs.
use crate::audio::*;
use crate::model::*;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// in the name of a file that is still being written, a crash leaves it behind
const UNFINISHED: &str = " (recording).wav";

#[derive(Clone, PartialEq, Debug)]
pub struct Mic {
    pub id: String,
    pub name: String,
}

/// All microphones, the one the system prefers first. Takes a moment, do not ask on the ui thread.
pub fn mics() -> Vec<Mic> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let mic = |d: cpal::Device| {
        let id = d.id().ok()?.to_string();
        Some(Mic { name: d.description().map_or_else(|_| id.clone(), |d| d.name().to_string()), id })
    };
    let first = host.default_input_device().and_then(mic);
    let all: Vec<Mic> = host.input_devices().into_iter().flatten().filter_map(mic).collect();
    let mut out: Vec<Mic> = first.into_iter().collect();
    for m in all {
        if !out.iter().any(|o| o.id == m.id) {
            out.push(m);
        }
    }
    if test_mic() {
        out.push(Mic { id: TEST.into(), name: "Test signal".into() });
    }
    out
}

/// a microphone for machines without one, to try the window: RUSTCUT_TEST_MIC=1 in a debug build
const TEST: &str = "test";
fn test_mic() -> bool {
    cfg!(test) || cfg!(debug_assertions) && std::env::var_os("RUSTCUT_TEST_MIC").is_some()
}

/// keeps a microphone open, dropping it closes it
pub enum Open {
    Real(#[allow(dead_code)] cpal::Stream),
    Test(Arc<AtomicBool>),
}

impl Drop for Open {
    fn drop(&mut self) {
        if let Open::Test(on) = self {
            on.store(false, Relaxed);
        }
    }
}

/// Open a microphone and hand everything it hears to `tape`. An empty id is the one the system prefers.
pub fn listen(id: &str, tape: &Tape, player: &Player) -> Result<Open, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    if id == TEST && test_mic() {
        return Ok(pretend(tape, player));
    }
    let host = cpal::default_host();
    let device = match id.parse::<cpal::DeviceId>() {
        Ok(id) => host.device_by_id(&id).ok_or(t!("This microphone is not plugged in. Choose another one."))?,
        _ => host.default_input_device().ok_or(t!("No microphone was found. Plug one in and look again."))?,
    };
    let config = device.default_input_config().map_err(|e| words(&e))?;
    let (channels, rate) = (config.channels() as usize, config.sample_rate());
    tape.lock().rate = rate;

    fn build<T: cpal::SizedSample>(
        d: &cpal::Device,
        c: cpal::StreamConfig,
        tape: &Tape,
        player: &Player,
    ) -> Result<cpal::Stream, cpal::Error>
    where
        f32: cpal::FromSample<T>,
    {
        let (channels, me, lost, player) = (c.channels as usize, tape.clone(), tape.clone(), player.clone());
        let mut block: Vec<Frame> = vec![];
        d.build_input_stream(
            c,
            move |data: &[T], info: &cpal::InputCallbackInfo| {
                let get = |v: T| <f32 as cpal::FromSample<T>>::from_sample_(v);
                block.clear();
                // of a mixer with many inputs the first two
                block.extend(data.chunks_exact(channels).map(|v| [get(v[0]), get(v[(channels > 1) as usize])]));
                let t = info.timestamp();
                let late = t.callback.checked_duration_since(t.capture).unwrap_or_default().min(Duration::from_millis(500));
                me.feed(&block, late.as_secs_f64(), &player);
            },
            move |e| {
                // it goes on after these
                if !matches!(e.kind(), cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied | cpal::ErrorKind::DeviceChanged) {
                    lost.lock().lost = Some(words(&e));
                }
            },
            None,
        )
    }
    use cpal::SampleFormat::*;
    let c = config.config();
    let stream = match config.sample_format() {
        F32 => build::<f32>(&device, c, tape, player),
        I16 => build::<i16>(&device, c, tape, player),
        I32 => build::<i32>(&device, c, tape, player),
        I24 => build::<cpal::I24>(&device, c, tape, player),
        U8 => build::<u8>(&device, c, tape, player),
        U16 => build::<u16>(&device, c, tape, player),
        F64 => build::<f64>(&device, c, tape, player),
        other => return Err(tf!("This microphone sends {other} sound, rustcut can not read that.")),
    }
    .map_err(|e| words(&e))?;
    stream.play().map_err(|e| words(&e))?;
    tape.lock().mono = channels == 1;
    Ok(Open::Real(stream))
}

/// what went wrong with a microphone, for people
fn words(e: &cpal::Error) -> String {
    use cpal::ErrorKind::*;
    let settings =
        t!("Open the Windows settings, Privacy & security, Microphone, and switch on \"Let desktop apps access your microphone\".");
    match e.kind() {
        PermissionDenied if cfg!(windows) => tf!("Windows does not let rustcut use the microphone. {settings}"),
        PermissionDenied if cfg!(target_os = "macos") => t!(
            "macOS does not let rustcut use the microphone. Open System Settings, Privacy & Security, Microphone, and switch rustcut on."
        )
        .into(),
        PermissionDenied => t!("The system does not let rustcut use the microphone.").into(),
        DeviceNotAvailable | StreamInvalidated => t!("The microphone can not be reached. Is it plugged in and switched on?").into(),
        DeviceBusy => t!("Another program uses this microphone alone. Close it and try again.").into(),
        HostUnavailable => t!("The sound system of this computer does not answer.").into(),
        // a refused microphone comes without a kind of its own there, and its text is in the language of the system
        _ if cfg!(windows) => tf!("The microphone could not be opened ({e}). If rustcut may not use it: {settings}"),
        _ => tf!("The microphone could not be opened: {e}"),
    }
}

/// speaks in a room without anybody
fn pretend(tape: &Tape, player: &Player) -> Open {
    let on = Arc::new(AtomicBool::new(true));
    let (go, tape, player) = (on.clone(), tape.clone(), player.clone());
    {
        let mut t = tape.lock();
        (t.rate, t.mono) = (SR as u32, true);
    }
    std::thread::spawn(move || {
        let (start, mut n) = (Instant::now(), 0i64);
        while go.load(Relaxed) {
            let to = (start.elapsed().as_secs_f64() * SR as f64) as i64;
            let block: Vec<Frame> = (n..to)
                .map(|i| {
                    let t = i as f32 / SR as f32;
                    let loud = (t * 2.3).sin().max(0.0) * (0.6 + 0.4 * (t * 0.7).sin());
                    [loud * 0.35 * ((t * 150.0 * std::f32::consts::TAU).sin() + 0.5 * (t * 450.0 * std::f32::consts::TAU).sin()); 2]
                })
                .collect();
            n = to;
            tape.feed(&block, 0.0, &player);
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    Open::Test(on)
}

/// Where the sound of a microphone goes: to the meter, to the speakers, and while recording into a file.
#[derive(Clone, Default)]
pub struct Tape(Arc<Mutex<Inner>>);

#[derive(Default)]
struct Inner {
    rate: u32,
    mono: bool,
    /// loudest since it was read last
    peak: Frame,
    /// anything but zeros so far
    alive: bool,
    fed: Option<Instant>,
    /// why no more sound comes
    lost: Option<String>,
    monitor: bool,
    /// where the resampling for the speakers stands
    between: f64,
    file: Option<Sender<Vec<Frame>>>,
    /// samples since the recording began
    count: i64,
    /// loudest of the recording
    top: Frame,
    marks: Marks,
    /// kept for measuring the delay, with the clock of the sound card
    probe: Option<(Vec<f32>, Marks)>,
}

/// At which sample of the project, or of the sound card, the recording began, as every block sees it. The first
/// numbers trust that nothing is delayed, the second ones what the sound system says about its delays.
#[derive(Default, Clone)]
struct Marks(Vec<(f64, f64)>);

impl Marks {
    fn add(&mut self, now: f64, count: i64, rate: u32, late: f64) {
        // the first minute is plenty
        if self.0.len() < 6000 {
            let start = now - count as f64 * SR as f64 / rate as f64;
            self.0.push((start, start - late * SR as f64));
        }
    }
    /// blocks come in lumps, the middle one is right within a millisecond or two
    fn start(&self) -> Option<(f64, f64)> {
        let mid = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v.get(v.len() / 2).copied()
        };
        Some((mid(self.0.iter().map(|m| m.0).collect())?, mid(self.0.iter().map(|m| m.1).collect())?))
    }
}

/// what the window shows while the microphone is open
#[derive(Clone, Debug, Default)]
pub struct Listening {
    pub peak: Frame,
    /// nothing but digital silence so far, a switch on it is off or the system blocks it
    pub dead: bool,
    pub lost: Option<String>,
}

/// a recording that goes on
pub struct Recording {
    pub path: PathBuf,
    tape: Tape,
    done: Receiver<Result<(), String>>,
    trouble: Option<String>,
}

/// a recording that is finished
#[derive(Debug, PartialEq)]
pub struct Finished {
    pub path: PathBuf,
    /// The sample of the project that was heard when the first sample was spoken. Nothing was playing when None.
    pub start: Option<i64>,
    /// a microphone on one side of a stereo input
    pub side: Channel,
    /// why it ended early, what came before is there
    pub trouble: Option<String>,
}

impl Tape {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap()
    }

    /// Sound from the microphone. The first of the samples was spoken `late` seconds before now.
    pub fn feed(&self, block: &[Frame], late: f64, player: &Player) {
        self.take(block, late + player.late(), player.sample(), player.card());
        let mut t = self.lock();
        if t.monitor && t.rate > 0 {
            let step = t.rate as f64 / SR as f64;
            let mut out = vec![];
            while t.between < block.len() as f64 {
                let (i, x) = (t.between as usize, t.between.fract() as f32);
                let (a, b) = (block[i], block[(i + 1).min(block.len() - 1)]);
                out.push([a[0] + (b[0] - a[0]) * x, a[1] + (b[1] - a[1]) * x]);
                t.between += step;
            }
            t.between -= block.len() as f64;
            drop(t);
            player.also(&out, true);
        }
    }

    /// `at` is the sample of the project that goes to the speakers now, `card` what the sound card has counted
    fn take(&self, block: &[Frame], late: f64, at: Option<f64>, card: f64) {
        let mut t = self.lock();
        let top = block.iter().fold([0f32; 2], |m, v| [m[0].max(v[0].abs()), m[1].max(v[1].abs())]);
        t.peak = [t.peak[0].max(top[0]), t.peak[1].max(top[1])];
        t.alive |= top != [0.0; 2];
        t.fed = Some(Instant::now());
        let (rate, count) = (t.rate.max(1), t.count);
        if t.file.as_ref().is_some_and(|f| f.send(block.to_vec()).is_ok()) {
            if let Some(at) = at {
                t.marks.add(at, count, rate, late);
            }
            t.count += block.len() as i64;
            t.top = [t.top[0].max(top[0]), t.top[1].max(top[1])];
        }
        if let Some((all, marks)) = &mut t.probe {
            marks.add(card, all.len() as i64, rate, 0.0);
            all.extend(block.iter().map(|v| (v[0] + v[1]) / 2.0));
        }
    }

    /// hear yourself
    pub fn monitor(&self, on: bool) {
        self.lock().monitor = on;
    }

    pub fn read(&self) -> Listening {
        let mut t = self.lock();
        // some systems just stop sending when it is unplugged
        if t.lost.is_none() && t.fed.is_some_and(|f| f.elapsed() > Duration::from_secs(2)) {
            t.lost = Some(t!("No sound comes from the microphone any more. Is it still plugged in?").into());
        }
        Listening { peak: std::mem::take(&mut t.peak), dead: t.fed.is_some() && !t.alive, lost: t.lost.clone() }
    }

    /// Record into a new file in `dir`, called `name` and a number.
    pub fn record(&self, dir: &Path, name: &str) -> Result<Recording, String> {
        let bad = |e: std::io::Error| tf!("Could not record into {}: {}", dir.display(), plain(&e));
        std::fs::create_dir_all(dir).map_err(bad)?;
        let free = |n: &u32| !dir.join(format!("{name} {n}.wav")).exists() && !dir.join(format!("{name} {n}{UNFINISHED}")).exists();
        let n = (1..100_000).find(free).ok_or(t!("This folder is full of recordings."))?;
        let path = dir.join(format!("{name} {n}{UNFINISHED}"));
        let file = File::options().write(true).create_new(true).open(&path).map_err(bad)?;
        let mut t = self.lock();
        let mut wav = Wav::new(file, t.rate, t.mono).map_err(bad)?;
        let (tx, rx) = channel::<Vec<Frame>>();
        let (say, done) = channel();
        std::thread::spawn(move || {
            // the file is closed when this is over, only then it can get another name on every system
            let write = move || -> std::io::Result<()> {
                while let Ok(block) = rx.recv() {
                    wav.push(&block)?;
                }
                wav.finish()
            };
            let _ = say.send(write().map_err(|e| tf!("The recording stopped: {}", plain(&e))));
        });
        (t.file, t.count, t.top, t.marks) = (Some(tx), 0, [0.0; 2], Marks::default());
        drop(t);
        Ok(Recording { path, tape: self.clone(), done, trouble: None })
    }
}

impl Recording {
    /// Why it can not go on: the disk is full or the microphone is gone. Then `stop` it, all that came before is kept.
    pub fn trouble(&mut self) -> Option<String> {
        if self.trouble.is_none() {
            self.trouble = self.done.try_recv().ok().and_then(|r| r.err()).or_else(|| self.tape.read_lost());
        }
        self.trouble.clone()
    }

    /// Close the file. `delay` is the measured time in seconds from the speakers through the air into the file,
    /// without it the delay the sound system claims is used.
    pub fn stop(mut self, delay: Option<f64>) -> Result<Finished, String> {
        let trouble = self.trouble();
        let (marks, top) = {
            let mut t = self.tape.lock();
            t.file = None; // the writer sees that and finishes
            (std::mem::take(&mut t.marks), t.top)
        };
        let end = self.done.recv_timeout(Duration::from_secs(10));
        let trouble = trouble.or_else(|| end.ok().and_then(|r| r.err()));
        let start = marks.start().map(|(plain, said)| delay.map_or(said, |d| plain - d * SR as f64).round() as i64);
        let quiet = |a: f32, b: f32| a < b * 0.01;
        let side = match top {
            [l, r] if quiet(r, l) => Channel::Left,
            [l, r] if quiet(l, r) => Channel::Right,
            _ => Channel::Both,
        };
        let path = finished(&self.path)?;
        Ok(Finished { path, start, side, trouble })
    }
}

impl Tape {
    fn read_lost(&self) -> Option<String> {
        let t = self.lock();
        t.lost.clone().or_else(|| {
            let gone = t.fed.is_some_and(|f| f.elapsed() > Duration::from_secs(2));
            gone.then(|| t!("No sound comes from the microphone any more. Is it still plugged in?").into())
        })
    }
}

/// give a recording its final name
pub fn finished(path: &Path) -> Result<PathBuf, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().replace(UNFINISHED, ".wav");
    let mut to = path.with_file_name(&name);
    for n in 2..1000 {
        if !to.exists() {
            break;
        }
        to = path.with_file_name(format!("{} ({n}).wav", name.trim_end_matches(".wav")));
    }
    // it is all there, just under the other name
    Ok(if std::fs::rename(path, &to).is_ok() { to } else { path.to_path_buf() })
}

/// recordings that a crash or a power cut left behind
pub fn left_behind(dir: &Path) -> Vec<PathBuf> {
    let all = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    let mine = all.filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(UNFINISHED)));
    // Another window may be writing one, that grows all the time. A lock would keep others from reading it on Windows.
    let old = |t: std::time::SystemTime| t.elapsed().is_ok_and(|e| e > Duration::from_secs(3));
    let still = |m: std::fs::Metadata| m.len() > HEAD as u64 && m.modified().is_ok_and(old);
    let mut found: Vec<PathBuf> = mine.filter(|p| p.metadata().is_ok_and(still)).collect();
    found.sort();
    found
}

const HEAD: usize = 44;

/// A sound file that is complete after every block. 24 bits, so a quiet voice can be made louder later.
pub(super) struct Wav {
    file: File,
    bytes: u64,
    mono: bool,
    synced: Instant,
}

impl Wav {
    pub(super) fn new(mut file: File, rate: u32, mono: bool) -> std::io::Result<Wav> {
        let wide = if mono { 3u16 } else { 6 };
        let mut h = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        h.extend(16u32.to_le_bytes());
        for v in [1, if mono { 1 } else { 2 }] {
            h.extend((v as u16).to_le_bytes());
        }
        h.extend(rate.to_le_bytes());
        h.extend((rate * wide as u32).to_le_bytes());
        h.extend([wide.to_le_bytes(), 24u16.to_le_bytes()].concat());
        h.extend(b"data\0\0\0\0");
        file.write_all(&h)?;
        Ok(Wav { file, bytes: 0, mono, synced: Instant::now() })
    }

    pub(super) fn push(&mut self, block: &[Frame]) -> std::io::Result<()> {
        let mut out = Vec::with_capacity(block.len() * 6);
        for v in block {
            for x in &v[..if self.mono { 1 } else { 2 }] {
                out.extend(&(((x.clamp(-1.0, 1.0) * 8_388_607.0) as i32) << 8).to_le_bytes()[1..]);
            }
        }
        if self.bytes + out.len() as u64 > u32::MAX as u64 - 100 {
            return Err(std::io::Error::other(t!("the file has reached 4 GB, start a new one")));
        }
        self.file.write_all(&out)?;
        self.bytes += out.len() as u64;
        self.sizes()?;
        // against a power cut
        if self.synced.elapsed() > Duration::from_secs(2) {
            self.synced = Instant::now();
            self.file.sync_data()?;
        }
        Ok(())
    }

    /// the header always tells how much there is
    fn sizes(&mut self) -> std::io::Result<()> {
        for (at, size) in [(4, self.bytes + 36), (40, self.bytes)] {
            self.file.seek(SeekFrom::Start(at))?;
            self.file.write_all(&(size as u32).to_le_bytes())?;
        }
        self.file.seek(SeekFrom::End(0)).map(drop)
    }

    pub(super) fn finish(self) -> std::io::Result<()> {
        self.file.sync_all()
    }
}

/// three rising whistles, nothing else in a room sounds like that
fn whistle() -> Vec<f32> {
    const LONG: usize = SR as usize / 5;
    let one = |i: usize| {
        let t = i as f32 / LONG as f32;
        let turn = std::f32::consts::TAU * 0.2 * (500.0 * t + 2500.0 * t * t);
        0.5 * turn.sin() * (std::f32::consts::PI * t).sin()
    };
    (0..3).flat_map(|_| (0..LONG).map(one).chain(std::iter::repeat_n(0.0, LONG / 2))).collect()
}

/// How long sound takes from the program out of the speakers and back through the microphone, in seconds.
/// Whistles, so it takes two seconds.
pub fn measure_delay(tape: &Tape, player: &Player) -> Result<f64, String> {
    let signal = whistle();
    tape.lock().probe = Some(Default::default());
    std::thread::sleep(Duration::from_millis(300));
    player.also(&signal.iter().map(|v| [*v; 2]).collect::<Vec<_>>(), false);
    std::thread::sleep(Duration::from_millis(1900));
    let (heard, marks) = tape.lock().probe.take().unwrap_or_default();
    let rate = tape.lock().rate.max(1) as f64;
    let out = player.also_at().ok_or(t!("The whistle could not be played."))? as f64;
    let (from, _) = marks.start().ok_or(t!("Nothing came from the microphone."))?;
    // to the clock of the project
    let step = rate / SR as f64;
    let at = |i: usize| {
        let (k, x) = ((i as f64 * step) as usize, (i as f64 * step).fract() as f32);
        Some(heard.get(k)? + (heard.get(k + 1)? - heard.get(k)?) * x)
    };
    let heard: Vec<f32> = (0..).map_while(at).collect();
    let found =
        find(&signal, &heard).ok_or(t!("The microphone did not hear the whistle. Turn the speakers up, or hold the headphones to it."))?;
    let delay = (from + found as f64 - out) / SR as f64;
    if (0.0..1.0).contains(&delay) { Ok(delay) } else { Err(t!("The delay could not be measured, try again.").into()) }
}

/// where in a recording a signal starts
pub(super) fn find(signal: &[f32], heard: &[f32]) -> Option<usize> {
    let fft = Fft::new((signal.len() + heard.len()).next_power_of_two().max(2));
    // both through one transform, see sync.rs
    let mut f: Vec<C> = (0..fft.len()).map(|i| [heard.get(i).copied().unwrap_or(0.0), signal.get(i).copied().unwrap_or(0.0)]).collect();
    fft.run(&mut f);
    let n = f.len();
    let mut c: Vec<C> = (0..n)
        .map(|k| {
            let (p, q) = (f[k], f[(n - k) % n]);
            let y = [(p[1] + q[1]) / 2.0, (q[0] - p[0]) / 2.0];
            mul([(p[0] + q[0]) / 2.0, (p[1] - q[1]) / 2.0], [y[0], -y[1]])
        })
        .collect();
    fft.back(&mut c);
    let r = &c[..heard.len().saturating_sub(signal.len() / 2)];
    let top = (0..r.len()).max_by(|a, b| r[*a][0].total_cmp(&r[*b][0]))?;
    let noise = (r.iter().map(|v| v[0] * v[0]).sum::<f32>() / r.len() as f32).sqrt();
    (r[top][0] > 8.0 * noise).then_some(top)
}

/// sound that is added to what the project plays: your own voice, or a test signal
#[derive(Default)]
pub(super) struct Also {
    ring: VecDeque<Frame>,
    /// what the sound card had counted when the last one began
    began: Option<usize>,
}

impl Also {
    pub(super) fn push(&mut self, v: &[Frame], live: bool) {
        if !live {
            self.began = None;
        }
        self.ring.extend(v);
        // clocks run apart, and an echo of yourself has to stay short
        let most = v.len() + SR as usize / 50;
        if live && self.ring.len() > most {
            self.ring.drain(..self.ring.len() - most);
        }
    }
    pub(super) fn next(&mut self, count: usize) -> Frame {
        let v = self.ring.pop_front();
        if v.is_some() && self.began.is_none() {
            self.began = Some(count);
        }
        v.unwrap_or_default()
    }
    pub(super) fn began(&self) -> Option<usize> {
        self.began
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    impl Tape {
        /// a microphone that a test speaks into
        pub fn fake(rate: u32, mono: bool) -> Tape {
            let t = Tape::default();
            (t.lock().rate, t.lock().mono) = (rate, mono);
            t
        }
        pub fn speak(&self, block: &[Frame], late: f64, at: Option<f64>) {
            self.take(block, late, at, 0.0);
        }
        pub fn unplug(&self) {
            self.lock().lost = Some("gone".into());
        }
    }

    #[test]
    fn a_full_disk_says_so() {
        if let Ok(f) = File::options().write(true).open("/dev/full") {
            let e = Wav::new(f, 48000, true).err().unwrap();
            assert_eq!(plain(&e), "the disk is full");
        }
    }
}
