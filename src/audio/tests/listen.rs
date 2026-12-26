//! Hits in a part of the spectrum, on known times and under louder things.
use super::*;

/// a drum of one tone at these moments
fn drum(t: f32, hits: &[f32], hz: f32) -> f32 {
    let k = hits.partition_point(|h| *h <= t);
    let Some(since) = k.checked_sub(1).map(|k| t - hits[k]) else { return 0.0 };
    (since * 1000.0).min(1.0) * (-since / 0.06).exp() * (TAU * hz * since).sin()
}

/// chords that go on all the time, around `hz`
fn pad(t: f32, hz: f32) -> f32 {
    [1.0, 1.26, 1.5].iter().map(|k| (TAU * hz * k * t).sin()).sum::<f32>() / 3.0 * (1.0 + 0.2 * (TAU * 0.3 * t).sin())
}

fn studio(name: &str, secs: f32, wave: impl Fn(f32) -> f32) -> Studio {
    let mut s = Studio::new(name);
    let m = s.media(secs, |i| wave(i / SR as f32));
    s.clip(0, m, 0, (secs * 30.0) as i64, 0);
    s
}

/// The frames on which a hit is the newest thing that happened, as a movement sees them: in the middle of a frame.
fn begins(s: &Studio, tones: Tones, rise: f32, frames: i64) -> Vec<i64> {
    let since = |f: i64| s.bank.ask(&s.p, Ask::Hit(Hear::Mix, tones, rise), f as f64 + 0.5, true).ok().unwrap().since;
    let mut all: Vec<i64> = (0..frames).filter(|f| since(*f) < 1.0 / 30.0 + 1e-4).collect();
    // one that lies between two frames to the millisecond is new on both
    all.dedup_by(|b, a| *b == *a + 1);
    all
}

fn near(found: &[i64], hits: &[f32]) -> (usize, usize) {
    let close = |f: i64, h: f32| (f as f32 - (h * 30.0).floor()).abs() <= 1.0;
    let missed = hits.iter().filter(|h| !found.iter().any(|f| close(*f, **h))).count();
    (missed, found.iter().filter(|f| !hits.iter().any(|h| close(**f, *h))).count())
}

#[test]
fn hits_are_heard_under_a_loud_pad() {
    let hits: Vec<f32> = (0..24).map(|i| 0.63 + i as f32 * 0.5 + (i % 3) as f32 * 0.013).collect();
    let s = studio("hits", 14.0, |t| 0.25 * drum(t, &hits, 60.0) + 0.55 * pad(t, 440.0) + 0.002 * noise(t * 48000.0));
    let begin = std::time::Instant::now();
    let found = begins(&s, Tones::Low, 5.0, 420);
    println!("one look takes {:?}", begin.elapsed() / 420);
    assert_eq!((near(&found, &hits), found.len()), ((0, 0), 24), "{found:?}");
    // the pad holds its notes, nothing is hit in there
    assert_eq!(begins(&s, Tones::From(400.0, 700.0), 5.0, 420).len(), 0);
    // the picture in the panel says the same
    let shown = s.bank.hits_around(&s.p, Hear::Mix, Tones::Low, 5.0, 60.0, 4.0).ok().unwrap();
    assert_eq!((shown.len(), shown.iter().filter(|v| v.2).count()), (401, hits.iter().filter(|h| **h < 4.0).count()));
    let early = s.bank.hits_around(&s.p, Hear::Mix, Tones::Low, 5.0, 0.0, 4.0).ok().unwrap();
    assert!(early[..200].iter().all(|v| !v.2) && early.iter().filter(|v| v.2).count() == 3, "nothing is before the start");
    // a line that is too high lets nothing through
    assert_eq!(begins(&s, Tones::Low, 40.0, 420).len(), 0);
}

