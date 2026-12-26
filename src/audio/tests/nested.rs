//! The sound of a compound clip has to be that of the clips in it.
use super::tools::tone;
use super::*;
use std::collections::BTreeSet;
use std::time::Instant;

impl Studio {
    /// all clips of these tracks in one
    fn compound(&mut self, tracks: &[usize]) -> Id {
        let ids: BTreeSet<Id> = tracks.iter().flat_map(|t| &self.p.tracks[*t].clips).map(|c| c.id).collect();
        self.p.make_compound(&ids).unwrap().0
    }
    fn around(&self, from: i64, n: usize, channels: usize) -> Vec<f32> {
        let _all = self.bank.wait_all(&self.p, &AtomicBool::new(false)).unwrap();
        let mut out = vec![0f32; n * channels];
        assert!(Mixer::new(None).mix_to(&self.p, &self.bank, from, 1, &mut out, channels));
        out
    }
    fn line(&self, clip: Id) -> Id {
        self.p.media_of(self.p.clip(clip).unwrap()).unwrap().id
    }
}

/// the largest difference
fn off(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}
fn flat(v: &[Frame]) -> &[f32] {
    bytemuck::cast_slice(v)
}
/// one step of the samples it is kept in, and what adding up in another order makes
const STEP: f32 = 1.1 / 32768.0;

/// voices with everything that changes them: two clips with a crossfade, a panned one with a line, a noisy one with an effect
fn band(name: &str) -> Studio {
    let mut s = Studio::new(name);
    let a = s.media(4.0, |i| 0.2 * (TAU * 440.0 * i / SR as f32).sin());
    let b = s.media(4.0, |i| 0.2 * (TAU * 660.0 * i / SR as f32).sin() * (i / 9000.0).sin());
    let n = s.media(4.0, |i| 0.1 * noise(i));
    s.clip(0, a, 0, 60, 3);
    s.clip(0, b, 60, 60, 20).trans = Some(Trans::new("to_dissolve", 20));
    let c = s.clip(1, b, 10, 100, 0);
    (c.fade_in, c.fade_out, c.speed) = (12, 20, 0.8);
    c.anim(Param::Volume).keys = vec![Key { t: 0, v: 0.3, ease: Ease::Linear }, Key { t: 90, v: 1.0, ease: Ease::InOut }];
    s.clip(2, n, 0, 120, 0).sound_effects = vec![effect(first_six()[0].fx.clone())];
    (s.p.tracks[1].pan, s.p.tracks[1].volume, s.p.tracks[2].volume) = (-0.6, 0.7, 0.5);
    s.p.tracks[2].auto.volume.keys = vec![Key { t: 0, v: 0.2, ease: Ease::Linear }, Key { t: 100, v: 0.9, ease: Ease::Linear }];
    s
}

#[test]
fn a_compound_clip_sounds_like_its_clips() {
    let mut s = band("soundin");
    let n = 4 * SR as usize;
    let before = s.mix(0, n, 1000);
    let film = s.p.clone();
    let id = s.compound(&[0, 1, 2]);
    assert_eq!(s.p.tracks.iter().map(|t| t.clips.len()).sum::<usize>(), 1);
    let now = s.mix(0, n, 1000);
    assert!(off(flat(&before), flat(&now)) <= STEP, "{}", off(flat(&before), flat(&now)));
    // three deep
    for _ in 0..2 {
        let t = s.p.tracks.iter().position(|t| !t.clips.is_empty()).unwrap();
        s.compound(&[t]);
    }
    let deep = s.mix(0, n, 1000);
    assert!(off(flat(&before), flat(&deep)) <= 3.0 * STEP, "{}", off(flat(&before), flat(&deep)));

    // backwards it is the same from its end, apart from the last moment that is faded so it does not click
    let mut back = Studio::new("soundinback");
    back.p = film;
    let id2 = back.compound(&[0, 1, 2]);
    assert_eq!(id, id2);
    back.p.clip_mut(id).unwrap().reverse = true;
    let mut turned = back.mix(0, n, 1000);
    turned.reverse();
    assert!(off(&flat(&before)[1000..n], &flat(&turned)[1000..n]) <= STEP);
    // twice as fast on a tape
    let c = back.p.clip_mut(id).unwrap();
    (c.reverse, c.tape) = (false, true);
    back.p.set_speed(id, 2.0);
    let fast = back.mix(0, n / 2, 1000);
    let slow = tone(&before.iter().map(|v| v.map(|x| (x * 32768.0) as i16)).collect::<Vec<_>>()[20_000..40_000], 440.0);
    let up = tone(&fast.iter().map(|v| v.map(|x| (x * 32768.0) as i16)).collect::<Vec<_>>()[10_000..20_000], 880.0);
    near(up, slow, 0.02);
}

