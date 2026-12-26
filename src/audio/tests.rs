use super::*;
mod alike;
mod cameras;
mod curves;
mod declip;
mod effects;
mod examples;
mod files;
mod listen;
mod mixing;
mod nested;
mod room;
mod scrub;
mod stems;
mod tape;
use crate::media::ffmpeg;
use crate::media::tests::dir;
use crate::model::*;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

mod tools;

/// a project made of sounds that are computed, in a folder that goes away again
pub struct Studio {
    pub dir: PathBuf,
    pub p: Project,
    pub bank: Bank,
}

impl Drop for Studio {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Studio {
    pub fn new(name: &str) -> Studio {
        let mut p = Project { tracks: vec![], magnetic: false, ..Default::default() };
        p.master.limiter = false;
        Studio { dir: dir(name), p, bank: Bank::default() }
    }
    /// a sound file, `wave` gets the number of the sample
    pub fn media(&mut self, secs: f32, wave: impl Fn(f32) -> f32) -> Id {
        let n = (secs * SR as f32) as usize;
        let data: Vec<[i16; 2]> = (0..n).map(|i| [(wave(i as f32) * 32767.0).round() as i16; 2]).collect();
        let id = self.p.id();
        let path = self.dir.join(format!("{id}.wav"));
        let size = (n * 4) as u32;
        let mut f = [b"RIFF", &(size + 36).to_le_bytes()[..], b"WAVEfmt ", &16u32.to_le_bytes(), &[1, 0, 2, 0]].concat();
        f.extend([48000u32.to_le_bytes(), 192000u32.to_le_bytes(), [4, 0, 16, 0], *b"data", size.to_le_bytes()].concat());
        f.extend_from_slice(bytemuck::cast_slice(&data));
        std::fs::write(&path, f).unwrap();
        self.p.media.push(Media { id, ..crate::media::probe(&path).unwrap() });
        id
    }
    pub fn clip(&mut self, track: usize, media: Id, start: i64, len: i64, src: i64) -> &mut Clip {
        while self.p.tracks.len() <= track {
            self.p.add_track(TrackKind::Audio);
        }
        let id = self.p.id();
        let c = Clip { src_in: self.p.fps.secs(src), ..Clip::new(id, Kind::Media(media), start, len) };
        let clips = &mut self.p.tracks[track].clips;
        clips.push(c);
        clips.last_mut().unwrap()
    }
    fn tone(&mut self, track: usize, freq: f32, level: f32) {
        let m = self.media(4.0, |i| level * (TAU * freq * i / SR as f32).sin());
        self.clip(track, m, 0, 120, 0);
    }
    fn mix(&self, from: i64, n: usize, block: usize) -> Vec<Frame> {
        self.bank.wait_all(&self.p, &AtomicBool::new(false)).unwrap();
        let mut out = vec![[0f32; 2]; n];
        let mut m = Mixer::new(None);
        for (i, b) in out.chunks_mut(block).enumerate() {
            assert!(m.mix(&self.p, &self.bank, from + (i * block) as i64, 1, b));
        }
        out
    }
    /// how loud half a second in the middle is, left and right
    fn level(&self) -> [f32; 2] {
        rms(&self.mix(SR, SR as usize / 2, 1000))
    }
}

fn rms(v: &[Frame]) -> [f32; 2] {
    [0, 1].map(|c| (v.iter().map(|x| (x[c] as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt() as f32)
}
fn near(a: f32, b: f32, by: f32) {
    assert!((a - b).abs() <= by, "{a} should be {b}");
}
/// the largest step from one sample to the next
fn jump(v: &[Frame]) -> f32 {
    v.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max)
}
/// repeatable noise, -1..1
fn noise(i: f32) -> f32 {
    let x = (i as u32).wrapping_mul(2654435761).rotate_left(13).wrapping_mul(2246822519);
    ((x ^ (x >> 15)) % 20001) as f32 / 10000.0 - 1.0
}
fn effect(fx: Fx) -> Effect {
    Effect::new(fx)
}

#[test]
fn volume_and_pan_follow_formulas() {
    let mut s = Studio::new("formulas");
    s.tone(0, 1000.0, 0.5);
    let plain = s.level()[0];
    let set = |s: &mut Studio, p: Param, text: &str| {
        let d = Drive { what: Address::Clip(p), by: Source::Formula(text.into()), factor: 1.0, offset: 0.0, replace: true };
        s.p.tracks[0].clips[0].set_drive(p.into(), Some(d));
    };
    set(&mut s, Param::Volume, "value / 2");
    near(s.level()[0], plain / 2.0, 1e-3);
    // on and off four times a second: half of the power is left
    set(&mut s, Param::Volume, "if(time * 4 % 1 < 0.5, 100, 0)");
    near(s.level()[0], plain / 2f32.sqrt(), 5e-3);
    // cut into blocks of any size it is the same
    assert!(s.mix(4000, 9000, 9000) == s.mix(4000, 9000, 337));
    set(&mut s, Param::Volume, "value");
    set(&mut s, Param::Pan, "-100");
    let l = s.level();
    assert!(l[0] > 0.3 && l[1] < 1e-4, "{l:?}");
    // a broken one leaves the sound as it was
    set(&mut s, Param::Volume, "value *");
    set(&mut s, Param::Pan, "bass");
    near(s.level()[0], plain, 1e-3);
}

#[test]
fn faders_and_pan() {
    let mut s = Studio::new("faders");
    s.tone(0, 1000.0, 0.5);
    let plain = s.level();
    near(plain[0], 0.5 / 2f32.sqrt(), 1e-3);
    // nothing in the way changes nothing, and the limiter does not delay the sound
    s.p.master.limiter = true;
    let out = s.mix(0, 48000, 777);
    for (i, v) in out.iter().enumerate().skip(200) {
        near(v[0], 0.5 * (TAU * 1000.0 * i as f32 / SR as f32).sin(), 1e-3);
    }
    s.p.master.limiter = false;
    s.p.tracks[0].volume = from_db(-6.0);
    s.p.master.volume = from_db(3.0);
    near(to_db(s.level()[0] / plain[0]), -3.0, 0.01);
    (s.p.tracks[0].volume, s.p.master.volume) = (1.0, 1.0);
    // the power of both sides together stays the same
    for (pan, l, r) in [(-1.0, 3.01, -200.0), (-0.5, 2.323, -5.333), (0.0, 0.0, 0.0), (1.0, -200.0, 3.01)] {
        s.p.tracks[0].pan = pan;
        let v = s.level().map(|v| v / plain[0]);
        near(v[0] * v[0] + v[1] * v[1], 2.0, 0.01);
        near(to_db(v[0]), l, 0.01);
        near(to_db(v[1]), r, 0.01);
    }
}

#[test]
fn a_clip_that_is_off_is_silent() {
    let mut s = Studio::new("off");
    s.tone(0, 1000.0, 0.5);
    let c = &mut s.p.tracks[0].clips[0];
    c.off = true;
    // a cut in the middle, one half on
    let id = c.id;
    let right = s.p.split(id, 60).unwrap();
    s.p.clip_mut(right).unwrap().off = false;
    s.p.clip_mut(right).unwrap().sound_effects = vec![effect(first_six()[0].fx.clone())];
    s.p.clip_mut(id).unwrap().sound_effects = s.p.clip(right).unwrap().sound_effects.clone();
    let out = s.mix(0, 4 * SR as usize, 1000);
    let (a, b) = out.split_at(2 * SR as usize);
    assert!(rms(&a[..95_000])[0] == 0.0 && rms(&b[1000..95_000])[0] > 0.1, "{:?} {:?}", rms(a), rms(b));
}

#[test]
fn solo_and_mute() {
    let mut s = Studio::new("solo");
    for (t, f) in [500.0, 1000.0, 2000.0].into_iter().enumerate() {
        s.tone(t, f, 0.1 * (1 << t) as f32);
    }
    let alone = |k: usize| 0.1 * (1 << k) as f32 / 2f32.sqrt();
    let all = |s: &Studio, on: [bool; 3]| {
        let power: f32 = (0..3).filter(|k| on[*k]).map(|k| alone(k).powi(2)).sum();
        near(s.level()[0], power.sqrt(), 1e-3);
    };
    all(&s, [true, true, true]);
    s.p.tracks[1].mute = true;
    all(&s, [true, false, true]);
    s.p.tracks[0].solo = true;
    all(&s, [true, false, false]);
    s.p.tracks[1].solo = true; // muted wins
    all(&s, [true, false, false]);
    s.p.tracks[1].mute = false;
    all(&s, [true, true, false]);
}

/// the effects rustcut started with
fn first_six() -> Vec<Effect> {
    Fx::all().into_iter().take(6).map(effect).collect()
}

/// a bit of everything
fn busy(name: &str) -> Studio {
    let mut s = Studio::new(name);
    let voice = s.media(4.0, |i| if (i / 9000.0) as i32 % 3 == 0 { 0.0 } else { 0.6 * (i * 0.031).sin() + 0.2 * noise(i) });
    let music = s.media(4.0, |i| 0.8 * (i * 0.009).sin() + 0.15 * noise(i + 7.0));
    s.clip(0, voice, 3, 50, 5).fade_in = 10;
    s.clip(0, voice, 53, 40, 60).trans = Some(Trans { sits: Sits::After, ..Trans::new("to_black", 9) });
    s.clip(1, music, 0, 100, 0);
    s.clip(2, music, 20, 30, 11).reverse = true;
    s.p.tracks[0].effects = first_six();
    s.p.tracks[0].effects[5].off = true;
    s.p.tracks[1].effects = preset("Voice warm");
    s.p.tracks[2].effects = preset("Hall");
    s.p.tracks[2].pan = 0.3;
    let id = s.p.track_id(0);
    s.p.tracks[1].duck.by = vec![id];
    s.p.master.limiter = true;
    s
}

#[test]
fn block_size_changes_nothing() {
    let s = busy("blocks");
    let n = 3 * SR as usize;
    let one = s.mix(0, n, n);
    assert!(peak(&one) > 0.3);
    for block in [100, 1024, 48000] {
        assert!(s.mix(0, n, block) == one, "{block}");
    }
}

#[test]
fn limiter_keeps_the_ceiling() {
    let mut s = busy("limiter");
    s.tone(3, 11990.0, 0.9); // peaks between the samples
    for t in &mut s.p.tracks {
        t.volume = LOUDEST;
    }
    let n = 3 * SR as usize;
    s.p.master.limiter = false;
    assert!(peak(&s.mix(0, n, 4096)) > 3.0);
    s.p.master.limiter = true;
    for ceiling in [-1.0, -6.0] {
        s.p.master.ceiling = ceiling;
        let out = s.mix(0, n, 4096);
        assert!(peak(&out) <= from_db(ceiling) * 1.00001, "{}", to_db(peak(&out)));
        let mut g = Gauge::default();
        g.push(&out);
        let top = g.read().peak;
        assert!(top < ceiling + 0.3 && top > ceiling - 1.0, "true peak {top}");
    }
}

/// dB an effect makes of a tone
fn through(e: &Effect, freq: f32, level: f32) -> f32 {
    let mut s = Stage::new(&e.fx, e.off, 0);
    let mut out = vec![];
    for n in 0..200 {
        let mut b: Chunk = std::array::from_fn(|i| [level * (TAU * freq * (n * CHUNK + i) as f32 / SR as f32).sin(); 2]);
        s.run(&e.fx, e.off, std::slice::from_mut(&mut b));
        if n >= 100 {
            out.extend(b);
        }
    }
    to_db(rms(&out)[1] * 2f32.sqrt() / level)
}

#[test]
fn equaliser_follows_theory() {
    let only = |i: usize, freq: f32, gain: f32, q: f32| {
        let mut e = Eq::default();
        e.bands[i] = Band { on: true, freq, gain, q };
        e
    };
    let flat = std::f32::consts::FRAC_1_SQRT_2;
    // band, its settings, then dB at some frequencies: half the gain at the corner of a shelf,
    // -3 dB at the corner of a cut and 12 dB less per octave
    let cases: [(Eq, &[(f32, f32)]); 6] = [
        (only(0, 200.0, 0.0, flat), &[(200.0, -3.01), (100.0, -12.3), (50.0, -24.1), (2000.0, 0.0)]),
        (only(1, 200.0, 8.0, flat), &[(200.0, 4.0), (20.0, 8.0), (4000.0, 0.0)]),
        (only(2, 1000.0, 9.0, 1.0), &[(1000.0, 9.0), (30.0, 0.0), (15000.0, 0.0)]),
        (only(3, 3000.0, -12.0, 3.0), &[(3000.0, -12.0), (100.0, 0.0)]),
        (only(4, 5000.0, -6.0, flat), &[(5000.0, -3.0), (200.0, 0.0), (20000.0, -6.0)]),
        (only(5, 1000.0, 0.0, flat), &[(1000.0, -3.01), (2000.0, -12.4), (100.0, 0.0)]),
    ];
    for (e, points) in cases {
        for &(f, db) in points {
            near(eq_db(&e, f), db, 0.15);
            near(through(&effect(Fx::Eq(e)), f, 0.25), db, 0.15);
        }
    }
    // the drawn curve is the sound, also with everything on
    let Fx::Eq(e) = preset("Phone")[0].fx else { panic!() };
    for f in [100.0, 700.0, 1700.0, 5000.0] {
        near(through(&effect(Fx::Eq(e)), f, 0.25), eq_db(&e, f), 0.15);
    }
}

#[test]
fn dynamics() {
    let c = Compressor { threshold: -20.0, ratio: 4.0, attack: 1.0, release: 300.0, makeup: 3.0 };
    // a tone at -8 is 12 over, 3 of them stay
    near(c.cut(-8.0), 9.0, 0.01);
    near(through(&effect(Fx::Compressor(c)), 1000.0, from_db(-8.0)), 3.0 - 9.0, 0.5);
    near(through(&effect(Fx::Compressor(c)), 1000.0, from_db(-40.0)), 3.0, 0.05);
    let g = effect(Fx::Gate(Gate { threshold: -40.0, floor: -50.0, release: 20.0, ..Default::default() }));
    near(through(&g, 300.0, from_db(-30.0)), 0.0, 0.05);
    near(through(&g, 300.0, from_db(-50.0)), -50.0, 0.5);
    let d = effect(Fx::DeEsser(DeEsser { freq: 6000.0, threshold: -30.0, amount: 10.0 }));
    near(through(&d, 300.0, 0.5), 0.0, 0.1);
    near(through(&d, 9000.0, 0.5), -10.0, 1.0);
    near(through(&d, 9000.0, 0.02), 0.0, 0.05);
    let mut off = g;
    off.off = true;
    assert_eq!(through(&off, 300.0, 0.001), through(&effect(Fx::Eq(Eq::default())), 300.0, 0.001));
}

#[test]
fn echoes_come_and_go() {
    let run = |fx: Fx| {
        let (e, mut all) = (effect(fx), vec![]);
        let mut s = Stage::new(&e.fx, false, 0);
        for n in 0..1200 {
            let mut b = [[0f32; 2]; CHUNK];
            if n < 20 {
                b = std::array::from_fn(|i| [0.5 * noise(((n * CHUNK + i) / 8) as f32); 2]);
            }
            s.run(&e.fx, false, std::slice::from_mut(&mut b));
            all.extend(b);
        }
        all
    };
    let at = |v: &[Frame], ms: usize| to_db(rms(&v[ms * 48..(ms + 100) * 48])[0]);
    // 60 dB in the length it was asked for
    let r = run(Fx::Reverb(Reverb { decay: 2.0, tone: 16000.0, mix: 1.0, before: 0.0, kind: Space::Hall }));
    near(at(&r, 1200) - at(&r, 200), -30.0, 5.0);
    // the first echo and its first repeat
    let d = run(Fx::Delay(Delay { time: 1000.0, feedback: 0.5, tone: 16000.0, mix: 1.0, sides: false }));
    assert!(at(&d, 500) < -100.0);
    near(at(&d, 1000), to_db(0.5 / 3f32.sqrt()), 1.5);
    near(at(&d, 2000) - at(&d, 1000), -6.0, 1.5);
}

#[test]
fn ducking_goes_down_and_comes_back() {
    let mut s = Studio::new("duck");
    s.tone(0, 1000.0, 0.2);
    let voice = s.media(1.0, |i| 0.3 * (i * 0.05).sin());
    s.clip(1, voice, 45, 30, 0);
    let id = s.p.track_id(1);
    s.p.tracks[0].duck = Duck { by: vec![id], how: Ducking { amount: -12.0, down: 0.1, up: 0.2 } };
    let out = s.mix(0, 4 * SR as usize, 512);
    let at = |ms: usize| to_db(rms(&out[ms * 48..(ms + 20) * 48])[0] * 2f32.sqrt() / 0.2);
    near(at(1000), 0.0, 0.05);
    near(at(3300), 0.0, 0.05);
    s.p.tracks[1].volume = 0.02; // too quiet to count
    let calm = s.mix(0, 4 * SR as usize, 512);
    near(to_db(rms(&calm[96000..97000])[0] * 2f32.sqrt() / 0.2), 0.0, 0.1);
    s.p.tracks[1].volume = 1.0;
    s.p.tracks[1].pan = 1.0; // the voice only right, so the left side shows the ducked track
    let out = s.mix(0, 4 * SR as usize, 512);
    near(to_db(rms(&out[96000..97920])[0] * 2f32.sqrt() / 0.2), -12.0, 0.2);
}

#[test]
fn no_clicks() {
    let mut s = Studio::new("clicks");
    // half a period per second: cut anywhere it is far from zero
    let m = s.media(4.0, |i| 0.8 * (FRAC_PI_2 + i * 0.0001).sin());
    s.clip(0, m, 10, 20, 0);
    s.clip(0, m, 30, 20, 20); // goes on where the one before ends
    s.clip(0, m, 60, 10, 5);
    let faded = s.clip(0, m, 80, 20, 0);
    (faded.fade_in, faded.fade_out) = (5, 5);
    let out = s.mix(0, 4 * SR as usize, 1024);
    assert!(peak(&out) > 0.75);
    assert!(jump(&out) < 0.8 / 100.0, "{}", jump(&out));
    // no dip where the two touch
    let seam = 30 * 1600;
    near(out[seam][0], 0.8 * (FRAC_PI_2 + (20 * 1600) as f32 * 0.0001).sin(), 1e-3);
    // a clip that is silent does not count as a neighbour
    s.p.tracks[0].clips[1].muted = true;
    let out = s.mix(0, 4 * SR as usize, 1024);
    assert!(jump(&out) < 0.8 / 100.0, "{}", jump(&out));

    // faders, pan, mute and effects while it plays
    s.p.tracks[0].clips = vec![Clip { len: 110, ..s.p.tracks[0].clips[0].clone() }];
    s.p.tracks[0].clips[0].start = 0;
    let mut mixer = Mixer::new(None);
    let mut out = vec![[0f32; 2]; 3 * SR as usize];
    for (i, b) in out.chunks_mut(4096).enumerate() {
        let t = &mut s.p.tracks[0];
        match i {
            5 => t.volume = 0.1,
            10 => t.pan = -1.0,
            15 => t.mute = true,
            20 => t.mute = false,
            23 => t.effects = preset("Voice clear")[1..].to_vec(),
            26 => t.effects[0].off = true,
            29 => t.effects.clear(),
            32 => s.p.master.volume = 0.0,
            _ => {}
        }
        mixer.mix(&s.p, &s.bank, i as i64 * 4096, 1, b);
    }
    assert!(jump(&out[200..]) < 0.01, "{}", jump(&out[200..]));
}

/// what ffmpeg says about the same samples: loudness and true peak
fn ebur128(dir: &Path, v: &[Frame]) -> (f32, f32) {
    let f = dir.join("mix.f32");
    std::fs::write(&f, bytemuck::cast_slice(v)).unwrap();
    let o = std::process::Command::new(ffmpeg().get_program())
        .args(["-hide_banner", "-f", "f32le", "-ar", "48000", "-ac", "2", "-i"])
        .arg(&f)
        .args(["-af", "ebur128=peak=true", "-f", "null", "-"])
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&o.stderr).into_owned();
    let sum = &text[text.rfind("Summary:").expect(&text)..];
    let get = |k: &str| sum.split(k).nth(1).unwrap().split_whitespace().next().unwrap().parse().unwrap();
    (get("I:"), get("Peak:"))
}

#[test]
fn loudness_agrees_with_ffmpeg() {
    let mut s = busy("loudness");
    let n = 4 * SR as usize;
    let mut sounds = vec![s.mix(0, n, 4096)];
    // -23 LUFS by definition: a tone of 1 kHz at -23 dB on both sides
    sounds.push((0..n).map(|i| [from_db(-23.0) * (TAU * 1000.0 * i as f32 / SR as f32).sin(); 2]).collect());
    // loud, silent and quiet parts, for the gates
    let steps = [0.5, 0.0, 0.02, 0.3, 0.001];
    sounds.push(
        (0..12 * SR as usize).map(|i| [noise(i as f32) * steps[i / 40000 % 5], (i as f32 * 0.02).sin() * steps[i / 70000 % 5]]).collect(),
    );
    for (i, v) in sounds.iter().enumerate() {
        let mut g = Gauge::default();
        g.push(v);
        let (l, (lufs, peak)) = (g.read(), ebur128(&s.dir, v));
        println!("sound {i}: {:.2} LUFS, ffmpeg {lufs}; true peak {:.2} dB, ffmpeg {peak}", l.lufs, l.peak);
        near(l.lufs, lufs, 0.3);
        near(l.peak, peak, 0.5); // the table of the standard allows that much next to 24 kHz
    }
    near(ebur128(&s.dir, &sounds[1]).0, -23.0, 0.1);

    // and an export lands on its target without getting over the ceiling
    s.p.master.match_loudness = true;
    for target in [-14.0, -23.0] {
        s.p.master.target = target;
        let mut m = Mixer::new(None);
        m.boost = matched(&s.p, &s.bank, (0, n as i64), &AtomicBool::new(false));
        let mut out = vec![[0f32; 2]; n];
        m.mix(&s.p, &s.bank, 0, 1, &mut out);
        let (lufs, _) = ebur128(&s.dir, &out);
        println!("target {target}: {lufs}, gain {:.1} dB", to_db(m.boost));
        near(lufs, target, 0.5);
        assert!(peak(&out) <= from_db(-1.0) * 1.00001);
    }
    assert_eq!(Gauge::default().read().lufs, f32::NEG_INFINITY);
}

#[test]
fn meters_show_the_moment() {
    let mut s = Studio::new("meters");
    s.tone(0, 1000.0, 0.5);
    let m = s.media(1.0, |i| 0.25 * (i * 0.1).sin());
    s.clip(1, m, 30, 30, 0);
    s.p.tracks[1].effects = vec![effect(Fx::Compressor(Compressor { threshold: -30.0, ..Default::default() }))];
    s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
    let meters = Arc::new(Meters::default());
    meters.watch(Some((Whose::Strip(1), 0)));
    let mut mixer = Mixer::new(Some(meters.clone()));
    let mut out = vec![[0f32; 2]; 1024];
    for i in 0..50 {
        mixer.mix(&s.p, &s.bank, i * 1024, 1, &mut out);
    }
    let at = |lane, ms: i64| meters.read(lane, ms * 48, ms * 48);
    near(at(1, 500).peak[0], 0.5, 0.01);
    near(at(2, 900).peak[0], 0.0, 0.0);
    assert!(at(2, 1040).peak[1] > 0.05 && at(2, 1040).cut > 5.0);
    near(at(2, 1040).level, 0.25, 0.01);
    assert!(at(0, 1040).peak[0] > 0.5);
    mixer.mix(&s.p, &s.bank, 0, 1, &mut out); // a seek forgets what was there
    near(at(1, 500).peak[0], 0.0, 0.0);
}

#[test]
fn old_and_odd_projects() {
    let mut s = Studio::new("old");
    s.tone(0, 100.0, 0.5);
    let file = s.dir.join("p.rustcut");
    let mut old = serde_json::to_value(&s.p).unwrap();
    old.as_object_mut().unwrap().remove("master");
    for t in old["tracks"].as_array_mut().unwrap() {
        for k in ["id", "volume", "pan", "solo", "effects", "duck"] {
            t.as_object_mut().unwrap().remove(k).unwrap();
        }
    }
    std::fs::write(&file, old.to_string()).unwrap();
    let p = Project::load(&file).unwrap();
    assert_eq!((p.master, p.tracks[0].volume, p.tracks[0].solo), (Master::default(), 1.0, false));

    s.p.tracks[0].effects = Fx::all().into_iter().map(effect).collect();
    s.p.track_id(0);
    s.p.save(&file).unwrap();
    assert!(Project::load(&file).unwrap() == s.p);

    // numbers no slider can make
    let mut odd = serde_json::to_value(&s.p).unwrap();
    odd["master"]["volume"] = 1e300.into(); // more than the number can hold, nothing to repair
    std::fs::write(&file, odd.to_string()).unwrap();
    assert!(Project::load(&file).is_err());
    odd["master"]["volume"] = 1e30.into();
    let t = &mut odd["tracks"][0];
    (t["volume"], t["pan"], t["id"]) = ((-5.0).into(), 90.0.into(), 5000.into());
    t["effects"][0]["fx"]["Eq"]["bands"][2]["q"] = 0.0.into();
    t["effects"][5]["fx"]["Delay"]["feedback"] = 40.0.into();
    std::fs::write(&file, odd.to_string()).unwrap();
    let p = Project::load(&file).unwrap();
    let t = &p.tracks[0];
    assert_eq!((p.master.volume, t.volume, t.pan, p.next_id), (LOUDEST, 0.0, 1.0, 5001));
    let (Fx::Eq(e), Fx::Delay(d)) = (t.effects[0].fx, t.effects[5].fx) else { panic!() };
    assert_eq!((e.bands[2].q, d.feedback), (0.1, 0.95));
}

/// `cargo test --release speed -- --nocapture` for the real number
#[test]
fn speed_of_twenty_tracks() {
    let mut s = Studio::new("speed");
    let m = s.media(11.0, |i| 0.1 * (i * 0.05).sin() + 0.05 * noise(i));
    for t in 0..20 {
        s.clip(t, m, 0, 300, t as i64);
        let all = first_six();
        s.p.tracks[t].effects = (0..3).map(|k| all[(t + k) % 6].clone()).collect();
        s.p.tracks[t].volume = 0.7;
    }
    s.p.master.limiter = true;
    s.mix(0, 1024, 1024);
    let start = std::time::Instant::now();
    s.mix(0, 10 * SR as usize, 1024);
    let factor = 10.0 / start.elapsed().as_secs_f64();
    println!("20 tracks with 3 effects each: {factor:.0} times faster than real time");
    s.p.tracks.iter_mut().for_each(|t| t.effects.clear());
    let start = std::time::Instant::now();
    s.mix(0, 10 * SR as usize, 1024);
    println!("without effects {:.0}", 10.0 / start.elapsed().as_secs_f64());
    assert!(factor > 1.0);
}

#[test]
fn backwards_is_one_sound_too() {
    let mut s = Studio::new("back");
    s.tone(0, 100.0, 0.5);
    s.p.tracks[0].effects =
        vec![effect(Fx::Eq(Eq::default())), effect(Fx::Compressor(Compressor::default())), preset("Voice clear")[0].clone()];
    s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
    let run = |block: usize| {
        let mut m = Mixer::new(None);
        let mut out = vec![[0f32; 2]; 48000];
        for (i, b) in out.chunks_mut(block).enumerate() {
            m.mix(&s.p, &s.bank, 96000 - (i * block) as i64, -1, b);
        }
        out
    };
    let out = run(1024);
    // effects start over nowhere, so there is no step between two blocks
    assert!(jump(&out[1024..]) < 0.01, "{}", jump(&out[1024..]));
    assert!(peak(&out) > 0.1 && out == run(777));
}

/// runs with and without a sound card
#[test]
fn the_position_follows_the_sound() {
    let player = Player::new(Bank::default());
    let p = Arc::new(Project { fps: Fps { num: 60, den: 1 }, ..Default::default() });
    let wait = || std::thread::sleep(Duration::from_millis(500));
    player.play(p.clone(), 100, 1);
    assert_eq!(player.frame(), 100);
    wait();
    let f = player.frame();
    assert!((110..=145).contains(&f), "{f} after half a second from 100");
    // a seek counts at once, and nothing mixed before it is played
    player.play(p.clone(), 1000, 1);
    assert!((1000..1003).contains(&player.frame()));
    wait();
    let f = player.frame();
    assert!((1010..=1045).contains(&f), "{f} after half a second from 1000");
    player.play(p.clone(), 1000, -2);
    assert_eq!(player.frame(), 1000);
    wait();
    let f = player.frame();
    assert!((910..=980).contains(&f), "{f} after half a second back from 1000 at double speed");
    player.pause();
    let f = player.frame();
    wait();
    assert_eq!(player.frame(), f);
}

#[test]
fn double_speed_and_backwards() {
    use crate::media::tests::make;
    let d = dir("twenty");
    let f = d.join("t.wav");
    make(&["-f", "lavfi", "-i", "aevalsrc='t*0.5|-t*0.5':s=48000:d=1", "-c:a", "pcm_s16le"], &f);
    let mut p = Project::default();
    crate::export::tests::put(&mut p, 1, &f, 0, 30, 0);
    let bank = Bank::default();
    bank.wait_all(&p, &Default::default()).unwrap();
    // the sound is a straight line, so a sample tells its own place
    let (mut wide, mut out) = (vec![], [Wide::default(); 100]);
    for (speed, last) in [(1, 24099.0), (2, 24198.5), (-1, 23901.0), (-2, 23801.5)] {
        mix_at(&mut Mixer::new(None), &p, &bank, 24000, speed, 2, &mut wide, &mut out);
        let place = |v: Wide| v[0] / 0.5 * 48000.0;
        assert!((place(out[0]) - 24000.0).abs() < 4.0, "{speed}: starts at {}", place(out[0]));
        assert!((place(out[99]) - last).abs() < 4.0, "{speed}: ends at {}", place(out[99]));
        assert!((out[99][0] + out[99][1]).abs() < 1e-3);
    }
    crate::media::tests::clear(&d);
}

#[test]
fn sound_tracks_and_channels_come_apart() {
    let mut s = Studio::new("apart");
    let f = s.dir.join("rec.mkv");
    // the first track only has something on the left, the second one is a mono microphone
    let (game, mic) = ("aevalsrc=0.5*sin(6283.1853*t)|0:d=4:s=48000", "aevalsrc=0.25*sin(6283.1853*t):d=4:s=48000");
    let args = ["-f", "lavfi", "-i", "color=s=64x36:r=30:d=4", "-f", "lavfi", "-i", game, "-f", "lavfi", "-i", mic];
    let maps = ["-map", "0", "-map", "1", "-map", "2", "-c:a", "pcm_s16le", "-metadata:s:a:1", "title=Microphone"];
    crate::media::tests::make(&[&args[..], &maps[..]].concat(), &f);
    let m = Media { id: s.p.id(), ..crate::media::probe(&f).unwrap() };
    let names: Vec<_> = m.sounds.iter().map(|s| (s.name.as_str(), s.channels)).collect();
    assert_eq!(names, [("Track 1", 2), ("Microphone", 1)]);
    let id = m.id;
    s.p.media.push(m);
    s.p.add_track(TrackKind::Video);
    let picture = s.clip(0, id, 0, 120, 0).id;
    let full = 0.5 / 2f32.sqrt();
    let both = |s: &Studio, l: f32, r: f32| {
        let v = s.level();
        near(v[0], l, 2e-3);
        near(v[1], r, 2e-3);
    };
    both(&s, full, 0.0);

    s.p.separate_sounds(picture);
    let parts =
        |p: &Project| p.tracks.iter().skip(1).map(|t| t.clips.iter().map(|c| (c.sound, c.side)).collect::<Vec<_>>()).collect::<Vec<_>>();
    assert_eq!(parts(&s.p), [[(0, Channel::Both)], [(1, Channel::Both)]]);
    assert!(s.p.clip(picture).unwrap().muted);
    let mic = s.p.tracks[2].clips[0].id;
    let game = s.p.tracks[1].clips[0].id;
    s.p.clip_mut(game).unwrap().muted = true;
    both(&s, full / 2.0, full / 2.0);
    s.p.clip_mut(game).unwrap().muted = false;
    s.p.clip_mut(mic).unwrap().muted = true;

    s.p.separate_sides(game);
    assert_eq!(parts(&s.p), [[(0, Channel::Left)], [(1, Channel::Both)], [(0, Channel::Right)]]);
    both(&s, full, full); // left on both speakers, right is silent
    s.p.clip_mut(game).unwrap().muted = true;
    both(&s, 0.0, 0.0);
    let groups: std::collections::BTreeSet<_> = s.p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.group).collect();
    assert_eq!(groups.len(), 1, "all of them move together");
}

/// frequency by counting, and how far the sound is from a clean sine of it
fn tone(v: &[Frame]) -> (f32, f32) {
    let up: Vec<f32> = v
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0][0] < 0.0 && w[1][0] >= 0.0)
        .map(|(i, w)| i as f32 - w[0][0] / (w[1][0] - w[0][0]))
        .collect();
    let freq = SR as f32 * (up.len() - 1) as f32 / (up[up.len() - 1] - up[0]);
    // the share that does not fit the best sine and cosine of this frequency
    let (mut s, mut c, mut all) = (0.0, 0.0, 0.0);
    for (i, x) in v.iter().enumerate() {
        let a = TAU as f64 * freq as f64 * (i as f64 - up[0] as f64) / SR as f64;
        (s, c, all) = (s + x[0] as f64 * a.sin(), c + x[0] as f64 * a.cos(), all + (x[0] as f64).powi(2));
    }
    (freq, (1.0 - 2.0 * (s * s + c * c) / (all * v.len() as f64)).max(0.0).sqrt() as f32)
}

