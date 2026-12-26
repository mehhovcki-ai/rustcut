//! Every effect against numbers it has to reach. `cargo test effects -- --nocapture` prints them.
use super::*;

/// one side of a sound as a tone or noise of so many seconds
pub fn made(secs: f32, f: impl Fn(f32) -> f32) -> Vec<Frame> {
    (0..(secs * SR as f32) as usize).map(|i| [f(i as f32); 2]).collect()
}
pub fn sine(freq: f32, level: f32) -> impl Fn(f32) -> f32 {
    move |i| (level as f64 * (std::f64::consts::TAU * freq as f64 * i as f64 / SR as f64).sin()) as f32
}
fn run(fx: Fx, sound: &[Frame]) -> Vec<Frame> {
    apply(&fx, sound)
}
/// how much of a tone is in a sound, as the peak of that tone
pub fn part(v: &[Frame], side: usize, freq: f32) -> f32 {
    let (mut s, mut c, mut sum) = (0f64, 0f64, 0f64);
    for (i, x) in v.iter().enumerate() {
        let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / v.len() as f64).cos();
        let a = std::f64::consts::TAU * freq as f64 * i as f64 / SR as f64;
        (s, c, sum) = (s + x[side] as f64 * a.sin() * w, c + x[side] as f64 * a.cos() * w, sum + w);
    }
    (2.0 * s.hypot(c) / sum) as f32
}
fn power(v: &[Frame]) -> f64 {
    v.iter().map(|v| (v[0] as f64).powi(2)).sum::<f64>() / v.len() as f64
}
/// dB the wanted sound is over what else is there. The level may differ, the best one is found.
pub fn snr(clean: &[Frame], v: &[Frame]) -> f32 {
    let (cc, cv): (f64, f64) =
        clean.iter().zip(v).fold((0.0, 0.0), |(a, b), (c, v)| (a + (c[0] as f64).powi(2), b + c[0] as f64 * v[0] as f64));
    let k = cv / cc;
    let left: f64 = clean.iter().zip(v).map(|(c, v)| (v[0] as f64 - k * c[0] as f64).powi(2)).sum();
    (10.0 * (k * k * cc / left).log10()) as f32
}
/// The same, deaf to phases like the ear: only how loud every tone is at every moment counts.
pub fn snr_heard(clean: &[Frame], v: &[Frame]) -> f32 {
    let mut look = Looker::new(2048);
    let (mut all, mut wrong) = (0f64, 0f64);
    let (mut a, mut b) = (vec![0f32; 1024], vec![0f32; 1024]);
    for at in (0..clean.len().min(v.len()) - 2048).step_by(1024) {
        look.look(|i| clean[at + i][0], &mut a);
        look.look(|i| v[at + i][0], &mut b);
        for (a, b) in a.iter().zip(&b) {
            (all, wrong) = (all + (*a as f64).powi(2), wrong + (*a as f64 - *b as f64).powi(2));
        }
    }
    (10.0 * (all / wrong).log10()) as f32
}
fn plus(a: &[Frame], b: &[Frame]) -> Vec<Frame> {
    a.iter().zip(b).map(|(a, b)| [a[0] + b[0], a[1] + b[1]]).collect()
}

/// Something like speech: beats of the vocal cords at `pitch`, through the resonances of vowels, in syllables with
/// gaps between words.
pub fn speech(secs: f32, pitch: f32, level: f32) -> Vec<Frame> {
    let n = (secs * SR as f32) as usize;
    let mut out = vec![[0f32; 2]; n];
    let vowels = [[700.0, 1200.0, 2600.0], [300.0, 2200.0, 3000.0], [450.0, 900.0, 2500.0], [500.0, 1700.0, 2500.0]];
    let (mut turn, mut soft) = (0f64, 0f64);
    let mut mouth: [Biquad; 3] = Default::default();
    for (i, o) in out.iter_mut().enumerate() {
        let t = i as f32 / SR as f32;
        // four syllables a second, every fifth is a pause
        let k = (t * 4.0) as usize;
        let within = (t * 4.0).fract();
        let loud = if k % 5 == 4 { 0.0 } else { (within / 0.15).min((0.9 - within) / 0.25).clamp(0.0, 1.0) };
        let v = vowels[k % 4];
        if i % 64 == 0 {
            for (m, f) in mouth.iter_mut().zip(v) {
                let w = std::f64::consts::TAU * f as f64 / SR as f64;
                let r = (-std::f64::consts::PI * 90.0 / SR as f64).exp();
                m.c = [1.0 - r, 0.0, r - 1.0, -2.0 * r * w.cos(), r * r];
            }
        }
        let before = turn;
        turn += (pitch * (1.0 + 0.03 * (TAU * 5.0 * t).sin() + 0.08 * (TAU * 0.4 * t).sin())) as f64 / SR as f64;
        // a beat falls between two samples
        let x = if turn.fract() < before.fract() { 1.0 } else { 0.0 };
        // the cords do not close with a bang, high tones are weaker
        soft += (x - soft) * 0.06;
        let x = [soft, 0.0];
        let y: f64 = mouth.iter_mut().zip([1.0, 0.6, 0.3]).map(|(m, g)| m.step(x)[0] * g).sum();
        *o = [(y as f32) * loud; 2];
    }
    let k = level / (power(&out) as f32).sqrt();
    out.iter_mut().for_each(|v| *v = v.map(|x| x * k));
    out
}
/// noise with a level in rms, a different one for every seed
pub fn noise_like(n: usize, seed: u32, level: f32) -> Vec<Frame> {
    (0..n).map(|i| [noise((i as u32 ^ seed.wrapping_mul(0x9e3779b9)) as f32 % 8e6) * level * 1.732; 2]).collect()
}

