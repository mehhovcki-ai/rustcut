//! Everything that was built by itself, on the same clips.
use super::*;
use crate::export::tests::put;
use crate::media::tests::{dir, make};
use crate::model::*;
use std::path::Path;

const SIZE: (u32, u32) = (640, 360);

fn line(a: (i64, f32), b: (i64, f32)) -> Vec<Key> {
    [a, b].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into()
}
fn set(c: &mut Clip, e: Id, key: &str, v: f32) {
    let s = c.effect(e).unwrap().slot(key, 0).unwrap();
    c.anim_mut(s).unwrap().v = v;
}
/// the largest and the average difference of two pictures
fn apart(a: &[u8], b: &[u8]) -> (u8, f32) {
    let all = || a.iter().zip(b).map(|(a, b)| a.abs_diff(*b));
    (all().max().unwrap(), all().map(|x| x as f32).sum::<f32>() / a.len() as f32)
}

/// Two shots and a song with a beat, and on them: masks, a look, a transition, a matte, a controller, things driven by beat, sound
/// and formulas, an adjustment layer, a background below the main track, trails, a speed curve, a turned around and a frozen clip.
pub fn film(d: &Path) -> Project {
    let shot = |name: &str, source: &str, more: &str| {
        let f = d.join(name);
        let graph = format!("{source}=s=640x360:r=30:d=6{more}");
        make(&["-f", "lavfi", "-i", &graph, "-c:v", "libx264", "-qp", "12", "-pix_fmt", "yuv420p"], &f);
        f
    };
    let (one, two) = (shot("one.mp4", "testsrc2", ""), shot("two.mp4", "testsrc", ",hflip"));
    let song = d.join("song.wav");
    make(&["-f", "lavfi", "-i", "aevalsrc='0.8*sin(2*PI*80*t)*exp(-8*mod(t,0.5))':d=10:s=48000"], &song);

    let mut p = Project { w: 1280, h: 720, magnetic: false, ..Default::default() };
    let fps = p.fps;
    p.tracks.clear();
    // 0 and 1 with pictures, 2 a text that cuts, 3 controller, 4 adjustment layer, 5 sound
    (0..5).for_each(|_| _ = p.add_track(TrackKind::Video));
    p.add_track(TrackKind::Audio);
    let (a, b) = (put(&mut p, 0, &one, 0, 60, 20), put(&mut p, 0, &two, 60, 60, 20));
    let c = put(&mut p, 1, &two, 10, 90, 10);
    let song = put(&mut p, 5, &song, 0, 200, 0);
    p.media.last_mut().unwrap().beats = Beats { at: (0..20).map(|i| i as f64 / 2.0).collect(), bar: 4, first: 0 };

    let ctl = p.id();
    let mut x = Clip::new(ctl, Kind::Controller, 0, 120);
    x.anim(Param::X).keys = line((0, 0.0), (100, 0.2));
    x.anim(Param::Rotation).keys = line((0, 0.0), (100, 30.0));
    p.tracks[3].clips.push(x);

    let text = p.id();
    let style = TextStyle { text: "TOGETHER".into(), size: 260.0, ..Default::default() };
    p.tracks[2].clips.push(Clip::new(text, Kind::Text(style), 0, 120));
    let track = p.track_id(2);

    let first = p.clip_mut(a).unwrap();
    let e = first.add_effect(EffectKind::find("vignette").unwrap());
    first.set_drive(
        first.effect(e).unwrap().slot("amount", 0).unwrap(),
        Some(Drive {
            what: Address::Clip(Param::X),
            by: Source::Beat { hear: Hear::Mix, every: 1, fall: 0.4 },
            factor: 60.0,
            offset: 0.0,
            replace: false,
        }),
    );
    first.add_motion(When::Loop, Motion::new(MotionKind::Beat, fps));

    let second = p.clip_mut(b).unwrap();
    second.add_mask(0, Form::Ellipse, [16.0 / 9.0, 1.0]);
    second.add_effect(EffectKind::find("echo").unwrap());
    second.reverse = true;
    second.trans = Some(Trans::new("to_push", 20));

    let cut = p.clip_mut(c).unwrap();
    cut.matte = Some(Matte { track, luma: false, invert: false });
    let g = cut.add_effect(EffectKind::find("glow").unwrap());
    set(cut, g, "mix", 0.7);
    cut.follow = Some(Follow { to: ctl, place: true, size: true, turn: true, rest: [0.5, 0.5, 1.0, 0.0], deep: None });
    let drive = |by| Drive { what: Address::Clip(Param::X), by, factor: 1.0, offset: 0.0, replace: false };
    cut.set_drive(Param::Rotation.into(), Some(drive(Source::Formula("value + wiggle(2, 10)".into()))));
    let loud = Source::Sound { hear: Hear::Clip(song), tones: Tones::Low, smooth: 0.15 };
    cut.set_drive(Param::Scale.into(), Some(Drive { factor: 20.0, ..drive(loud) }));

    let all = p.id();
    let mut x = Clip::new(all, Kind::Adjust, 30, 60);
    x.add_effect(EffectKind::find("halftone").unwrap());
    x.anim(Param::Opacity).v = 0.4;
    x.add_mask(0, Form::Half, [16.0 / 9.0, 1.0]);
    p.tracks[4].clips.push(x);

    let ground = Clip { id: p.id(), len: 120, ..MATERIAL_PRESETS[8].clip(p.fps, 120) };
    p.place_under(ground);
    p.set_ramp(a, None);
    p
}