#[test]
fn pitch_stays_or_follows_the_speed() {
    let mut s = Studio::new("tape");
    let m = s.media(4.0, |i| 0.5 * (TAU * 1000.0 * i / SR as f32).sin());
    s.clip(0, m, 0, 60, 30);
    for speed in [0.8, 0.5, 1.2, 2.0] {
        for tape in [false, true] {
            let c = &mut s.p.tracks[0].clips[0];
            (c.speed, c.tape) = (speed, tape);
            let (freq, dirt) = tone(&s.mix(SR / 2, SR as usize / 2, 1000));
            near(freq, if tape { 1000.0 * speed as f32 } else { 1000.0 }, 2.0);
            if tape {
                assert!(dirt < 0.01, "no seams at {speed}: {dirt}");
            }
        }
    }
    // both show the same moment of the file: a beep that starts at 2 s
    let beep = s.media(4.0, |i| if i >= 2.0 * SR as f32 { 0.5 * (TAU * 500.0 * i / SR as f32).sin() } else { 0.0 });
    s.p.tracks[0].clips.clear();
    s.clip(0, beep, 0, 110, 0);
    for tape in [false, true] {
        let c = &mut s.p.tracks[0].clips[0];
        (c.speed, c.tape) = (0.8, tape);
        let v = s.mix(0, 3 * SR as usize, 1000);
        let at = v.iter().position(|x| x[0].abs() > 0.1).unwrap() as f32 / SR as f32;
        near(at, 2.5, 0.03);
    }
}

