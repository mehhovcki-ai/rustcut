//! The music of our own templates. It is computed, so it belongs to nobody, takes no room in the program, and its beats are
//! known to the sample: the first one is at 0.
use crate::model::{Beats, SR};
use std::f32::consts::TAU;

/// A song as a list of bars. Each string says what plays in every bar, a letter for each instrument:
/// `k` kick, `s` clap, `h` hats, `b` bass, `p` chords, `a` melody, `r` a riser that leads to the next bar, `x` a deep hit.
pub struct Song {
    pub bpm: f64,
    /// four notes for each bar, the lowest first, as piano keys (60 is the middle C). They go round.
    pub chords: &'static [[u8; 4]],
    pub bars: &'static [&'static str],
    /// sixteenths of a bar, "x" is a hit
    pub kick: &'static str,
    pub bass: &'static str,
    /// which note of the chord comes on each sixteenth, 4 to 7 are an octave higher, "." is none
    pub melody: &'static str,
}

fn pitch(note: u8) -> f32 {
    440.0 * 2f32.powf((note as f32 - 69.0) / 12.0)
}

/// the same noise on every computer
struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// a saw out of its lowest tones, so it does not hiss
fn saw(phase: f32, tones: usize) -> f32 {
    (1..=tones).map(|n| (phase * n as f32 * TAU).sin() / n as f32).sum::<f32>() * 0.6
}

struct Mix {
    out: Vec<[f32; 2]>,
    wet: Vec<[f32; 2]>,
    noise: Noise,
}

impl Mix {
    /// Adds a sound of `secs` from `at`. `side` goes from -1 to 1, `room` is how much of it echoes.
    fn add(&mut self, at: f64, secs: f64, side: f32, room: f32, mut sound: impl FnMut(f32, f32) -> f32) {
        let from = (at * SR as f64).round() as usize;
        let gain = [(1.0 - side).min(1.0), (1.0 + side).min(1.0)];
        for i in 0..(secs * SR as f64) as usize {
            let Some(o) = self.out.get_mut(from + i) else { break };
            let v = sound(i as f32 / SR as f32, self.noise.next());
            for s in 0..2 {
                o[s] += v * gain[s];
                self.wet[from + i][s] += v * gain[s] * room;
            }
        }
    }

    /// four echoes that feed themselves on each side, and not the same ones
    fn echo(&mut self) {
        for s in 0..2 {
            for (n, late) in [1557usize, 1617, 1491, 1422].into_iter().enumerate() {
                let mut line = vec![0f32; late * 2 + s * 46];
                let (len, mut low) = (line.len(), 0.0);
                for i in 0..self.out.len() {
                    let was = line[i % len];
                    low += (was - low) * 0.35;
                    line[i % len] = self.wet[i][s] + low * (0.82 - n as f32 * 0.01);
                    self.out[i][s] += was * 0.22;
                }
            }
        }
    }
}

impl Song {
    pub fn secs(&self) -> f64 {
        self.bars.len() as f64 * 240.0 / self.bpm
    }

    pub fn beats(&self) -> Beats {
        Beats { at: (0..self.bars.len() * 4).map(|i| i as f64 * 60.0 / self.bpm).collect(), bar: 4, first: 0 }
    }