#[test]
fn bent_sound_keeps_its_time() {
    // nothing is bent at a low level, so what comes out has to be what went in, also with half of it mixed in:
    // a sample too early or too late would take 6 dB from the highest tones
    for mix in [1.0, 0.5] {
        for f in [100.0, 5000.0, 15000.0, 19000.0] {
            let d = Distortion { drive: 0.0, tone: 20000.0, level: 0.0, kind: Dirt::Hard, mix, ..Default::default() };
            let out = run(Fx::Distortion(d), &made(0.3, sine(f, 0.1)));
            let db = to_db(part(&out[4800..9600], 0, f) / 0.1);
            println!("unbent, mix {mix}, {f} Hz: {db:.2} dB");
            near(db, 0.0, 0.6);
        }
    }
}

#[test]
fn distortion_makes_overtones_and_no_wrong_tones() {
    for (kind, name) in [(Dirt::Soft, "soft"), (Dirt::Hard, "hard"), (Dirt::Tube, "tube")] {
        let d = |drive| Fx::Distortion(Distortion { kind, drive, tone: 20000.0, level: 0.0, ..Default::default() });
        // overtones of 1 kHz
        let out = run(d(24.0), &made(0.6, sine(1000.0, 0.25)));
        let tones: Vec<f32> = (1..=7).map(|k| to_db(part(&out[4800..24000], 0, 1000.0 * k as f32))).collect();
        println!("{name}, 1 kHz at 24 dB: overtones {:?}", tones.iter().map(|t| (t - tones[0]).round()).collect::<Vec<_>>());
        assert!(tones[2] - tones[0] > -20.0);
        // only an uneven curve makes even ones
        assert_eq!(tones[1] - tones[0] > -40.0, kind == Dirt::Tube);
        // everything of a 4.3 kHz tone that is not an overtone came back from above half the rate
        let out = run(d(24.0), &made(0.6, sine(4300.0, 0.25)));
        let all = power(&out[4800..24000]);
        let right: f64 = (1..=5).map(|k| (part(&out[4800..24000], 0, 4300.0 * k as f32) as f64).powi(2) / 2.0).sum();
        let wrong = 10.0 * ((all - right).max(1e-12) / all).log10();
        println!("{name}: wrong tones {wrong:.0} dB");
        assert!(wrong < -50.0, "{name} {wrong}");
    }
    // the bit crusher: noise of the steps, 6 dB for every bit
    let crush =
        |bits| Fx::Distortion(Distortion { kind: Dirt::Crush, drive: 0.0, bits, rate: 48000.0, tone: 20000.0, level: 0.0, mix: 1.0 });
    let x = made(1.0, |i| 0.8 * noise(i / 50.0) * 0.3 + sine(313.7, 0.5)(i));
    let clean = apply(&crush(16.0), &x);
    let s = [4.0, 6.0, 8.0].map(|b| snr(&clean[2000..40000], &apply(&crush(b), &x)[2000..40000]));
    println!("bit crusher at 4, 6 and 8 bits: {s:.1?} dB");
    near(s[1] - s[0], 12.0, 2.0);
    near(s[2] - s[1], 12.0, 2.0);
}

#[test]
fn exciter_adds_only_high_overtones() {
    let e = Fx::Exciter(Exciter { freq: 3000.0, drive: 24.0, mix: 0.5 });
    let x = plus(&made(0.6, sine(200.0, 0.3)), &made(0.6, sine(4000.0, 0.1)));
    let out = run(e, &x);
    let at = |f| to_db(part(&out[4800..24000], 0, f));
    println!(
        "exciter: 200 Hz {:.1}, 400 Hz {:.0}, 4 kHz {:.1}, 8 kHz {:.0}, 12 kHz {:.0}",
        at(200.0),
        at(400.0),
        at(4000.0),
        at(8000.0),
        at(12000.0)
    );
    near(at(200.0), to_db(0.3), 0.3);
    assert!(at(400.0) < -60.0);
    assert!(at(8000.0) > -50.0);
}

