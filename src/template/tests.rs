use super::*;
use crate::media::probe;
use crate::media::tests::{clear, dir, make};
use crate::render::{fit, place};

fn film(id: Id, w: u32, h: u32, dur: f64) -> Media {
    Media { id, w, h, dur, fps: 30.0, video: true, path: format!("{id}.mp4").into(), name: format!("{id}"), ..Default::default() }
}

fn one(w: u32, h: u32, change: impl Fn(&mut Clip)) -> (Project, Id) {
    let mut p = Project { next_id: 100, ..Default::default() };
    p.media.push(film(1, w, h, 60.0));
    let mut c = Clip { src_in: 7.0, ..Clip::new(50, Kind::Media(1), 0, 90) };
    change(&mut c);
    p.tracks[0].clips.push(c);
    (p.as_template(&[50].into()).0, 50)
}

fn corners(p: &Project, id: Id, t: f64) -> [[f32; 2]; 4] {
    let c = p.clip(id).unwrap();
    let m = p.media_of(c).unwrap();
    let canvas = (p.w as f32, p.h as f32);
    place(c, t, &[], fit(m.w as f32, m.h as f32, canvas), canvas).corners()
}
fn near(a: [[f32; 2]; 4], b: [[f32; 2]; 4]) -> bool {
    a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 1.0)
}

#[test]
fn a_file_of_any_shape_fills_the_place() {
    let key = |t, v| Key { t, v, ease: Ease::Linear };
    let moves = |c: &mut Clip| {
        c.anim(Param::Scale).keys = vec![key(0, 0.4), key(89, 1.3)];
        c.anim(Param::Rotation).keys = vec![key(0, 0.0), key(89, 50.0)];
        c.anim(Param::X).keys = vec![key(0, -0.2), key(89, 0.3)];
    };
    let cases: [(&str, &dyn Fn(&mut Clip)); 6] = [
        ("plain", &|_| {}),
        ("moves", &moves),
        ("cropped at one side", &|c| {
            (c.anim(Param::CropL).v, c.anim(Param::CropB).v, c.anim(Param::Y).v) = (0.6, 0.1, 0.1);
        }),
        ("cropped at one side and moves", &|c| {
            moves(c);
            (c.anim(Param::CropL).v, c.anim(Param::AnchorX).v) = (0.5, 0.4);
        }),
        ("the crop moves", &|c| c.anim(Param::CropR).keys = vec![key(0, 0.0), key(89, 0.7)]),
        ("stretched", &|c| (c.anim(Param::Width).v, c.anim(Param::Rotation).v) = (1.7, 20.0)),
    ];
    for (name, change) in cases {
        for (w, h) in [(1920, 1080), (1080, 1920), (500, 500), (4000, 700)] {
            let (mut p, id) = one(1920, 1080, change);
            let was = [0.0, 30.0, 89.0].map(|t| corners(&p, id, t));
            p.media.push(film(2, w, h, 60.0));
            p.fill(id, 2).unwrap();
            for (t, was) in [0.0, 30.0, 89.0].into_iter().zip(was) {
                let now = corners(&p, id, t);
                assert!(near(was, now), "{name}, {w}x{h}, frame {t}: {was:?} became {now:?}");
            }
            for lean in [[0.0, 0.0], [1.0, 1.0], [0.3, 0.8], [0.5, 0.5]] {
                p.lean(id, lean);
                for (t, was) in [0.0, 30.0, 89.0].into_iter().zip(was) {
                    let now = corners(&p, id, t);
                    assert!(near(was, now), "{name}, {w}x{h}, leaning {lean:?}, frame {t}: {was:?} became {now:?}");
                }
                let [l, r] = [Param::CropL, Param::CropR].map(|e| p.clip(id).unwrap().get(e, 0.0));
                if !name.contains("the crop") && !name.contains("and moves") {
                    assert!((l - (l + r) * lean[0]).abs() < 1e-4, "{name}, {w}x{h}: {l} {r}");
                }
            }
            assert_eq!(p.clip(id).unwrap().ratio(0.0), [1.0; 2], "{name}");
            p.media.push(film(3, 1920, 1080, 60.0));
            p.fill(id, 3).unwrap();
            assert!(near(was[1], corners(&p, id, 30.0)), "{name}, back again");
        }
    }
}

