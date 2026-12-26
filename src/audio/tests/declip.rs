//! Recordings that were too loud: how much of what was cut off comes back, and that others are left alone.
use super::effects::{snr, speech};
use super::*;

fn limit(v: &[Frame]) -> Cut {
    let mut t = Tops::default();
    t.listen(v);
    t.limit()
}
/// cut so many dB below the highest peak, then turned down
fn cut_off(v: &[Frame], db: f32, then: f32) -> Vec<Frame> {
    let l = peak(v) * from_db(-db);
    v.iter().map(|v| v.map(|x| x.clamp(-l, l) * from_db(then))).collect()
}
fn repaired(v: &[Frame]) -> Vec<Frame> {
    apply(&Fx::Declip(Declip { cut: limit(v), found: true, ..Default::default() }), v)
}
/// chords with a bass and a beat
fn song(secs: f32) -> Vec<Frame> {
    super::examples::music(secs)
}
/// through an encoder and back
fn through(name: &str, v: &[Frame], codec: &[&str]) -> Vec<Frame> {
    let d = dir(name);
    let (raw, packed, back) = (d.join("a.f32"), d.join("a.mkv"), d.join("b.f32"));
    std::fs::write(&raw, bytemuck::cast_slice(v)).unwrap();
    let pcm = ["-f", "f32le", "-ar", "48000", "-ac", "2"];
    let run = |c: &mut std::process::Command| assert!(c.args(["-v", "error"]).status().unwrap().success());
    run(ffmpeg().arg("-y").args(pcm).arg("-i").arg(&raw).args(codec).arg(&packed));
    run(ffmpeg().arg("-y").arg("-i").arg(&packed).args(pcm).arg(&back));
    let out: Vec<Frame> = std::fs::read(&back)
        .unwrap()
        .chunks_exact(8)
        .map(|b| [0, 4].map(|i| f32::from_le_bytes(b[i..i + 4].try_into().unwrap())))
        .collect();
    std::fs::remove_dir_all(d).unwrap();
    // the encoder may put something in front
    let far = |lag: usize| (20000..30000).map(|i| (out[i + lag][0] - v[i][0]).powi(2)).sum::<f32>();
    let lag = (0..3000).min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap();
    (0..v.len()).map(|i| out.get(i + lag).copied().unwrap_or_default()).collect()
}

/// prints how it went and gives the dB it is closer to what was there before
fn gained(name: &str, clean: &[Frame], bad: &[Frame]) -> f32 {
    let l = limit(bad);
    let out = repaired(bad);
    let (a, b) = (snr(&clean[4800..200000], &bad[4800..200000]), snr(&clean[4800..200000], &out[4800..200000]));
    println!("{name}: limit {:.3} {:.3} of {:.3}, soft {:.4}, {a:.1} -> {b:.1} dB", l.up, l.down, peak(bad), l.soft);
    b - a
}

#[test]
fn tops_come_back() {
    // for 3, 6 and 12 dB cut off
    for (name, clean, least) in [
        ("speech", speech(5.0, 130.0, 0.1), [9.0, 8.0, 6.0]),
        ("high voice", speech(5.0, 220.0, 0.1), [9.0, 8.0, 5.0]),
        ("music", song(5.0), [9.0, 5.0, 2.0]),
    ] {
        for (db, least) in [3.0, 6.0, 12.0].into_iter().zip(least) {
            let name = format!("{name} cut at {db} dB");
            assert!(gained(&name, &clean, &cut_off(&clean, db, 0.0)) > least, "{name}");
        }
    }
}

#[test]
fn also_after_mp3_and_quieter() {
    for (name, clean) in [("speech", speech(5.0, 130.0, 0.1)), ("music", song(5.0))] {
        // every ffmpeg has another AAC encoder, so there it only has to get better
        for (codec, args, least) in [("mp3", ["-c:a", "libmp3lame", "-b:a", "128k"], 1.0), ("aac", ["-c:a", "aac", "-b:a", "128k"], 0.0)] {
            for db in [6.0, 12.0] {
                let name = format!("{name} cut at {db} dB, 8 dB quieter, {codec}");
                let bad = through("declip", &cut_off(&clean, db, -8.0), &args);
                near(limit(&bad).up / (peak(&clean) * from_db(-db - 8.0)), 1.0, 0.06);
                assert!(gained(&name, &clean, &bad) > least, "{name}");
            }
        }
    }
}