#[test]
fn levels() {
    // twice as far below the threshold
    let e = effect(Fx::Expander(Expander { threshold: -30.0, ratio: 2.0, most: 40.0, ..Default::default() }));
    for (x, y) in [(-10.0, 0.0), (-40.0, -10.0), (-50.0, -20.0), (-80.0, -40.0)] {
        near(super::through(&e, 1000.0, from_db(x)), y, 1.0);
    }
    // hits every half second, each rings on
    let hits = made(4.0, |i| 0.5 * (-(i % 24000.0) / 6000.0).exp() * (i * 0.1).sin());
    let level = |v: &[Frame], ms: usize| to_db(rms(&v[96000 + ms * 48..96000 + (ms + 8) * 48])[0]);
    for (attack, sustain) in [(12.0, 0.0), (-12.0, 0.0), (0.0, 12.0), (0.0, -12.0)] {
        let out = run(Fx::Transients(Transients { attack, sustain }), &hits);
        let (hit, rest) = (level(&out, 2) - level(&hits, 2), level(&out, 250) - level(&hits, 250));
        println!("transients {attack} {sustain}: hit {hit:.1} dB, ringing {rest:.1} dB");
        if attack != 0.0 {
            assert!(hit * attack.signum() > 5.0 && rest.abs() < 2.0);
        } else {
            assert!(rest * sustain.signum() > 5.0 && hit.abs() < 3.0);
        }
    }
}

#[test]
fn width() {
    let x: Vec<Frame> = made(0.5, sine(2000.0, 0.2)).iter().zip(made(0.5, sine(3000.0, 0.2))).map(|(a, b)| [a[0], b[0]]).collect();
    let out = |width| run(Fx::Width(Width { width, bass: 20.0 }), &x);
    assert!(out(1.0).iter().zip(&x).all(|(a, b)| (a[0] - b[0]).abs() < 1e-6));
    let mono = out(0.0);
    assert!(mono.iter().skip(4000).all(|v| (v[0] - v[1]).abs() < 1e-4));
    let side = |v: &[Frame]| to_db(rms(&v[4800..].iter().map(|v| [v[0] - v[1]; 2]).collect::<Vec<_>>())[0]);
    near(side(&out(2.0)) - side(&x), 6.02, 0.1);
}

#[test]
fn moving_effects() {
    // chorus and flanger: impulses show the delays
    let click = made(0.5, |i| if i == 4800.0 { 1.0 } else { 0.0 });
    let c = run(Fx::Chorus(Chorus { rate: 0.02, depth: 0.0, delay: 20.0, mix: 1.0 }), &click);
    let at = |v: &[Frame]| (0..v.len()).max_by(|a, b| v[*a][0].abs().total_cmp(&v[*b][0].abs())).unwrap() as f32 / 48.0 - 100.0;
    near(at(&c), 20.0, 0.03);
    // a flanger standing still is a comb: 1 ms puts holes at 500, 1500, 2500 Hz
    let f = |freq| {
        let f = Flanger { rate: 0.02, depth: 0.0, delay: 1.0, feedback: 0.0, mix: 0.5 };
        to_db(part(&run(Fx::Flanger(f), &made(0.5, sine(freq, 0.5)))[4800..19200], 0, freq) / 0.5)
    };
    println!("flanger: 500 Hz {:.0}, 1000 Hz {:.1}, 1500 Hz {:.0} dB", f(500.0), f(1000.0), f(1500.0));
    assert!(f(500.0) < -30.0 && f(1500.0) < -30.0);
    near(f(1000.0), 0.0, 0.2);
    // six allpasses turn by 180 degrees at 0.27, 1 and 3.7 times their frequency
    let p = |freq| {
        let p = Phaser { rate: 0.02, depth: 0.0, freq: 1000.0, feedback: 0.0, mix: 0.5 };
        to_db(part(&run(Fx::Phaser(p), &made(0.5, sine(freq, 0.5)))[4800..19200], 0, freq) / 0.5)
    };
    println!("phaser: 268 Hz {:.0}, 577 Hz {:.1}, 1000 Hz {:.0} dB", p(268.0), p(577.4), p(1000.0));
    assert!(p(1000.0) < -30.0 && p(268.0) < -25.0);
    near(p(577.4), 0.0, 0.3);
    // tremolo: 4 Hz, half as loud at its lowest, and the other way round on the other side
    let t = run(Fx::Tremolo(Tremolo { rate: 4.0, depth: 0.5, sides: 1.0 }), &made(1.0, sine(1000.0, 0.5)));
    let level = |ms: usize, c: usize| rms(&t[ms * 48..(ms + 4) * 48])[c] * 2f32.sqrt() / 0.5;
    near(level(248, 0), 1.0, 0.02);
    near(level(373, 0), 0.5, 0.02);
    near(level(248, 1), 0.5, 0.02);
}