fn frames(r: &mut Renderer, p: &Project, all: &[i64]) -> Vec<Vec<u8>> {
    let gpu = r.gpu.clone();
    let one = |f: &i64| {
        assert!(r.draw(p, *f, SIZE, true), "frame {f} is not ready");
        r.grab(false).read(&gpu).unwrap()
    };
    all.iter().map(one).collect()
}

#[test]
fn everything_at_once() {
    let d = dir("together");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let p = film(&d);
    let all = [0, 7, 15, 31, 49, 50, 55, 59, 60, 65, 69, 70, 85, 99, 100, 119];
    let want = frames(&mut r, &p, &all);
    if std::env::var_os("SHEET").is_some() {
        for (f, px) in all.iter().zip(&want) {
            let raw = d.join("raw");
            std::fs::write(&raw, px).unwrap();
            let out = std::path::PathBuf::from(format!("shots/together-{f:03}.png"));
            make(&["-f", "rawvideo", "-pix_fmt", "rgba", "-s", "640x360", "-i", raw.to_str().unwrap()], &out);
        }
    }
    let same = |what: &str, got: &[Vec<u8>], most: u8| {
        let wrong: Vec<_> = all.iter().zip(want.iter().zip(got)).map(|(f, (a, b))| (*f, apart(a, b))).filter(|x| x.1.0 > most).collect();
        println!("{what}: {wrong:?}");
        wrong.is_empty()
    };
    let mut good = true;
    // any order, and a renderer that has seen nothing yet, as in the export
    let mut back = all;
    back.reverse();
    let mut got = frames(&mut Renderer::new(gpu.clone()), &p, &back);
    got.reverse();
    good &= same("backwards in a new renderer", &got, 0);
    // saved and opened
    let file = d.join("film.rustcut");
    p.save(&file).unwrap();
    let q = Project::load(&file).unwrap();
    good &= q == p;
    good &= same("opened again", &frames(&mut Renderer::new(gpu.clone()), &q, &all), 0);
    // cuts change nothing one can see
    let ids: Vec<Id> = p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    let text = p.tracks.iter().flat_map(|t| &t.clips).find(|c| matches!(c.kind, Kind::Text(_))).unwrap().id;
    let (all, want) = ([15, 49, 60, 99], [2, 4, 8, 13].map(|i| want[i].clone()));
    for id in ids {
        let c = p.clip(id).unwrap().clone();
        // the transition into the second shot takes 10 frames of the first, and what is left of the title cuts nothing any more
        let mut q = p.clone();
        for at in [c.start + c.len / 3, c.end() - 12].into_iter().take(2 - (c.id == text) as usize) {
            let id = q.family(id).find(|c| c.start < at && at < c.end()).unwrap().id;
            q.split(id, at).unwrap();
        }
        for (f, (a, b)) in all.iter().zip(want.iter().zip(frames(&mut r, &q, &all))) {
            assert!(apart(a, &b).0 <= 2, "{} is cut, frame {f}: {:?}", p.called(&c), apart(a, &b));
        }
    }
    assert!(good);
    crate::media::tests::clear(&d);
}

