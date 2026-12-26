//! Moving the playhead by hand, with a mouse and a sound card that are computed.
use super::effects::speech;
use super::*;
use crate::audio::scrub::{Piece, Scrub};
use std::collections::VecDeque;

/// What the sound card gets while the playhead is at `head(ms)`, asked 60 times a second as the window does. The card
/// takes 10 ms at once, and mixing takes 3 ms.
pub fn heard(s: &Studio, ms: i64, head: impl Fn(i64) -> i64) -> Vec<Frame> {
    s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
    let mut scrub = Scrub::default();
    let mut mixer = Mixer::new(None);
    let (mut out, mut wide, mut at, mut ready) = (vec![], vec![], head(0), None);
    for t in 0..ms {
        if t % 16 == 0 && head(t) != at {
            scrub.go(Piece::new(s.p.fps, head(t), (head(t) - at).signum()));
            at = head(t);
        }
        if ready.is_none() {
            ready = scrub.due(480).map(|p| (p, t + 3));
        }
        if let Some((p, _)) = ready.take_if(|r| r.1 <= t) {
            let mut raw = vec![Wide::default(); p.needs()];
            mix_at(&mut mixer, &s.p, &s.bank, p.at, p.way, 2, &mut wide, &mut raw);
            scrub.put(p, &raw);
        }
        if t % 10 == 0 {
            out.extend((0..480).map(|_| scrub.take().map_or([0.0; 2], |v| [v[0], v[1]])));
        }
    }
    out
}
fn sounding(v: &[Frame]) -> f32 {
    v.iter().filter(|v| v[0].abs() > 1e-4).count() as f32 / SR as f32 * 1000.0
}
/// a second of something like a voice on the timeline, thirty frames for every one
fn talk(name: &str, secs: f32) -> Studio {
    let mut s = Studio::new(name);
    let v = speech(secs, 120.0, 0.1);
    let m = s.media(secs, |i| v[i as usize][0]);
    s.clip(0, m, 0, (secs * 30.0) as i64, 0);
    s
}

#[test]
fn a_playhead_that_rests_is_silent() {
    let mut s = Studio::new("scrub-rest");
    s.tone(0, 440.0, 0.5);
    // half a second at the same place, one frame on, and half a second there
    let out = heard(&s, 1200, |t| if t < 500 { 30 } else { 31 });
    assert_eq!(peak(&out[..SR as usize / 2]), 0.0);
    let rest = &out[SR as usize / 2..];
    println!("one frame is heard for {:.0} ms", sounding(rest));
    assert!((25.0..45.0).contains(&sounding(rest)) && peak(rest) > 0.45);
    assert_eq!(peak(&rest[SR as usize / 10..]), 0.0, "still something after 100 ms");
    // and nothing ever clicks: a tone of 440 Hz moves by 0.029 from sample to sample, the soft edges add a little
    let slope = 0.5 * TAU * 440.0 / SR as f32;
    println!("largest step {:.4}, that of the tone {slope:.4}", jump(&out));
    assert!(jump(&out) < slope * 1.15);
}

#[test]
fn dragging_sounds_like_playing() {
    let mut tone = Studio::new("scrub-tone");
    tone.tone(0, 220.0, 0.5);
    let slope = 0.5 * TAU * 220.0 / SR as f32;
    // frames in 1.5 seconds: a slow drag, as fast as playing, three times as fast, and the same backwards
    for speed in [0.5, 1.0, 2.0, -0.5, -1.0, -2.0] {
        let start = if speed > 0.0 { 5.0 } else { 115.0 };
        let out = heard(&tone, 1700, |t| (start + t.min(1500) as f64 * 0.03 * speed) as i64);
        let middle = &out[SR as usize / 10..SR as usize * 14 / 10];
        // how even it is: the level of every 10 ms
        let levels: Vec<f32> = middle.chunks(480).map(|b| rms(b)[0]).collect();
        let mean = levels.iter().sum::<f32>() / levels.len() as f32;
        println!(
            "{speed} x: {:.0} ms of 1500 sound, level {mean:.2} of 0.35, largest step {:.4} of {slope:.4}",
            sounding(&out),
            jump(&out)
        );
        assert!(jump(&out) < slope * 1.3, "{speed}: a click of {}", jump(&out));
        assert_eq!(peak(&out[SR as usize * 162 / 100..]), 0.0, "{speed}: it goes on after the mouse rests");
        if speed.abs() >= 1.0 {
            assert!(mean > 0.33 && levels.iter().all(|l| *l > 0.28), "{speed}: gaps, {levels:.2?}");
        }
    }
}

