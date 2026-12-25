use crate::audio::record::Also;
use crate::audio::*;
use crate::model::*;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Play {
    project: Arc<Project>,
    playing: bool,
    /// next sample to mix
    next: i64,
    ring: VecDeque<Wide>,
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
}

impl Play {
    /// the next sample for the sound card, silence when the mixer is behind
    fn take(&mut self) -> Wide {
        let v = self.ring.pop_front().filter(|_| self.playing).unwrap_or_default();
        if self.heard.is_multiple_of(SR as usize / 20) {
            self.level = [[0.0; 2], self.level[0]];
        }
        let own = self.also.next(self.heard);
        self.heard += 1;
        let side = |c: usize| v.iter().skip(c).step_by(2).fold(self.level[0][c], |m, v| m.max(v.abs()));
        self.level[0] = [side(0), side(1)];
        let mut v = v;
        (v[0], v[1]) = (v[0] + own[0], v[1] + own[1]);
        v.map(|x| x.clamp(-1.0, 1.0))
    }
    /// the card takes samples in lumps, glide between them
    fn since(&self) -> f64 {
        self.taken.elapsed().as_secs_f64().min(0.03) * SR as f64
    }
    /// the sample of the project that is taken now
    fn at(&self) -> f64 {
        let left = self.ring.len() as f64;
        (self.next as f64 - (left - self.since().min(left)) * self.speed as f64).floor()
    }
    fn start(&mut self, frame: i64, speed: i64) {
        // backwards from the end of the frame, so it is seen as long as the others
        let fps = self.project.fps;
        self.next = if speed < 0 { fps.sample(frame + 1) - 2 } else { fps.sample(frame) };
        self.speed = speed;
        self.ring.clear();
        self.turn += 1;
        self.playing = true;
        self.taken = Instant::now();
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
pub struct Player(Arc<Mutex<Play>>, Arc<Meters>);

impl Player {
    pub fn new(bank: Bank) -> Player {
        let play = Play {
            project: Arc::default(),
            playing: false,
            next: 0,
            ring: VecDeque::with_capacity(SR as usize / 4),
            taken: Instant::now(),
            speed: 1,
            turn: 0,
            level: [[0.0; 2]; 2],
            heard: 0,
            channels: 2,
            also: Also::default(),
            late: 0.0,
        };
        let p = Player(Arc::new(Mutex::new(play)), Arc::default());
        let me = p.clone();
        std::thread::spawn(move || {
            let broken = Arc::new(AtomicBool::new(false));
            let mut device = me.open(&broken);
            let mut opened = Speakers::Stereo;
            let mut tried = Instant::now();
            let mut block = vec![Wide::default(); 1024];
            let mut mixer = Mixer::new(Some(me.1.clone()));
            let mut wide = vec![];
            loop {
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
                        (0..n).for_each(|_| _ = s.take());
                        s.taken += Duration::from_secs_f64(n as f64 / SR as f64);
                    }
                    (s.playing && s.ring.len() < SR as usize / 8).then(|| (s.project.clone(), s.next, s.speed, s.turn, s.channels))
                };
                let Some((project, at, speed, turn, channels)) = job else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                mix_at(&mut mixer, &project, &bank, at, speed, channels, &mut wide, &mut block);
                let mut s = me.0.lock().unwrap();
                if s.turn == turn {
                    s.ring.extend(&block);
                    s.next += block.len() as i64 * speed;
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
        s.playing = false;
        s.ring.clear();
        s.turn += 1;
        s.level = [[0.0; 2]; 2];
    }
    /// edits made while playing
    pub fn update(&self, project: &Arc<Project>) {
        let mut s = self.0.lock().unwrap();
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