/// in the program: learned from the clip, and still right when the clip gets another gain
#[test]
fn a_clip_is_repaired_whatever_its_gain() {
    let clean = speech(4.0, 130.0, 0.1);
    let bad = cut_off(&clean, 6.0, 0.0);
    let mut s = Studio::new("declip-clip");
    let teach = |s: &mut Studio, sound: &[Frame], fx: Fx| {
        let m = s.media(4.0, |i| sound[i as usize][0]);
        s.p.tracks.iter_mut().for_each(|t| t.clips.clear());
        s.clip(0, m, 0, 120, 0).sound_effects = vec![effect(fx)];
        let id = s.p.tracks[0].clips[0].id;
        (id, learn(&s.p, &s.bank, Whose::Clip(id), 0, None, &AtomicBool::new(false)).unwrap())
    };
    let (id, fx) = teach(&mut s, &bad, Fx::Declip(Declip::default()));
    s.p.clip_mut(id).unwrap().sound_effects[0].fx = fx;
    for gain in [0.0, 9.0, -20.0] {
        s.p.clip_mut(id).unwrap().set_gain(gain);
        let out = s.mix(0, 3 * SR as usize, 1000);
        let b = snr(&clean[4800..140000], &out[4800..140000]);
        println!("clip gain {gain}: {b:.1} dB");
        assert!(b > 22.0);
    }
    // enhance does it when it is needed, and takes no time for it when not
    for (sound, needed) in [(&bad, true), (&clean, false)] {
        let Fx::Enhance(e) = teach(&mut s, sound, Fx::Enhance(Enhance::default())).1 else { panic!() };
        assert_eq!((e.cut.known(), e.chain().len()), (needed, if needed { 6 } else { 5 }));
    }
}

#[test]
fn what_was_not_cut_stays() {
    let sine = |f: f32| (0..240000).map(|i| [0.5 * (TAU * f * i as f32 / SR as f32).sin(); 2]).collect::<Vec<Frame>>();
    let square: Vec<Frame> = (0..240000).map(|i| [if (i / 109) % 2 == 0 { 0.4 } else { -0.4 }; 2]).collect();
    for (name, v) in [
        ("speech", speech(5.0, 130.0, 0.1)),
        ("low speech", speech(5.0, 80.0, 0.1)),
        ("high speech", speech(5.0, 250.0, 0.1)),
        ("music", song(5.0)),
        ("noise", (0..240000).map(|i| [0.1 * (noise(i as f32) + noise(i as f32 + 3e5) + noise(i as f32 + 6e5)); 2]).collect()),
        ("a tone of 60 Hz", sine(60.0)),
        ("a tone of 3 kHz", sine(3000.0)),
        ("a square wave", square),
        ("silence", vec![[0.0; 2]; 48000]),
    ] {
        let l = limit(&v);
        println!("{name}: {l:?}");
        assert!(!l.known(), "{name}");
        assert!(repaired(&v) == v);
        let high = Fx::Declip(Declip { cut: Cut { up: 0.9, down: 0.9, soft: 0.0 }, found: true, ..Default::default() });
        assert!(apply(&high, &v) == v, "{name}: nothing gets that high");
    }
}

#[test]
#[ignore = "a table to look at"]
fn many_codecs() {
    let mut all = vec![];
    for (name, clean) in [("speech", speech(4.5, 130.0, 0.1)), ("high voice", speech(4.5, 220.0, 0.1)), ("music", song(4.5))] {
        for (codec, args) in [
            ("none", ["-c:a", "pcm_s16le", "-ac", "2", "-ar", "48000"]),
            ("mp3 128", ["-c:a", "libmp3lame", "-b:a", "128k", "-ac", "2"]),
            ("mp3 64", ["-c:a", "libmp3lame", "-b:a", "64k", "-ac", "2"]),
            ("aac 128", ["-c:a", "aac", "-b:a", "128k", "-ac", "2"]),
            ("aac 64", ["-c:a", "aac", "-b:a", "64k", "-ac", "2"]),
            ("aac fast", ["-c:a", "aac", "-b:a", "96k", "-aac_coder", "fast"]),
            ("opus 96", ["-c:a", "libopus", "-b:a", "96k", "-ac", "2"]),
        ] {
            for db in [3.0, 6.0, 12.0] {
                all.push((format!("{name} {db} {codec}"), clean.clone(), through("declip-many", &cut_off(&clean, db, -8.0), &args)));
            }
        }
    }
    let gains: Vec<f32> = all.iter().map(|(name, clean, bad)| gained(name, clean, bad)).collect();
    println!("on average {:.2} dB closer", gains.iter().sum::<f32>() / gains.len() as f32);
}
