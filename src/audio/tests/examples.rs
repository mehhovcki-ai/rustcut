//! Short sounds to listen to, and a project to look at: `cargo test examples -- --ignored --nocapture`. They land in shots/.
use super::effects::{noise_like, snr_heard, taught};
use super::*;

fn write(name: &str, v: &[Frame]) {
    let f = PathBuf::from(format!("shots/{name}.f32"));
    std::fs::write(&f, bytemuck::cast_slice(v)).unwrap();
    let args = ["-y", "-f", "f32le", "-ar", "48000", "-ac", "2", "-i"];
    let ok = ffmpeg().args(args).arg(&f).args(["-c:a", "pcm_s16le", &format!("shots/{name}.wav")]).status().unwrap();
    assert!(ok.success());
    std::fs::remove_file(f).unwrap();
}
fn read(args: &[&str]) -> Vec<Frame> {
    let o = ffmpeg().args(args).args(["-f", "f32le", "-ar", "48000", "-ac", "2", "-"]).stdout(Stdio::piped()).output().unwrap();
    o.stdout.chunks_exact(8).map(|b| [0, 4].map(|i| f32::from_le_bytes(b[i..i + 4].try_into().unwrap()))).collect()
}
fn say(text: &str, voice: &str) -> Vec<Frame> {
    let mut v = read(&["-f", "lavfi", "-i", &format!("flite=text='{text}':voice={voice}"), "-af", "pan=stereo|c0=c0|c1=c0"]);
    let k = 0.1 / rms(&v)[0];
    v.iter_mut().for_each(|v| *v = v.map(|x| x * k));
    v
}
fn mix(a: &[Frame], b: &[Frame], k: f32) -> Vec<Frame> {
    a.iter().zip(b).map(|(a, b)| [a[0] + b[0] * k, a[1] + b[1] * k]).collect()
}
/// four chords with a bass and a beat
pub fn music(secs: f32) -> Vec<Frame> {
    let chords = [[220.0, 261.6, 329.6], [174.6, 220.0, 261.6], [130.8, 164.8, 196.0], [196.0, 246.9, 293.7]];
    let n = (secs * SR as f32) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / SR as f32;
            let c = chords[(t / 2.0) as usize % 4];
            let soft = (-(t % 0.5) * 3.0).exp();
            let tones: f32 = c.iter().map(|f| (TAU * f * t).sin() + 0.4 * (TAU * f * 2.0 * t).sin()).sum();
            let bass = (TAU * c[0] / 2.0 * t).sin() * 0.8;
            let kick = (TAU * 55.0 * (t % 1.0)).sin() * (-(t % 1.0) * 14.0).exp() * 2.0;
            let hat = noise(i as f32) * (-((t + 0.25) % 0.5) * 60.0).exp() * 0.5;
            let v = tones * 0.25 * (0.4 + 0.6 * soft) + bass * 0.3 + kick;
            [v * 0.16 + hat * 0.05, v * 0.16 + hat * 0.08]
        })
        .collect()
}