#[test]
fn effects_and_followers_keep_their_size() {
    let (mut p, id) = one(1920, 1080, |c| {
        let e = c.add_effect(EffectKind::find("blur").unwrap());
        let s = c.effect(e).unwrap().slot("radius", 0).unwrap();
        c.anim_mut(s).unwrap().v = 0.1;
    });
    let mut t = Clip::new(60, Kind::Text(TextStyle::default()), 0, 90);
    t.follow = Some(Follow::all(id));
    p.place_above(t);
    p.media.push(film(2, 1080, 1920, 60.0));
    p.fill(id, 2).unwrap();
    let c = p.clip(id).unwrap();
    let k = c.get(Param::Scale, 0.0);
    assert!((k - (1920.0f32 / 607.5)).abs() < 0.01, "{k}");
    let radius = c.get(c.effects[0].slot("radius", 0).unwrap(), 0.0);
    assert!((radius * k - 0.1).abs() < 1e-4);
    assert!((p.clip(60).unwrap().follow.unwrap().rest[2] - k).abs() < 1e-4);
}

#[test]
fn short_files_are_slower_or_begin_again() {
    let shown = |dur: f64, change: &dyn Fn(&mut Clip)| {
        let (mut p, id) = one(1920, 1080, change);
        p.media.push(film(2, 1920, 1080, dur));
        p.fill(id, 2).unwrap();
        let c = p.clip(id).unwrap();
        let all: Vec<f64> = (0..c.len).map(|k| c.source_at(k as f64, p.fps)).collect();
        assert!(c.len == 90 && all.iter().all(|s| (-1e-6..dur).contains(s)), "{dur}: {all:?}");
        (c.fits(), all, p)
    };
    let plain = |_: &mut Clip| {};
    assert_eq!(shown(10.0, &plain).0, Fit::Whole);
    assert_eq!(shown(3.0, &plain).0, Fit::Whole);
    let (fit, all, _) = shown(2.0, &plain);
    assert!(matches!(fit, Fit::Slower(k) if (k - 2.0 / 3.0).abs() < 0.01), "{fit:?}");
    assert!(all.windows(2).all(|w| w[1] > w[0]) && all[89] > 1.97);
    let (fit, all, mut p) = shown(1.0, &plain);
    assert_eq!(fit, Fit::Again);
    for k in 0..90 {
        assert!((all[k] - (k % 30) as f64 / 30.0).abs() < 1e-4, "{k}: {}", all[k]);
    }
    p.media.push(film(3, 1920, 1080, 20.0));
    p.fill(50, 3).unwrap();
    let c = p.clip(50).unwrap();
    assert_eq!((c.fits(), c.speed, c.remapped()), (Fit::Whole, 1.0, false));
    let fast = |c: &mut Clip| c.speed = 2.0;
    let (fit, ..) = shown(4.0, &fast);
    assert!(matches!(fit, Fit::Slower(k) if (k - 2.0 / 3.0).abs() < 0.01));
    let (fit, all, _) = shown(1.0, &fast);
    assert!(fit == Fit::Again && (all[1] - 2.0 / 30.0).abs() < 1e-4 && all[15] < 1e-4);
    let (fit, all, _) = shown(1.0, &|c: &mut Clip| c.reverse = true);
    assert!(fit == Fit::Again && all[0] > 0.96 && all[29] < 1e-4 && all[30] > 0.96);
    let keys = |c: &mut Clip| {
        c.anim(Param::Time).keys = [(0, -4.0), (89, 2.0)].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into();
    };
    let (_, all, _) = shown(1.5, &keys);
    assert!(all[0] < 0.01 && all[89] > 1.4);
    shown(1.5, &|c: &mut Clip| c.ramp = Some(Ramp::new(&Ramp::ready()[1].1, (0.0, 60.0), false)));
    shown(0.04, &plain);
    shown(0.0001, &plain);
}