    /// all of it, with two seconds in which it rings out
    pub fn play(&self) -> Vec<[f32; 2]> {
        let n = ((self.secs() + 2.0) * SR as f64) as usize;
        let mut m = Mix { out: vec![[0.0; 2]; n], wet: vec![[0.0; 2]; n], noise: Noise(0x2545_f491) };
        let step = 15.0 / self.bpm;
        let hits = |pattern: &'static str| pattern.bytes().enumerate().filter(|h| h.1 != b'.').map(|(i, h)| (i as f64 * step, h));
        for (n, bar) in self.bars.iter().enumerate() {
            let (at, long) = (n as f64 * 16.0 * step, 16.0 * step);
            let chord = self.chords[n % self.chords.len()];
            let has = |c: char| bar.contains(c);
            let beat = 4.0 * step as f32;
            let duck = |t: f32| if has('k') { 1.0 - 0.75 * (-(t % beat) * 9.0).exp() } else { 1.0 };
            if has('k') {
                for (t, _) in hits(self.kick) {
                    m.add(at + t, 0.4, 0.0, 0.0, |t, z| {
                        let body = (TAU * (46.0 * t + 3.4 * (1.0 - (-t * 34.0).exp()))).sin() * (-t * 7.5).exp();
                        body * 0.95 + z * 0.25 * (-t * 260.0).exp()
                    });
                }
            }
            if has('s') {
                for t in [4.0, 12.0] {
                    let mut last = 0.0;
                    m.add(at + t * step, 0.3, 0.0, 0.35, |t, z| {
                        let hiss = z - last * 0.6;
                        last = z;
                        // three hands that are not quite together
                        let hands = if t < 0.022 { 1.0 - (t % 0.011) / 0.011 } else { (-(t - 0.022) * 19.0).exp() };
                        (hiss * 0.33 + (TAU * 190.0 * t).sin() * 0.2 * (-t * 30.0).exp()) * hands
                    });
                }
            }
            if has('h') {
                for i in 0..16 {
                    let open = i % 4 == 2;
                    let (fall, loud) = if open { (22.0, 0.16) } else { (75.0, if i % 2 == 0 { 0.1 } else { 0.05 }) };
                    let mut last = [0.0; 2];
                    m.add(at + i as f64 * step, 0.2, 0.25, 0.05, |t, z| {
                        let v = z - 2.0 * last[0] + last[1];
                        last = [z, last[0]];
                        v * 0.5 * loud * (-t * fall).exp()
                    });
                }
            }
            if has('b') {
                let f = pitch(chord[0] - 12);
                for (t, _) in hits(self.bass) {
                    let from = t as f32;
                    m.add(at + t, step * 1.9, 0.0, 0.0, |t, _| {
                        let on = (t * 300.0).min(1.0) * ((step as f32 * 1.9 - t) * 60.0).clamp(0.0, 1.0);
                        ((f * t * TAU).sin() * 0.6 + saw(f * t, 7) * 0.4 * (-t * 5.0).exp()) * on * 0.5 * duck(from + t)
                    });
                }
            }
            if has('p') {
                for (i, note) in chord.into_iter().enumerate() {
                    for (side, off) in [(-0.7, 0.997), (0.7, 1.003)] {
                        let f = pitch(note) * off;
                        m.add(at, long + 0.5, side, 0.5, |t, _| {
                            let on = (t * 6.0).min(1.0) * ((long as f32 + 0.5 - t) * 2.0).clamp(0.0, 1.0);
                            let bright = 0.5 + 0.5 * (t / long as f32 * TAU * 0.5).sin();
                            let v = saw(f * t + i as f32 * 0.21, 3)
                                + bright * (saw(f * t + i as f32 * 0.21, 9) - saw(f * t + i as f32 * 0.21, 3));
                            v * on * 0.055 * duck(t)
                        });
                    }
                }
            }
            if has('a') {
                for (i, (t, h)) in hits(self.melody).enumerate() {
                    let n = (h - b'0') as usize;
                    let f = pitch(chord[n % 4] + 12 + 12 * (n / 4) as u8);
                    let side = if i % 2 == 0 { -0.35 } else { 0.35 };
                    for (late, loud, side) in [(0.0, 0.2, side), (3.0 * step, 0.07, -side)] {
                        m.add(at + t + late, 0.9, side, 0.4, |t, _| {
                            let ring = 1.6 * (-t * 9.0).exp() * (TAU * f * 2.0 * t).sin();
                            (TAU * f * t + ring).sin() * (t * 900.0).min(1.0) * (-t * 5.5).exp() * loud
                        });
                    }
                }
            }
            if has('r') {
                let mut low = 0.0;
                m.add(at, long, 0.0, 0.3, |t, z| {
                    let x = t / long as f32;
                    low += (z - low) * (0.02 + 0.5 * x * x);
                    low * 0.35 * x * x
                });
            }
            if has('x') {
                m.add(at, 2.4, 0.0, 0.3, |t, z| {
                    let deep = (TAU * (34.0 * t + 2.2 * (1.0 - (-t * 14.0).exp()))).sin() * (-t * 1.7).exp();
                    deep * 0.8 + z * 0.2 * (-t * 7.0).exp()
                });
            }
        }
        m.echo();
        let top = m.out.iter().flatten().fold(0f32, |a, v| a.max(v.abs())).max(1e-6);
        let k = 1.7 / top;
        let mut out: Vec<[f32; 2]> = m.out.into_iter().map(|f| f.map(|v| (v * k).tanh() * 0.88)).collect();
        let fade = (1.5 * SR as f64) as usize;
        let n = out.len();
        out[n - fade..].iter_mut().enumerate().for_each(|(i, f)| f.iter_mut().for_each(|v| *v *= 1.0 - i as f32 / fade as f32));
        out
    }

    /// as a sound file
    pub fn wav(&self) -> Vec<u8> {
        let sound = self.play();
        let (size, rate) = (sound.len() as u32 * 4, SR as u32);
        let head = [&b"RIFF"[..], &(size + 36).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &[1, 0, 2, 0], &rate.to_le_bytes()];
        let mut out = head.concat();
        out.extend([&(rate * 4).to_le_bytes()[..], &[4, 0, 16, 0], b"data", &size.to_le_bytes()].concat());
        out.extend(sound.iter().flatten().flat_map(|v| ((v * 32767.0).round() as i16).to_le_bytes()));
        out
    }
}
