use super::engine::*;
use super::*;
use crate::audio::tests::Studio;

fn said(lines: &str) -> Listener {
    let mut l = Listener::default();
    lines.lines().for_each(|x| _ = l.line(x.as_bytes()));
    l
}
fn seen(l: &Listener) -> Vec<(&str, i64, i64, u8)> {
    l.words.iter().map(|w| (&w.text[..], w.start, w.end, w.sure)).collect()
}

/// as the engine wrote it down
const ENGLISH: &str = "on CPU
at 352
piece 0 11407 0.000
token 240 560 0.999  And
token 560 880 1.000  so
token 880 880 0.784 ,
token 1040 1280 0.998  my
token 1280 1360 0.978  f
token 1360 1520 1.000 ell
token 1520 1760 0.450 ow
token 1760 2000 1.000  Amer
token 2000 2320 1.000 ic
token 2320 2640 1.000 ans
token 2896 2896 0.851 ,
at 12288
end";

#[test]
fn tokens_become_words() {
    let l = said(ENGLISH);
    let want = [
        ("And", 240, 560, 100),
        ("so,", 560, 880, 100),
        ("my", 1040, 1280, 100),
        ("fellow", 1280, 1760, 45),
        ("Americans,", 1760, 2640, 100),
    ];
    assert_eq!(seen(&l), want);
    assert_eq!((l.done, l.card), (12288, false));
    assert!(said("on AMD Radeon RX 6600").card);
}

#[test]
fn a_letter_can_be_cut_in_two() {
    let mut l = Listener::default();
    // Whisper cuts Cyrillic and Chinese letters where it likes
    let lines: [&[u8]; 6] = [
        b"token 0 200 0.9  \xd0\x9f\xd1",
        b"token 200 400 0.8 \x80\xd0\xb8",
        "token 400 600 0.9 вет".as_bytes(),
        "token 600 700 0.9  —".as_bytes(),
        "token 1000 1300 0.7  мир".as_bytes(),
        b"end",
    ];
    assert!(lines.iter().map(|x| l.line(x)).collect::<Vec<_>>().ends_with(&[false, true]));
    assert_eq!(seen(&l), [("Привет —", 0, 600, 80), ("мир", 1000, 1300, 70)]);
    // no spaces, so each sign has a time
    let l = said("token 0 400 0.9 今日\ntoken 400 600 0.8 は、\ntoken 600 900 0.9 雨\nend");
    assert_eq!(
        seen(&l),
        [("今", 0, 400, 90), ("日", 0, 400, 90), ("は、", 400, 600, 80), ("雨", 600, 900, 90)].map(|w| if w.0 == "今" {
            ("今", 0, 1, 90)
        } else {
            w
        })
    );
}

#[test]
fn what_nobody_said_is_left_out() {
    // it doubts that somebody speaks, and is not sure of the words
    let l = said(
        "piece 0 900 0.850\ntoken 0 400 0.300  Thank\ntoken 400 900 0.200  you\npiece 1000 2000 0.850\ntoken 1000 1400 0.950  Really\nend",
    );
    assert_eq!(seen(&l), [("Really", 1000, 1400, 95)]);
    // the people who made its subtitles, however sure it is
    let l =
        said("piece 0 900 0.100\ntoken 0 400 0.990  Субтитры\ntoken 400 700 0.990  сделал\ntoken 700 900 0.990  DimaTorzok\nat 900\nend");
    assert!(l.words.is_empty());
}

/// a tone at a level of 0.5
fn tone(s: &mut Studio, hz: f32) -> Id {
    s.media(5.0, |i| 0.5 * (std::f32::consts::TAU * hz * i / SR as f32).sin())
}