#[test]
fn louder_than_the_samples_and_around_the_listener() {
    // three at full level: more than a file could hold, and the fader outside brings it down again
    let mut s = Studio::new("soundinloud");
    for t in 0..3 {
        s.tone(t, 500.0, 0.9);
    }
    s.p.master.volume = 0.25;
    let before = s.mix(0, SR as usize, 1000);
    s.compound(&[0, 1, 2]);
    let now = s.mix(0, SR as usize, 1000);
    assert!(peak(&now) > 0.6 && off(flat(&before), flat(&now)) < 4.0 * STEP, "{}", off(flat(&before), flat(&now)));

    // 5.1, one voice behind, one in the middle
    let mut s = band("soundinwide");
    s.p.speakers = Speakers::Five;
    s.p.tracks[1].place = Place { back: 0.8, ..Default::default() };
    s.p.tracks[2].place = Place { middle: 1.0, low: 0.5, ..Default::default() };
    let n = 3 * SR as usize;
    let (six, two) = (s.around(0, n, 6), s.around(0, n, 2));
    s.compound(&[0, 1, 2]);
    let (six2, two2) = (s.around(0, n, 6), s.around(0, n, 2));
    for c in 0..6 {
        let of = |v: &[f32]| v.iter().skip(c).step_by(6).copied().collect::<Vec<_>>();
        let (a, b) = (of(&six), of(&six2));
        assert!(a.iter().any(|v| v.abs() > 0.001), "speaker {c} has something to say");
        assert!(off(&a, &b) <= STEP, "speaker {c}: {}", off(&a, &b));
    }
    assert!(off(&two, &two2) < 4.0 * STEP, "folded down: {}", off(&two, &two2));
}

#[test]
fn a_change_inside_is_heard_outside() {
    let mut s = Studio::new("soundinchange");
    s.tone(0, 1000.0, 0.5);
    s.p.tracks[0].clips[0].len = 90;
    let id = s.compound(&[0]);
    let (line, main) = (s.line(id), s.p.open);
    let loud = s.level()[0];
    let how = |s: &Studio| (s.p.media_of(s.p.clip(id).unwrap()).unwrap().clone(), Heard::plain());
    let (old, _) = how(&s);
    // a new colour is no new sound
    s.p.open_line(line);
    s.p.tracks.iter_mut().flat_map(|t| &mut t.clips).for_each(|c| c.color = Some([1, 2, 3]));
    s.p.open_line(main);
    assert_eq!(how(&s).0.path, old.path);
    s.p.open_line(line);
    s.p.tracks.iter_mut().flat_map(|t| &mut t.clips).for_each(|c| c.anim(Param::Volume).v = 0.5);
    s.p.open_line(main);
    let (new, plain) = how(&s);
    assert_ne!(new.path, old.path);
    // the first moment after it the old one is heard, and it never goes silent
    let mut mixer = Mixer::new(None);
    let mut out = vec![[0f32; 2]; 4800];
    let begin = Instant::now();
    loop {
        mixer.mix(&s.p, &s.bank, SR, 1, &mut out);
        let now = rms(&out)[0];
        // it can come in the middle of this
        assert!((loud / 2.0 - 1e-3..loud + 1e-3).contains(&now), "{now} is neither the old nor the new one");
        if (now - loud / 2.0).abs() < 1e-3 {
            break;
        }
        assert!(begin.elapsed().as_secs() < 30);
    }
    assert!(s.bank.peek(&new, plain).is_some());
    // whoever waits gets the right one at once
    s.p.open_line(line);
    s.p.tracks.iter_mut().flat_map(|t| &mut t.clips).for_each(|c| c.anim(Param::Volume).v = 0.25);
    s.p.open_line(main);
    near(s.level()[0], loud / 4.0, 1e-3);
    // the one that was played when the second came had to stay until now
    assert!([&old, &new].iter().all(|m| s.bank.peek(m, plain).is_none()), "nobody needs the old ones");
}

