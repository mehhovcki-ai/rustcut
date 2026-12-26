//! Recording, beats, syncing, repairing: everything that looks into a sound.
use super::*;

/// how strong `freq` is in a piece of sound, 1 for a full scale sine
pub(super) fn tone(v: &[[i16; 2]], freq: f32) -> f32 {
    let (mut re, mut im) = (0f64, 0f64);
    let w = hann(v.len());
    for (i, (v, w)) in v.iter().zip(&w).enumerate() {
        let (s, c) = (std::f64::consts::TAU * freq as f64 * i as f64 / SR as f64).sin_cos();
        let x = v[0] as f64 / 32768.0 * *w as f64;
        (re, im) = (re + x * c, im + x * s);
    }
    (re.hypot(im) * 4.0 / v.len() as f64) as f32
}

#[test]
fn transform_and_back() {
    let f = Fft::new(64);
    let x: Vec<C> = (0..64).map(|i| [noise(i as f32), noise(i as f32 + 99.0)]).collect();
    let mut a = x.clone();
    f.run(&mut a);
    for k in [0, 1, 7, 33, 63] {
        let slow = x.iter().enumerate().fold([0f32; 2], |s, (i, v)| {
            let (sin, cos) = (-TAU * (i * k % 64) as f32 / 64.0).sin_cos();
            let t = mul(*v, [cos, sin]);
            [s[0] + t[0], s[1] + t[1]]
        });
        near(a[k][0], slow[0], 1e-4);
        near(a[k][1], slow[1], 1e-4);
    }
    f.back(&mut a);
    a.iter().zip(&x).for_each(|(a, b)| near(a[0], b[0], 1e-5));
}

#[test]
fn a_level_follows_the_sound() {
    let mut s = Studio::new("levels");
    // a deep tone for a second, silence, a high tone
    let wave = |i: f32| {
        let t = i / SR as f32;
        if t < 1.0 {
            0.25 * (TAU * 80.0 * t).sin()
        } else if t < 2.0 {
            0.0
        } else {
            0.25 * (TAU * 8000.0 * t).sin()
        }
    };
    let m = s.media(3.0, wave);
    let id = s.clip(0, m, 30, 90, 0).id;
    let track = s.p.track_id(0);
    let get = |s: &Studio, what, band, smooth, t: f64| s.bank.level(&s.p, what, band, smooth, t, true).ok().unwrap();
    let (low, high) = (Tones::Low, Tones::High);
    let full = get(&s, Hear::Mix, low, 0.0, 45.0);
    // -12 dB peak of the way from -54 to -10
    near(full, (-12.04 + 54.0) / 44.0, 0.03);
    near(get(&s, Hear::Mix, Tones::All, 0.0, 45.0), full, 0.02);
    near(get(&s, Hear::Mix, Tones::From(50.0, 130.0), 0.0, 45.0), full, 0.03);
    near(get(&s, Hear::Mix, high, 0.0, 45.0), 0.0, 0.01);
    near(get(&s, Hear::Mix, high, 0.0, 105.0), full, 0.03);
    near(get(&s, Hear::Mix, low, 0.0, 105.0), 0.0, 0.01);
    near(get(&s, Hear::Mix, low, 0.0, 20.0), 0.0, 0.0);
    // falls to a third in the time it is given
    near(get(&s, Hear::Mix, low, 0.3, 69.0), full * (-1.0f32).exp(), 0.05);
    // faders count for the mix and not for one track
    s.p.tracks[0].volume = from_db(-12.0);
    near(get(&s, Hear::Mix, low, 0.0, 45.0), full - 12.0 / 44.0, 0.02);
    s.p.tracks[0].mute = true;
    near(get(&s, Hear::Mix, low, 0.0, 45.0), 0.0, 0.0);
    near(get(&s, Hear::Track(track), low, 0.0, 45.0), full, 0.01);
    s.p.tracks[0].clips[0].params.insert(Param::Volume, Anim { v: 0.0, ..Default::default() });
    near(get(&s, Hear::Track(track), low, 0.0, 45.0), 0.0, 0.0);
    near(get(&s, Hear::Clip(id), low, 0.0, 45.0), full, 0.01);
    // backwards the high tone comes first
    s.p.tracks[0].clips[0].reverse = true;
    near(get(&s, Hear::Clip(id), high, 0.0, 45.0), full, 0.03);
    // without waiting there is nothing yet, later there is
    let fresh = Bank::default();
    assert!(fresh.level(&s.p, Hear::Clip(id), low, 0.0, 45.0, false).is_err());
    let wave = s.bank.wave(&s.p, Hear::Clip(id), 105.0, 0.02, 480, true).ok().unwrap();
    near(wave.iter().fold(0.0, |m, v| v.abs().max(m)), 0.25, 0.01);
}