#[test]
fn files_go_into_the_empty_places_in_order() {
    let mut p = Project { next_id: 100, ..Default::default() };
    p.media.push(film(1, 1920, 1080, 60.0));
    for i in 0..4 {
        p.tracks[0].clips.push(Clip::new(10 + i, Kind::Media(1), 30 * i as i64, 30));
    }
    let (mut p, stands) = p.as_template(&[10, 11, 13].into());
    assert_eq!((stands.len(), p.media.len(), p.openings().len()), (3, 4, 3));
    p.media.push(Media { still: true, dur: 0.0, ..film(2, 300, 400, 0.0) });
    p.media.push(film(3, 1920, 1080, 20.0));
    p.media.push(Media { video: false, audio: true, ..film(4, 0, 0, 20.0) });
    p.fill(11, 3).unwrap();
    p.slip(11, 150);
    assert_eq!(p.fill_in(&[4, 2, 3, 3]), 2);
    let now = |p: &Project| p.tracks[0].clips.iter().map(|c| c.media().unwrap()).collect::<Vec<_>>();
    assert_eq!(now(&p), [2, 3, 1, 3]);
    p.swap_openings(10, 11).unwrap();
    assert_eq!((now(&p), p.clip(10).unwrap().src_in), (vec![3, 2, 1, 3], 5.0));
    assert_eq!(p.end(), 120);
    p.media.iter_mut().find(|m| m.id == 3).unwrap().audio = true;
    p.fill(10, 3).unwrap();
    p.detach_audio(10);
    let sound = |p: &Project| p.tracks[1].clips.iter().map(|c| (c.media().unwrap(), c.speed)).collect::<Vec<_>>();
    assert_eq!((sound(&p), p.songs().len()), (vec![(3, 1.0)], 0));
    p.media.push(Media { audio: true, ..film(5, 1920, 1080, 0.8) });
    p.fill(10, 5).unwrap();
    assert!(sound(&p)[0].0 == 5 && (sound(&p)[0].1 - 0.8).abs() < 0.01);
    p.fill(10, 2).unwrap();
    assert!(sound(&p).is_empty());
    p.fill(13, stands[2]).unwrap();
    assert!(p.clip(13).unwrap().is_open());
    p.swap_openings(10, 13).unwrap();
    assert!(p.clip(10).unwrap().is_open() && !p.clip(13).unwrap().is_open());
    p.check().unwrap();
}

#[test]
fn nothing_private_is_in_a_template() {
    let mut p = Project { next_id: 100, script: "my secret speech".into(), ..Default::default() };
    for (id, name) in [(1, "me.mp4"), (2, "song.mp3"), (3, "unused.mp4"), (4, "inside.mp4")] {
        let m = film(id, 1920, 1080, 60.0);
        p.media.push(Media { path: format!("/home/somebody/{name}").into(), name: name.into(), audio: true, video: id != 2, ..m });
    }
    p.media[0].sounds = vec![Sound { name: String::new(), channels: 2 }];
    let said = vec![Word { t: 1, len: 5, text: "word that was said".into(), sure: 9 }];
    p.tracks[0].clips.push(Clip { name: "Ann at home".into(), said: said.into(), ..Clip::new(10, Kind::Media(1), 0, 60) });
    p.tracks[0].clips.push(Clip::new(11, Kind::Media(4), 60, 60));
    p.tracks[1].clips.push(Clip::new(12, Kind::Media(2), 0, 120));
    p.detach_audio(10);
    let old = p.make_compound(&[11].into()).unwrap().0;
    let other = p.new_line();
    p.open_line(other);
    p.tracks[0].clips.push(Clip::new(900, Kind::Media(3), 0, 60));
    let (made, _) = p.as_template(&[10, 12].into());
    let text = made.text().unwrap();
    for word in ["secret", "me.mp4", "Ann", "word that", "unused"] {
        assert!(!text.contains(word), "{word}");
    }
    assert!(text.contains("song.mp3") && text.contains("inside.mp4") && made.clip(old).is_some());
    assert!(!made.clip(10).unwrap().muted && made.clip(12).unwrap().opening.is_some());
    assert_eq!(made.tracks.iter().filter(|t| t.kind == TrackKind::Audio).map(|t| t.clips.len()).sum::<usize>(), 1);
    made.clone().check().unwrap();
}