#[test]
fn the_line_goes_with_the_music() {
    // loud for ten seconds, then the same drum 24 dB quieter with another pitch, then a break of two seconds in between
    let a: Vec<f32> = (0..20).map(|i| 0.5 + i as f32 * 0.5).collect();
    let b: Vec<f32> = (0..20).map(|i| 13.0 + i as f32 * 0.5).collect();
    let s = studio("line", 24.0, |t| {
        if t < 12.0 { 0.8 * drum(t, &a, 55.0) + 0.1 * pad(t, 130.0) } else { 0.05 * drum(t, &b, 80.0) + 0.006 * pad(t, 130.0) }
    });
    let all: Vec<f32> = a.iter().chain(&b).copied().collect();
    let found = begins(&s, Tones::Low, 5.0, 720);
    assert_eq!(near(&found, &all), (0, 0), "{found:?}");
    let at = |t: f64| s.bank.ask(&s.p, Ask::Hit(Hear::Mix, Tones::Low, 5.0), t * 30.0, true).ok().unwrap();
    assert!(at(5.1).strength > 0.9 && at(18.1).strength > 0.9, "each is as loud as those around it");
    assert!(at(5.1).line > at(18.1).line + 15.0);
}

#[test]
fn louder_hits_are_stronger_and_a_held_note_is_steady() {
    let hits: Vec<f32> = (0..12).map(|i| 1.0 + i as f32).collect();
    let s = studio("loudhits", 14.0, |t| (if t as i32 % 2 == 0 { 0.8 } else { 0.2 }) * drum(t, &hits, 60.0));
    let at = |t: f64| s.bank.ask(&s.p, Ask::Hit(Hear::Mix, Tones::Low, 5.0), t * 30.0, true).ok().unwrap();
    assert!(at(6.1).strength > 0.95 && (0.5..0.7).contains(&at(5.1).strength), "{} {}", at(6.1).strength, at(5.1).strength);
    let level: Vec<f32> = (0..30).map(|i| at(6.05 + i as f64 / 32.0).level).collect();
    assert!(level[0] > 0.85 && level[14] < 0.2 && level.windows(2).take(28).all(|w| w[1] <= w[0] + 0.02), "{level:?}");
    // a note of an organ does not tremble
    let s = studio("held", 6.0, |t| 0.3 * (TAU * 82.4 * t).sin() + 0.2 * (TAU * 110.0 * t).sin());
    let at = |t: f64| s.bank.ask(&s.p, Ask::Hit(Hear::Mix, Tones::Low, 5.0), t * 30.0, true).ok().unwrap();
    let level: Vec<f32> = (0..60).map(|i| at(2.0 + i as f64 / 30.0).level).collect();
    let (low, high) = level.iter().fold((1f32, 0f32), |(a, b), v| (a.min(*v), b.max(*v)));
    assert!(low > 0.8 && high - low < 0.12, "{low} to {high}");
    // and is one hit at most, where it begins
    assert!(begins(&s, Tones::Low, 5.0, 180).iter().all(|f| *f < 3));
}