#[test]
fn painting_repairs_the_sound() {
    let mut s = Studio::new("repair");
    // a steady tone, and over it a loud whistle for 200 ms at 1 s
    let whistle = |i: f32| {
        let t = i / SR as f32;
        0.2 * (TAU * 440.0 * t).sin() + if (1.0..1.2).contains(&t) { 0.4 * (TAU * 3000.0 * t).sin() } else { 0.0 }
    };
    let m = s.media(3.0, whistle);
    let id = s.clip(0, m, 0, 90, 0).id;
    let sound = |s: &Studio| {
        let c = s.p.clip(id).unwrap();
        s.bank.sound(&s.p, s.p.media_of(c).unwrap(), c, true).unwrap()
    };
    let part = |p: &Pcm| p.samples()[SR as usize..SR as usize * 6 / 5].to_vec();
    let before = sound(&s);
    near(tone(&part(&before), 3000.0), 0.4, 0.02);
    let areas = [
        Area::Box([0.97, 2000.0], [1.23, 4500.0]),
        Area::Lasso(vec![[0.95, 3000.0], [1.0, 2000.0], [1.2, 2000.0], [1.25, 3000.0], [1.2, 4500.0], [1.0, 4500.0]]),
        Area::Brush(vec![[0.99, 3000.0], [1.21, 3000.0]], [0.1, 0.4]),
    ];
    for area in areas {
        for cure in [Cure::Remove, Cure::Fill, Cure::Lower(-20.0)] {
            s.p.clip_mut(id).unwrap().repairs = vec![Repair { area: area.clone(), cure }];
            let after = sound(&s);
            let want = if cure == Cure::Lower(-20.0) { 0.04 } else { 0.0 };
            near(tone(&part(&after), 3000.0), want, 0.006);
            near(tone(&part(&after), 440.0), 0.2, 0.005);
            // away from it not one sample changes
            let n = SR as usize * 9 / 10;
            assert!(after.samples()[..n] == before.samples()[..n]);
            let n = SR as usize * 13 / 10;
            assert!(after.samples()[n..] == before.samples()[n..]);
        }
    }
    // a hole through all frequencies: the tone goes on inside
    let m = s.media(3.0, |i| if (48000.0..49440.0).contains(&i) { 0.9 * noise(i) } else { 0.2 * (TAU * 440.0 * i / SR as f32).sin() });
    let c = s.p.clip_mut(id).unwrap();
    c.kind = Kind::Media(m);
    c.repairs = vec![Repair { area: Area::Box([0.998, 0.0], [1.032, 24000.0]), cure: Cure::Fill }];
    let after = sound(&s);
    for (i, v) in after.samples()[46000..52000].iter().enumerate() {
        near(v[0] as f32 / 32768.0, 0.2 * (TAU * 440.0 * (i as f32 + 46000.0) / SR as f32).sin(), 0.03);
    }
    // a hum through the whole file goes down to what is next to it
    let m = s.media(20.0, |i| 0.3 * (TAU * 50.0 * i / SR as f32).sin() + 0.01 * noise(i));
    let c = s.p.clip_mut(id).unwrap();
    c.kind = Kind::Media(m);
    c.repairs = vec![Repair { area: Area::Box([0.0, 35.0], [20.0, 65.0]), cure: Cure::Fill }];
    let after = sound(&s);
    assert!(tone(&after.samples()[480_000..528_000], 50.0) < 0.003);
    near(rms(&after.samples()[480_000..528_000].iter().map(|v| v.map(|v| v as f32 / 32768.0)).collect::<Vec<_>>())[0], 0.0058, 0.001);
    // and at another speed the repair is still there
    let c = s.p.clip_mut(id).unwrap();
    (c.speed, c.len) = (2.0, 300);
    let fast: Vec<[i16; 2]> = s.mix(5 * SR, 24000, 1024).iter().map(|v| v.map(|v| (v * 32768.0) as i16)).collect();
    assert!(tone(&fast, 50.0) < 0.01);
}