/// what version 0.1.3 made of this project, every 4001st sample
#[rustfmt::skip]
const OLD: [Frame; 36] = [[0.0, 0.0], [0.01617752, 0.0038838792], [0.09361095, 0.0996342], [0.0019603698, -0.004470104], [-0.14624217, -0.16918005], [0.0015810253, 0.0033824053], [0.011843123, 0.029201474], [-0.006234434, 0.030805485], [-0.06436776, -0.08474935], [0.4217257, 0.5851197], [0.17641917, 0.23068403], [-0.34416625, -0.7087701], [0.13598531, 0.3076956], [0.48464403, 0.7950139], [-0.25100935, -0.311484], [-0.36774167, -0.52576107], [0.225739, 0.40381813], [0.3212213, 0.60172427], [-0.4062196, -0.6511217], [-0.18275546, -0.34200642], [0.016839216, 0.078553125], [-0.18196236, -0.040956516], [0.033639733, -0.09672801], [-0.17654149, -0.22461523], [0.03408953, -0.10764687], [-0.03859302, -0.30660534], [0.08676613, 0.089885525], [0.16646378, 0.15908895], [0.033300526, 0.012899989], [-0.074619845, -0.07384646], [-0.018262565, 0.076191954], [0.108209416, 0.10880103], [-0.048679225, 0.04958904], [-0.073939994, -0.053458367], [0.0135485, 0.020670423], [0.18655868, 0.21059972]];