#[test]
fn rooms() {
    for (kind, name) in [(Space::Hall, "hall"), (Space::Plate, "plate"), (Space::Room, "room")] {
        for decay in [0.5, 2.0] {
            let r = Fx::Reverb(Reverb { decay, before: 0.0, tone: 16000.0, mix: 1.0, kind });
            let burst = made(4.0, |i| if i < 4800.0 { 0.3 * noise(i / 4.0) } else { 0.0 });
            let out = run(r, &burst);
            let at = |ms: f32| to_db(rms(&out[(ms * 48.0) as usize..((ms + 60.0) * 48.0) as usize])[0]);
            let (a, b) = (120.0, 120.0 + decay * 400.0);
            let fall = (at(a) - at(b)) / (b - a) * 1000.0;
            // how full it is 60 ms after a click: the share of samples outside of one deviation, 0.32 for a dense room
            let click = run(r, &made(0.5, |i| if i == 0.0 { 1.0 } else { 0.0 }));
            let part = &click[60 * 48..80 * 48];
            let dev = rms(part)[0];
            let dense = part.iter().filter(|v| v[0].abs() > dev).count() as f32 / part.len() as f32 / 0.317;
            println!("{name} {decay} s: 60 dB in {:.2} s, density after 60 ms {dense:.2}", 60.0 / fall);
            near(60.0 / fall / decay, 1.0, 0.25);
            assert!(dense > if kind == Space::Hall { 0.3 } else { 0.7 });
        }
    }
}

/// strongest pitch between 60 and 600 Hz by comparing the sound with itself, and how alike it is
fn pitch(v: &[Frame]) -> (f32, f32) {
    let v: Vec<f32> = v.iter().map(|v| v[0]).collect();
    let n = v.len() - 800;
    let like = |d: usize| {
        let (mut ab, mut aa, mut bb) = (0f64, 0f64, 0f64);
        for i in 0..n {
            let (a, b) = (v[i] as f64, v[i + d] as f64);
            (ab, aa, bb) = (ab + a * b, aa + a * a, bb + b * b);
        }
        ab / (aa * bb).sqrt().max(1e-12)
    };
    let all: Vec<f64> = (80..800).map(like).collect();
    let top = all.iter().copied().fold(0.0, f64::max);
    // the shortest of nearly equal ones, or it finds an octave below
    let i = (1..all.len() - 1).find(|i| all[*i] > top * 0.93 && all[*i] >= all[i - 1] && all[*i] >= all[i + 1]).unwrap_or(1);
    let (a, b, c) = (all[i - 1], all[i], all[i + 1]);
    let x = (a - c) / (2.0 * (a - 2.0 * b + c));
    (SR as f32 / (80.0 + i as f32 + x as f32), top as f32)
}

/// the middle of all power between two frequencies
fn centre(v: &[Frame], lo: f32, hi: f32) -> f32 {
    let mut look = Looker::new(8192);
    let mut bins = vec![0f32; 4096];
    look.look(|i| v[i][0], &mut bins);
    let all = bins.iter().enumerate().map(|(i, p)| (i as f32 * SR as f32 / 8192.0, p * p)).filter(|(f, _)| (lo..hi).contains(f));
    let (sum, n) = all.fold((0.0, 0.0), |(s, n), (f, p)| (s + f * p, n + p));
    sum / n
}

/// a held vowel
fn vowel(freq: f32) -> Vec<Frame> {
    let mut mouth: Vec<Biquad> = [600.0, 1100.0, 2500.0]
        .iter()
        .map(|f| {
            let w = std::f64::consts::TAU * f / SR as f64;
            let r = (-std::f64::consts::PI * 90.0 / SR as f64).exp();
            Biquad::new([1.0 - r, 0.0, r - 1.0, -2.0 * r * w.cos(), r * r])
        })
        .collect();
    // overtones added up, so no beat falls between samples
    let n = (12000.0 / freq) as usize;
    made(1.0, |i| (1..=n).map(|k| sine(freq * k as f32, 1.0 / n as f32)(i)).sum::<f32>())
        .into_iter()
        .map(|x| [mouth.iter_mut().map(|m| m.step([x[0] as f64, 0.0])[0] as f32).sum::<f32>() * 3.0; 2])
        .collect()
}