#[test]
#[ignore = "makes files to listen to"]
fn examples() {
    std::fs::create_dir_all("shots").unwrap();
    let text = "The quick brown fox jumps over the lazy dog. She sells sea shells. Every video needs a clear voice.";
    let (her, him) = (say(text, "slt"), say(text, "rms"));
    let gap = vec![[0.0; 2]; SR as usize / 2];
    let voice = [&gap[..], &her, &gap, &him, &gap].concat();
    write("ex-00-voice", &voice);

    let teach = |sound: &[Frame], fx: Fx| taught("examples", sound, fx, None);
    let n = voice.len();
    let hiss = apply(&Fx::Eq(Eq::with(&[(1, 200.0, 8.0), (4, 5000.0, -8.0)])), &noise_like(n, 3, 0.02));
    let hum: Vec<Frame> =
        (0..n).map(|i| [(1..9).map(|k| (TAU * 50.0 * (k * i) as f32 / SR as f32).sin() * 0.04 / k as f32).sum(); 2]).collect();
    let room = apply(&Fx::Reverb(Reverb { decay: 0.9, before: 5.0, tone: 7000.0, mix: 1.0, kind: Space::Room }), &voice);
    let low = apply(&Fx::Eq(Eq::with(&[(5, 70.0, 0.0)])), &noise_like(n, 9, 1.0));
    let mut clicks = vec![[0f32; 2]; n];
    (0..n / 9000).for_each(|k| (0..8).for_each(|j| clicks[k * 9000 + 77 * k % 500 + j] = [0.5 * noise((k * 31 + j) as f32); 2]));
    let all = [
        ("noise", mix(&voice, &hiss, 1.0), Fx::Noise(Noise::default())),
        ("hum", mix(&voice, &hum, 1.0), Fx::Hum(Hum::default())),
        ("room", mix(&voice, &room, 0.5), Fx::Echo(Echo { amount: 0.8, length: 0.9 })),
        ("wind", mix(&voice, &low, 0.5), Fx::Wind(Wind { amount: 1.0, freq: 90.0 })),
        ("clicks", mix(&voice, &clicks, 1.0), Fx::Clicks(Clicks::default())),
    ];
    for (i, (name, dirty, fx)) in all.into_iter().enumerate() {
        let fx = if fx.unlearned() { teach(&dirty, fx) } else { fx };
        let out = apply(&fx, &dirty);
        let kept = apply(&fx, &voice);
        println!(
            "{name}: {:.1} -> {:.1} dB, a clean voice through it {:.0} dB, {:+.1} dB loud",
            snr_heard(&voice, &dirty),
            snr_heard(&voice, &out),
            snr_heard(&voice, &kept),
            to_db(rms(&kept)[0] / rms(&voice)[0])
        );
        write(&format!("ex-{:02}-{name}-before", 10 + i), &dirty);
        write(&format!("ex-{:02}-{name}-after", 10 + i), &out);
    }
    for (name, sound) in [("voice", &voice), ("music", &music(8.0))] {
        for db in [6.0, 12.0] {
            let l = peak(sound) * from_db(-db);
            let bad: Vec<Frame> = sound.iter().map(|v| v.map(|x| x.clamp(-l, l))).collect();
            let fx = teach(&bad, Fx::Declip(Declip::default()));
            write(&format!("ex-15-too-loud-{name}-{db}-dB-before"), &bad);
            write(&format!("ex-15-too-loud-{name}-{db}-dB-after"), &apply(&fx, &bad));
            if (name, db) == ("voice", 12.0) {
                write("demo-too-loud", &bad.iter().map(|v| v.map(|x| x * 0.8)).collect::<Vec<_>>());
            }
        }
    }
    let poor = mix(&mix(&voice, &hiss, 0.6), &hum, 0.5).iter().map(|v| v.map(|x| x * 0.15)).collect::<Vec<_>>();
    write("ex-20-enhance-before", &poor);
    write("ex-20-enhance-after", &apply(&teach(&poor, Fx::Enhance(Enhance::default())), &poor));

    let chain = |name: &str, sound: &[Frame]| {
        let long = [sound, &vec![[0.0; 2]; SR as usize * 3]].concat();
        preset(name).iter().fold(long, |v, e| apply(&e.fx, &v))
    };
    for (i, name) in voices().enumerate() {
        write(&format!("ex-30-{i:02}-{}", name.to_lowercase().replace(' ', "-")), &chain(name, &voice));
    }
    let song = music(8.0);
    write("ex-40-music", &song);
    for name in ["Hall", "Plate", "Small room", "Punchy drums"] {
        write(&format!("ex-41-{}", name.to_lowercase().replace(' ', "-")), &chain(name, &song));
    }
    for fx in
        [Fx::Chorus(Chorus::default()), Fx::Flanger(Flanger::default()), Fx::Phaser(Phaser::default()), Fx::Tremolo(Tremolo::default())]
    {
        write(&format!("ex-42-{}", fx.name().to_lowercase()), &apply(&fx, &song));
    }
    for (name, fx) in Fx::Distortion(Distortion::default()).presets() {
        write(&format!("ex-43-{}", name.to_lowercase().replace(' ', "-")), &apply(&fx, &song));
    }

    let mut p = Project { w: 1280, h: 720, ..Default::default() };
    p.add_track(TrackKind::Audio);
    let (id, c) = (p.id(), p.id());
    let file = std::env::current_dir().unwrap().join("shots/demo-too-loud.wav");
    p.media.push(Media { id, ..crate::media::probe(&file).unwrap() });
    p.tracks[1].clips.push(Clip::new(c, Kind::Media(id), 0, voice.len() as i64 * 30 / SR));
    p.save(&std::env::current_dir().unwrap().join("shots/sound-too-loud.rustcut")).unwrap();

    // two sentences in a room, first with a hole between them, then with the room in it
    let noisy = mix(&voice, &hiss, 0.5);
    let mut s = Studio::new("examples-room");
    let file = write_sound(&noisy, &std::env::current_dir().unwrap().join("shots"), "demo-room").unwrap();
    let id = s.p.id();
    s.p.media.push(Media { id, ..crate::media::probe(&file).unwrap() });
    s.clip(0, id, 0, 95, 0);
    s.clip(0, id, 155, 110, 235);
    write("ex-50-hole-before", &s.mix(0, 9 * SR as usize, 1000));
    s.p.save(&std::env::current_dir().unwrap().join("shots/sound-holes.rustcut")).unwrap();
    let h = s.p.holes(&Default::default(), 120)[0];
    let made = write_sound(&crate::audio::room(&s.p, &s.bank, &h).unwrap(), &s.dir, "Room").unwrap();
    let id = s.p.id();
    s.p.media.push(Media { id, ..crate::media::probe(&made).unwrap() });
    s.p.fill_hole(&h, id).unwrap();
    write("ex-50-hole-after", &s.mix(0, 9 * SR as usize, 1000));

    // the playhead moved by hand over a voice and over music: slowly, as fast as playing, quickly, back, frame by frame
    for (name, sound) in [("voice", &voice), ("music", &song)] {
        let mut s = Studio::new("examples-scrub");
        let m = s.media(8.0, |i| sound[i as usize][0]);
        s.clip(0, m, 0, 240, 0);
        let drag = |from: f64, speed: f64| move |t: i64| (from + (t.min(3000) as f64 / 1000.0) * 30.0 * speed) as i64;
        write(&format!("ex-60-scrub-{name}-1-slow"), &super::scrub::heard(&s, 3500, drag(20.0, 0.4)));
        write(&format!("ex-60-scrub-{name}-2-as-playing"), &super::scrub::heard(&s, 3500, drag(20.0, 1.0)));
        write(&format!("ex-60-scrub-{name}-3-quick"), &super::scrub::heard(&s, 3500, drag(20.0, 2.0)));
        write(&format!("ex-60-scrub-{name}-4-back"), &super::scrub::heard(&s, 3500, drag(115.0, -1.0)));
        write(&format!("ex-60-scrub-{name}-5-frame-by-frame"), &super::scrub::heard(&s, 3500, |t| 30 + t / 300));
    }

    // a project that has something of everything, for pictures
    let mut p = Project { w: 1280, h: 720, ..Default::default() };
    let here = std::env::current_dir().unwrap().join("shots");
    let long = |v: &[Frame]| v.iter().cycle().take(20 * SR as usize).copied().collect::<Vec<_>>();
    write("demo-voice", &long(&mix(&voice, &hiss, 1.0)));
    write("demo-music", &long(&song));
    write("demo-guest", &long(&him));
    p.add_track(TrackKind::Audio);
    p.add_track(TrackKind::Audio);
    for (t, name) in [(1, "demo-voice"), (2, "demo-guest"), (3, "demo-music")] {
        let id = p.id();
        p.media.push(Media { id, ..crate::media::probe(&here.join(format!("{name}.wav"))).unwrap() });
        let c = p.id();
        p.tracks[t].clips.push(Clip::new(c, Kind::Media(id), if t == 2 { 150 } else { 0 }, if t == 2 { 300 } else { 540 }));
        p.tracks[t].name = ["", "Voice", "Guest", "Music"][t].into();
    }
    p.save(&here.join("sound.rustcut")).unwrap();
    let g = p.add_bus("Voices");
    let r = p.add_bus("Reverb");
    p.buses[1].effects = preset("Plate");
    (p.tracks[1].out, p.tracks[2].out) = (g, g);
    p.tracks[1].sends = vec![Feed { to: r, level: Anim { v: 0.25, ..Default::default() }, pre: false }];
    p.tracks[1].effects = preset("Voice clear");
    p.tracks[1].clips[0].add_sound_effect(Effect::new(teach(&mix(&voice, &hiss, 1.0), Fx::Noise(Noise::default()))));
    preset("Slowed + reverb").into_iter().for_each(|e| _ = p.tracks[3].clips[0].add_sound_effect(e));
    let hand: Vec<(i64, f32)> = (0..200).map(|f| (f + 60, from_db(-14.0 * (f as f32 / 60.0).sin().abs()))).collect();
    p.tracks[3].record(Lane::Volume, &hand, true);
    p.tracks[3].shown = Some(Lane::Volume);
    p.save(&here.join("sound-full.rustcut")).unwrap();
    p.speakers = Speakers::Five;
    p.save(&here.join("sound-wide.rustcut")).unwrap();
}