#[test]
fn old_projects_sound_the_same() {
    let mut s = busy("golden");
    s.p.tracks[0].effects[5].off = false;
    s.p.tracks[1].effects.extend(preset("Phone"));
    // a project keeps the numbers of its time, this preset has become louder since
    s.p.tracks[1].effects.last_mut().unwrap().set_plain("makeup", 6.0);
    s.p.tracks[0].clips[0].side = Channel::Left;
    let a = s.p.tracks[1].clips[0].anim(Param::Pan);
    a.key(10, -0.7);
    a.key(60, 0.9);
    s.p.tracks[2].volume = 1.7;
    let out = s.mix(0, 3 * SR as usize, 1024);
    let hash = out.iter().flatten().fold(0xcbf29ce484222325u64, |h, v| (h ^ v.to_bits() as u64).wrapping_mul(0x100000001b3));
    // every bit was the same when the mixer was rebuilt. Sines differ a little between systems, so here it is close enough.
    println!("all samples: {hash:016x}, 0.1.3 had 17498b5e25cbf59d");
    for (v, old) in out.iter().step_by(4001).zip(OLD) {
        near(v[0], old[0], 2e-5);
        near(v[1], old[1], 2e-5);
    }
}

/// Share of the sound that is none of these tones, 0 to 1. What a stretched chord should consist of is known.
fn stray(v: &[Frame], tones: &[f64]) -> f32 {
    // the best sines and cosines of all the tones together
    let n = tones.len() * 2;
    let wave = |k: usize, i: usize| {
        let a = std::f64::consts::TAU * tones[k / 2] * i as f64 / SR as f64;
        if k % 2 == 0 { a.sin() } else { a.cos() }
    };
    let mut m = vec![vec![0f64; n + 1]; n];
    let mut all = 0.0;
    for (i, x) in v.iter().enumerate() {
        let row: Vec<f64> = (0..n).map(|k| wave(k, i)).chain([x[0] as f64]).collect();
        all += row[n] * row[n];
        for (a, m) in m.iter_mut().enumerate() {
            m.iter_mut().zip(&row).for_each(|(m, b)| *m += row[a] * b);
        }
    }
    let right: Vec<f64> = m.iter().map(|r| r[n]).collect();
    for i in 0..n {
        let top = m[i].clone();
        for r in (0..n).filter(|r| *r != i) {
            let k = m[r][i] / top[i];
            m[r].iter_mut().zip(&top).for_each(|(a, b)| *a -= k * b);
        }
    }
    let fits: f64 = (0..n).map(|i| m[i][n] / m[i][i] * right[i]).sum();
    (1.0 - fits / all).max(0.0).sqrt() as f32
}

