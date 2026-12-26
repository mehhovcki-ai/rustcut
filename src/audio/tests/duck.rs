use super::*;

#[test]
fn speech_ducking_follows_phrases_and_leaves_the_voice_alone() {
    let mut s = Studio::new("speech-duck");
    s.tone(0, 1000.0, 0.2);
    // Two voiced bursts with changing pitch, on top of a fan, room noise and one loud click.
    let voice = s.media(4.0, |i| {
        let t = i / SR as f32;
        let phase = TAU * (142.0 * t + 8.0 * t * t);
        let room = 0.07 * (TAU * 45.0 * t).sin() + 0.006 * noise(i);
        let click = if i == 12000.0 { 0.5 } else { 0.0 };
        let words = if (1.0..1.37).contains(&t) || (1.51..1.94).contains(&t) {
            0.1 * (phase.sin() + (3.0 * phase).sin() + 0.6 * (7.0 * phase).sin())
        } else {
            0.0
        };
        room + click + words
    });
    s.clip(1, voice, 0, 120, 0);
    // The left speaker lets us measure just the background, the right just the narration.
    s.p.tracks[0].pan = -1.0;
    s.p.tracks[1].pan = 1.0;
    let n = 3 * SR as usize;
    let plain = s.mix(0, n, n);
    let id = s.p.track_id(1);
    let how = Ducking { speech: true, amount: -16.0, down: 0.12, hold: 0.2, up: 0.3, ..Default::default() };
    s.p.tracks[0].duck = Duck { by: vec![id], how };
    let out = s.mix(0, n, 337);
    assert!(s.mix(0, n, n) == out);
    assert!(out.iter().zip(&plain).all(|(v, p)| v[1] == p[1]));
    let at = |ms: usize| {
        let range = ms * 48..(ms + 20) * 48;
        to_db(rms(&out[range.clone()])[0] / rms(&plain[range])[0])
    };
    assert!(out[..47000] == plain[..47000]); // even at the click
    assert!((-10.0..-1.0).contains(&at(1020)));
    for ms in [1300, 1460, 1850, 2080] {
        near(at(ms), -16.0, 0.05);
    }
    assert!(at(2080) < at(2170) && at(2170) < at(2290) && at(2290) < -1.0);
    near(at(2900), 0.0, 0.05);
    // No steps at a chunk boundary, including the end of the release.
    for (a, b) in out.windows(2).zip(plain.windows(2)) {
        if b[0][0].abs() > 0.001 && b[1][0].abs() > 0.001 {
            assert!((a[1][0] / b[1][0] - a[0][0] / b[0][0]).abs() < 0.002);
        }
    }
    s.p.tracks[0].duck.how.off = true;
    assert!(s.mix(0, n, 512) == plain);
    s.p.tracks[0].duck.how.off = false;
    s.p.tracks[1].mute = true;
    assert!(s.mix(0, n, 512).iter().zip(&plain).all(|(v, p)| v[0] == p[0]));
}

#[test]
fn speech_ducking_threshold_and_project_limits() {
    let mut s = Studio::new("duck-level");
    s.tone(0, 1000.0, 0.2);
    s.tone(1, 480.0, 0.04);
    s.p.tracks[1].pan = 1.0;
    let id = s.p.track_id(1);
    let how = Ducking { speech: true, amount: -6.0, threshold: -20.0, hold: 0.0, down: 0.01, ..Default::default() };
    s.p.tracks[0].duck = Duck { by: vec![id], how };
    let level = |s: &Studio| to_db(rms(&s.mix(0, 48000, 777)[24000..])[0] * 2f32.sqrt() / 0.2);
    near(level(&s), 0.0, 0.05);
    s.p.tracks[0].duck.how.threshold = -40.0;
    near(level(&s), -6.0, 0.05);

    // Bypassing a running effect restores the level promptly without losing its sources.
    let mut mixer = Mixer::new(None);
    let mut block = vec![[0.0; 2]; SR as usize / 2];
    s.p.tracks[0].duck.how.up = 5.0;
    assert!(mixer.mix(&s.p, &s.bank, 0, 1, &mut block));
    s.p.tracks[0].duck.how.off = true;
    assert!(mixer.mix(&s.p, &s.bank, SR / 2, 1, &mut block));
    near(to_db(rms(&block[2400..7200])[0] * 2f32.sqrt() / 0.2), 0.0, 0.05);

    let file = s.dir.join("duck.rustcut");
    s.p.save(&file).unwrap();
    assert_eq!(Project::load(&file).unwrap().tracks[0].duck, s.p.tracks[0].duck);
    s.p.tracks[0].duck.how.threshold = -1000.0;
    s.p.tracks[0].duck.how.hold = 40.0;
    s.p.check().unwrap();
    let how = s.p.tracks[0].duck.how;
    assert_eq!((how.threshold, how.hold), (-60.0, 1.0));
    let old: Duck = serde_json::from_str(r#"{"by":[2],"amount":-9.0,"down":0.1,"up":0.3}"#).unwrap();
    assert!(old.active() && !old.how.speech);
    assert_eq!((old.how.hold, old.how.amount), (0.25, -9.0));
}
