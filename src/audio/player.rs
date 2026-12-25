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
    ring: VecDeque<[f32; 2]>,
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
}

impl Play {
    /// the next sample for the sound card, silence when the mixer is behind
    fn take(&mut self) -> [f32; 2] {
        let v = self.ring.pop_front().filter(|_| self.playing).unwrap_or_default();
        if let Some(p) = self.parts.front_mut() {
            *p = (p.0 + self.speed, p.1 - 1);
            if p.1 == 0 {
                self.parts.pop_front();
            }
        }
        if self.heard.is_multiple_of(SR as usize / 20) {
            self.level = [[0.0; 2], self.level[0]];
        }
        self.heard += 1;
        self.level[0] = [self.level[0][0].max(v[0].abs()), self.level[0][1].max(v[1].abs())];
        v.map(|x| x.clamp(-1.0, 1.0))
    }
    fn start(&mut self, frame: i64, speed: i64) {
        // backwards from the end of the frame, so it is seen as long as the others
        let fps = self.project.fps;
        self.next = if speed < 0 { fps.sample(frame + 1) - 2 } else { fps.sample(frame) };
        self.speed = speed;
        self.ring.clear();
        self.parts.clear();
        self.turn += 1;
        self.playing = true;
        self.taken = Instant::now();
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
    fn put(&mut self, block: &[[f32; 2]]) {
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
    fn at(&self, mut since: usize) -> i64 {
        for &(at, n) in &self.parts {
            if since < n {
                return at + since as i64 * self.speed;
            }
            since -= n;
        }
        self.next
    }
}

/// Mix `out` as it sounds from sample `at` on at `speed`. Up to double speed, faster is only noise.
pub(super) fn mix_at(m: &mut Mixer, p: &Project, bank: &Bank, at: i64, speed: i64, wide: &mut Vec<[f32; 2]>, out: &mut [[f32; 2]]) {
    let n = speed.unsigned_abs() as usize;
    if n > 2 {
        out.fill([0.0; 2]);
        return;
    }
    wide.resize(out.len() * n, [0.0; 2]);
    m.mix(p, bank, at, speed.signum(), wide);
    for (o, v) in out.iter_mut().zip(wide.chunks_exact(n)) {
        *o = [0, 1].map(|side| v.iter().map(|v| v[side]).sum::<f32>() / n as f32);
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
            parts: VecDeque::new(),
            round: None,
            ring: VecDeque::with_capacity(SR as usize / 4),
            taken: Instant::now(),
            speed: 1,
            turn: 0,
            level: [[0.0; 2]; 2],
            heard: 0,
        };
        let p = Player(Arc::new(Mutex::new(play)), Arc::default());
        let me = p.clone();
        std::thread::spawn(move || {
            let broken = Arc::new(AtomicBool::new(false));
            let mut device = me.open(&broken);
            let mut tried = Instant::now();
            let mut block = vec![[0f32; 2]; 1024];
            let mut mixer = Mixer::new(Some(me.1.clone()));
            let mut wide = vec![];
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
                        (0..n).for_each(|_| _ = s.take());
                        s.taken += Duration::from_secs_f64(n as f64 / SR as f64);
                    }
                    (s.playing && s.ring.len() < SR as usize / 8).then(|| (s.project.clone(), s.next, s.speed, s.turn, s.room(1024)))
                };
                let Some((project, at, speed, turn, n)) = job else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                mix_at(&mut mixer, &project, &bank, at, speed, &mut wide, &mut block[..n]);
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
        // Windows converts to whatever the device runs at
        let config = cpal::StreamConfig { channels: 2, sample_rate: SR as u32, buffer_size: cpal::BufferSize::Default };
        let (me, broken) = (self.clone(), broken.clone());
        let fill = move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
            let mut s = me.0.lock().unwrap();
            for o in out.chunks_exact_mut(2) {
                o.copy_from_slice(&s.take());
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
        s.parts.clear();
        s.turn += 1;
        s.level = [[0.0; 2]; 2];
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
        // the card takes samples in lumps, glide between them
        let since = (s.taken.elapsed().as_secs_f64().min(0.03) * SR as f64) as usize;
        s.project.fps.frame_of_sample(s.at(since))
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
                let block: Vec<_> = (0..n as i64).map(|i| [(p.next + i * p.speed) as f32 / 1000.0; 2]).collect();
                p.put(&block);
            }
            // what the clock says is what is heard, now and a moment later
            let (now, soon) = (p.at(0), p.at(9));
            assert_eq!(p.take()[0], now as f32 / 1000.0);
            heard.push(now);
            assert_eq!(p.at(8), soon);
        }
        assert_eq!(heard[..want.len()], want, "at speed {speed}");
        if speed.abs() == 1 && next > 50 {
            assert_eq!(heard[..10], heard[50..], "the same after one round");
        }
    }
    // a round shorter than what is mixed ahead
    let mut p = play(1, 10, Some((10, 13)));
    (0..5).for_each(|_| p.put(&vec![[0.0; 2]; p.room(16)]));
    assert_eq!((0..7).map(|i| p.at(i)).collect::<Vec<_>>(), [10, 11, 12, 10, 11, 12, 10]);
}