/// how long the mix of a long timeline takes: cargo test cost_of_a_mix -- --ignored --nocapture
#[test]
#[ignore]
fn cost_of_a_mix() {
    let mut s = band("soundincost");
    let m = s.media(600.0, |i| 0.2 * noise(i));
    for t in 0..3 {
        s.p.tracks[t].clips.clear();
        s.clip(t, m, 0, 18_000, 0);
    }
    let _all = s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
    s.compound(&[0, 1, 2]);
    let t = Instant::now();
    let _all = s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
    println!("ten minutes of three tracks: {:?}", t.elapsed());
}

#[test]
fn a_missing_file_does_not_silence_the_others() {
    let mut s = Studio::new("soundinmissing");
    s.tone(0, 1000.0, 0.5);
    s.tone(1, 500.0, 0.5);
    let gone = s.p.media[1].path.clone();
    let id = s.compound(&[0, 1]);
    std::fs::remove_file(gone).unwrap();
    let m = s.p.media_of(s.p.clip(id).unwrap()).unwrap().clone();
    let begin = Instant::now();
    while s.bank.get(&s.p, &m, Heard::plain()).is_none() && begin.elapsed().as_secs() < 10 {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(s.bank.error(&m, Heard::plain()), None);
    let mut out = vec![[0f32; 2]; 4800];
    Mixer::new(None).mix(&s.p, &s.bank, SR, 1, &mut out);
    near(rms(&out)[0], 0.5 / 2f32.sqrt(), 0.01);
}

#[test]
fn silence_after_the_last_sound_is_not_kept() {
    let mut s = Studio::new("soundinfar");
    s.tone(0, 1000.0, 0.5);
    let text = Clip::new(s.p.id(), Kind::Text(TextStyle::default()), 30 * 3600 * 100, 30);
    s.p.place_on_top(text);
    let video = s.p.tracks.iter().position(|t| t.kind == TrackKind::Video).unwrap();
    let id = s.compound(&[0, video]);
    near(s.level()[0], 0.5 / 2f32.sqrt(), 1e-3);
    let m = s.p.media_of(s.p.clip(id).unwrap()).unwrap();
    assert_eq!(s.bank.peek(m, Heard::plain()).unwrap().samples().len(), 64 * SR as usize);
}

/// a voice of one second on track 0, music on track 1 that is lowered by 12 dB under it, a title on a video track
fn spoken(name: &str) -> (Studio, usize) {
    let mut s = Studio::new(name);
    let voice = s.media(1.0, |i| 0.3 * (TAU * 300.0 * i / SR as f32).sin());
    s.clip(0, voice, 45, 30, 0);
    s.tone(1, 2000.0, 0.2);
    let id = s.p.track_id(0);
    s.p.tracks[1].duck = Duck { by: vec![id], how: Ducking { amount: -12.0, down: 0.1, up: 0.2 } };
    let text = Clip::new(s.p.id(), Kind::Text(TextStyle::default()), 0, 120);
    let title = text.id;
    s.p.place_on_top(text);
    let at = s.p.find(title).unwrap().0;
    (s, at)
}
/// the music before, under and after the voice, in dB
fn music_at(s: &Studio) -> [f32; 3] {
    let out = s.mix(0, 4 * SR as usize, 512);
    [0.5f32, 2.2, 3.7].map(|at| {
        let from = (at * SR as f32) as usize;
        let part: Vec<[i16; 2]> = out[from..from + 9600].iter().map(|v| v.map(|x| (x * 32768.0) as i16)).collect();
        to_db(tone(&part, 2000.0) / 0.2)
    })
}
#[track_caller]
fn levels(s: &Studio, want: [f32; 3]) {
    let is = music_at(s);
    assert!(is.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.3), "{is:?} instead of {want:?}");
}