/// Turned by a leader but not taken along, a clip turns around its own place, also when a formula says where that is.
#[test]
fn turning_around_a_place_that_is_driven() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let mut p = Project { w: 640, h: 360, magnetic: false, ..Default::default() };
    p.add_track(TrackKind::Video);
    let (lead, own) = (p.id(), p.id());
    let mut l = Clip::new(lead, Kind::Controller, 0, 100);
    l.anim(Param::Rotation).keys = line((0, 0.0), (90, 90.0));
    p.tracks[2].clips.push(l);
    let mut c = Clip { id: own, len: 100, ..MATERIAL_PRESETS[0].clip(p.fps, 100) };
    c.anim(Param::Scale).v = 0.2;
    c.follow = Some(Follow { to: lead, place: false, size: false, turn: true, rest: [0.5, 0.5, 1.0, 0.0], deep: None });
    let by = Source::Formula("25".into());
    c.set_drive(Param::X.into(), Some(Drive { what: Address::Clip(Param::X), by, factor: 1.0, offset: 0.0, replace: true }));
    p.tracks[0].clips.push(c);
    let c = p.clip(own).unwrap();
    let (n, leads) = (r.natural(&p, c), r.leads(&p, c));
    for t in [0, 45, 90] {
        // the frame in the player and the picture itself
        let k = placed(&p, c, t, n, &leads).corners();
        let mid = [(k[0][0] + k[2][0]) / 2.0, (k[0][1] + k[2][1]) / 2.0];
        let px = &frames(&mut r, &p, &[t])[0];
        let lit = |x: usize, y: usize| px[(y * 640 + x) * 4..][..3].iter().any(|v| *v > 8);
        let all: Vec<_> = (0..360).flat_map(|y| (0..640).map(move |x| (x, y))).filter(|(x, y)| lit(*x, *y)).collect();
        let sum = all.iter().fold([0, 0], |s, a| [s[0] + a.0, s[1] + a.1]).map(|s| s as f32 / all.len() as f32);
        for at in [mid, sum] {
            assert!((at[0] - 480.0).abs() < 2.0 && (at[1] - 180.0).abs() < 2.0, "frame {t}: {mid:?} {sum:?}");
        }
    }
}

/// a strip of a picture, far larger than the canvas of a 4K video
#[test]
fn a_soft_mask_on_something_very_wide() {
    let d = dir("widemask");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let strip = d.join("strip.png");
    make(&["-f", "lavfi", "-i", "color=white:s=2000x100", "-frames:v", "1", "-pix_fmt", "rgb24"], &strip);
    let mut p = Project { w: 3840, h: 2160, magnetic: false, ..Default::default() };
    let id = put(&mut p, 0, &strip, 0, 40, 0);
    let c = p.clip_mut(id).unwrap();
    c.anim(Param::Scale).v = 8.0;
    let at = c.add_mask(0, Form::Ellipse, [16.0 / 9.0, 0.1]).unwrap();
    c.mask_mut(at).unwrap().put("feather", 0, 0, 0.002);
    println!("limit {}", gpu.device.limits().max_texture_dimension_2d);
    assert!(r.draw(&p, 5, (3840, 2160), true));
    crate::media::tests::clear(&d);
}

/// tracks that cut each other in long lines with transitions, from a file of a stranger
#[test]
fn many_mattes_do_not_take_forever() {
    let mut r = Renderer::new(Gpu::headless().unwrap());
    let mut p = Project { magnetic: false, ..Default::default() };
    p.tracks.clear();
    const N: usize = 40;
    for t in 0..N {
        p.add_track(TrackKind::Video);
        p.track_id(t);
    }
    for t in 0..N {
        for start in [0, 30] {
            let id = p.id();
            let mut c = Clip::new(id, Kind::Text(TextStyle::default()), start, 30);
            c.matte = p.tracks.get(t + 1).map(|t| Matte { track: t.id, luma: false, invert: false });
            c.trans = Some(Trans::new("to_dissolve", 20));
            // the second one by the track after the next
            c.matte = c.matte.filter(|_| start == 0).or(p.tracks.get(t + 2).map(|t| Matte { track: t.id, luma: false, invert: false }));
            p.tracks[t].clips.push(c);
        }
    }
    let begin = std::time::Instant::now();
    r.draw(&p, 30, (64, 36), true);
    println!("{N} tracks: {:?}", begin.elapsed());
    assert!(begin.elapsed().as_secs() < 10);
}