#[test]
fn the_beat_is_found_wherever_it_sits() {
    let hits: Vec<f32> = (0..36).map(|i| 0.7 + i as f32 * 0.52).collect();
    for (hz, other) in [(60.0, 900.0), (200.0, 2500.0), (2000.0, 150.0), (8000.0, 300.0)] {
        let s = studio(&format!("sits{hz}"), 20.0, |t| 0.2 * drum(t, &hits, hz) + 0.6 * pad(t, other) + 0.002 * noise(t * 48000.0));
        let (tones, rise) = s.bank.stands_out(&s.p, Hear::Mix, (0, 600)).unwrap();
        let found = begins(&s, tones, rise, 600);
        println!("a beat at {hz} Hz under a pad at {other}: {tones:?}, {rise} dB, missed and wrong {:?}", near(&found, &hits));
        let (from, to) = tones.hz();
        assert!(from <= hz && hz <= to && to / from < 8.0, "{hz}: {tones:?}");
        assert_eq!(near(&found, &hits), (0, 0), "{hz}: {found:?}");
    }
    // eight hats in a second are clearer than the kick under them, and nothing anybody would move to
    let hats: Vec<f32> = (0..150).map(|i| 0.7 + i as f32 * 0.13).collect();
    let s = studio("sitsunder", 20.0, |t| 0.4 * drum(t, &hits, 60.0) + 0.3 * drum(t, &hats, 9000.0) + 0.05 * pad(t, 300.0));
    let (tones, rise) = s.bank.stands_out(&s.p, Hear::Mix, (0, 600)).unwrap();
    assert_eq!((tones.hz().1 < 200.0, near(&begins(&s, tones, rise, 600), &hits)), (true, (0, 0)), "{tones:?}");
    // hats on every second beat, far below the music, are clearer than the kick too, but the kick is what one feels
    let (kicks, hats): (Vec<f32>, Vec<f32>) =
        ((0..36).map(|i| hits[i] + (i % 4 / 3) as f32 * 0.13).collect(), hits.iter().step_by(2).map(|t| t + 0.26).collect());
    let song = |t: f32, kick: f32| kick * drum(t, &kicks, 60.0) + 0.02 * drum(t, &hats, 9000.0) + 0.2 * pad(t, 300.0) + 0.06 * pad(t, 65.0);
    let s = studio("sitsheavy", 20.0, |t| song(t, 0.3));
    let (tones, rise) = s.bank.stands_out(&s.p, Hear::Mix, (0, 600)).unwrap();
    assert_eq!((tones.hz().1 < 200.0, near(&begins(&s, tones, rise, 600), &kicks)), (true, (0, 0)), "{tones:?}");
    // without a kick they are all there is, however quiet
    let s = studio("sitsquiet", 20.0, |t| song(t, 0.0));
    let (tones, rise) = s.bank.stands_out(&s.p, Hear::Mix, (0, 600)).unwrap();
    assert_eq!((tones.hz().0 > 4000.0, near(&begins(&s, tones, rise, 600), &hats)), (true, (0, 0)), "{tones:?}");
    // nothing to go by
    let s = studio("sitsnowhere", 10.0, |t| 0.5 * pad(t, 300.0));
    assert_eq!(s.bank.stands_out(&s.p, Hear::Mix, (0, 300)), None);
    assert_eq!(s.bank.stands_out(&Project::default(), Hear::Mix, (0, 300)), None, "nothing is there");
}

/// Real music: `DRUMS=folder`, see alike.rs. What is chosen there, and how much of it is a drum.
#[test]
#[ignore]
fn where_real_songs_have_their_beat() {
    let mut files: Vec<PathBuf> = std::fs::read_dir(std::env::var("DRUMS").unwrap()).unwrap().map(|f| f.unwrap().path()).collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "wav"));
    files.sort();
    for f in files {
        let mut s = Studio::new("beatreal");
        let m = Media { id: 1, ..crate::media::probe(&f).unwrap() };
        let len = (m.dur * 30.0) as i64;
        s.p.media.push(m);
        s.clip(0, 1, 0, len, 0);
        let begin = std::time::Instant::now();
        let got = s.bank.stands_out(&s.p, Hear::Mix, (0, len));
        let took = begin.elapsed();
        let text = std::fs::read_to_string(f.with_extension("txt")).unwrap();
        let of = |kind: &str| -> Vec<f32> {
            let l = text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()).filter(|l| l.len() == 2 && l[1] == kind);
            l.map(|l| l[0].parse().unwrap()).collect()
        };
        let line = got.map(|(tones, rise)| {
            let found = begins(&s, tones, rise, len);
            let hits = ["KD", "SD", "HH"].map(|k| {
                let real = of(k);
                format!("{k} {}/{}", real.len() - near(&found, &real).0, real.len())
            });
            let any: Vec<f32> = ["KD", "SD", "HH", "CY", "TT", "OT"].iter().flat_map(|k| of(k)).collect();
            format!("{:?} {rise} dB, {} hits, {} beside every drum, {hits:?}", tones.hz(), found.len(), near(&found, &any).1)
        });
        println!("{}: {line:?} in {took:?}", f.file_stem().unwrap().to_string_lossy());
    }
}