#[test]
fn voices_change_pitch_and_throat() {
    let voice = |pitch, formant, kind| Fx::Voice(Voice { pitch, formant, kind });
    for base in [110.0, 220.0] {
        let v = vowel(base);
        let (_, alike) = pitch(&v[9600..28800]);
        let throat = centre(&v[9600..], 200.0, 5000.0);
        for st in [-8.0, -4.0, 3.0, 7.0] {
            let out = run(voice(st, 0.0, Speech::Natural), &v);
            let (freq, clean) = pitch(&out[9600..28800]);
            let c = centre(&out[9600..], 200.0, 5000.0);
            let cents = 1200.0 * (freq / base).log2() - st * 100.0;
            println!(
                "{base} Hz {st:+} st: {freq:.1} Hz ({cents:+.0} cents), regularity {clean:.3} of {alike:.3}, throat {throat:.0} -> {c:.0} Hz, level {:+.1} dB",
                to_db(rms(&out[9600..28800])[0] / rms(&v[9600..28800])[0])
            );
            assert!(cents.abs() < 15.0 && clean > 0.93, "{st}");
            near(c / throat, 1.0, 0.2);
        }
        let out = run(voice(0.0, 5.0, Speech::Natural), &v);
        let (freq, c) = (pitch(&out[9600..28800]).0, centre(&out[9600..], 200.0, 6000.0));
        println!("{base} Hz, throat +5 st: {freq:.1} Hz, throat {throat:.0} -> {c:.0} Hz");
        near(freq / base, 1.0, 0.01);
        near(c / throat, 1.33, 0.2);
    }
    let v = speech(3.0, 140.0, 0.1);
    let robot = run(voice(0.0, 0.0, Speech::Robot), &v);
    let whisper = run(voice(0.0, 0.0, Speech::Whisper), &v);
    let (r, w) = (pitch(&robot[4800..14400]), pitch(&whisper[4800..14400]));
    println!("robot {:.1} Hz, regularity {:.2}. whisper regularity {:.2}", r.0, r.1, w.1);
    near(r.0, 93.75, 0.5);
    assert!(r.1 > 0.9 && w.1 < 0.6);
    // untouched but for the delay that is taken out
    assert!(snr(&v[4800..100000], &run(voice(0.0, 0.0, Speech::Natural), &v)[4800..100000]) > 90.0);
}

/// how spiky noise is, 3 for smooth noise. Musical noise has single tones that come and go and is far spikier.
fn spiky(v: &[Frame]) -> f32 {
    let fft = Fft::new(1024);
    let w = hann(1024);
    let mut all = vec![];
    for at in (0..v.len() - 1024).step_by(1024) {
        let mut z: Vec<C> = v[at..at + 1024].iter().zip(&w).map(|(v, w)| [v[0] * w, 0.0]).collect();
        fft.run(&mut z);
        all.push(z[10..400].iter().map(|z| z[0] as f64 * z[0] as f64 + z[1] as f64 * z[1] as f64).collect::<Vec<_>>());
    }
    // every frequency against its own mean, or a coloured noise would look spiky
    let n = (all.len() * all[0].len()) as f64;
    let means: Vec<f64> = (0..all[0].len()).map(|k| all.iter().map(|m| m[k]).sum::<f64>() / all.len() as f64).collect();
    all.iter_mut().for_each(|m| m.iter_mut().zip(&means).for_each(|(p, m)| *p /= m));
    let mean = 1.0;
    let m2 = all.iter().flatten().map(|p| (p - mean).powi(2)).sum::<f64>() / n;
    let m4 = all.iter().flatten().map(|p| (p - mean).powi(4)).sum::<f64>() / n;
    (m4 / (m2 * m2)) as f32
}

/// the project around one sound, to let an effect learn from it as it does in the program
pub fn taught(name: &str, sound: &[Frame], fx: Fx, range: Option<(i64, i64)>) -> Fx {
    let mut s = Studio::new(name);
    let m = s.media(sound.len() as f32 / SR as f32, |i| sound.get(i as usize).map_or(0.0, |v| v[0].clamp(-1.0, 1.0)));
    let len = sound.len() as i64 * 30 / SR;
    s.clip(0, m, 0, len, 0).sound_effects = vec![Effect::new(fx)];
    let id = s.p.tracks[0].clips[0].id;
    learn(&s.p, &s.bank, Whose::Clip(id), 0, range, &AtomicBool::new(false)).unwrap()
}

#[test]
fn noise_goes_without_chirping() {
    let clean = speech(8.0, 130.0, 0.1);
    for (db, least) in [(10.0, 5.0), (20.0, 2.0)] {
        // coloured, like a real fan or a cheap microphone
        let n = apply(&Fx::Eq(Eq::with(&[(1, 300.0, 9.0), (4, 5000.0, -9.0)])), &noise_like(clean.len(), 7, 1.0));
        let k = 0.1 * from_db(-db) / (power(&n) as f32).sqrt();
        let n: Vec<Frame> = n.iter().map(|v| v.map(|x| x * k)).collect();
        let mixed = plus(&clean, &n);
        for (range, how) in [(None, "by itself"), (Some((31, 36)), "from a piece")] {
            let fx = taught("noise", &mixed, Fx::Noise(Noise::default()), range);
            let out = run(fx, &mixed);
            let (a, b) = (snr(&clean[9600..], &mixed[9600..]), snr(&clean[9600..], &out[9600..]));
            // only noise, in and out
            let alone = run(fx, &n);
            let less = to_db(rms(&alone[48000..])[0] / rms(&n[48000..])[0]);
            let (s0, s1) = (spiky(&n[48000..]), spiky(&alone[48000..]));
            println!("noise {db} dB below, learned {how}: {a:.1} -> {b:.1} dB, pauses {less:.1} dB, spikiness {s0:.0} -> {s1:.0}");
            assert!(b - a > least && less < -12.0 && s1 < s0 * 2.5);
        }
    }
    // a clean voice stays what it was
    let fx = taught("quiet", &plus(&clean, &noise_like(clean.len(), 3, 1e-4)), Fx::Noise(Noise::default()), None);
    let s = snr(&clean[9600..], &run(fx, &clean)[9600..]);
    println!("a voice with nearly no noise: {s:.0} dB unchanged");
    assert!(s > 25.0);
}