/// A computed song: drums, bass and chords. `beat(t)` counts beats, `bar` of them in a bar, `swing` is where
/// the off beat sits between two beats.
struct Song {
    secs: f32,
    bar: i64,
    swing: f32,
    beats: Vec<f32>,
}

impl Song {
    fn new(secs: f32, bar: i64, swing: f32, bpm: impl Fn(f32) -> f32) -> Song {
        let mut t = 0.37;
        let mut beats = vec![];
        while t < secs {
            beats.push(t);
            t += 60.0 / bpm(t);
        }
        Song { secs, bar, swing, beats }
    }
    fn at(&self, i: f32) -> f32 {
        let t = i / SR as f32;
        let k = self.beats.partition_point(|b| *b <= t) as i64 - 1;
        let Some(&start) = usize::try_from(k).ok().and_then(|k| self.beats.get(k)) else { return 0.0 };
        let next = self.beats.get(k as usize + 1).copied().unwrap_or(start + 0.5);
        let (since, len) = (t - start, next - start);
        let hit = |s: f32, fall: f32| if s >= 0.0 { (-s / fall).exp() * (s * 2000.0).min(1.0) } else { 0.0 };
        let kick = if (k % self.bar) % 2 == 0 {
            hit(since, 0.09) * (TAU * (50.0 * since + 4.0 * (1.0 - (-since * 30.0).exp()))).sin()
        } else {
            0.0
        };
        let snare = if (k % self.bar) % 2 == 1 { hit(since, 0.05) * (noise(i) * 0.7 + 0.3 * (TAU * 190.0 * since).sin()) } else { 0.0 };
        let hat = |s: f32| hit(s, 0.012) * (noise(i) - noise(i - 1.0)) * 0.5;
        let chord =
            [[220.0, 277.2, 329.6], [196.0, 246.9, 293.7], [174.6, 220.0, 261.6], [164.8, 207.7, 246.9]][(k / self.bar % 4) as usize];
        let pad: f32 = chord.iter().map(|f| (TAU * f * t).sin()).sum::<f32>() * 0.04;
        let bass = 0.15 * (TAU * chord[0] / 4.0 * t).sin() * hit(since, 0.3);
        0.5 * kick + 0.35 * snare + 0.12 * hat(since) + 0.09 * hat(since - len * self.swing) + pad + bass
    }
    fn sound(&self) -> Vec<[i16; 2]> {
        (0..(self.secs * SR as f32) as usize).map(|i| [(self.at(i as f32) * 24000.0) as i16; 2]).collect()
    }
    /// share of beats that were found within 25 ms, and how many were found that are none
    fn check(&self, b: &Beats) -> (f32, usize, f32) {
        let gap = |t: f64, all: &[f32]| all.iter().map(|x| (*x as f64 - t).abs()).fold(f64::MAX, f64::min);
        let found: Vec<f32> = b.at.iter().map(|t| *t as f32).collect();
        let good = self.beats.iter().filter(|t| gap(**t as f64, &found) < 0.025).count();
        let wrong = b.at.iter().filter(|t| gap(**t, &self.beats) > 0.05).count();
        let mut off: Vec<f32> =
            b.at.iter().filter_map(|t| self.beats.iter().map(|x| *t as f32 - x).min_by(|a, b| a.abs().total_cmp(&b.abs()))).collect();
        off.sort_by(f32::total_cmp);
        (good as f32 / self.beats.len() as f32, wrong, off[off.len() / 2])
    }
}