fn studio(d: &Path) -> Project {
    make(&["-f", "lavfi", "-i", "color=red:s=320x180:r=30:d=2", "-pix_fmt", "yuv420p"], &d.join("mine.mp4"));
    make(&["-f", "lavfi", "-i", "color=lime:s=180x320:r=30:d=4", "-pix_fmt", "yuv420p"], &d.join("theirs.mp4"));
    make(&["-f", "lavfi", "-i", "sine=d=2"], &d.join("Lied ü.wav"));
    make(&["-f", "lavfi", "-i", "color=blue:s=64x64", "-frames:v", "1"], &d.join("logo.png"));
    let mut p = Project::default();
    for f in ["mine.mp4", "Lied ü.wav", "logo.png"] {
        let id = p.id();
        p.media.push(Media { id, ..probe(&d.join(f)).unwrap() });
        let (kind, c) = p.clip_from(id, 0).unwrap();
        p.place(kind, Clip { len: c.len.min(60), ..c });
    }
    let logo = p.tracks.iter().position(|t| t.clips.iter().any(|c| c.kind == Kind::Media(3))).unwrap();
    p.tracks[logo].clips[0].anim(Param::Scale).v = 0.2;
    let id = p.id();
    p.place_on_top(Clip::new(id, Kind::Text(TextStyle { text: "Hello".into(), ..Default::default() }), 0, 60));
    p
}

fn middle(p: &Project, x: f32, y: f32, gpu: &Gpu) -> [u8; 3] {
    let i = picture(&mut Renderer::new(gpu.clone()), p, 30, 320).unwrap();
    let at = ((y * i.height as f32) as u32 * i.width + (x * i.width as f32) as u32) as usize * 4;
    i.rgba[at..at + 3].try_into().unwrap()
}

#[test]
fn a_template_goes_to_somebody_else_and_is_filled() {
    let d = dir("template");
    let gpu = Gpu::headless().unwrap();
    let p = studio(&d);
    let mine = p.users(1);
    let file = d.join(format!("My ü.{ENDING}"));
    let chosen: BTreeSet<Id> = mine.iter().copied().chain(p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).last()).collect();
    save(&p, &chosen, 30, &file, gpu.clone()).unwrap();
    let t = Template::look(&file).unwrap();
    let pic = t.picture.as_ref().unwrap();
    assert_eq!((pic.width, pic.height), (480, 270));
    let raw = std::fs::read(&file).unwrap();
    let has = |w: &str| raw.windows(w.len()).any(|x| x == w.as_bytes());
    assert!(!has("mine.mp4") && !has(&d.to_string_lossy()[..]), "nobody learns where it was made");

    let mut q = t.unpack(&d.join("new")).unwrap();
    assert!(q.media.iter().all(|m| m.path.starts_with(d.join("new").join("My ü")) && m.path.exists()));
    assert_eq!((q.openings().len(), q.end(), q.w), (1, p.end(), p.w));
    let open = middle(&q, 0.1, 0.1, &gpu);
    assert!(open[0] < 200 && open != [0; 3], "{open:?}");
    let id = q.id();
    q.media.push(Media { id, ..probe(&d.join("theirs.mp4")).unwrap() });
    assert_eq!(q.fill_in(&[id]), 1);
    for (x, y, want) in [(0.02, 0.02, 1), (0.98, 0.98, 1), (0.45, 0.42, 2)] {
        let c = middle(&q, x, y, &gpu);
        assert!((0..3).all(|i| if i == want { c[i] > 200 } else { c[i] < 60 }), "{x} {y}: {c:?}");
    }
    let again = t.unpack(&d.join("new")).unwrap();
    assert!(again.media[1].path.starts_with(d.join("new").join("My ü 2")));
    let f = d.join("done.rustcut");
    q.save(&f).unwrap();
    assert_eq!(Project::load(&f).unwrap().tracks, q.tracks);
    clear(&d);
}