#[test]
fn speech_is_heard_once_and_without_clicks() {
    let s = talk("scrub-talk", 4.0);
    s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
    let plain = jump(&s.mix(0, 3 * SR as usize, 1000));
    for speed in [0.3, 1.0, 4.0, -1.0] {
        let start = if speed > 0.0 { 0.0 } else { 110.0 };
        let out = heard(&s, 1200, |t| (start + t.min(900) as f64 * 0.03 * speed) as i64);
        println!("speech at {speed} x: largest step {:.4}, while playing {plain:.4}", jump(&out));
        assert!(peak(&out) > 0.1 && jump(&out) < plain * 1.4);
    }
}

#[test]
fn the_first_frame_after_a_cut_is_only_that() {
    let mut s = Studio::new("scrub-cut");
    let (a, b) =
        (s.media(2.0, |i| 0.5 * (TAU * 500.0 * i / SR as f32).sin()), s.media(2.0, |i| 0.5 * (TAU * 2000.0 * i / SR as f32).sin()));
    s.clip(0, a, 0, 30, 5);
    s.clip(0, b, 30, 30, 5);
    let part = |v: &[Frame], f: f32| {
        let (s, c) = v.iter().enumerate().fold((0.0, 0.0), |(s, c), (i, v)| {
            let w = TAU * f * i as f32 / SR as f32;
            (s + v[0] * w.sin(), c + v[0] * w.cos())
        });
        f32::hypot(s, c) * 2.0 / v.iter().filter(|v| v[0] != 0.0).count().max(1) as f32
    };
    for (from, to, own, other) in [(29, 30, 2000.0, 500.0), (31, 30, 2000.0, 500.0), (28, 29, 500.0, 2000.0), (30, 29, 500.0, 2000.0)] {
        let out = heard(&s, 200, |t| if t < 50 { from } else { to });
        println!("{from} to {to}: {:.3} of its own tone, {:.3} of the other", part(&out, own), part(&out, other));
        // a piece lasts 40 ms and a frame 33, so a little of the neighbour is in it
        assert!(part(&out, own) > 0.25 && part(&out, other) < 0.06);
    }
}

#[test]
fn playing_ends_and_begins_softly() {
    let mut s = Studio::new("scrub-stop");
    s.tone(0, 440.0, 0.5);
    // stopped at the top of the wave
    let playing: VecDeque<Wide> =
        s.mix(SR + 27, 4000, 1000).iter().map(|v| std::array::from_fn(|c| if c < 2 { v[c] } else { 0.0 })).collect();
    let mut scrub = Scrub::default();
    scrub.let_go(&playing);
    let out: Vec<Frame> = (0..1000).map(|_| scrub.take().map_or([0.0; 2], |v| [v[0], v[1]])).collect();
    near(out[0][0], playing[0][0], 0.001);
    assert!(out[0][0].abs() > 0.4 && peak(&out[400..]) == 0.0 && jump(&out) < 0.032, "{}", jump(&out));
}

/// the real player, with its thread and without a sound card
#[test]
fn the_player_lets_a_place_be_heard() {
    let mut s = Studio::new("scrub-player");
    s.tone(0, 440.0, 0.5);
    s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
    let (player, p) = (Player::new(s.bank.clone()), Arc::new(s.p.clone()));
    let loudest = || (0..60).map(|_| (std::thread::sleep(Duration::from_millis(5)), player.level()[0]).1).fold(0.0, f32::max);
    player.scrub(p.clone(), 40, 1);
    assert!(loudest() > 0.45);
    // time for the last 50 ms to leave the meter
    let before = player.frame();
    assert!(loudest() >= 0.0 && before == player.frame());
    player.play(p.clone(), 10, 1);
    assert!(loudest() > 0.45 && player.frame() > 12);
}
