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
    /// when the sound card last took samples
    taken: Instant,
    /// changes on every seek, so a mix that was under way is thrown out
    turn: u64,
    level: [f32; 2],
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
            ring: VecDeque::new(),
            taken: Instant::now(),
            turn: 0,
            level: [0.0; 2],
        };
        let p = Player(Arc::new(Mutex::new(play)), Arc::default());
        let me = p.clone();
        std::thread::spawn(move || {
            let broken = Arc::new(AtomicBool::new(false));
            let mut device = me.open(&broken);
            let mut tried = Instant::now();
            let mut block = vec![[0f32; 2]; 1024];
            let mut mixer = Mixer::new(Some(me.1.clone()));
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
                mixer.mix(&project, &bank, at, &mut block);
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
    /// levels of every track
    pub fn meters(&self) -> &Meters {
        &self.1
    }
    pub fn level(&self) -> [f32; 2] {
        self.0.lock().unwrap().level
    }
}