#[test]
fn beats_of_known_songs() {
    let mut songs: Vec<(String, Song)> = vec![];
    for bpm in [60, 73, 85, 97, 110, 128, 140, 155, 174, 180] {
        songs.push((format!("{bpm} bpm"), Song::new(30.0, 4, 0.5, move |_| bpm as f32)));
    }
    songs.push(("swing at 120".into(), Song::new(30.0, 4, 0.667, |_| 120.0)));
    songs.push(("swing at 92".into(), Song::new(30.0, 4, 0.62, |_| 92.0)));
    songs.push(("waltz at 150".into(), Song::new(30.0, 3, 0.5, |_| 150.0)));
    songs.push(("from 100 to 140 at once".into(), Song::new(40.0, 4, 0.5, |t| if t < 20.0 { 100.0 } else { 140.0 })));
    songs.push(("slowly from 110 to 125".into(), Song::new(40.0, 4, 0.5, |t| 110.0 + t * 15.0 / 40.0)));
    let mut bad = vec![];
    for (name, song) in &songs {
        let (b, sure) = find_beats(&Onsets::new(&song.sound())).unwrap();
        let (good, wrong, off) = song.check(&b);
        println!(
            "{name}: {:.0}% within 25 ms, {wrong} wrong, {:.1} bpm, off by {:.1} ms, bar {} from {}, sure {sure:.2}",
            good * 100.0,
            b.bpm().unwrap(),
            off * 1000.0,
            b.bar,
            b.first
        );
        if good < 0.9 || wrong > 2 || sure < 0.6 || b.bar != 0 && (b.bar as i64 != song.bar || b.first != 0) {
            bad.push(name);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
    // speech and noise do not beat
    let talk = |i: f32| noise(i) * 0.2 * (1.0 + (i / 4100.0).sin() * (i / 9700.0 + (i / 31000.0).sin() * 3.0).sin()).max(0.0);
    let noise: Vec<[i16; 2]> = (0..SR * 20).map(|i| [(talk(i as f32) * 20000.0) as i16; 2]).collect();
    if let Some((_, sure)) = find_beats(&Onsets::new(&noise)) {
        assert!(sure < 0.5, "{sure}");
    }
    assert!(find_beats(&Onsets::new(&vec![[0; 2]; 480_000])).is_none(), "silence");
}

#[test]
fn taps_set_the_beat() {
    // half the speed of the song, tapped by a person
    let song = Song::new(30.0, 4, 0.5, |_| 128.0);
    let o = Onsets::new(&song.sound());
    let person = |t: f64, i: usize| t + noise(i as f32 + 5.0) as f64 * 0.03;
    let taps: Vec<f64> = song.beats[10..26].iter().step_by(2).enumerate().map(|(i, t)| person(*t as f64, i)).collect();
    let b = tapped(&o, &taps, 30.0).unwrap();
    near(b.bpm().unwrap() as f32, 64.0, 0.5);
    let (_, wrong, off) = song.check(&b);
    assert!(wrong == 0 && off.abs() < 0.01, "{wrong} {off}");
    assert_eq!(b.at.len(), song.beats.len() / 2);
    // without music there is only what was tapped, one tap left out
    let taps: Vec<f64> = [0, 1, 2, 4, 5, 6, 7].iter().map(|i| person(5.0 + *i as f64 * 0.6, *i)).collect();
    let b = tapped(&Onsets::new(&vec![[0; 2]; 48000 * 20]), &taps, 20.0).unwrap();
    near(b.bpm().unwrap() as f32, 100.0, 1.0);
    assert_eq!((b.at[0] < 0.6, b.at[b.at.len() - 1] > 19.4), (true, true), "from start to end");
    assert!(tapped(&o, &[1.0, 2.0], 30.0).is_none());
}

/// `noise` repeats itself roughly after a while, which is exactly what syncing looks for
fn random(i: f64) -> f32 {
    let mut x = (i as i64 as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    for k in [0xBF58_476D_1CE4_E5B9u64, 0x94D0_49BB_1331_11EB] {
        x = (x ^ (x >> 30)).wrapping_mul(k);
    }
    ((x ^ (x >> 31)) % 20001) as f32 / 10000.0 - 1.0
}

/// something like people talking: noise and tones that come and go, never the same twice
fn talk(i: f64) -> f32 {
    let t = i / SR as f64;
    let step = (t * 5.0).floor();
    let r = |k: f64| random(step * 3.0 + k + 77.0);
    let on = (r(0.0) > -0.2) as u8 as f32 * (0.5 + 0.5 * r(1.0)) * (t.fract() * 5.0).fract().mul_add(-1.0, 1.0) as f32;
    let f = 120.0 + 60.0 * r(2.0) as f64;
    let voice: f64 = (1..4).map(|k| (std::f64::consts::TAU * f * k as f64 * t).sin() / k as f64).sum();
    // noise that is the same function of time in both recordings, between the samples too
    let hiss = random(i.floor()) * (1.0 - i.fract() as f32) + random(i.floor() + 1.0) * i.fract() as f32;
    on * (0.2 * voice as f32 + 0.15 * hiss)
}

/// a recording of `talk` that starts at a second, with a clock that is off by `ppm`, a loudness and its own noise
fn recorded(from: f64, secs: f64, ppm: f64, gain: f32, hiss: f32, seed: u32) -> Vec<[i16; 2]> {
    let own = |i: usize| random(i as f64 + seed as f64 * 1e9);
    (0..(secs * SR as f64) as usize)
        .map(|i| {
            let v = talk((from * SR as f64) + i as f64 * (1.0 + ppm * 1e-6)) * gain + own(i) * hiss;
            [(v * 20000.0).clamp(-32000.0, 32000.0) as i16; 2]
        })
        .collect()
}

#[test]
fn recordings_find_each_other() {
    let camera = recorded(0.0, 90.0, 0.0, 0.6, 0.08, 1);
    // started later, earlier and much shorter, louder or quieter, with noise as loud as the voice
    for (from, secs, gain, hiss) in [(12.3456, 60.0, 1.0, 0.02), (-7.1, 80.0, 0.05, 0.005), (71.2, 8.0, 1.0, 0.1), (3.0, 60.0, 0.5, 0.2)] {
        let m = sync(&camera, &recorded(from, secs, 0.0, gain, hiss, 2)).unwrap();
        println!("{from}: off by {:.3} ms, drift {:.2}, sure {:.2}", (m.offset - from) * 1000.0, m.drift, m.sure);
        assert!((m.offset - from).abs() < 0.0005 && m.drift.abs() < 5.0 && m.sure > 0.7, "{from}: {m:?}");
    }
    // clocks that run apart
    let long = recorded(0.0, 240.0, 0.0, 0.6, 0.05, 1);
    for ppm in [100.0, -60.0] {
        let m = sync(&long, &recorded(20.0, 210.0, ppm, 0.9, 0.05, 3)).unwrap();
        println!("{ppm} ppm: off by {:.3} ms, drift {:.2}, sure {:.2}", (m.offset - 20.0) * 1000.0, m.drift, m.sure);
        assert!((m.offset - 20.0).abs() < 0.001 && (m.drift + ppm).abs() < 3.0 && m.sure > 0.7, "{ppm}: {m:?}");
    }
    // another place, another time
    if let Some(m) = sync(&camera, &recorded(1000.0, 60.0, 0.0, 1.0, 0.02, 4)) {
        println!("strangers: {m:?}");
        assert!(m.sure < 0.4);
    }
    assert!(sync(&camera, &vec![[0; 2]; 480_000]).is_none_or(|m| m.sure < 0.3));
}

#[test]
fn repeated_sounds_do_not_choose_a_camera_offset() {
    let take = recorded(0.0, 8.0, 0.0, 0.9, 0.008, 1);
    let other = recorded(0.0, 8.0, 0.0, 0.6, 0.012, 2);
    assert!(sync(&take.repeat(2), &other).is_none());
    // Both inside one fine search and several rough peaks apart.
    for ms in [37, 240] {
        let repeated = take[..ms * 48].repeat(9000 / ms + 1);
        assert!(sync(&repeated, &repeated[137..]).is_none(), "{ms} ms");
    }
}

#[test]
fn cameras_with_no_overlap_share_a_recorder() {
    let first = recorded(0.0, 12.0, 0.0, 0.8, 0.01, 11);
    let recorder = recorded(5.123, 19.0, 0.0, 0.8, 0.01, 12);
    let last = recorded(15.2345, 10.0, 0.0, 0.8, 0.01, 13);
    assert!(sync(&first, &last).is_none());
    let found = sync_cameras(&first, &[&last, &recorder, &[]]);
    let m = found[0].unwrap();
    assert_eq!(m.via, Some(1));
    assert!((m.offset - 15.2345).abs() < 0.0005 && m.sure >= 0.5, "{m:?}");
    assert_eq!(found[1].unwrap().via, None);
    assert_eq!(found[2], None);

    // A second recorder with an extra second inserted between the cameras disagrees.
    let mut broken = recorder.clone();
    broken.splice(7 * SR as usize..7 * SR as usize, vec![[0; 2]; SR as usize]);
    let conflict = sync_cameras(&first, &[&recorder, &broken, &last]);
    assert!(conflict[0].is_some() && conflict[1].is_some());
    assert_eq!(conflict[2], None);
}

#[test]
fn music_gets_the_length_it_should() {
    // 96 beats of 0.5 s, the chords repeat every 16
    let song = Song::new(49.0, 4, 0.5, |_| 120.0);
    let s = song.sound();
    let (beats, _) = find_beats(&Onsets::new(&s)).unwrap();
    let all = |r: &Remix| r.pieces.iter().map(|p| format!("{:.2}-{:.2}", p[0], p[1])).collect::<Vec<_>>().join(" ");
    // 17 s is 64 beats less, for 14 s the chords can not go on as they were
    for (want, right) in [(14.0, false), (17.0, true), (33.2, true), (48.9, true), (73.0, true), (177.3, true)] {
        let r = remix(&s, &beats, (0.0, 49.0), want).unwrap();
        println!("{want} s: {:.2} s, alike {:.2}: {}", r.secs(), r.alike, all(&r));
        assert!((r.secs() - want).abs() < if right { 0.3 } else { 1.05 }, "whole bars come out or go in");
        assert_eq!((r.pieces[0][0], r.pieces[r.pieces.len() - 1][1]), (0.0, 49.0), "beginning and end stay");
        assert!(r.alike > if right { 0.85 } else { 0.5 }, "{}", r.alike);
        for w in r.pieces.windows(2) {
            let place = |t: f64| {
                (0..song.beats.len())
                    .min_by(|a, b| (song.beats[*a] as f64 - t).abs().total_cmp(&(song.beats[*b] as f64 - t).abs()))
                    .unwrap()
            };
            let (i, j) = (place(w[0][1]), place(w[1][0]));
            assert!((song.beats[i] as f64 - w[0][1]).abs() < 0.025 && (song.beats[j] as f64 - w[1][0]).abs() < 0.03, "joints are on beats");
            assert_eq!(i % if right { 16 } else { 4 }, j % if right { 16 } else { 4 }, "the chords go on");
            // the waves lie on each other: as far from their beats as the other
            let miss = (w[1][0] - song.beats[j] as f64) - (w[0][1] - song.beats[i] as f64);
            assert!(miss.abs() < 0.002, "{miss}");
        }
    }
    assert!(remix(&s, &Beats::default(), (0.0, 49.0), 20.0).is_none());
    assert!(remix(&s, &beats, (0.0, 5.0), 20.0).is_none());
}

#[test]
fn loudness_over_time() {
    // EBU Tech 3341 and 3342: a sine at -23 dB on both sides is -23 LUFS, 20 s at -20 and 20 s at -30 are 10 LU apart
    let mut g = Gauge::default();
    let mut feed = |db: f32, secs: i64| {
        let v: Vec<Frame> = (0..SR * secs).map(|i| [from_db(db) * (TAU * 1000.0 * (i % 48000) as f32 / SR as f32).sin(); 2]).collect();
        g.push(&v);
    };
    feed(-20.0, 20);
    feed(-30.0, 20);
    let c = g.course();
    assert_eq!([c.momentary.len(), c.short.len(), c.peak.len(), c.whole.len()], [400; 4]);
    near(c.range, 10.0, 0.5);
    near(c.momentary[100], -20.0, 0.1);
    near(c.momentary[300], -30.0, 0.1);
    near(c.short[214], (-20.0 + -30.0) / 2.0, 3.0); // half way down
    near(c.short[240], -30.0, 0.1);
    near(c.peak[50], -20.0, 0.1);
    near(c.whole[150], -20.0, 0.1);
    near(c.whole[399], c.total.lufs, 0.1);
    near(c.total.lufs, -22.6, 0.15); // the mean power of both halves
}

#[test]
fn a_recording_lands_where_it_was_spoken() {
    let d = dir("record");
    // a microphone at 44.1 kHz on the left side only, blocks of 10 ms that come up to 4 ms late
    let tape = Tape::fake(44100, false);
    let voice = |i: i64| 0.5 * (TAU * 300.0 * i as f32 / 44100.0).sin();
    let mut rec = tape.record(&d, "Voice").unwrap();
    assert_eq!(left_behind(&d), Vec::<PathBuf>::new(), "somebody is still writing it");
    for k in 0..500i64 {
        let block: Vec<Frame> = (0..441).map(|i| [voice(k * 441 + i), 0.0]).collect();
        // one second of countdown, then the project plays from sample 96000 on. The block ends now, the sound
        // system says 20 ms went by between the speakers and here
        let now = k * 480 + 480;
        let at = (now > 48000).then(|| (now - 48000 + 96000) as f64 + (noise(k as f32) as f64 + 1.0) * 96.0);
        tape.speak(&block, 0.02, at.map(|a| a - 480.0));
        if k == 250 {
            // it is a whole file at every moment
            std::thread::sleep(Duration::from_millis(300));
            near(crate::media::probe(&rec.path).unwrap().dur as f32, 2.5, 0.05);
        }
    }
    assert!(rec.trouble().is_none());
    let copy = d.join("copy of a crash (recording).wav");
    std::fs::copy(&rec.path, &copy).unwrap();
    let f = std::fs::File::options().write(true).open(&copy).unwrap();
    f.set_modified(std::time::SystemTime::now() - Duration::from_secs(9)).unwrap();
    drop(f);
    let r = rec.stop(None).unwrap();
    assert_eq!((r.path.file_name().unwrap().to_str(), r.side, &r.trouble), (Some("Voice 1.wav"), Channel::Left, &None));
    // the first sample belongs a second before the start, 20 ms earlier, and blocks are 2 ms late in the middle
    near(r.start.unwrap() as f32, 96000.0 - 48000.0 - 960.0 + 96.0, 30.0);
    let m = Media { id: 1, ..crate::media::probe(&r.path).unwrap() };
    assert_eq!((m.dur, m.sounds[0].channels), (5.0, 2));
    let pcm = Bank::default();
    let c = Clip::new(1, Kind::Media(1), 0, 10);
    near(tone(&pcm.sound(&Project::default(), &m, &c, true).unwrap().samples()[48000..96000], 300.0), 0.5, 0.005);
    // what a crash leaves is found and gets a name
    assert_eq!(left_behind(&d), [copy.clone()]);
    assert_eq!(finished(&copy).unwrap(), d.join("copy of a crash.wav"));

    // a measured delay goes before what the system says, and an unplugged microphone keeps what there is
    let mut rec = tape.record(&d, "Voice").unwrap();
    for k in 0..100i64 {
        tape.speak(&[[0.1; 2]; 441], 0.02, Some((k * 480) as f64));
    }
    tape.unplug();
    assert_eq!(rec.trouble().as_deref(), Some("gone"));
    let r = rec.stop(Some(0.1)).unwrap();
    assert_eq!((r.start, r.side, r.trouble.as_deref()), (Some(-4800), Channel::Both, Some("gone")));
    assert_eq!(r.path, d.join("Voice 2.wav"));
    near(crate::media::probe(&r.path).unwrap().dur as f32, 1.0, 0.001);
    assert!(tape.record(&d.join("Voice 2.wav/no"), "x").err().unwrap().contains("Could not record"));
    crate::media::tests::clear(&d);
}

#[test]
fn a_signal_is_found_in_a_noisy_room() {
    let signal: Vec<f32> = (0..20_000).map(|i| (TAU * (0.01 + i as f32 * 1e-6) * i as f32).sin()).collect();
    let room = |i: usize| 0.05 * noise(i as f32) + if i >= 31_234 { 0.02 * signal.get(i - 31_234).copied().unwrap_or(0.0) } else { 0.0 };
    let heard: Vec<f32> = (0..90_000).map(room).collect();
    assert_eq!(super::super::record::find(&signal, &heard), Some(31_234));
    let nothing: Vec<f32> = (0..90_000).map(|i| 0.05 * noise(i as f32)).collect();
    assert_eq!(super::super::record::find(&signal, &nothing), None);
}

/// Two hours against one, takes a while and 2 GB: cargo test hours -- --ignored --nocapture
#[test]
#[ignore]
fn hours_of_recording_find_each_other() {
    let sound = |t: f64| {
        let loud = |k: f64| random(k + 1e7).max(0.0).powi(2);
        let (k, x) = ((t * 4.0).floor(), (t * 4.0).fract() as f32);
        let i = t * SR as f64;
        let wave = random(i.floor()) * (1.0 - i.fract() as f32) + random(i.floor() + 1.0) * i.fract() as f32;
        wave * (loud(k) * (1.0 - x) + loud(k + 1.0) * x)
    };
    let record = |from: f64, secs: i64, ppm: f64| -> Vec<[i16; 2]> {
        each((secs * SR) as usize, 2, |_, i| {
            [((sound(from + i as f64 / SR as f64 * (1.0 + ppm * 1e-6)) + random(i as f64 + ppm * 1e9) * 0.02) * 20000.0) as i16; 2]
        })
    };
    let (a, b) = (record(0.0, 7200, 0.0), record(1800.0, 3600, 80.0));
    let start = std::time::Instant::now();
    let m = sync(&a, &b).unwrap();
    println!(
        "{:.1} s, off by {:.3} ms, drift {:.2}, sure {:.2}",
        start.elapsed().as_secs_f32(),
        (m.offset - 1800.0) * 1000.0,
        m.drift,
        m.sure
    );
    assert!((m.offset - 1800.0).abs() < 0.001 && (m.drift + 80.0).abs() < 1.0 && m.sure > 0.7);
}
