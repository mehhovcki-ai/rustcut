use crate::audio::record::Also;
use crate::audio::scrub::{FADE, Piece, Scrub};
use crate::audio::*;
use crate::model::*;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// samples until playing is as loud as it should be, 2 ms: too short to hear, and no click
const SOFT: usize = FADE / 4;

struct Play {
    project: Arc<Project>,
    playing: bool,
    /// next sample to mix
    next: i64,
    ring: VecDeque<Wide>,
    /// which samples of the project are in the ring: where a part begins, and how many are left of it
    parts: VecDeque<(i64, usize)>,
    /// goes around between these two samples, the end not included
    round: Option<(i64, i64)>,
    /// samples of the project per sample heard: 1, 2 for double speed, below zero for backwards
    speed: i64,
    /// when the sound card last took samples
    taken: Instant,
    /// changes on every seek, so a mix that was under way is thrown out
    turn: u64,
    /// loudest samples before clipping: in the stretch of 50 ms that is playing, and in the one before
    level: [[f32; 2]; 2],
    heard: usize,
    /// speakers the sound card has and the project uses
    channels: usize,
    /// heard on top of the project, also while it stands still
    also: Also,
    /// seconds from handing samples to the sound card until they are heard, as the system says
    late: f64,
    /// what is heard while the playhead is moved by hand
    scrub: Scrub,
    /// samples since it began to play, the first ones come softly
    since_start: usize,
    /// how many samples the sound card takes at a time
    lump: usize,
}

impl Play {
    /// the next sample for the sound card, silence when the mixer is behind
    fn take(&mut self) -> Wide {
        let mut v = self.ring.pop_front().filter(|_| self.playing).unwrap_or_default();
        if self.playing && !self.parts.is_empty() && self.since_start < SOFT {
            self.since_start += 1;
            v = v.map(|v| v * self.since_start as f32 / SOFT as f32);
        }
        if let Some(own) = self.scrub.take() {
            v = std::array::from_fn(|c| v[c] + own[c]);
        }
        if let Some(p) = self.parts.front_mut() {
            *p = (p.0 + self.speed, p.1 - 1);
            if p.1 == 0 {
                self.parts.pop_front();
            }
        }
        if self.heard.is_multiple_of(SR as usize / 20) {
            self.level = [[0.0; 2], self.level[0]];
        }
        let own = self.also.next(self.heard);
        self.heard += 1;
        let side = |c: usize| v.iter().skip(c).step_by(2).fold(self.level[0][c], |m, v| m.max(v.abs()));
        self.level[0] = [side(0), side(1)];
        (v[0], v[1]) = (v[0] + own[0], v[1] + own[1]);
        v.map(|x| x.clamp(-1.0, 1.0))
    }
    /// the card takes samples in lumps, glide between them
    fn since(&self) -> f64 {
        self.taken.elapsed().as_secs_f64().min(0.03) * SR as f64
    }
    /// the sample of the project that is taken now
    fn at(&self) -> f64 {
        self.place(self.since() as usize) as f64
    }
    fn start(&mut self, frame: i64, speed: i64) {
        // backwards from the end of the frame, so it is seen as long as the others
        let fps = self.project.fps;
        self.next = if speed < 0 { fps.sample(frame + 1) - 2 } else { fps.sample(frame) };
        self.speed = speed;
        self.playing = true; // so that a piece from moving the playhead ends here too
        self.stop();
        self.since_start = 0;
        self.playing = true;
        self.taken = Instant::now();
    }
    /// no more of what was mixed ahead
    fn stop(&mut self) {
        if self.playing {
            self.scrub.let_go(&self.ring);
        }
        self.playing = false;
        self.ring.clear();
        self.parts.clear();
        self.turn += 1;
    }
}

impl Play {
    /// how many samples, `most` at a time, until it has to go around
    fn room(&self, most: usize) -> usize {
        let Some((from, to)) = self.round else { return most };
        let left = if self.speed > 0 { to - self.next } else { self.next - from + 1 };
        let step = self.speed.abs().max(1);
        ((left + step - 1) / step).clamp(1, most as i64) as usize
    }
    /// samples from `next` on are mixed
    fn put(&mut self, block: &[Wide]) {
        self.ring.extend(block);
        self.parts.push_back((self.next, block.len()));
        self.next += block.len() as i64 * self.speed;
        match self.round {
            Some((from, to)) if self.speed > 0 && self.next >= to => self.next = from,
            Some((from, to)) if self.speed < 0 && self.next < from => self.next = to - 1,
            _ => {}
        }
    }
    /// the sample that is heard `since` samples after the sound card took the last ones
    fn place(&self, mut since: usize) -> i64 {
        for &(at, n) in &self.parts {
            if since < n {
                return at + since as i64 * self.speed;
            }
            since -= n;
        }
        self.next
    }
}

