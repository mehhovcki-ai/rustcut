//! The tools of a sound page on files as people have them: 44.1 and 48 kHz, one, two and six channels, and an hour long.
use super::effects::speech;
use super::*;
use crate::audio::scrub::{Piece, Scrub};

/// a recording that was cut off and has a quiet room in its pauses, as 24 bits with this rate and so many channels
fn file(s: &mut Studio, rate: u32, channels: usize) -> Id {
    let room = |i: usize| noise(i as f32) * 0.002;
    let v: Vec<Frame> = speech(6.0, 130.0, 0.2).iter().enumerate().map(|(i, v)| [v[0].clamp(-0.4, 0.4) + room(i); 2]).collect();
    let id = s.p.id();
    let (raw, path) = (s.dir.join(format!("{id}.wav")), s.dir.join(format!("{id}.mkv")));
    let mut wav = record::Wav::new(std::fs::File::create(&raw).unwrap(), rate, channels == 1).unwrap();
    wav.push(&v).unwrap();
    wav.finish().unwrap();
    let path = if channels == 6 {
        // everybody speaks out of the middle, as in films
        let args = ["-i", raw.to_str().unwrap(), "-af", "pan=5.1|c0=0*c0|c1=0*c0|c2=c0|c3=0*c0|c4=0*c0|c5=0*c0", "-c:a", "pcm_s24le"];
        crate::media::tests::make(&args, &path);
        path
    } else {
        raw
    };
    s.p.media.push(Media { id, ..crate::media::probe(&path).unwrap() });
    id
}

#[test]
fn every_rate_and_every_number_of_channels() {
    for (rate, channels) in [(44100, 1), (44100, 2), (48000, 1), (48000, 2), (44100, 6), (48000, 6)] {
        for speakers in [Speakers::Stereo, Speakers::Five] {
            let mut s = Studio::new("files");
            s.p.speakers = speakers;
            let m = file(&mut s, rate, channels);
            assert_eq!(s.p.media[0].sounds[0].channels as usize, channels);
            s.clip(0, m, 0, 150, 0).sound_effects = vec![effect(Fx::Declip(Declip::default()))];
            let id = s.p.tracks[0].clips[0].id;
            let count = speakers.channels();
            let mix = |s: &Studio| {
                let _kept = s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
                let mut out = vec![0f32; 4 * SR as usize * count];
                assert!(Mixer::new(None).mix_to(&s.p, &s.bank, 0, 1, &mut out, count));
                out
            };
            let top = |v: &[f32]| v.iter().fold(0f32, |m, v| m.max(v.abs()));
            let bad = top(&mix(&s));
            let new = learn(&s.p, &s.bank, Whose::Clip(id), 0, None, &AtomicBool::new(false)).unwrap();
            let Fx::Declip(d) = new else { panic!() };
            s.p.clip_mut(id).unwrap().sound_effects[0].fx = new;
            let mixed = mix(&s);
            let good = top(&mixed);
            // a word goes, the room stays
            let h = s.p.hole(0, (60, 90)).unwrap();
            let made = room(&s.p, &s.bank, &h).unwrap();
            let made = &made[4800..made.len() - 4800]; // the word swings out first
            // moving the playhead: one frame, then nothing
            let mut scrub = Scrub::default();
            scrub.go(Piece::new(s.p.fps, 19, 1));
            let piece = scrub.due(0).unwrap();
            let (mut wide, mut raw) = (vec![], vec![Wide::default(); piece.needs()]);
            mix_at(&mut Mixer::new(None), &s.p, &s.bank, piece.at, 1, count, &mut wide, &mut raw);
            scrub.put(piece, &raw);
            let heard: Vec<Wide> = std::iter::from_fn(|| scrub.take()).collect();
            let loud = heard.iter().flatten().fold(0f32, |m, v| m.max(v.abs()));
            println!(
                "{rate} Hz, {channels} channels to {count} speakers: cut at {:.3}, highest {bad:.3} -> {good:.3}, room {:.1} dB, scrubbed {} samples up to {loud:.2}",
                d.cut.up,
                to_db(rms(made)[0]),
                heard.len()
            );
            assert!(d.cut.known() && good > bad * 1.3, "nothing was repaired");
            assert!((-70.0..-50.0).contains(&to_db(rms(made)[0])));
            // the same as playing makes of these 40 ms, but for the soft ends
            let own = top(&mixed[piece.at as usize * count..][..1920 * count]);
            assert!(loud > 0.01 && loud <= own * 1.01 && loud > own * 0.5 && heard.len() == 1920, "{loud} of {own}");
        }
    }
}

/// An hour that was too loud for one second. It has to be found, and not to take forever.
#[test]
fn an_hour_with_one_shout() {
    let mut s = Studio::new("hour");
    let v = speech(5.0, 130.0, 0.05);
    let n = v.len();
    let m = s.media(3600.0, |i| {
        let i = i as usize;
        let x = v[i % n][0];
        if (i / SR as usize) == 2000 { (x * 6.0).clamp(-0.5, 0.5) } else { x }
    });
    s.clip(0, m, 0, 3600 * 30, 0).sound_effects = vec![effect(Fx::Declip(Declip::default()))];
    let id = s.p.tracks[0].clips[0].id;
    drop(s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap());
    let from = std::time::Instant::now();
    let Fx::Declip(d) = learn(&s.p, &s.bank, Whose::Clip(id), 0, None, &AtomicBool::new(false)).unwrap() else { panic!() };
    println!("an hour: cut at {:.3}, found in {:.1} s", d.cut.up, from.elapsed().as_secs_f32());
    near(d.cut.up, 0.5, 0.01);
    assert!(from.elapsed().as_secs() < 15);
}

#[test]
fn a_bug_while_decoding_is_an_error_and_no_endless_wait() {
    let mut s = Studio::new("bug");
    let m = s.media(1.0, |_| 0.1);
    let nowhere = Repair { area: Area::Box([f64::NAN, 100.0], [f64::NAN, 200.0]), cure: Cure::Remove };
    s.clip(0, m, 0, 30, 0).repairs = vec![nowhere];
    let (done, wait) = std::sync::mpsc::channel();
    let (p, bank) = (s.p.clone(), s.bank.clone());
    std::thread::spawn(move || done.send(bank.wait_all(&p, &AtomicBool::new(false)).map(|_| ())));
    let e = wait.recv_timeout(Duration::from_secs(30)).unwrap().unwrap_err();
    assert!(e.contains("hit a bug"), "{e}");
}