/// Draws the files of model/hostile.rs, FROM and SECS say which: cargo test draws_numbers -- --ignored --nocapture
#[test]
#[ignore = "takes long"]
fn draws_numbers_nobody_wrote() {
    let number = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(or);
    let (from, secs, step) = (number("FROM", 0) as usize, number("SECS", 50), number("STEP", 1) as usize);
    let d = dir(&format!("hostile{from}"));
    let (film, song) = (d.join("film.mp4"), d.join("song.wav"));
    make(&["-f", "lavfi", "-i", "testsrc2=s=64x36:r=30:d=10", "-c:v", "libx264", "-pix_fmt", "yuv420p"], &film);
    make(&["-f", "lavfi", "-i", "sine=d=60"], &song);
    let mut r = Renderer::new(Gpu::headless().unwrap());
    let begin = std::time::Instant::now();
    let mut wrong = vec![];
    let mut at = from;
    for (n, (what, p)) in crate::model::hostile::spoiled().enumerate().skip(from).step_by(step) {
        at = n;
        if begin.elapsed().as_secs() > secs {
            break;
        }
        let Ok(mut p) = p else { continue };
        p.media.iter_mut().for_each(|m| {
            m.path = if m.is_line() {
                m.path.clone()
            } else if m.video {
                film.clone()
            } else {
                song.clone()
            }
        });
        let own = std::time::Instant::now();
        if std::env::var_os("SLOW").is_some() {
            println!("{n} {what}");
        }
        let gpu = r.gpu.clone();
        let tried = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for f in [0, 30, 62, 85] {
                r.draw(&p, f, (64, 36), true);
            }
        }));
        if tried.is_err() {
            wrong.push(format!("{what}: PANIC"));
            r = Renderer::new(gpu);
        }
        if own.elapsed().as_secs_f32() > 4.0 {
            wrong.push(format!("{what}: took {:?}", own.elapsed()));
        }
    }
    println!("up to {at}\n{}", wrong.join("\n"));
    crate::media::tests::clear(&d);
}

/// A white square that jumps with the kick under a loud pad: how large it is in the player and in an exported file.
#[test]
fn a_loop_starts_with_every_kick_in_preview_and_export() {
    let d = dir("kicks");
    let (square, song) = (d.join("square.png"), d.join("song.wav"));
    make(&["-f", "lavfi", "-i", "color=white:s=160x160", "-frames:v", "1"], &square);
    // kicks at 0.4, 0.95, 1.5 .. and chords three times as loud
    let wave = "aevalsrc='0.25*sin(2*PI*60*mod(t+0.15,0.55))*exp(-18*mod(t+0.15,0.55))*gte(t,0.4)\
                +0.25*(sin(2*PI*440*t)+sin(2*PI*554*t)+sin(2*PI*659*t))':d=6:s=48000";
    make(&["-f", "lavfi", "-i", wave], &song);
    let mut p = Project { w: 320, h: 180, magnetic: false, ..Default::default() };
    let id = put(&mut p, 0, &square, 0, 165, 0);
    put(&mut p, 1, &song, 0, 165, 0);
    let fps = p.fps;
    let c = p.clip_mut(id).unwrap();
    c.anim(Param::Scale).v = 0.5;
    let listen = Some(Listen { rise: 6.0, ..Default::default() });
    c.add_motion(When::Loop, Motion { listen, strength: 2.0, len: 12, ..Motion::new(MotionKind::Beat, fps) });
    let kicks: Vec<i64> = (0..10).map(|i| ((0.4 + i as f64 * 0.55) * 30.0).floor() as i64).filter(|f| *f < 165).collect();
    let check = |what: &str, light: Vec<f32>| {
        // a frame on which it is clearly larger than on the one before
        let rest = light[3];
        let begins: Vec<i64> = (1..165).filter(|i| light[*i as usize] > light[*i as usize - 1] * 1.2).collect();
        assert_eq!(begins.len(), kicks.len(), "{what}: {begins:?} instead of {kicks:?}");
        assert!(begins.iter().zip(&kicks).all(|(b, k)| (b - k).abs() <= 1), "{what}: {begins:?} instead of {kicks:?}");
        // between them it is back at its size
        assert!(kicks.iter().all(|k| (light[*k as usize - 2] / rest - 1.0).abs() < 0.02), "{what} rests before each");
        light
    };
    let mean = |px: &[u8]| px.iter().map(|v| *v as f32).sum::<f32>() / px.len() as f32;
    let mut r = Renderer::new(Gpu::headless().unwrap());
    let gpu = r.gpu.clone();
    let shown = (0..165).map(|f| {
        assert!(r.draw(&p, f, (320, 180), true));
        let px = r.grab(false).read(&gpu).unwrap();
        mean(&px.chunks(4).map(|c| c[0]).collect::<Vec<_>>())
    });
    let shown = check("player", shown.collect());
    let out = d.join("out.mp4");
    crate::export::tests::go(&p, &out, |_| {}).unwrap();
    let px = crate::export::tests::decode(&out, &["-f", "rawvideo", "-pix_fmt", "gray"]);
    let file = check("export", px.chunks(320 * 180).map(mean).collect());
    // the same size on the same frame, limited range is what the file has more of black
    let near = shown.iter().zip(&file).filter(|(a, b)| (*a - *b).abs() < 3.0).count();
    assert_eq!(near, 165, "{shown:?} {file:?}");
    drop(r);
    crate::media::tests::clear(&d);
}