/// Mix `out` as it sounds from sample `at` on at `speed`, for so many channels. Up to double speed, faster is only noise.
#[allow(clippy::too_many_arguments)]
pub(super) fn mix_at(m: &mut Mixer, p: &Project, bank: &Bank, at: i64, speed: i64, channels: usize, all: &mut Vec<f32>, out: &mut [Wide]) {
    let n = speed.unsigned_abs() as usize;
    out.fill(Wide::default());
    if n > 2 {
        return;
    }
    all.resize(out.len() * n * channels, 0.0);
    m.mix_to(p, bank, at, speed.signum(), all, channels);
    for (o, v) in out.iter_mut().zip(all.chunks_exact(n * channels)) {
        for (c, o) in o.iter_mut().enumerate().take(channels) {
            *o = v.iter().skip(c).step_by(channels).sum::<f32>() / n as f32;
        }
    }
}

/// Plays the project. The position comes from what the sound card has taken, and the picture follows it.
#[derive(Clone)]
pub struct Player(Arc<Mutex<Play>>, Arc<Meters>, Option<Arc<()>>);

impl Player {
    pub fn new(bank: Bank) -> Player {
        let play = Play {
            project: Arc::default(),
            playing: false,
            next: 0,
            parts: VecDeque::new(),
            round: None,
            ring: VecDeque::with_capacity(SR as usize / 4),
            taken: Instant::now(),
            speed: 1,
            turn: 0,
            level: [[0.0; 2]; 2],
            heard: 0,
            channels: 2,
            also: Also::default(),
            late: 0.0,
            scrub: Scrub::default(),
            since_start: 0,
            lump: 0,
        };
        // The worker and the device callback must not keep each other alive after the last editor drops.
        let clients = Arc::new(());
        let p = Player(Arc::new(Mutex::new(play)), Arc::default(), Some(clients));
        let alive = Arc::downgrade(p.2.as_ref().unwrap());
        let me = Player(p.0.clone(), p.1.clone(), None);
        std::thread::spawn(move || {
            let broken = Arc::new(AtomicBool::new(false));
            let mut device = me.open(&broken);
            let mut opened = Speakers::Stereo;
            let mut tried = Instant::now();
            let mut block = vec![Wide::default(); 1024];
            let mut mixer = Mixer::new(Some(me.1.clone()));
            let mut wide = vec![];
            let mut tap = Tap::open();
            while alive.strong_count() > 0 {
                if broken.swap(false, Ordering::Relaxed) {
                    device = None;
                }
                // more speakers than two are only asked for when the project has them
                let wanted = me.0.lock().unwrap().project.speakers;
                if wanted != opened {
                    drop(device.take()); // some cards let only one in at a time
                    opened = wanted;
                    device = me.open(&broken);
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
                        (0..n).for_each(|_| tap.put(s.take()));
                        s.taken += Duration::from_secs_f64(n as f64 / SR as f64);
                    } else if device.is_none() {
                        let n = if s.scrub.sounds() { (s.taken.elapsed().as_secs_f64() * SR as f64) as usize } else { 0 };
                        (0..n).for_each(|_| tap.put(s.take()));
                        s.taken = Instant::now();
                        if !s.scrub.sounds() {
                            tap.quiet();
                        }
                    }
                    let lump = s.lump;
                    if let Some(piece) = (!s.playing).then(|| s.scrub.due(lump)).flatten() {
                        let (project, channels) = (s.project.clone(), s.channels);
                        drop(s);
                        let mut raw = vec![Wide::default(); piece.needs()];
                        let mix = || mix_at(&mut mixer, &project, &bank, piece.at, piece.way, channels, &mut wide, &mut raw);
                        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(mix)).is_err() {
                            mixer = Mixer::new(Some(me.1.clone()));
                            raw.fill(Wide::default());
                        }
                        let mut s = me.0.lock().unwrap();
                        if !s.playing {
                            s.scrub.put(piece, &raw);
                        }
                        continue;
                    }
                    (s.playing && s.ring.len() < SR as usize / 8)
                        .then(|| (s.project.clone(), s.next, s.speed, s.turn, s.channels, s.room(1024)))
                };
                let Some((project, at, speed, turn, channels, n)) = job else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                // A bug in here must not end this thread: without it nothing ever plays again, and the picture waits for the sound.
                let mix = || mix_at(&mut mixer, &project, &bank, at, speed, channels, &mut wide, &mut block[..n]);
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(mix)).is_err() {
                    mixer = Mixer::new(Some(me.1.clone()));
                    block.fill(Wide::default());
                }
                let mut s = me.0.lock().unwrap();
                if s.turn == turn {
                    s.put(&block[..n]);
                }
            }
        });
        p
    }

    fn open(&self, broken: &Arc<AtomicBool>) -> Option<cpal::Stream> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let device = cpal::default_host().default_output_device()?;
        let wanted = self.0.lock().unwrap().project.speakers.channels().max(2);
        let there = device.default_output_config().map_or(2, |c| c.channels() as usize);
        // 7.1 on six speakers is folded to those, anything on fewer to two
        let channels = [8, 6, 2].into_iter().find(|n| *n <= wanted && *n <= there).unwrap_or(2);
        self.0.lock().unwrap().channels = channels;
        // Windows converts to whatever the device runs at
        let config = cpal::StreamConfig { channels: channels as u16, sample_rate: SR as u32, buffer_size: cpal::BufferSize::Default };
        let (me, broken) = (self.clone(), broken.clone());
        let fill = move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
            let t = info.timestamp();
            let mut s = me.0.lock().unwrap();
            s.late = t.playback.checked_duration_since(t.callback).unwrap_or_default().as_secs_f64().min(1.0);
            s.lump = out.len() / channels;
            for o in out.chunks_exact_mut(channels) {
                o.copy_from_slice(&s.take()[..channels]);
            }
            s.taken = Instant::now();
        };
        let stream = device.build_output_stream(config, fill, move |_| broken.store(true, Ordering::Relaxed), None).ok()?;
        stream.play().ok()?;
        Some(stream)
    }

    // the sound card waits for this lock, so an old project is freed only after letting go of it

    /// `speed` is how many samples of the project go into one that is heard, below zero backwards
    pub fn play(&self, mut project: Arc<Project>, frame: i64, speed: i64) {
        let mut s = self.0.lock().unwrap();
        std::mem::swap(&mut s.project, &mut project);
        s.start(frame, speed);
    }
    pub fn pause(&self) {
        let mut s = self.0.lock().unwrap();
        s.stop();
        s.level = [[0.0; 2]; 2];
    }
    /// The playhead was moved to this frame by hand while nothing plays: let it be heard, once. `way` -1 backwards.
    pub fn scrub(&self, mut project: Arc<Project>, frame: i64, way: i64) {
        let mut s = self.0.lock().unwrap();
        let fps = project.fps;
        std::mem::swap(&mut s.project, &mut project);
        s.scrub.go(Piece::new(fps, frame, way));
    }
    /// Edits made while playing, and the frames between which it goes around, the end not included. Going around
    /// is done here and not by a jump from outside, so there is no gap.
    pub fn update(&self, project: &Arc<Project>, round: Option<(i64, i64)>) {
        let mut s = self.0.lock().unwrap();
        s.round = round.map(|(a, b)| (project.fps.sample(a), project.fps.sample(b))).filter(|r| r.0 < r.1);
        if !Arc::ptr_eq(&s.project, project) {
            let old = std::mem::replace(&mut s.project, project.clone());
            drop(s);
            drop(old);
        }
    }
    pub fn frame(&self) -> i64 {
        let s = self.0.lock().unwrap();
        s.project.fps.frame_of_sample(s.at() as i64)
    }
    /// the sample of the project that goes to the sound card now, None unless it plays at normal speed
    pub fn sample(&self) -> Option<f64> {
        let s = self.0.lock().unwrap();
        // the mixer needs a moment after a jump, until then nothing moves
        (s.playing && s.speed == 1 && !s.ring.is_empty()).then(|| s.at())
    }
    /// samples the sound card has taken since the start
    pub fn card(&self) -> f64 {
        let s = self.0.lock().unwrap();
        s.heard as f64 + s.since()
    }
    /// see `Play::late`
    pub fn late(&self) -> f64 {
        self.0.lock().unwrap().late
    }
    /// Play something on top of the project. `live` sound drops what comes too late.
    pub fn also(&self, v: &[Frame], live: bool) {
        self.0.lock().unwrap().also.push(v, live);
    }
    /// what `card` said when the last sound that was not live began
    pub fn also_at(&self) -> Option<usize> {
        self.0.lock().unwrap().also.began()
    }
    /// levels of every track
    pub fn meters(&self) -> &Meters {
        &self.1
    }
    /// loudest sample left and right in the last moment, above 1 it clips
    pub fn level(&self) -> [f32; 2] {
        let l = self.0.lock().unwrap().level;
        [l[0][0].max(l[1][0]), l[0][1].max(l[1][1])]
    }
}