#[test]
fn a_voice_in_a_compound_clip_is_still_one() {
    const LOW: [f32; 3] = [0.0, -12.0, 0.0];
    let (mut s, title) = spoken("soundinvoice");
    levels(&s, LOW);
    let film = s.p.clone();
    let id = s.compound(&[0, title]);
    assert_eq!(film.changed_by_compound(&s.p, id), Vec::<&str>::new());
    levels(&s, LOW);
    // deeper, and only as long as it is heard
    let t = s.p.find(id).unwrap().0;
    let deep = s.compound(&[t]);
    levels(&s, LOW);
    s.p.clip_mut(deep).unwrap().muted = true;
    levels(&s, [0.0; 3]);
    s.p.clip_mut(deep).unwrap().muted = false;
    // apart again
    s.p.take_apart(&[deep].into());
    let id = s.p.tracks.iter().flat_map(|t| &t.clips).find(|c| s.p.media_of(c).is_some_and(|m| m.is_line())).unwrap().id;
    s.p.take_apart(&[id].into());
    levels(&s, LOW);

    // another sound in the same compound clip is no voice, and neither is one on the track of the voice
    for with_title in [true, false] {
        let (mut s, title) = spoken("soundinnoise");
        let noise = s.media(4.0, |i| 0.2 * (TAU * 700.0 * i / SR as f32).sin());
        s.clip(title + 1, noise, 0, 120, 0);
        // without the title it takes the place of the voice
        let id = if with_title { s.compound(&[0, title, title + 1]) } else { s.compound(&[0, title + 1]) };
        assert_eq!(s.p.find(id).unwrap().0 == 0, !with_title);
        levels(&s, LOW);
    }

    // voice and music both go in
    for with in [vec![0, 1], vec![0, 1, 2]] {
        let (mut s, _) = spoken("soundinboth");
        s.compound(&with);
        levels(&s, LOW);
    }
}

#[test]
fn music_in_a_compound_clip_is_still_lowered() {
    let (mut s, title) = spoken("soundinlow");
    let film = s.p.clone();
    let id = s.compound(&[1, title]);
    assert_eq!(film.changed_by_compound(&s.p, id), Vec::<&str>::new());
    levels(&s, [0.0, -12.0, 0.0]);
    // with a sound that was not lowered there is no right way, and it is said
    let (mut s, title) = spoken("soundinlow2");
    let other = s.media(4.0, |i| 0.1 * (TAU * 700.0 * i / SR as f32).sin());
    s.clip(title + 1, other, 0, 120, 0);
    let film = s.p.clone();
    let id = s.compound(&[1, title, title + 1]);
    let said = film.changed_by_compound(&s.p, id);
    assert!(said.len() == 1 && said[0].contains("lowered under a voice"), "{said:?}");
    levels(&s, [0.0; 3]);
}

#[test]
fn the_fader_of_one_track_is_not_for_the_others() {
    let both = |s: &Studio| {
        // from the start, or an echo would not know what came before
        let out = s.mix(0, 2 * SR as usize, 1000);
        [0, 1].map(|side| {
            let part: Vec<[i16; 2]> = out[SR as usize..].iter().map(|v| [(v[side] * 32768.0) as i16; 2]).collect();
            [300.0, 2000.0].map(|f| tone(&part, f))
        })
    };
    let made = |change: &dyn Fn(&mut Track)| {
        let mut s = Studio::new("soundinfader");
        s.tone(0, 300.0, 0.3);
        s.tone(1, 2000.0, 0.2);
        change(&mut s.p.tracks[0]);
        s
    };
    let changes: [&dyn Fn(&mut Track); 4] =
        [&|t| t.volume = 0.25, &|t| t.pan = -1.0, &|t| t.effects = vec![effect(Fx::Reverb(Default::default()))], &|t| {
            t.auto.volume.keys = vec![Key { t: 0, v: 0.2, ease: Ease::Linear }, Key { t: 100, v: 0.9, ease: Ease::Linear }]
        }];
    for (n, change) in changes.into_iter().enumerate() {
        let mut s = made(change);
        let want = both(&s);
        let film = s.p.clone();
        let id = s.compound(&[0, 1]);
        let is = both(&s);
        assert!(is.iter().flatten().zip(want.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-3), "{n}: {is:?} instead of {want:?}");
        assert!(s.p.find(id).unwrap().0 != 0 && film.changed_by_compound(&s.p, id).is_empty());
        // alone it stays on its track
        let mut s = made(change);
        let want = both(&s);
        let id = s.compound(&[0]);
        assert!(s.p.find(id).unwrap().0 == 0 && both(&s).iter().flatten().zip(want.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-3));
    }
    // on the main track there is no other place, so it is said
    let mut s = made(&|t| t.volume = 0.25);
    (s.p.tracks[0].kind, s.p.magnetic, s.p.media[0].video) = (TrackKind::Video, true, true);
    let film = s.p.clone();
    let id = s.compound(&[0, 1]);
    let said = film.changed_by_compound(&s.p, id);
    assert!(said.len() == 1 && said[0].contains("goes through the volume"), "{said:?}");
}