/// the same sound through ffmpeg, which is what a good stretch has to beat
fn atempo(s: &Studio, media: Id, speed: f64) -> Vec<Frame> {
    let o = ffmpeg()
        .arg("-i")
        .arg(&s.p.media(media).unwrap().path)
        .args(["-af", &format!("atempo={speed}"), "-f", "f32le", "-ac", "2", "-"])
        .stdout(Stdio::piped())
        .output()
        .unwrap();
    bytemuck::pod_collect_to_vec(&o.stdout)
}

/// hits of noise that die away, four in a second
fn drum(i: f32) -> f32 {
    let t = i % (SR as f32 / 4.0);
    if i < SR as f32 / 8.0 { 0.0 } else { noise(i) * 0.6 * (-t / 900.0).exp() }
}

/// when a drum is hit: the energy of 2.5 ms is much more than that of the 10 ms before
fn hits(v: &[Frame]) -> Vec<f32> {
    let e: Vec<f32> = v.chunks(120).map(|c| c.iter().map(|x| x[0] * x[0]).sum::<f32>() / 120.0).collect();
    let mut at: Vec<f32> = vec![];
    for i in 4..e.len() {
        let t = i as f32 / 400.0;
        if e[i] > 0.002 && e[i] > 5.0 * e[i - 4..i].iter().fold(0f32, |m, x| m.max(*x)) && at.last().is_none_or(|l| t - l > 0.006) {
            at.push(t);
        }
    }
    at
}