/// Without a sound card, what would go to one can be written to a file, as f32 for two speakers with all the silence
/// in between: RUSTCUT_HEAR=file. Only for trying things, so not in a release.
struct Tap(Option<(std::io::BufWriter<std::fs::File>, Instant, u64)>);

impl Tap {
    fn open() -> Tap {
        let file = std::env::var_os("RUSTCUT_HEAR").filter(|_| cfg!(debug_assertions));
        Tap(file.and_then(|f| Some((std::io::BufWriter::new(std::fs::File::create(f).ok()?), Instant::now(), 0))))
    }
    fn put(&mut self, v: Wide) {
        if let Some((f, _, n)) = &mut self.0 {
            let _ = std::io::Write::write_all(f, bytemuck::cast_slice(&v[..2]));
            *n += 1;
        }
    }
    /// nothing sounds now
    fn quiet(&mut self) {
        while self.0.as_ref().is_some_and(|(_, from, n)| *n < (from.elapsed().as_secs_f64() * SR as f64) as u64) {
            self.put(Wide::default());
        }
        self.0.iter_mut().for_each(|(f, ..)| _ = std::io::Write::flush(f));
    }
}

#[test]
fn going_around_leaves_no_gap() {
    let play = |speed, next, round| Play {
        project: Arc::default(),
        playing: true,
        next,
        ring: VecDeque::new(),
        parts: VecDeque::new(),
        round,
        taken: Instant::now(),
        speed,
        turn: 0,
        level: [[0.0; 2]; 2],
        heard: 0,
        channels: 2,
        also: Also::default(),
        late: 0.0,
        scrub: Scrub::default(),
        since_start: SOFT,
        lump: 0,
    };
    // samples carry their own number, 3 are always ready before some are taken
    for (speed, next, want) in [
        (1, 95, vec![95, 96, 97, 98, 99, 50, 51]),
        (2, 95, vec![95, 97, 99, 50, 52]),
        (-1, 52, vec![52, 51, 50, 99, 98]),
        // it begins before the part that is repeated
        (1, 47, vec![47, 48, 49, 50, 51]),
    ] {
        let mut p = play(speed, next, Some((50, 100)));
        let mut heard = vec![];
        while heard.len() < 60 {
            while p.ring.len() < 40 {
                let n = p.room(16);
                let block: Vec<_> = (0..n as i64).map(|i| Wide::from([(p.next + i * p.speed) as f32 / 1000.0; 8])).collect();
                p.put(&block);
            }
            // what the clock says is what is heard, now and a moment later
            let (now, soon) = (p.place(0), p.place(9));
            assert_eq!(p.take()[0], now as f32 / 1000.0);
            heard.push(now);
            assert_eq!(p.place(8), soon);
        }
        assert_eq!(heard[..want.len()], want, "at speed {speed}");
        if speed.abs() == 1 && next > 50 {
            assert_eq!(heard[..10], heard[50..], "the same after one round");
        }
    }
    // a round shorter than what is mixed ahead
    let mut p = play(1, 10, Some((10, 13)));
    (0..5).for_each(|_| p.put(&vec![Wide::default(); p.room(16)]));
    assert_eq!((0..7).map(|i| p.place(i)).collect::<Vec<_>>(), [10, 11, 12, 10, 11, 12, 10]);
}

#[test]
fn a_closed_player_releases_its_project() {
    let player = Player::new(Bank::default());
    let state = Arc::downgrade(&player.0);
    drop(player);
    let start = Instant::now();
    while state.strong_count() > 0 && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(state.strong_count(), 0);
}