#[test]
fn the_engine_hears_the_timeline() {
    let hear = |hz: f32| {
        let mut s = Studio::new("feed");
        s.p.fps = Fps { num: 30, den: 1 };
        // from second 1 to 3, and half as fast from 4 to 6
        let m = tone(&mut s, hz);
        s.clip(0, m, 30, 60, 0);
        let slow = s.clip(0, m, 120, 60, 0);
        (slow.speed, slow.tape) = (0.5, true);
        let (p, from, to) = only(&s.p, &Who::Tracks([0].into())).unwrap();
        assert_eq!((from, to), (30, 180));
        s.bank.wait_all(&p, &AtomicBool::new(false)).unwrap();
        let (from, to) = (p.fps.sample(from), p.fps.sample(to));
        let blocks: Vec<Vec<f32>> = Feed::new(&p, &s.bank, from, to).collect();
        let sound = blocks.concat();
        assert_eq!((blocks.len(), sound.len()), (5, 5 * 16000), "a second at a time");
        // from the middle on it is the same sound
        let late: Vec<f32> = Feed::new(&p, &s.bank, from + SR * 3, to).flatten().collect();
        assert!(late[8000..].iter().zip(&sound[3 * 16000 + 8000..]).all(|(a, b)| (a - b).abs() < 2e-3));
        let level = |a: f32, b: f32| {
            let part = &sound[(a * 16000.0) as usize..(b * 16000.0) as usize];
            (part.iter().map(|x| x * x).sum::<f32>() / part.len() as f32).sqrt() * 2f32.sqrt()
        };
        [level(0.5, 1.5), level(2.3, 2.7), level(3.5, 4.5)]
    };
    let voice = hear(1000.0);
    assert!((voice[0] - 0.5).abs() < 0.02 && voice[1] < 1e-4 && (voice[2] - 0.5).abs() < 0.02, "{voice:?}");
    // 11 kHz would come back as 5 kHz, at half the speed it is a tone of 5.5 kHz that belongs there
    let high = hear(11_000.0);
    assert!(high[0] < 1e-3 && (high[2] - 0.5).abs() < 0.03, "{high:?}");
}

#[test]
fn music_is_not_listened_to() {
    let mut s = Studio::new("speaks");
    let (voice, song) = (tone(&mut s, 200.0), tone(&mut s, 300.0));
    let put = |p: &mut Project, name: &str, m: Id| {
        let t = p.add_track(TrackKind::Audio);
        let id = p.id();
        p.tracks[t].name = name.into();
        p.tracks[t].clips.push(Clip::new(id, Kind::Media(m), 0, 60));
        t
    };
    let a = put(&mut s.p, "Audio 5", voice);
    let b = put(&mut s.p, "Audio 6", song);
    assert_eq!(speaks(&s.p), [a, b].into());
    // somebody has looked for its beats
    s.p.media.iter_mut().find(|m| m.id == song).unwrap().beats.at = vec![0.0, 0.5, 1.0];
    assert_eq!(speaks(&s.p), [a].into());
    let c = put(&mut s.p, "Background music", voice);
    assert_eq!(speaks(&s.p), [a].into());
    // the music that is lowered under a voice
    let id = s.p.track_id(a);
    let d = put(&mut s.p, "x", voice);
    s.p.tracks[d].duck.by = vec![id];
    assert_eq!(speaks(&s.p), [a].into());
    // when all of it is music somebody sings
    s.p.tracks[a].mute = true;
    assert_eq!(speaks(&s.p), [b, c, d].into());
    // one clip alone, even on a track that is muted
    let id = s.p.tracks[a].clips[0].id;
    assert!(only(&s.p, &Who::Clips([id].into())).is_some());
    assert!(only(&s.p, &Who::Clips([9999].into())).is_none());
}

/// A program that stands in for the engine. On a graphics card it breaks after the first word.
#[cfg(unix)]
#[test]
fn the_processor_goes_on_where_the_card_gave_up() {
    use std::os::unix::fs::PermissionsExt;
    let d = crate::media::tests::dir("engine");
    let f = d.join("engine.sh");
    let script = r#"#!/bin/sh
case "$2" in
wait) echo "on CPU"; echo "at 100"; exec sleep 60;;
hang) [ "$4" = no-gpu ] || exec sleep 60;;
esac
if [ "$4" = no-gpu ]; then
    n=$(wc -c); echo "on CPU"; echo "piece 0 500 0"; echo "token 100 400 0.9  later"; echo "language ru 0.9"; echo "at $((n / 64))"; echo end