fn with(good: &[u8], name: &str, change: impl Fn(&mut [u8; 512])) -> Vec<u8> {
    let mut h = head(name, 4);
    change(&mut h);
    let s = sum(&h);
    h[148..156].copy_from_slice(format!("{s:06o}\0 ").as_bytes());
    let mut body = [0u8; 512];
    body[..4].copy_from_slice(b"evil");
    [&h[..], &body, good].concat()
}

#[test]
fn templates_of_strangers() {
    let d = dir("template-hostile");
    let gpu = Gpu::headless().unwrap();
    let p = studio(&d);
    let file = d.join(format!("good.{ENDING}"));
    save(&p, &p.users(1), 0, &file, gpu).unwrap();
    let good = std::fs::read(&file).unwrap();
    let bad = d.join(format!("bad.{ENDING}"));
    let new = d.join("new");
    let tries = |bytes: &[u8]| {
        std::fs::write(&bad, bytes).unwrap();
        Template::look(&bad).and_then(|t| t.unpack(&new))
    };
    assert!(tries(&with(&good, "media/77.mp4", |_| ())).is_ok());
    std::fs::remove_dir_all(&new).unwrap();

    let before = std::fs::read_dir(&d).unwrap().count();
    let names = [
        "../evil.mp4",
        "media/../../evil.mp4",
        "media/..",
        "/tmp/evil.mp4",
        "media//tmp/evil.mp4",
        "C:\\evil.mp4",
        "media\\1.mp4",
        "media/1.exe",
        "media/1.mp4.lnk",
        "media/con.mp4",
        "media/1.mp4 ",
        "media/1. mp4",
        "media/",
        "",
        "readme.txt",
        PROJECT,
        "media/1.wav",
        "media/9999999.mp4",
    ];
    for name in names {
        assert!(tries(&with(&good, name, |_| ())).is_err(), "{name:?}");
    }
    for kind in b"1234567xgKL\0" {
        assert!(tries(&with(&good, "media/77.mp4", |h| h[156] = *kind)).is_err(), "kind {kind}");
    }
    assert!(tries(&with(&good, "media/77.mp4", |h| h[157..163].copy_from_slice(b"/etc/x"))).is_err());
    assert!(tries(&with(&good, "media/77.mp4", |h| h[345..350].copy_from_slice(b"/home"))).is_err());
    assert!(tries(&with(&good, "media/77.mp4", |h| h[0] = 0xff)).is_err());
    for size in ["00100000000", "77777777777", "-0000000001", "          4x", "\u{80}\u{80}000004"] {
        let all = with(&good, "media/77.mp4", |h| h[124..124 + size.len()].copy_from_slice(size.as_bytes()));
        assert!(tries(&all).is_err(), "{size}");
    }
    let mut all = good.clone();
    all[3] ^= 1;
    assert!(tries(&all).is_err());
    for part in [0, 1, 511, 512, 700, good.len() / 3, good.len() / 2, good.len() - 1025] {
        assert!(tries(&good[..part]).is_err(), "{part} of {}", good.len());
    }
    let many: Vec<u8> = (0..MOST_FILES + 1).flat_map(|i| head(&format!("media/{}.mp4", i + 1000), 0)).collect();
    assert!(tries(&[&many[..], &good].concat()).is_err());

    let t = Template::look(&file).unwrap();
    let paths =
        ["/etc/passwd", "../../x.mp4", "media/88.mp4", "media/../media/1.png", "C:\\Users\\x.mp4", "\\\\server\\x.mp4", "http://a/b.mp4"];
    for path in paths {
        let mut p = t.project.clone();
        p.media[1].path = path.into();
        let files = [(PROJECT.to_string(), What::Bytes(p.text().unwrap().into_bytes()))];
        write(&bad, &files).unwrap();
        assert!(Template::look(&bad).is_err(), "{path}");
    }
    let broken = [(PROJECT.to_string(), What::Bytes(b"{\"version\": 1}".to_vec()))];
    write(&bad, &broken).unwrap();
    assert!(Template::look(&bad).is_err());
    assert!(!new.exists(), "nothing was unpacked");

    std::fs::write(&bad, &good).unwrap();
    let t = Template::look(&bad).unwrap();
    let last = t.media.iter().map(|e| e.at).max().unwrap();
    std::fs::write(&bad, &good[..last as usize + 1]).unwrap();
    assert!(t.unpack(&new).is_err());
    assert_eq!(std::fs::read_dir(&new).unwrap().count(), 0, "nothing is left of it");
    std::fs::remove_dir(&new).unwrap();
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), before);
    let no = d.join("no folder").join("x.rustcut-template");
    assert!(write(&no, &broken).is_err() && !no.exists());
    assert!(std::fs::read_dir(&d).unwrap().flatten().all(|e| e.path().extension().is_none_or(|e| e != "part")));
    clear(&d);
}