#[test]
fn hum_is_found_and_taken_out() {
    let clean = speech(8.0, 130.0, 0.1);
    for f in [50.0f32, 59.94] {
        let hum = made(8.0, |i| (1..=8).map(|k| sine(f * k as f32, 0.05 / k as f32)(i + k as f32 * 100.0)).sum());
        let mixed = plus(&clean, &hum);
        let fx = taught("hum", &mixed, Fx::Hum(Hum::default()), None);
        let Fx::Hum(h) = fx else { panic!() };
        near(h.freq, f, 0.05);
        let out = run(fx, &mixed);
        let less = to_db(rms(&run(fx, &hum)[96000..])[0] / rms(&hum[96000..])[0]);
        // against the voice as the same dips leave it
        let (a, b) = (snr(&clean[48000..], &mixed[48000..]), snr(&run(fx, &clean)[48000..], &out[48000..]));
        println!("hum at {f}: found {:.2} Hz, {less:.0} dB less, voice {a:.1} -> {b:.1} dB", h.freq);
        assert!(less < -25.0 && b > a + 6.0);
    }
    let Fx::Hum(h) = taught("nohum", &clean, Fx::Hum(Hum::default()), None) else { panic!() };
    assert_eq!((h.found, h.amount), (true, 0.0));
}

#[test]
fn clicks_are_repaired() {
    let clean = speech(6.0, 130.0, 0.1);
    let mut mixed = clean.clone();
    let mut count = 0;
    for k in 0..60 {
        let at = 10007 + k * 4397;
        for j in 0..(3 + k % 20) {
            if let Some(v) = mixed.get_mut(at + j) {
                *v = v.map(|x| x + 0.5 * noise((at + j) as f32));
            }
        }
        count += 1;
    }
    let out = run(Fx::Clicks(Clicks::default()), &mixed);
    let (a, b) = (snr(&clean[4800..], &mixed[4800..]), snr(&clean[4800..], &out[4800..]));
    let alone = snr(&clean[4800..], &run(Fx::Clicks(Clicks::default()), &clean)[4800..]);
    println!("{count} clicks: {a:.1} -> {b:.1} dB, a clean voice stays the same to {alone:.0} dB");
    assert!(b > a + 10.0 && alone > 25.0);
    // smacks: short, quiet, bright, in the gaps
    let clean = plus(&clean, &noise_like(clean.len(), 9, 0.0005));
    let places: Vec<usize> = (0..4).map(|k| 55000 + k * 60000 + 137 * k).collect();
    let mut mixed = clean.clone();
    for at in &places {
        (0..60).for_each(|j| mixed[at + j] = mixed[at + j].map(|x| x + 0.03 * noise((at * 7 + j) as f32) * (-(j as f32) / 20.0).exp()));
    }
    let out = run(Fx::Mouth(Mouth::default()), &mixed);
    // what is wrong where the smacks are
    let wrong = |v: &[Frame]| {
        let d: Vec<Frame> = places.iter().flat_map(|a| (*a..a + 60).map(|i| [v[i][0] - clean[i][0]; 2])).collect();
        to_db(rms(&d)[0])
    };
    let (a, b) = (wrong(&mixed), wrong(&out));
    let alone = snr(&clean[4800..], &run(Fx::Mouth(Mouth::default()), &clean)[4800..]);
    println!("smacks of the mouth: {a:.1} -> {b:.1} dB, a clean voice stays the same to {alone:.0} dB");
    assert!(b < a - 6.0 && alone > 20.0);
}