else
    echo "on Some card"; echo "piece 0 500 0"; echo "token 100 400 0.9  first"; echo "at 2000"; echo "token 2100 2400 0.9  lost"; echo "device lost" >&2; exit 1
fi
"#;
    std::fs::write(&f, script).unwrap();
    std::fs::set_permissions(&f, PermissionsExt::from_mode(0o755)).unwrap();
    let order = |language: &str| Order { who: Who::Clips(BTreeSet::new()), model: "m".into(), language: language.into(), card: true };
    // five seconds of silence
    let sound = |from: i64| (0..(5000 - from) / 100).map(|_| vec![0f32; 1600]);
    // a driver that hangs before the engine has said anything
    let words = run(&f, sound, &order("hang"), &Progress::default()).unwrap();
    assert_eq!(words.iter().map(|w| &w.text[..]).collect::<Vec<_>>(), ["later"]);
    engine::trust_the_card();
    let prog = Progress::default();
    let words = run(&f, sound, &order("auto"), &prog).unwrap();
    assert_eq!(words.iter().map(|w| (&w.text[..], w.start)).collect::<Vec<_>>(), [("first", 100), ("later", 2100)]);
    assert_eq!((prog.done.load(Ordering::Relaxed), prog.language.lock().unwrap().as_deref()), (5000, Some("ru")));
    // it ends at once when somebody stops it
    let prog = Progress::default();
    let start = Instant::now();
    std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(500));
            prog.stop.store(true, Ordering::Relaxed);
        });
        assert_eq!(run(&f, sound, &order("wait"), &prog).unwrap_err(), CANCELLED);
    });
    assert!(start.elapsed().as_secs() < 20);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn every_model_and_language_is_known() {
    assert!(EUROPE.iter().all(|c| LANGUAGES.iter().any(|l| l.0 == *c)));
    assert!(LANGUAGES.windows(2).all(|w| w[0].1 < w[1].1), "by name");
    assert!(MODELS[0].knows("ru") && !MODELS[0].knows("ja") && MODELS[1].knows("ja"));
}

/// The real thing, with a project that somebody made: the engine from tools/speech.sh and a model.
/// RUSTCUT_SPEECH=.../rustcut-speech MODEL=file.bin PROJECT=file.rustcut SPOKEN="some words" cargo test really_listens -- --ignored --nocapture
#[test]
#[ignore]
fn really_listens() {
    let get = |n: &str| std::env::var(n).unwrap_or_else(|_| panic!("{n} says which"));
    let p = Project::load(&PathBuf::from(get("PROJECT"))).unwrap();
    let model = PathBuf::from(get("MODEL"));
    let card = !get("MODEL").contains("parakeet");
    let (prog, start) = (Progress::default(), Instant::now());
    let order = Order { who: Who::Tracks(speaks(&p)), model, language: "auto".into(), card };
    let words = listen(&p, &Bank::default(), &order, &prog).unwrap();
    let all = prog.all.load(Ordering::Relaxed) as f64 / 1000.0;
    println!("{} words in {all:.0} s of sound, took {:.1} s", words.len(), start.elapsed().as_secs_f64());
    captions_of(&words, Amount::Lines, p.w as f32 / p.h as f32)
        .iter()
        .for_each(|c| println!("{:>7} {:>7}  {}", c.start, c.end, c.text.replace('\n', " / ")));
    let text = words.iter().map(|w| w.text.to_lowercase()).collect::<Vec<_>>().join(" ");
    assert!(text.contains(&get("SPOKEN").to_lowercase()));
    assert!(words.windows(2).all(|w| w[0].start <= w[1].start && w[0].end <= w[1].start.max(w[0].start + 1)));
}