#[test]
fn stretched_better_than_by_ffmpeg() {
    let mut s = Studio::new("stretch");
    let hz = |f: f64, i: f32| (std::f64::consts::TAU * f * i as f64 / SR as f64).sin() as f32;
    let voice: Vec<f64> = (1..=18).map(|n| 131.0 * n as f64).collect();
    let chord = vec![220.0, 277.18, 329.63, 440.0, 554.37];
    for (name, tones, level) in [("sine", vec![1000.0], 0.5), ("voice", voice, 0.12), ("chord", chord, 0.15)] {
        let m = s.media(8.0, |i| tones.iter().enumerate().map(|(n, f)| level * hz(*f, i + 7.0 * n as f32) / (1.0 + n as f32 * 0.15)).sum());
        for speed in [0.5, 0.8, 0.95, 1.2, 1.5, 2.0] {
            s.p.tracks.clear();
            s.clip(0, m, 0, 90, 0).speed = speed;
            let ours = stray(&s.mix(SR / 2, SR as usize, 1000), &tones);
            let theirs = stray(&atempo(&s, m, speed)[SR as usize / 2..][..SR as usize], &tones);
            println!("measured {name} at {speed}: ours {ours:.4}, atempo {theirs:.4}");
            // no two moments of a chord sound the same, there it is only as good
            let share = if name == "chord" { 1.05 } else { 0.5 };
            assert!(ours < theirs.max(0.01) * share, "{name} at {speed}: {ours}, atempo has {theirs}");
        }
    }
    // every hit is heard once, and in time
    let m = s.media(8.0, drum);
    for speed in [0.5, 0.8, 1.2, 1.5] {
        s.p.tracks.clear();
        s.clip(0, m, 0, (7.0 / speed * 30.0) as i64, 0).speed = speed;
        let ours = hits(&s.mix(0, (7.0 / speed * SR as f64) as usize, 1000));
        let theirs = hits(&atempo(&s, m, speed)[..(7.0 / speed * SR as f64) as usize]);
        println!("measured drums at {speed}: ours {} hits, atempo {}, there are 27", ours.len(), theirs.len());
        let want: Vec<f32> = (1..28).map(|n| n as f32 / 4.0 / speed as f32).collect();
        assert_eq!(ours.len(), want.len(), "at {speed}: {ours:?}");
        for (a, b) in ours.iter().zip(want) {
            near(*a, b, 0.006);
        }
    }
}