#[test]
fn echo_and_wind() {
    let clean = speech(8.0, 130.0, 0.1);
    let room = Reverb { decay: 0.8, before: 0.0, tone: 8000.0, mix: 1.0, kind: Space::Hall };
    let wet: Vec<Frame> = run(Fx::Reverb(room), &clean).iter().map(|v| v.map(|x| x * 0.6)).collect();
    let mixed = plus(&clean, &wet);
    let out = run(Fx::Echo(Echo { amount: 0.8, length: 0.8 }), &mixed);
    // the pauses are where one hears the room: 1.0 to 1.25 s of every 1.25
    let gaps = |v: &[Frame]| {
        let g: Vec<Frame> = (1..6).flat_map(|k| v[(k * 60000 + 50000)..(k * 60000 + 59000)].to_vec()).collect();
        to_db(rms(&g)[0])
    };
    let (a, b) = (gaps(&mixed), gaps(&out));
    let kept = to_db(rms(&out[9600..])[0] / rms(&mixed[9600..])[0]);
    let (s0, s1) = (snr(&clean[9600..], &mixed[9600..]), snr(&clean[9600..], &out[9600..]));
    println!("echo in the pauses {a:.1} -> {b:.1} dB, voice {kept:.1} dB, to the clean voice {s0:.1} -> {s1:.1} dB");
    assert!(b < a - 6.0 && kept > -3.0 && s1 > s0);

    // gusts: noise below 100 Hz that comes and goes, far louder than the voice
    let low = apply(&Fx::Eq(Eq::with(&[(5, 60.0, 0.0)])), &noise_like(clean.len(), 11, 1.0));
    let low = apply(&Fx::Eq(Eq::with(&[(5, 90.0, 0.0)])), &low);
    let k = 0.3 / (power(&low) as f32).sqrt();
    let wind: Vec<Frame> = low.iter().enumerate().map(|(i, v)| v.map(|x| x * k * (0.6 + 0.4 * (i as f32 / 30000.0).sin()))).collect();
    let mixed = plus(&clean, &wind);
    let fx = Fx::Wind(Wind { amount: 1.0, freq: 90.0 });
    let (a, b) = (snr_heard(&clean[9600..], &mixed[9600..]), snr_heard(&clean[9600..], &run(fx, &mixed)[9600..]));
    let less = to_db(rms(&run(fx, &wind)[9600..])[0] / rms(&wind[9600..])[0]);
    let alone = to_db(rms(&run(fx, &clean)[9600..])[0] / rms(&clean[9600..])[0]);
    println!("wind: {less:.0} dB less, to the clean voice {a:.1} -> {b:.1} dB, voice alone {alone:.1} dB");
    assert!(b > a + 8.0 && less < -15.0 && alone > -2.0);
}

#[test]
fn enhance_makes_it_loud_and_clean() {
    for level in [0.01, 0.2] {
        let clean = speech(10.0, 130.0, level);
        let n = noise_like(clean.len(), 5, level * 0.1);
        let mixed = plus(&clean, &n);
        let fx = taught("enhance", &mixed, Fx::Enhance(Enhance { amount: 1.0, ..Default::default() }), None);
        let Fx::Enhance(e) = fx else { panic!() };
        let lufs = |v: &[Frame]| {
            let mut g = Gauge::default();
            g.push(v);
            g.read().lufs
        };
        let out = run(fx, &mixed);
        // pauses against speech
        let depth = |v: &[Frame]| to_db(rms(&v[108000..114000])[0] / rms(&v[60000..100000])[0]);
        println!(
            "enhance: {:.1} -> {:.1} LUFS, gain {:.1}, pauses {:.1} -> {:.1} dB",
            lufs(&mixed),
            lufs(&out),
            e.gain,
            depth(&mixed),
            depth(&out)
        );
        near(lufs(&out), e.target, 0.7);
        assert!(depth(&out) < depth(&mixed) - 6.0);
        let still = run(Fx::Enhance(Enhance { amount: 0.0, ..e }), &mixed);
        near(lufs(&still), lufs(&mixed), 0.3);
    }
}

/// how many times faster than real time each effect is
#[test]
fn cost_of_each_effect() {
    let v = speech(4.0, 130.0, 0.1);
    for fx in Fx::all() {
        let start = std::time::Instant::now();
        let out = run(fx, &v);
        println!("{:>18}: {:>5.0} x", fx.name(), 4.0 / start.elapsed().as_secs_f64());
        assert!(out.iter().flatten().all(|x| x.is_finite() && x.abs() < 20.0), "{}", fx.name());
    }
}

#[test]
fn every_effect_survives_every_setting() {
    let v = plus(&speech(0.6, 130.0, 0.3), &noise_like(28800, 1, 0.05));
    for fx in Fx::all() {
        for high in [false, true] {
            let mut fx = fx;
            fx.knobs().into_iter().for_each(|k| *k.v = if high { k.max } else { k.min });
            for s in 0..fx.sorts().map_or(1, |s| s.0.len()) {
                fx.set_sort(s);
                let out = run(fx, &v);
                let top = peak(&out);
                assert!(top.is_finite() && top < 400.0, "{} {high} {s}: {top}", fx.name());
            }
        }
    }
}