fn beats(first: f64, gap: f64, n: usize) -> Beats {
    Beats { at: (0..n).map(|i| first + i as f64 * gap).collect(), bar: 4, first: 1 }
}

#[test]
fn cuts_move_to_the_beats_of_another_song() {
    let mut p = Project { next_id: 100, ..Default::default() };
    p.media.push(film(1, 1920, 1080, 60.0));
    let song = |id, dur, beats| Media { video: false, audio: true, beats, ..film(id, 0, 0, dur) };
    p.media.push(song(2, 60.0, beats(0.0, 0.5, 120)));
    for (i, (from, to)) in [(0, 15), (15, 45), (45, 60), (60, 120)].into_iter().enumerate() {
        p.tracks[0].clips.push(Clip::new(10 + i as Id, Kind::Media(1), from, to - from));
    }
    p.tracks[1].clips.push(Clip::new(20, Kind::Media(2), 0, 120));
    let mut title = Clip::new(30, Kind::Text(TextStyle::default()), 15, 45);
    title.anim(Param::X).keys = [0, 15, 45].map(|t| Key { t, v: t as f32, ease: Ease::Linear }).into();
    p.place_above(title);
    p.media.push(song(3, 0.4, Beats::default()));
    p.place(TrackKind::Audio, Clip::new(40, Kind::Media(3), 45, 12));
    p.place(TrackKind::Audio, Clip::new(41, Kind::Media(3), 57, 12));
    p.markers.push(Marker { t: 60, ..Default::default() });
    let (mut p, _) = p.as_template(&[10, 11, 12, 13, 20].into());
    p.media.push(film(5, 1920, 1080, 60.0));
    p.media.push(film(6, 1920, 1080, 1.5));
    p.fill_in(&[5, 5, 5, 6]);
    p.slip(12, 90);
    let twice = p.clone();

    p.media.push(song(7, 60.0, beats(0.25, 0.6, 99)));
    assert!(p.change_song(20, 7, 0).unwrap());
    let spans = |p: &Project, t: usize| p.tracks[t].clips.iter().map(|c| (c.start, c.end())).collect::<Vec<_>>();
    assert_eq!(spans(&p, 0), [(0, 18), (18, 54), (54, 72), (72, 144)]);
    let s = p.clip(20).unwrap();
    assert_eq!((s.kind.clone(), s.start, s.len), (Kind::Media(7), 0, 144));
    assert!((s.src_in - 0.25).abs() < 1e-6, "it begins one beat before its bar, as the old one did: {}", s.src_in);
    let mut settled = p.clone();
    settled.follow_main(&twice);
    assert_eq!(settled.tracks, p.tracks);
    let heard: Vec<i64> = p.beats(s).map(|b| b.0).collect();
    assert!(spans(&p, 0).iter().all(|c| heard.contains(&c.0)), "{heard:?}");
    let title = p.clip(30).unwrap();
    assert_eq!((title.start, title.len), (18, 54));
    assert_eq!(title.params[&Param::X].keys.iter().map(|k| k.t).collect::<Vec<_>>(), [0, 18, 54]);
    assert_eq!([40, 41].map(|id| p.clip(id).map(|c| (c.start, c.len)).unwrap()), [(54, 12), (68, 12)]);
    assert_eq!(p.markers[0].t, 72);
    assert!((p.clip(12).unwrap().src_in - 3.0).abs() < 0.02);
    assert_eq!(p.clip(10).unwrap().speed, 1.0);
    let c = p.clip(13).unwrap();
    assert!(c.fits() == Fit::Again || c.speed < 0.7, "{}", c.speed);
    let before = spans(&p, 0);
    assert!(p.change_song(20, 7, 5).unwrap());
    assert!((p.clip(20).unwrap().src_in - (0.25 + 20.0 * 0.6)).abs() < 1e-6);
    assert_eq!(spans(&p, 0), before);
    p.change_song(20, 2, 0).unwrap();
    assert_eq!(spans(&p, 0), spans(&twice, 0));

    let mut q = twice.clone();
    q.media.push(song(8, 60.0, beats(0.1, 0.25, 230)));
    q.media.push(song(9, 60.0, beats(0.1, 1.0, 58)));
    for id in [8, 9] {
        assert!(q.change_song(20, id, 0).unwrap());
        assert_eq!(spans(&q, 0), spans(&twice, 0), "{id}");
    }
    q.media.push(song(11, 2.0, Beats::default()));
    assert!(!q.change_song(20, 11, 0).unwrap());
    assert_eq!((spans(&q, 0), q.clip(20).unwrap().len), (spans(&twice, 0), 60));
    assert!(q.change_song(20, 5, 0).is_err());
    q.check().unwrap();
}

