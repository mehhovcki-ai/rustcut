//! Makes the film and the tune of the tutorial, with nothing but rustcut: `tools/example.sh`.
use crate::audio::write_sound;
use crate::export::tests::go;
use crate::model::*;

const FPS: Fps = Fps { num: 30, den: 1 };

struct Scene {
    p: Project,
    from: i64,
    len: i64,
}

impl Scene {
    fn put(&mut self, kind: Kind, place: [f32; 3], more: impl FnOnce(&mut Clip)) {
        let mut c = Clip::new(self.p.id(), kind, self.from, self.len);
        for (p, v) in [Param::X, Param::Y, Param::Scale].into_iter().zip(place) {
            c.anim(p).v = v;
        }
        more(&mut c);
        if self.p.tracks[0].clips.is_empty() || matches!(c.kind, Kind::Material(_)) && place == [0.0, 0.0, 1.0] && c.params.len() == 3 {
            self.p.tracks[0].clips.push(c);
        } else {
            self.p.place_on_top(c);
        }
    }
    fn fill(&mut self, name: &str, colours: &[(&'static str, u32)], y: f32, high: f32) {
        let like = MATERIAL_PRESETS.iter().find(|m| m.name == name).unwrap();
        let part = |c: u32, at: u32| (c >> at & 255) as f32 / 255.0;
        let mine = colours.iter().map(|(key, c)| (*key, [part(*c, 16), part(*c, 8), part(*c, 0), 1.0]));
        let values: Vec<_> = like.values.iter().copied().filter(|v| colours.iter().all(|c| c.0 != v.0)).chain(mine).collect();
        let m = MaterialPreset { values: values.leak(), ..*like }.make();
        self.put(Kind::Material(m), [0.0, y, 1.0], |c| {
            if high < 1.0 {
                c.anim(Param::Height).v = high;
            }
        });
    }
    fn emoji(&mut self, sign: &str, place: [f32; 3], more: impl FnOnce(&mut Clip)) {
        self.put(Kind::Text(Emoji::style(sign)), place, more);
    }
}

fn moves(c: &mut Clip, p: Param, from: f32, to: f32, until: i64) {
    c.anim(p).keys = [(0, from), (until, to)].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into();
}
fn sways(c: &mut Clip, kind: MotionKind, len: i64, strength: f32) {
    c.anim_loop = vec![Motion { len, strength, ..Motion::new(kind, FPS) }];
}
fn pops(c: &mut Clip, after: i64) {
    (c.start, c.len) = (c.start + after, c.len - after);
    c.anim_in = vec![Motion::new(MotionKind::Pop, FPS)];
}

/// A crab goes for a walk at the beach, then for a while there is only a snail in the fog, and at night there is a fire.
fn film() -> Project {
    let mut s = Scene { p: Project { w: 1280, h: 720, fps: FPS, ..Default::default() }, from: 0, len: super::GREY.0 };
    s.fill("Mint", &[("one", 0x6cc7f2), ("two", 0xfff0cf)], 0.0, 1.0);
    s.emoji("☀️", [0.3, -0.3, 0.75], |c| moves(c, Param::Rotation, 0.0, 40.0, 120));
    s.emoji("☁️", [0.0, -0.32, 0.6], |c| moves(c, Param::X, -0.12, -0.02, 120));
    s.emoji("☁️", [0.0, -0.22, 0.4], |c| moves(c, Param::X, 0.02, 0.1, 120));
    s.fill("Ocean", &[("one", 0x4fc3e8), ("two", 0x1f7fc4)], 0.12, 0.3);
    s.emoji("⛵", [0.0, -0.05, 0.42], |c| moves(c, Param::X, 0.32, 0.08, 120));
    s.fill("White", &[("colour", 0xf4d9a0)], 0.38, 0.26);
    s.emoji("🌴", [-0.36, 0.0, 1.75], |c| sways(c, MotionKind::Sway, 90, 0.3));
    s.emoji("⛱️", [0.33, 0.2, 1.0], |_| {});
    s.emoji("🦀", [0.0, 0.31, 0.75], |c| {
        moves(c, Param::X, -0.6, 0.12, 105);
        sways(c, MotionKind::Wiggle, 24, 0.6);
    });

    (s.from, s.len) = (super::GREY.0, super::GREY.1 - super::GREY.0);
    s.fill("Grey", &[("colour", 0x8f8f8f)], 0.0, 1.0);
    s.fill("Grey", &[("colour", 0x7f7f7f)], 0.12, 0.3);
    s.fill("Grey", &[("colour", 0x9b9b9b)], 0.38, 0.26);
    s.emoji("🐌", [0.0, 0.29, 0.4], |c| moves(c, Param::X, 0.06, 0.01, 120));

    (s.from, s.len) = (super::GREY.1, super::LONG - super::GREY.1);
    s.fill("Stars", &[], 0.0, 1.0);
    s.emoji("🌙", [0.3, -0.3, 0.6], |_| {});
    s.fill("Ocean", &[("one", 0x1d3f6e), ("two", 0x0d2145)], 0.12, 0.3);
    s.fill("White", &[("colour", 0x5a4660)], 0.38, 0.26);
    s.emoji("🌴", [-0.36, 0.0, 1.75], |c| sways(c, MotionKind::Sway, 90, 0.3));
    s.emoji("🔥", [0.04, 0.22, 0.9], |c| sways(c, MotionKind::Pulse, 14, 0.6));
    s.emoji("🦀", [-0.13, 0.31, 0.75], |c| sways(c, MotionKind::Sway, 20, 1.2));
    s.emoji("🐌", [0.2, 0.31, 0.5], |c| sways(c, MotionKind::Sway, 20, 1.0));
    for (i, (sign, x, y)) in [("🎵", -0.2, -0.02), ("🎶", 0.16, -0.06), ("✨", 0.05, -0.28)].into_iter().enumerate() {
        s.emoji(sign, [x, y, 0.4], |c| {
            pops(c, 25 + 22 * i as i64);
            sways(c, MotionKind::Float, 40, 1.0);
        });
    }
    s.p
}

/// Sixteen beats like from a small marimba: C, G, A minor, F, with a bass and a melody of five tones, so nothing can clash.
fn tune() -> Vec<[f32; 2]> {
    const SR: f32 = 48000.0;
    let (beat, long) = (0.6_f32, 11.0_f32);
    let mut out = vec![[0.0_f32; 2]; (SR * long) as usize];
    let mut hit = |at: f32, note: f32, loud: f32, side: f32, ring: f32| {
        let hz = 440.0 * 2f32.powf((note - 69.0) / 12.0);
        let first = (at * SR) as usize;
        for (i, s) in out[first..].iter_mut().enumerate() {
            let t = i as f32 / SR;
            let w = std::f32::consts::TAU * hz * t;
            let v = w.sin() * (-t * ring).exp() + 0.25 * (4.0 * w).sin() * (-t * 22.0).exp();
            let v = v * loud * (t * 300.0).min(1.0);
            s[0] += v * 1.6 * (1.0 - side);
            s[1] += v * 1.6 * (1.0 + side);
        }
    };
    let chords = [[48.0, 64.0, 67.0, 72.0], [43.0, 62.0, 67.0, 71.0], [45.0, 60.0, 64.0, 69.0], [41.0, 60.0, 65.0, 69.0]];
    let melody: [[u8; 8]; 4] =
        [[76, 0, 79, 76, 0, 74, 72, 0], [74, 0, 79, 0, 74, 0, 71, 74], [72, 0, 76, 72, 0, 69, 72, 0], [81, 0, 79, 76, 74, 0, 72, 0]];
    for (bar, [bass, rest @ ..]) in chords.into_iter().enumerate() {
        let at = |half: usize| (bar * 8 + half) as f32 * beat / 2.0;
        [0, 3, 4].into_iter().for_each(|h| hit(at(h), bass, 0.16, 0.0, 3.0));
        for h in 0..8 {
            hit(at(h), rest[[0, 1, 2, 1][h % 4]], 0.05, if h % 2 == 0 { -0.4 } else { 0.4 }, 6.0);
            if melody[bar][h] > 0 {
                hit(at(h), melody[bar][h] as f32, 0.13, 0.0, 4.0);
            }
        }
    }
    [48.0, 64.0, 72.0, 76.0].into_iter().for_each(|n| hit(16.0 * beat, n, 0.12, 0.0, 2.5));
    let all = out.len();
    out.iter_mut().rev().enumerate().for_each(|(i, s)| *s = s.map(|v| v * (i as f32 / (all as f32 * 0.05)).min(1.0)));
    out
}

#[test]
#[ignore]
fn example_film() {
    let shots = std::env::current_dir().unwrap().join("shots");
    println!("{:?}", write_sound(&tune(), &shots, "tune").unwrap());
    println!("{:?}", go(&film(), &shots.join("example.mp4"), |_| {}).unwrap());
}

#[test]
fn the_example_is_what_ffprobe_finds() {
    let (p, _) = super::example().unwrap();
    for m in &p.media {
        let found = Media { id: m.id, ..crate::media::probe(&m.path).unwrap() };
        assert_eq!(Media { dur: found.dur, ..m.clone() }, found);
        assert!((m.dur - found.dur).abs() < 0.02, "{} and {}", m.dur, found.dur);
    }
    assert_eq!(p.duration(), super::LONG);
    p.clone().check().unwrap();
}

#[test]
fn the_bubble_finds_a_place() {
    use eframe::egui::{Rect, pos2, vec2};
    let window = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 600.0));
    let size = vec2(300.0, 140.0);
    let beside = |spot: Rect, see: &[(Rect, f32)]| super::beside(window, spot, size, see);
    for (x, y) in [(10.0, 10.0), (960.0, 10.0), (10.0, 570.0), (960.0, 570.0), (500.0, 300.0)] {
        for spot in [vec2(30.0, 24.0), vec2(280.0, 300.0)] {
            let spot = Rect::from_center_size(pos2(x, y), spot).intersect(window);
            let b = beside(spot, &[]);
            assert!(window.contains_rect(b) && !b.intersect(spot).is_positive(), "{spot:?} {b:?}");
        }
    }
    let spot = Rect::from_center_size(pos2(500.0, 300.0), vec2(40.0, 24.0));
    let low = Rect::from_min_max(pos2(0.0, 312.0), pos2(1000.0, 600.0));
    assert!(beside(spot, &[(low, 1.0)]).bottom() < 300.0);
}