/// Every ready-made voice is another one, and none jumps out: choosing one must not be a surprise for the ears.
#[test]
fn voices_differ_and_are_equally_loud() {
    let clean = [speech(4.0, 120.0, 0.08), speech(4.0, 210.0, 0.08)].concat();
    let lufs = |v: &[Frame]| {
        let mut g = Gauge::default();
        g.push(v);
        g.read().lufs
    };
    let mut bad = vec![];
    let mut heard: Vec<(&str, Vec<Frame>)> = vec![("none", clean.clone())];
    for name in voices() {
        let out = preset(name).iter().fold(clean.clone(), |v, e| apply(&e.fx, &v));
        let louder = lufs(&out) - lufs(&clean);
        // how alike it is to the closest other one
        let close = heard.iter().map(|(n, v)| (snr_heard(v, &out), *n)).fold((-99.0, ""), |a, b| if b.0 > a.0 { b } else { a });
        println!("{name:>12}: {louder:+.1} dB, peak {:.2}, closest {:.1} dB to {}", peak(&out), close.0, close.1);
        if louder.abs() > 2.0 || peak(&out) > 1.0 || close.0 > 12.0 {
            bad.push(name);
        }
        heard.push((name, out));
    }
    assert!(voices().count() >= 15 && bad.is_empty(), "{bad:?}");
}

/// Ours is RNNoise written anew, so it has to do what the one in ffmpeg does with the same weights.
#[test]
fn isolate_is_rnnoise() {
    let clean = speech(6.0, 130.0, 0.1);
    let mixed = plus(&clean, &noise_like(clean.len(), 5, 0.02));
    let d = dir("isolate");
    // the weights as ffmpeg wants them: sizes and sort of each layer, then its numbers
    let mut all = include_bytes!("../../../assets/rnnoise.bin").iter().map(|b| (*b as i8).to_string());
    let mut text = String::from("rnnoise-nu model file version 1\n");
    for (inputs, cells, sort, gates) in [(42, 24, 0, 1), (24, 24, 2, 3), (90, 48, 2, 3), (114, 96, 2, 3), (96, 22, 1, 1), (24, 1, 1, 1)] {
        text += &format!("{inputs} {cells} {sort}\n");
        let own = if gates == 3 { cells * cells * 3 } else { 0 };
        for n in [inputs * cells * gates, own, cells * gates].into_iter().filter(|n| *n > 0) {
            text += &all.by_ref().take(n).collect::<Vec<_>>().join(" ");
            text += "\n";
        }
    }
    assert!(all.next().is_none());
    std::fs::write(d.join("voice.rnnn"), text).unwrap();
    std::fs::write(d.join("in.f32"), bytemuck::cast_slice(&mixed)).unwrap();
    let ours = run(Fx::Isolate(Isolate { amount: 200.0 }), &mixed);
    let raw = ["-f", "f32le", "-ar", "48000", "-ac", "2"];
    let alike = || {
        let mut c = ffmpeg();
        c.current_dir(&d).args(raw).args(["-i", "in.f32", "-af", "arnndn=m=voice.rnnn"]).args(raw).arg("-");
        let o = c.stdout(Stdio::piped()).stderr(Stdio::piped()).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let theirs: Vec<Frame> =
            o.stdout.chunks_exact(8).map(|b| [0, 4].map(|i| f32::from_le_bytes(b[i..i + 4].try_into().unwrap()))).collect();
        let near = (0..=960).step_by(480).map(|k| (snr(&theirs[k + 4800..200000], &ours[4800..200000]), k));
        let (best, at) = near.fold((-99.0, 0), |a, b| if b.0 > a.0 { b } else { a });
        println!("as ffmpeg does it: {best:.1} dB, {at} samples later there");
        best
    };
    // arnndn of ffmpeg 6.1 gives another result in one of 100 runs, with the same file and one thread
    assert!((0..3).any(|_| alike() > 30.0));
    crate::media::tests::clear(&d);
}

/// Where playing begins must not be heard, though the network remembers. And it does nothing when it is asked for nothing.
#[test]
fn isolate_starts_anywhere() {
    let mixed = plus(&speech(8.0, 130.0, 0.1), &noise_like(8 * SR as usize, 5, 0.02));
    let mut s = Studio::new("isolate-anywhere");
    let m = s.media(8.0, |i| mixed[i as usize][0]);
    s.clip(0, m, 0, 240, 0).sound_effects = vec![Effect::new(Fx::Isolate(Isolate::default()))];
    let all = s.mix(0, 7 * SR as usize, 1000);
    let worst = [50_003, 100_100, 171_717, 240_000]
        .map(|at| snr(&all[at..at + 48000], &s.mix(at as i64, 48000, 700)))
        .into_iter()
        .fold(99.0, f32::min);
    let still = snr_heard(&mixed[9600..], &run(Fx::Isolate(Isolate { amount: 0.0 }), &mixed)[9600..]);
    println!("begun in the middle: {worst:.1} dB alike, taking nothing off: {still:.1} dB");
    assert!(worst > 15.0 && still > 25.0);
}