#[test]
fn ours_are_in_order() {
    for r in &READY {
        let (p, stands, song) = r.project();
        p.clone().check().unwrap();
        let main = &p.tracks[p.of_kind(TrackKind::Video)[0]].clips;
        assert!(main[0].start == 0 && main.windows(2).all(|w| w[0].end() == w[1].start), "{}: holes", r.name);
        let mut packed = p.clone();
        packed.pack_main();
        assert_eq!(packed.tracks, p.tracks, "{}", r.name);
        assert_eq!((p.openings().len(), p.songs().len(), p.songs()[0].media()), (stands.len(), 1, Some(song)));
        assert!(!p.blanks().is_empty() && p.openings().iter().all(|c| c.is_open()), "{}", r.name);
        let secs = p.fps.secs(p.duration());
        assert!((secs - r.song.secs()).abs() < 0.1 && (4.0..25.0).contains(&secs), "{}: {secs}", r.name);
        let beats: Vec<i64> = p.beats(p.songs()[0]).map(|b| b.0).collect();
        assert!(main.iter().all(|c| beats.contains(&c.start)), "{}", r.name);
        assert!((0..p.duration()).contains(&r.frame(&p)));
    }
}

#[test]
fn our_music_beats_where_it_says() {
    use crate::audio::{Onsets, find_beats};
    let mut wrong = vec![];
    for r in &READY {
        let sound = r.song.play();
        let whole: Vec<[i16; 2]> = sound.iter().map(|f| f.map(|v| (v * 32767.0) as i16)).collect();
        let top = whole.iter().flatten().map(|v| v.unsigned_abs()).max().unwrap();
        let found = find_beats(&Onsets::new(&whole));
        let bpm = found.as_ref().and_then(|f| f.0.bpm()).unwrap_or(0.0);
        println!(
            "{}: {:.1} s, top {top}, {bpm:.1} beats a minute, wanted {}, sure {:?}",
            r.name,
            r.song.secs(),
            r.song.bpm,
            found.map(|f| f.1)
        );
        let near = [0.5, 1.0, 2.0].iter().any(|k| (bpm / r.song.bpm / k - 1.0).abs() < 0.02);
        if !near || !(20_000..30_000).contains(&top) {
            wrong.push(r.name);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
#[ignore]
fn sheet_of_ready() {
    let gpu = Gpu::headless().unwrap();
    let only = std::env::var("ONLY").unwrap_or_default();
    for r in READY.iter().filter(|r| r.key.contains(&only)) {
        let begin = std::time::Instant::now();
        let file = r.file(gpu.clone()).unwrap();
        println!("{}: {:?}, {} KB", r.name, begin.elapsed(), std::fs::metadata(&file).unwrap().len() / 1024);
        let all = moving_pictures(&file).unwrap();
        std::fs::write(format!("shots/ready-{}.png", r.key), all.to_png_bytes().unwrap()).unwrap();
        std::fs::write(format!("shots/ready-{}.wav", r.key), r.song.wav()).unwrap();
    }
}
