//! How much work a picture is, counted: what is slow here and on a weak computer for the same reason.
use super::*;
use crate::export::tests::put;
use crate::model::*;
use std::cell::Cell;
use std::path::Path;
use std::time::Instant;

#[derive(Clone, Copy, Default, Debug)]
pub struct Work {
    pub passes: usize,
    /// of the textures that were drawn on
    pub pixels: usize,
    /// bytes to the graphics card
    pub sent: usize,
    /// made anew
    pub textures: usize,
}

thread_local!(static WORK: Cell<Work> = Cell::default());

pub fn count(add: impl FnOnce(&mut Work)) {
    WORK.with(|w| {
        let mut now = w.get();
        add(&mut now);
        w.set(now);
    });
}

/// seconds of processor this program took so far, and this thread alone
fn used() -> [f64; 2] {
    let of = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    let all: f64 = std::fs::read_dir("/proc/self/task")
        .into_iter()
        .flatten()
        .filter_map(|t| of(t.ok()?.path().join("schedstat").to_str()?).split(' ').next()?.parse::<f64>().ok())
        .sum();
    let mine = of("/proc/thread-self/schedstat").split(' ').next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    [all / 1e9, mine / 1e9]
}

const SIZE: (u32, u32) = (1280, 720);

fn measure(what: &str, gpu: &Gpu, p: &Project, from: i64) {
    let mut r = Renderer::new(gpu.clone());
    (r.pool.keep, r.quick) = (512 << 20, true);
    let begin = Instant::now();
    let mut draw = |f: i64| {
        assert!(r.draw(p, f, SIZE, true), "{what}");
        gpu.device.poll(eframe::wgpu::PollType::wait_indefinitely()).unwrap();
    };
    draw(from);
    let first = begin.elapsed().as_secs_f64() * 1e3;
    (1..4).for_each(|f| draw(from + f));
    WORK.with(|w| w.set(Work::default()));
    let old = used();
    const N: usize = 16;
    (0..N as i64).for_each(|f| draw(from + 4 + f));
    let ([a, mine], [b, before]) = (used(), old);
    let w = WORK.with(|w| w.get());
    println!(
        "{what:<34} {:>5.1} passes {:>6.1} Mpx {:>5.1} MB sent {:>4.1} new textures {:>6.1} ms cpu {:>5.1} own  first {first:>5.0} ms",
        w.passes as f64 / N as f64,
        w.pixels as f64 / N as f64 / 1e6,
        w.sent as f64 / N as f64 / 1e6,
        w.textures as f64 / N as f64,
        (a - b) * 1e3 / N as f64,
        (mine - before) * 1e3 / N as f64,
    );
}

/// Not a test, a table: FOOTAGE=folder with a.mp4 and b.mp4, 1080p. ONLY=part of a name
/// cargo test work_per_picture -- --ignored --nocapture
#[test]
#[ignore]
fn work_per_picture() {
    let dir = std::env::var("FOOTAGE").unwrap();
    let (a, b) = (Path::new(&dir).join("a.mp4"), Path::new(&dir).join("b.mp4"));
    let only = std::env::var("ONLY").unwrap_or_default();
    let gpu = Gpu::headless().unwrap();
    let one = |at: i64| {
        let mut p = Project { w: 1920, h: 1080, magnetic: false, ..Default::default() };
        let id = put(&mut p, 0, &a, 0, 150, at);
        (p, id)
    };
    let title = |p: &mut Project| {
        let id = p.id();
        p.place_above(Clip::new(id, Kind::Text(TextStyle { text: "A title".into(), size: 120.0, ..Default::default() }), 0, 150));
        id
    };
    let show = |what: &str, p: &Project, from: i64| {
        if what.contains(&only) {
            measure(what, &gpu, p, from)
        }
    };
    show("video", &one(0).0, 0);
    let (mut p, video) = one(0);
    let text = title(&mut p);
    show("video, title", &p, 20);
    p.clip_mut(text).unwrap().add_effect(EffectKind::find("shadow").unwrap());
    show("video, title with shadow", &p, 20);
    for k in ["colour", "vignette", "sharpen"] {
        p.clip_mut(video).unwrap().add_effect(EffectKind::find(k).unwrap());
        p.clip_mut(video).unwrap().effects.iter_mut().for_each(super::grade_tests::touch);
    }
    show("and three effects", &p, 20);
    let (mut p, _) = one(0);
    let id = put(&mut p, 0, &b, 150, 150, 0);
    p.clip_mut(id).unwrap().trans = Some(Trans::new("to_dissolve", 60));
    show("dissolve", &p, 135);
    for k in EffectKind::all() {
        let (mut p, id) = one(0);
        let c = p.clip_mut(id).unwrap();
        c.add_effect(k);
        c.effects.iter_mut().for_each(super::grade_tests::touch);
        show(&format!("effect {}", k.name), &p, 40);
    }
    for k in TransKind::all() {
        let (mut p, _) = one(0);
        let id = put(&mut p, 0, &b, 150, 150, 0);
        p.clip_mut(id).unwrap().trans = Some(Trans::new(k.look.key, 60));
        show(&format!("transition {}", k.look.name), &p, 135);
    }
    for s in SPACE_PRESETS.iter().filter(|s| s.name == "Title in a room" || s.name == "Around") {
        let (mut p, _) = one(0);
        let id = title(&mut p);
        p.put_in_space(s, &[id].into(), 0, 0.1);
        show(&format!("3D {}", s.name), &p, 40);
    }
    for name in ["Gold", "Own colours"] {
        let (mut p, _) = one(0);
        let mut c = SOLID_PRESETS.iter().find(|w| w.name == name).unwrap().title(&p);
        c.stand(true);
        c.id = p.id();
        p.place_above(c);
        show(&format!("thick title {name}"), &p, 20);
    }
}