#[test]
fn cuts_and_directions_of_a_stretched_sound() {
    let mut s = Studio::new("stretchcut");
    let m = s.media(8.0, |i| 0.4 * (TAU * 200.0 * i / SR as f32).sin());
    s.clip(0, m, 0, 200, 10).speed = 0.8;
    let id = s.p.tracks[0].clips[0].id;
    let whole = jump(&s.mix(SR, SR as usize, 1000));
    // over a cut nothing clicks and nothing gets quiet
    for speed in [0.8, 1.3] {
        s.p.tracks[0].clips.truncate(1);
        s.p.clip_mut(id).unwrap().len = 100;
        s.p.set_speed(id, speed);
        s.p.split(id, 45).unwrap();
        let v = s.mix(SR, SR as usize, 1000);
        assert!(jump(&v) < whole * 1.2, "a click at {speed}: {} instead of {whole}", jump(&v));
        assert!(
            v.chunks(480).all(|c| (0.25..0.31).contains(&rms(c)[0])),
            "{speed}: {:?}",
            v.chunks(480).map(|c| rms(c)[0]).collect::<Vec<_>>()
        );
    }
    // played backwards it is still one clean tone
    let mut out = vec![[0f32; 2]; SR as usize / 2];
    let mut mixer = Mixer::new(None);
    for (i, b) in out.chunks_mut(1000).enumerate() {
        mixer.mix(&s.p, &s.bank, 2 * SR - (i * 1000) as i64, -1, b);
    }
    let (freq, dirt) = tone(&out[..SR as usize / 4]);
    near(freq, 200.0, 1.0);
    assert!(dirt < 0.02, "{dirt}");

    // keyframes: forwards, held, backwards
    s.p.tracks.clear();
    let c = s.clip(0, m, 0, 90, 0);
    let key = |t, v| Key { t, v, ease: Ease::Linear };
    c.anim(Param::Time).keys = vec![key(0, 1.0), key(30, 2.0), key(60, 2.0), key(90, 0.5)];
    for tape in [false, true] {
        s.p.tracks[0].clips[0].tape = tape;
        let v = s.mix(0, 3 * SR as usize, 1000);
        let level = |from: f32| rms(&v[(from * SR as f32) as usize..][..SR as usize / 4])[0];
        near(level(0.5), 0.283, 0.01);
        assert!(level(1.4) < 1e-3, "a held picture is silent");
        near(level(2.4), 0.283, 0.01);
        near(tone(&v[SR as usize * 9 / 4..][..SR as usize / 2]).0, if tape { 300.0 } else { 200.0 }, 2.0);
    }
}