/// Both ways to take out noise, for each `*.noisy.wav` in the folder NOISY: `noise.wav` and `isolate.wav` beside them.
#[test]
#[ignore = "needs recordings"]
fn noise_two_ways() {
    let dir = PathBuf::from(std::env::var("NOISY").expect("NOISY=folder"));
    for f in std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()) {
        let Some(name) = f.to_str().unwrap().strip_suffix(".noisy.wav") else { continue };
        let sound = read(&["-i", f.to_str().unwrap(), "-af", "pan=stereo|c0=c0|c1=c0"]);
        for (way, fx) in
            [("noise", taught("two-ways", &sound, Fx::Noise(Noise::default()), None)), ("isolate", Fx::Isolate(Isolate::default()))]
        {
            std::fs::write(format!("{name}.{way}.f32"), bytemuck::cast_slice(&apply(&fx, &sound))).unwrap();
        }
    }
}

/// Every set of an old recording at three ages, from the file SONG or from music that is computed.
#[test]
#[ignore = "makes files to listen to"]
fn old_recordings() {
    std::fs::create_dir_all("shots").unwrap();
    let song = std::env::var("SONG").map_or_else(|_| music(8.0), |f| read(&["-i", &f]));
    write("old-0-before", &song);
    for age in [0.3, 0.6, 1.0] {
        for (name, fx) in Fx::Aged(Aged { age, ..Default::default() }).presets() {
            let name = name.to_lowercase().replace(' ', "-").replace('\'', "");
            write(&format!("old-{name}-{:.0}", age * 100.0), &apply(&fx, &song));
        }
    }
}