/// A clip with repairs needs the sound as it was, and another clip of the same file wants just that at the same time.
#[test]
fn the_same_sound_decoded_twice_at_a_time() {
    let mut s = Studio::new("twice");
    let m = s.media(20.0, |i| 0.3 * (i * 0.05).sin());
    let path = &s.p.media(m).unwrap().path;
    let start = std::sync::Barrier::new(4);
    let all: Vec<_> = std::thread::scope(|x| {
        let one = || {
            start.wait();
            decode(path, Heard::plain(), 2, &[]).map(|p| p.samples().to_vec())
        };
        let jobs: Vec<_> = (0..4).map(|_| x.spawn(one)).collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    let want: Vec<[i16; 2]> = (0..20 * SR).map(|i| [((0.3 * (i as f32 * 0.05).sin()) * 32767.0).round() as i16; 2]).collect();
    for got in all {
        let got = got.expect("every one gets the sound");
        assert!(got == want, "{} samples instead of {}, or others", got.len(), want.len());
    }
}

/// An export waits for its sounds, and somebody opens another project or changes a compound clip: what nobody holds yet is
/// forgotten, maybe before the export has seen it.
#[test]
fn a_sound_that_was_forgotten_is_made_again_for_who_waits() {
    let mut s = Studio::new("forgotten");
    for t in 0..12 {
        s.tone(t, 300.0 + t as f32, 0.1);
    }
    let stop = AtomicBool::new(false);
    let begin = std::time::Instant::now();
    let late = || begin.elapsed().as_secs() >= 40;
    let got = std::thread::scope(|x| {
        let all = x.spawn(|| s.bank.wait_all(&s.p, &stop));
        for m in &s.p.media {
            while s.bank.peek(m, Heard::plain()).is_none() && !all.is_finished() && !late() {
                std::hint::spin_loop();
            }
            s.bank.keep_only(&Default::default());
        }
        while !all.is_finished() && !late() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        all.join().unwrap()
    });
    assert_eq!(got.map(|all| all.len()), Ok(12), "it waits for a sound that nobody makes any more");
}
