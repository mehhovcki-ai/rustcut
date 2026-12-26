//! One film in which every moment can be recognised by its number, its colour and its pitch, and the same question in every
//! place that shows or plays it. They have to agree with each other and with arithmetic.
use crate::audio::{Bank, Heard, Mixer};
use crate::export::tests::decode;
use crate::export::{Format, Progress, Settings, run};
use crate::media::tests::{cannot_make, clear, dir, fake_card, make, proxies, proxy_file};
use crate::media::{Proxies, probe};
use crate::model::fuzz::Dice;
use crate::model::*;
use crate::render::{Gpu, Renderer, Scope, Scopes};
use crate::ui::settings::UseProxies;
use crate::ui::{Editor, library, timeline};
use eframe::egui::{self, Pos2, Rect, vec2};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

const W: usize = 320;
const H: usize = 180;
const BITS: usize = 10;
const COLOURS: [[u8; 3]; 5] = [[200, 100, 50], [60, 150, 70], [50, 70, 160], [180, 170, 60], [150, 60, 140]];

/// steps of 255: rounded when stored (1.6), by ffmpeg on the way to another matrix (2), by graphics cards (2)
const NEAR: u8 = 5;
/// the same, stored once more by an export
const TWICE: u8 = 7;
/// seconds, how exactly 40 ms of a tone say where they are after AAC
const HEARD: f64 = 0.004;
/// pieces of another speed may lie 600 samples beside their place, REACH in stretch.rs
const STRETCHED: f64 = HEARD + 600.0 / 48000.0;

fn level(t: f64) -> f64 {
    0.2 + 0.6 * t.rem_euclid(1.0)
}

struct Recipe {
    name: &'static str,
    rate: (u32, u32),
    store: (bool, bool, bool),
    vf: &'static str,
    video: &'static [&'static str],
    audio: &'static str,
    hz: usize,
    channels: usize,
    late: f64,
    when: fn(u32) -> Option<f64>,
    again: Option<(&'static str, &'static str)>,
    from: (f64, f64),
    cut: f64,
}

const X264: &str = "-c:v libx264 -preset veryfast -qp 6 -g 30 -bf 2";
const AAC: &str = "-c:a aac -b:a 192k";
const PLAIN: Recipe = Recipe {
    name: "plain.mp4",
    rate: (30, 1),
    store: (true, false, false),
    vf: "null",
    video: &[X264],
    audio: AAC,
    hz: 48000,
    channels: 2,
    late: 0.0,
    when: |n| Some(n as f64 / 30.0),
    again: None,
    from: (0.0, 0.0),
    cut: 1.0,
};
const ONE_KEY: Recipe = Recipe { name: "one key.mp4", video: &["-c:v libx264 -preset veryfast -qp 6 -g 300 -bf 3"], ..PLAIN };
const SECS: f64 = 4.0;

struct Film {
    m: Media,
    pictures: Vec<(f64, u32)>,
    rate: f64,
    step: f64,
    sound: Option<(f64, f64, f64)>,
}

/// brightness and both colours after ITU-R BT.601 and BT.709, before they are rounded
fn stored(rgb: [u8; 3], bt601: bool, full: bool) -> [f64; 3] {
    let [r, g, b] = rgb.map(|v| v as f64 / 255.0);
    let (kr, kb) = if bt601 { (0.299, 0.114) } else { (0.2126, 0.0722) };
    let y = kr * r + (1.0 - kr - kb) * g + kb * b;
    let (cb, cr) = ((b - y) / (2.0 - 2.0 * kb), (r - y) / (2.0 - 2.0 * kr));
    if full { [255.0 * y, 128.0 + 255.0 * cb, 128.0 + 255.0 * cr] } else { [16.0 + 219.0 * y, 128.0 + 224.0 * cb, 128.0 + 224.0 * cr] }
}
fn seen(yuv: [f64; 3]) -> [u8; 3] {
    let (y, cb, cr) = ((yuv[0] - 16.0) / 219.0, (yuv[1] - 128.0) / 224.0, (yuv[2] - 128.0) / 224.0);
    let (r, b) = (y + 1.5748 * cr, y + 1.8556 * cb);
    [r, (y - 0.2126 * r - 0.0722 * b) / 0.7152, b].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
}
fn lit(n: u32, x: usize, y: usize) -> bool {
    (n >> (BITS - 1 - x * BITS / W) & 1 == 1) != (y >= H / 4)
}
fn colour(n: u32, rate: f64) -> [u8; 3] {
    COLOURS[(n as f64 / rate + 1e-6) as usize % COLOURS.len()]
}

fn film(d: &Path, r: &Recipe) -> Film {
    let rate = r.rate.0 as f64 / r.rate.1 as f64;
    let count = (SECS * rate).round() as u32;
    let (bt601, full, deep) = r.store;
    let mut raw = vec![];
    for n in 0..count {
        let value = |rgb| stored(rgb, bt601, full);
        let (patch, ends) = (value(colour(n, rate)), [value([0; 3]), value([255; 3])]);
        let mut put = |v: f64| {
            if deep { raw.extend(((v * 4.0).round() as u16).to_le_bytes()) } else { raw.push(v.round() as u8) }
        };
        for y in 0..H {
            (0..W).for_each(|x| put(if y < H / 2 { ends[lit(n, x, y) as usize][0] } else { patch[0] }));
        }
        for c in 1..3 {
            (0..W * H / 4).for_each(|i| put(if i < W * H / 8 { 128.0 } else { patch[c] }));
        }
    }
    let (file, picture, tone) = (d.join(r.name), d.join(format!("{}.yuv", r.name)), d.join(format!("{}.f32", r.name)));
    std::fs::write(&picture, raw).unwrap();
    let first = (r.late * r.hz as f64) as usize;
    let sound: Vec<f32> = (first..(SECS * r.hz as f64) as usize)
        .flat_map(|i| {
            let t = i as f64 / r.hz as f64;
            let v = level(t) * (std::f64::consts::TAU * (400.0 * t + 250.0 * t * t)).sin();
            std::iter::repeat_n(v as f32, r.channels)
        })
        .collect();
    std::fs::write(&tone, bytemuck::cast_slice(&sound)).unwrap();

    let (rates, hz, channels, late) = (format!("{}/{}", r.rate.0, r.rate.1), r.hz.to_string(), r.channels.to_string(), r.late.to_string());
    let size = format!("{W}x{H}");
    let input = ["-f", "rawvideo", "-pix_fmt", if deep { "yuv420p10le" } else { "yuv420p" }, "-s", &size, "-framerate", &rates];
    let input = [&input[..], &["-i", picture.to_str().unwrap()]].concat();
    let heard = ["-itsoffset", &late, "-f", "f32le", "-ar", &hz, "-ac", &channels, "-i", tone.to_str().unwrap()];
    let words = |s: &'static str| s.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>();
    let made = r.video.iter().any(|video| {
        let mut args = input.clone();
        if !r.audio.is_empty() {
            args.extend(heard);
        }
        args.extend(["-vf", r.vf]);
        args.extend(words(video));
        args.extend(words(r.audio));
        cannot_make(&args, &file).is_none()
    });
    assert!(made, "no ffmpeg here makes {}", r.name);
    if let Some((before, behind)) = r.again {
        let first = d.join(format!("first {}", r.name));
        std::fs::rename(&file, &first).unwrap();
        make(&[words(before), vec!["-i", first.to_str().unwrap(), "-c", "copy"], words(behind)].concat(), &file);
    }
    if r.cut < 1.0 {
        let long = file.metadata().unwrap().len();
        std::fs::File::options().write(true).open(&file).unwrap().set_len((long as f64 * r.cut) as u64).unwrap();
    }
    [picture, tone].iter().for_each(|f| std::fs::remove_file(f).unwrap());

    let m = Media { id: 1, ..probe(&file).unwrap() };
    let mut pictures: Vec<_> = (0..count).filter_map(|n| Some(((r.when)(n)? - r.from.0, n))).filter(|p| p.0 > -EARLY).collect();
    let mut sound = (!r.audio.is_empty()).then_some((r.from.1, r.late - r.from.1, SECS - r.from.1));
    if r.cut < 1.0 {
        let raw = decode(&file, &["-map", "0:v", "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "rgb24"]);
        let left = raw.chunks_exact(W * H * 3).map(|p| sight(|x, y| pixel(p, 3, x, y)));
        let left: Vec<u32> = left.filter_map(|s| if let Sight::Number(n, _) = s { Some(n) } else { None }).collect();
        let heard = decode(&file, &["-map", "0:a", "-f", "f32le", "-ac", "1", "-ar", "48000"]).len() / 4;
        pictures.retain(|p| left.contains(&p.1));
        sound.iter_mut().for_each(|s| s.2 = heard as f64 / 48000.0);
        assert!((40..80).contains(&pictures.len()), "{} pictures are left", pictures.len());
    }
    // the small copy has a steady rate, so with a clock that is not it can be one of its own pictures late
    let step = if r.vf.contains("select") { 1.0 / Fps::nearest(m.fps).f64() } else { 0.0 };
    Film { m, pictures, rate, step, sound }
}

const EARLY: f64 = 0.001;

impl Film {
    /// the number of the picture that is up at a second of the file
    fn number(&self, secs: f64) -> u32 {
        let n = self.pictures.partition_point(|p| p.0 <= secs + EARLY);
        self.pictures[n.saturating_sub(1)].1
    }
    /// the moment one hears at a second of the file
    fn tone(&self, secs: f64) -> Option<f64> {
        self.sound.filter(|s| secs > s.1 && secs < s.2).map(|s| secs + s.0)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sight {
    Black,
    Unclear,
    Number(u32, [u8; 3]),
}

/// a point of a picture as large as the film, both from 0 to 1
fn pixel(px: &[u8], channels: usize, x: f64, y: f64) -> [u8; 3] {
    let i = ((y * H as f64) as usize * W + (x * W as f64) as usize) * channels;
    [px[i], px[i + 1], px[i + 2]]
}

/// `at` is one point of a picture, both from 0 to 1
fn sight(at: impl Fn(f64, f64) -> [u8; 3]) -> Sight {
    let bright = |x: f64, y: f64| at(x, y).iter().map(|v| *v as u32).sum::<u32>() / 3;
    let rows = [0.125, 0.375].map(|y| (0..BITS).map(|b| bright((b as f64 + 0.5) / BITS as f64, y)).collect::<Vec<_>>());
    let patch = at(0.5, 0.75);
    if rows.iter().flatten().chain([&(patch.iter().map(|v| *v as u32).sum::<u32>())]).all(|v| *v < 12) {
        return Sight::Black;
    }
    let mut n = 0;
    for (a, b) in rows[0].iter().zip(&rows[1]) {
        n = n * 2
            + match (*a, *b) {
                (170.., ..=85) => 1,
                (..=85, 170..) => 0,
                _ => return Sight::Unclear,
            };
    }
    Sight::Number(n, patch)
}

/// What the pictures in these meshes show, each with the place of its left edge. Without those that are cut at the end.
fn small_sights(meshes: &[egui::Mesh], new: &[(egui::TextureId, egui::ColorImage)]) -> Vec<(f32, Sight)> {
    let mut out: Vec<(f32, Sight)> = vec![];
    for m in meshes {
        let Some((_, t)) = new.iter().find(|t| t.0 == m.texture_id && t.1.width() > 1) else { continue };
        for q in m.vertices.chunks_exact(4).filter(|q| (q[3].pos.x - q[0].pos.x) / (q[3].pos.y - q[0].pos.y) > 1.7) {
            let (a, b) = (q[0].uv, q[3].uv);
            let got = sight(|x, y| {
                let (u, v) = (a.x as f64 + (b.x - a.x) as f64 * x, a.y as f64 + (b.y - a.y) as f64 * y);
                let c = t[((u * t.width() as f64) as usize, (v * t.height() as f64) as usize)];
                [c.r(), c.g(), c.b()]
            });
            out.push((q[0].pos.x, got));
        }
    }
    out
}

/// The moment a piece of sound comes from, by its pitch, and how loud it is. None when it is silent.
fn hear(v: &[f32], hz: f64) -> Option<(f64, f64)> {
    let top = v.iter().fold(0f32, |m, v| m.max(v.abs())) as f64;
    if top < 0.02 {
        return None;
    }
    let ups: Vec<f64> =
        (1..v.len()).filter(|&i| v[i - 1] < 0.0 && v[i] >= 0.0).map(|i| i as f64 - v[i] as f64 / (v[i] - v[i - 1]) as f64).collect();
    let (first, last) = (ups.first()?, ups.last()?);
    Some((((ups.len() - 1) as f64 * hz / (last - first) - 400.0) / 500.0, top))
}

#[derive(Clone, Copy, Debug)]
struct Piece {
    start: i64,
    len: i64,
    low: f64,
    speed: f64,
}

struct Case {
    name: String,
    p: Project,
    pieces: Vec<Piece>,
}

impl Case {
    fn piece(&self, f: i64) -> Option<&Piece> {
        self.pieces.iter().find(|c| (c.start..c.start + c.len).contains(&f))
    }
    /// The second of the file that frame `f` shows. Backwards each is seen from its beginning.
    fn secs(&self, f: i64) -> Option<f64> {
        let c = self.piece(f)?;
        let k = if c.speed < 0.0 { c.start + c.len - 1 - f } else { f - c.start };
        Some(c.low + k as f64 / self.p.fps.f64() * c.speed.abs())
    }
    /// The second that is heard at a second of the timeline, when no other clip and no end is close.
    fn heard(&self, t: f64) -> Option<f64> {
        let fps = self.p.fps.f64();
        let c = self.pieces.iter().find(|c| t * fps > c.start as f64 && t * fps < (c.start + c.len) as f64)?;
        let (from, to) = (c.start as f64 / fps, (c.start + c.len) as f64 / fps);
        (c.speed != 0.0).then(|| c.low + if c.speed < 0.0 { to - t } else { t - from } * c.speed.abs())
    }
    fn end(&self) -> i64 {
        self.pieces.iter().map(|c| c.start + c.len).max().unwrap()
    }
    /// frames where something could go wrong: both ends of every piece, and a few inside
    fn places(&self) -> Vec<i64> {
        self.pieces.iter().flat_map(|c| [0, 1, c.len / 3, c.len / 2, c.len - 2, c.len - 1].map(|k| c.start + k)).collect()
    }
    /// seconds of the timeline in the middle of 40 ms that are heard as one
    fn listens(&self) -> Vec<f64> {
        let fps = self.p.fps.f64();
        let inside = |c: &Piece, x: f64| (c.len as f64 * x.min(1.0 - x) / fps > 0.05).then(|| (c.start as f64 + c.len as f64 * x) / fps);
        self.pieces.iter().flat_map(|c| [0.15, 0.4, 0.6, 0.85].into_iter().filter_map(|x| inside(c, x))).collect()
    }
}

/// The film in its whole length at the beginning of the first track, then trimmed at both ends: from 1.2 to 2.8 s, always whole
/// frames of the project.
fn trimmed(film: &Film, fps: Fps) -> (Case, Id) {
    let mut p = Project { w: W as u32, h: H as u32, fps, magnetic: false, media: vec![film.m.clone()], next_id: 10, ..Default::default() };
    let (_, c) = p.clip_from(1, 0).unwrap();
    let id = c.id;
    p.tracks[0].clips.push(c);
    let (from, to) = ((1.2 * fps.f64()).round() as i64, (2.8 * fps.f64()).round() as i64);
    p.trim_start(id, from, false);
    p.trim_end(id, to, false);
    let piece = Piece { start: from, len: to - from, low: fps.secs(from), speed: 1.0 };
    (Case { name: film.m.name.clone(), p, pieces: vec![piece] }, id)
}

struct Desk {
    gpu: Gpu,
    bank: Bank,
    bad: Vec<String>,
}

impl Desk {
    fn new() -> Desk {
        Desk { gpu: Gpu::headless().unwrap(), bank: Bank::default(), bad: vec![] }
    }

    fn picture(&mut self, what: &str, film: &Film, case: &Case, f: i64, got: impl Into<Option<Sight>>, near: u8) {
        let Some(got) = got.into() else {
            return self.bad.push(format!("{}, {what}, frame {f} never came", case.name));
        };
        let late = if what == "small copy" { film.step } else { 0.0 };
        let want = case.secs(f).map(|s| film.number(s - late)..=film.number(s));
        let same = match (got, &want) {
            (Sight::Number(n, seen), Some(want)) => {
                want.contains(&n) && seen.iter().zip(colour(n, film.rate)).all(|(a, b)| a.abs_diff(b) <= near)
            }
            (got, None) => got == Sight::Black,
            _ => false,
        };
        if !same {
            self.bad.push(format!(
                "{}, {what}, frame {f}: {got:?} instead of {want:?} {:?}",
                case.name,
                case.secs(f).map(|s| colour(film.number(s), film.rate))
            ));
        }
    }

    fn sound(&mut self, what: &str, film: &Film, case: &Case, all: &[f32]) {
        for t in case.listens() {
            let edge = film.sound.is_some_and(|s| case.heard(t).is_some_and(|h| [s.1, s.2].iter().any(|e| (h - e).abs() < 0.1)));
            if edge {
                continue;
            }
            let at = (t * SR as f64) as usize;
            let got = all.get(at - 960..at + 960).and_then(|v| hear(v, SR as f64));
            let want = case.heard(t).and_then(|s| film.tone(s));
            let speed = case.pieces.iter().map(|c| c.speed.abs()).fold(1.0, f64::max);
            let off = if case.pieces.iter().all(|c| [1.0, 0.0].contains(&c.speed.abs())) { HEARD } else { STRETCHED * speed };
            let same = match (got, want) {
                (Some((a, loud)), Some(b)) => {
                    let quiet = level(b - 0.02 * speed).min(level(b + 0.02 * speed));
                    let around = quiet - 0.03..=level(b - 0.02 * speed).max(level(b + 0.02 * speed)).max(level(b)) + 0.03;
                    (a - b).abs() <= off && (around.contains(&loud) || b.rem_euclid(1.0) < 0.1 || b.rem_euclid(1.0) > 0.9)
                }
                (a, b) => a.is_none() && b.is_none(),
            };
            if !same {
                self.bad.push(format!("{}, {what}, second {t:.3}: heard {got:.3?} instead of {want:.3?}", case.name));
            }
        }
    }

    /// Draws until everything is there, as the window does. None when that never happens.
    fn shown(&mut self, r: &mut Renderer, p: &Project, f: i64) -> Option<Sight> {
        let start = Instant::now();
        while !r.draw(p, f, (W as u32, H as u32), false) {
            if start.elapsed().as_secs() >= 10 {
                return None;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let px = r.grab(false).read(&self.gpu).unwrap();
        Some(sight(|x, y| pixel(&px, 4, x, y)))
    }

    fn compare(&mut self, d: &Path, film: &Film, case: &Case) {
        let p = &case.p;
        let mut r = Renderer::new(self.gpu.clone());
        r.pool.keep = 1 << 26;
        r.pool.use_proxies(&Proxies::default(), false);
        let scopes = Scopes::new(&self.gpu).unwrap();
        for f in case.places() {
            let got = self.shown(&mut r, p, f);
            self.picture("standing", film, case, f, got, NEAR);
        }
        if let Some(n) = case.secs(case.end() - 1).map(|s| film.number(s)) {
            self.scopes(&scopes, &mut r, &format!("{}, scopes", case.name), colour(n, film.rate));
        }
        for c in &case.pieces {
            let mut r = Renderer::new(self.gpu.clone());
            r.pool.keep = 1 << 26;
            r.pool.use_proxies(&Proxies::default(), false);
            let first = (c.start - 2).max(0);
            self.shown(&mut r, p, first);
            r.pool.step = 1;
            for f in first..c.start + c.len.min(10) {
                let got = self.shown(&mut r, p, f);
                self.picture("playing", film, case, f, got, NEAR);
            }
        }
        let small = proxies(std::slice::from_ref(&film.m));
        let mut r = Renderer::new(self.gpu.clone());
        r.pool.use_proxies(&small, true);
        r.pool.step = 1;
        for f in case.places() {
            let got = self.shown(&mut r, p, f);
            self.picture("small copy", film, case, f, got, NEAR);
        }
        drop((r, small));

        self.exported(d, film, case);

        if film.m.audio {
            self.bank.wait_all(p, &AtomicBool::new(false)).unwrap();
            let mut all = vec![[0f32; 2]; p.fps.sample(case.end()) as usize];
            let mut m = Mixer::new(None);
            for (i, b) in all.chunks_mut(1024).enumerate() {
                assert!(m.mix(p, &self.bank, i as i64 * 1024, 1, b));
            }
            let left: Vec<f32> = all.iter().map(|v| v[0]).collect();
            self.sound("player", film, case, &left);
            self.wave(film, case);
        }
    }

    fn exported(&mut self, d: &Path, film: &Film, case: &Case) {
        let p = &case.p;
        let mut export = |name: &str, format, range| {
            let out = d.join(name);
            let set = Settings { replace: true, encoder: "libx264".into(), quality: 95, range, ..Settings::new(p, out.clone(), format) };
            let prog = Progress::default();
            run(p, &set, self.gpu.clone(), &self.bank, &prog);
            let end = prog.end.lock().unwrap().take().unwrap();
            end.map(|_| out).map_err(|e| self.bad.push(format!("{}, export: {e}", case.name))).ok()
        };
        let (video, still) = (
            export("out.mp4", Format::H264, None),
            export("still.png", Format::Png, {
                let c = case.pieces.last().unwrap();
                Some((c.start + c.len / 2, c.start + c.len / 2 + 1))
            }),
        );
        if let Some(out) = video {
            let raw = decode(&out, &["-f", "rawvideo", "-pix_fmt", "yuv420p"]);
            let size = W * H * 3 / 2;
            if raw.len() != size * case.end() as usize {
                self.bad.push(format!("{}, export: {} pictures instead of {}", case.name, raw.len() as f64 / size as f64, case.end()));
            }
            for (f, v) in raw.chunks_exact(size).enumerate() {
                let got = sight(|x, y| {
                    let (x, y) = ((x * W as f64) as usize, (y * H as f64) as usize);
                    let c = W * H + y / 2 * (W / 2) + x / 2;
                    seen([v[y * W + x], v[c], v[c + W * H / 4]].map(f64::from))
                });
                self.picture("export", film, case, f as i64, got, TWICE);
            }
            if film.m.audio {
                let raw = decode(&out, &["-map", "0:a", "-f", "f32le", "-ac", "2", "-ar", "48000"]);
                let left: Vec<f32> = raw.chunks_exact(8).map(|b| f32::from_le_bytes(b[..4].try_into().unwrap())).collect();
                self.sound("export", film, case, &left);
            }
        }
        if let Some(out) = still {
            let px = decode(&out, &["-f", "rawvideo", "-pix_fmt", "rgb24"]);
            let c = case.pieces.last().unwrap();
            let got = sight(|x, y| pixel(&px, 3, x, y));
            self.picture("saved picture", film, case, c.start + c.len / 2, got, NEAR);
        }
    }

    /// The parade of the picture drawn last has a line for the colour of the second, in each of its three parts.
    fn scopes(&mut self, scopes: &Scopes, r: &mut Renderer, what: &str, want: [u8; 3]) {
        let (w, h) = Scope::Parade.size();
        let chart = Scopes::chart(&self.gpu, Scope::Parade, (w, h));
        scopes.draw(&self.gpu, &r.target, Scope::Parade, &chart);
        r.target = chart;
        let px = r.grab(false).read(&self.gpu).unwrap();
        for (c, want) in want.into_iter().enumerate() {
            let x = c * w as usize / 3 + 94;
            let rows = (1..255usize).filter(|y| px[(y * w as usize + x) * 4 + 3] > 100).map(|y| 255 - y as u8);
            let rows: Vec<u8> = rows.filter(|v| (12..244).contains(v)).collect();
            if rows.is_empty() || rows.iter().any(|v| v.abs_diff(want) > NEAR) {
                self.bad.push(format!("{what}, part {c}: {rows:?} instead of {want}"));
            }
        }
    }

    /// The meshes that are drawn in a window without anything else, and the textures they need.
    fn drawn(&self, ctx: &egui::Context, draw: impl FnOnce(&egui::Painter)) -> (Vec<egui::Mesh>, Vec<(egui::TextureId, egui::ColorImage)>) {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(4000.0, 200.0))), ..Default::default() };
        let mut draw = Some(draw);
        let mut out = ctx.run_ui(input, |ui| {
            draw.take().into_iter().for_each(|draw| draw(&ui.ctx().layer_painter(egui::LayerId::background())));
        });
        let new = std::mem::take(&mut out.textures_delta.set).into_iter().filter_map(|(id, all)| {
            let egui::ImageData::Color(i) = &all.first()?.image;
            Some((id, (**i).clone()))
        });
        let new = new.collect();
        out.textures_delta.clear();
        let meshes = out.shapes.into_iter().filter_map(|s| if let egui::Shape::Mesh(m) = s.shape { Some((*m).clone()) } else { None });
        (meshes.collect(), new)
    }

    fn wave(&mut self, film: &Film, case: &Case) {
        const SCALE: f32 = 4.0;
        let p = &case.p;
        for c in p.tracks.iter().flat_map(|t| &t.clips).filter(|c| p.media_of(c).is_some_and(|m| !m.is_line() && m.audio) && !c.freeze) {
            let pcm = self.bank.get(p, p.media_of(c).unwrap(), Heard::plain()).unwrap();
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(c.len as f32 * SCALE, 101.0));
            let (all, _) = self.drawn(&Default::default(), |paint| timeline::wave(paint, c, &pcm, rect, rect.x_range(), SCALE, p.fps));
            let speed = c.speed;
            for x in [0.2, 0.45, 0.7, 0.9].map(|x| (c.len as f64 * SCALE as f64 * x) as usize) {
                let got = ((101.0 - all[0].vertices[x * 2].pos.y) / 100.0).powi(2) as f64;
                let secs = case.heard((c.start as f64 + (x as f64 + 0.5) / SCALE as f64) / p.fps.f64());
                let Some(want) = secs.and_then(|s| film.tone(s)) else {
                    if got > 0.02 && secs.is_some_and(|s| film.sound.is_some_and(|f| (s - f.1).abs() > 0.05)) {
                        self.bad.push(format!("{}, wave, point {x}: {got:.3} where nothing is heard", case.name));
                    }
                    continue;
                };
                if want.rem_euclid(1.0) < 0.06 * speed || want.rem_euclid(1.0) > 1.0 - 0.06 * speed {
                    continue;
                }
                let off = 0.6 * (0.01 + 0.25 / p.fps.f64() * speed) + 1.0 / 128.0 + 0.01;
                if (got - level(want)).abs() > off {
                    self.bad.push(format!("{}, wave, point {x}: {got:.3} instead of {:.3}", case.name, level(want)));
                }
            }
        }
    }

    /// The small pictures on the clips and in the media bin, once the window had time to make them.
    fn small_pictures(&mut self, film: &Film, case: &Case) {
        const SCALE: f32 = 4.0;
        let mut ed = Editor::new(egui::Context::default(), Renderer::new(self.gpu.clone()));
        ed.settings.proxies = UseProxies::Never;
        ed.replace_project(case.p.clone(), None);
        let mut all = vec![];
        let start = Instant::now();
        let bad = loop {
            ed.tick();
            let mut bad = vec![];
            for (c, piece) in ed.p.tracks.iter().flat_map(|t| &t.clips).zip(&case.pieces) {
                let rect = Rect::from_min_size(Pos2::ZERO, vec2(c.len as f32 * SCALE, 30.0));
                let (meshes, new) = self.drawn(&ed.ctx, |paint| {
                    ed.tiles(c).iter().for_each(|t| timeline::thumbs(paint, t, rect, rect.x_range(), SCALE));
                });
                all.extend(new);
                let seen = small_sights(&meshes, &all);
                if seen.is_empty() {
                    bad.push(format!("{}, timeline: nothing on the clip at {}", case.name, piece.start));
                }
                // a tile shows a moment of its first quarter
                let quarter = (30.0 * W as f32 / H as f32 / SCALE / 4.0).ceil() as i64;
                for (x, got) in seen {
                    let f = piece.start + (x / SCALE) as i64;
                    let ends = [f, (f + quarter).min(piece.start + piece.len - 1)].map(|f| film.number(case.secs(f).unwrap()));
                    let want = ends[0].min(ends[1])..=ends[0].max(ends[1]);
                    if !matches!(got, Sight::Number(n, _) if want.contains(&n)) {
                        bad.push(format!("{}, timeline, frame {f}: {got:?} instead of {want:?}", case.name));
                    }
                }
            }
            for at in [None, Some(0.02), Some(0.35), Some(0.7), Some(0.97)] {
                let rect = Rect::from_min_size(Pos2::ZERO, vec2(160.0, 90.0));
                let (meshes, new) = self.drawn(&ed.ctx, |paint| library::media::picture(&ed, paint, rect, &film.m, at));
                all.extend(new);
                // asked for from the last whole frame of the project on
                let secs = at.unwrap_or(0.1) as f64 * film.m.dur;
                let (seen, want) =
                    (small_sights(&meshes, &all), film.number(secs - 1.0 / case.p.fps.f64())..=film.number(secs + film.m.dur / 160.0));
                if !matches!(seen[..], [(_, Sight::Number(n, _))] if want.contains(&n)) {
                    bad.push(format!("{}, media bin at {at:?}: {seen:?} instead of {want:?}", case.name));
                }
            }
            if bad.is_empty() || start.elapsed().as_secs() >= 10 {
                break bad;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        self.bad.extend(bad);
    }

    fn done(self, d: &Path) {
        let Desk { bad, .. } = self;
        clear(d);
        assert!(bad.is_empty(), "{} differ:\n{}", bad.len(), bad.join("\n"));
    }
}

const THIRTY: Fps = Fps { num: 30, den: 1 };

/// all of these files, each with a clip that is trimmed at both ends
fn files(name: &str, recipes: &[Recipe]) {
    let d = dir(name);
    let mut desk = Desk::new();
    for r in recipes {
        let film = film(&d, r);
        desk.compare(&d, &film, &trimmed(&film, THIRTY).0);
        let _ = std::fs::remove_file(proxy_file(&film.m));
    }
    desk.done(&d);
}

#[test]
fn files_with_unusual_pictures() {
    files(
        "agree-pictures",
        &[
            PLAIN,
            ONE_KEY,
            Recipe {
                name: "open gop.mp4",
                video: &["-c:v libx264 -preset veryfast -qp 6 -bf 3 -x264-params open-gop=1:keyint=24:min-keyint=24:scenecut=0"],
                ..PLAIN
            },
            Recipe { name: "sideways.mp4", vf: "transpose=1", again: Some(("-display_rotation 90", "")), ..PLAIN },
            Recipe {
                name: "odd.mov",
                vf: "setparams=range=pc,scale=321:181:flags=neighbor",
                video: &["-c:v mjpeg -q:v 1 -pix_fmt yuvj420p"],
                store: (true, true, false),
                ..PLAIN
            },
            Recipe { name: "narrow pixels.mp4", vf: "scale=240:180,setsar=4/3", ..PLAIN },
        ],
    );
}

#[test]
fn files_with_unusual_colours() {
    files(
        "agree-colours",
        &[
            Recipe { name: "709.mp4", store: (false, false, false), vf: "setparams=colorspace=bt709:range=tv", ..PLAIN },
            Recipe { name: "601.mp4", vf: "setparams=colorspace=smpte170m:range=tv", ..PLAIN },
            Recipe { name: "full.mp4", store: (false, true, false), vf: "setparams=colorspace=bt709:range=pc", ..PLAIN },
            Recipe { name: "large.mp4", store: (false, false, false), vf: "scale=1280:720:flags=neighbor", ..PLAIN },
            Recipe {
                name: "deep.mp4",
                store: (false, false, true),
                vf: "setparams=colorspace=bt709:range=tv",
                video: &[
                    "-c:v libx265 -preset fast -qp 6 -pix_fmt yuv420p10le -x265-params log-level=none",
                    "-c:v libsvtav1 -preset 8 -crf 5",
                ],
                ..PLAIN
            },
        ],
    );
}

/// a phone or a screen recorder: 60 pictures a second, some left out, each up to 3 ms late
fn unsteady(n: u32) -> Option<f64> {
    (n % 7 != 3 && !(100..130).contains(&n)).then_some(n as f64 / 60.0 + (n * 7 % 5) as f64 * 0.0007)
}
const PHONE: Recipe = Recipe {
    name: "phone.mp4",
    rate: (60, 1),
    vf: "settb=AVTB,setpts='PTS+mod(N*7,5)*700',select='not(eq(mod(n,7),3))*not(between(n,100,129))'",
    video: &["-fps_mode vfr -enc_time_base 1/90000 -c:v libx264 -preset veryfast -qp 6 -g 60 -video_track_timescale 90000"],
    when: unsteady,
    ..PLAIN
};

#[test]
fn files_with_unusual_clocks() {
    files(
        "agree-clocks",
        &[
            PHONE,
            Recipe { name: "29.97.mp4", rate: (30000, 1001), when: |n| Some(n as f64 * 1001.0 / 30000.0), ..PLAIN },
            Recipe { name: "59.94.mp4", rate: (60000, 1001), when: |n| Some(n as f64 * 1001.0 / 60000.0), ..PLAIN },
            // the copy keeps 1024 samples from before the beginning, and `Inside::video` makes whole pictures of that
            Recipe { name: "later.mkv", again: Some(("", "-output_ts_offset 5.5")), from: (-1.0 / 30.0, -1024.0 / 48000.0), ..PLAIN },
            // cut within picture 25, and ffmpeg moves the next one to the beginning
            Recipe { name: "trimmed on the phone.mp4", again: Some(("-ss 0.84", "")), from: (26.0 / 30.0, 0.84), ..PLAIN },
        ],
    );
}

#[test]
fn files_with_unusual_sound() {
    files(
        "agree-sounds",
        &[
            Recipe { name: "late.mp4", late: 1.7, ..PLAIN },
            Recipe { name: "44100.mp4", hz: 44100, ..PLAIN },
            Recipe { name: "mono.mov", channels: 1, audio: "-c:a pcm_s16le", ..PLAIN },
            Recipe { name: "silent.mp4", audio: "", ..PLAIN },
            Recipe { name: "cut off.mp4", again: Some(("", "-movflags +faststart")), cut: 0.55, ..PLAIN },
        ],
    );
}

/// The trimmed clip after something was done to it. `change` does the same to the project and to its pieces.
fn changed(film: &Film, name: &str, fps: Fps, change: impl FnOnce(&mut Project, Id, &mut Vec<Piece>)) -> Case {
    let (mut case, id) = trimmed(film, fps);
    change(&mut case.p, id, &mut case.pieces);
    case.name = format!("{} {name}", film.m.name);
    case
}

fn odd_clips(film: &Film) -> Vec<Case> {
    vec![
        changed(film, "split", THIRTY, |p, id, all| {
            let right = p.split(id, 60).unwrap();
            p.trim_start(right, 66, false);
            *all = vec![Piece { len: 24, ..all[0] }, Piece { start: 66, len: 18, low: 2.2, speed: 1.0 }];
        }),
        changed(film, "slow", THIRTY, |p, id, all| {
            p.set_speed(id, 0.5);
            (all[0].len, all[0].speed) = (96, 0.5);
        }),
        changed(film, "fast", THIRTY, |p, id, all| {
            p.set_speed(id, 3.0);
            (all[0].len, all[0].speed) = (16, 3.0);
        }),
        changed(film, "backwards", THIRTY, |p, id, all| {
            p.clip_mut(id).unwrap().turn_around();
            all[0].speed = -1.0;
        }),
        changed(film, "frozen", THIRTY, |p, id, all| {
            p.freeze(id, 60, 20).unwrap();
            let still = Piece { start: 60, len: 20, low: 2.0, speed: 0.0 };
            *all = vec![Piece { len: 24, ..all[0] }, still, Piece { start: 80, len: 24, low: 2.0, speed: 1.0 }];
        }),
        changed(film, "compound", THIRTY, |p, id, _| {
            p.make_compound(&[id].into()).unwrap();
        }),
        changed(film, "in 25", Fps { num: 25, den: 1 }, |_, _, _| ()),
        changed(film, "in 59.94", Fps { num: 60000, den: 1001 }, |_, _, _| ()),
    ]
}

fn clips(name: &str, recipe: &Recipe) {
    let d = dir(name);
    let mut desk = Desk::new();
    let film = film(&d, recipe);
    for case in odd_clips(&film) {
        desk.compare(&d, &film, &case);
    }
    let _ = std::fs::remove_file(proxy_file(&film.m));
    desk.done(&d);
}

#[test]
fn odd_clips_of_a_plain_file() {
    clips("agree-clips", &ONE_KEY);
}
#[test]
fn odd_clips_of_a_phone() {
    clips("agree-phone", &PHONE);
}

#[test]
fn small_pictures_show_what_the_clip_shows() {
    let d = dir("agree-small");
    let mut desk = Desk::new();
    for r in [ONE_KEY, PHONE] {
        let film = film(&d, &r);
        desk.small_pictures(&film, &trimmed(&film, THIRTY).0);
        odd_clips(&film).iter().for_each(|case| desk.small_pictures(&film, case));
    }
    desk.done(&d);
}

/// Decoders on a graphics card that go wrong and say nothing. Nobody may see any of it.
#[test]
fn cards_that_lie_are_never_seen() {
    let d = dir("agree-cards");
    let mut desk = Desk::new();
    for (name, card) in [
        ("grey.mp4", "geq=lum='lum(X,Y)':cb=128:cr=128,"),
        ("black.mp4", "geq=lum=16:cb=128:cr=128,"),
        ("before.mp4", "setpts=PTS+1/30/TB,"),
        ("tenth.mp4", "geq=lum='if(lt(N,9),lum(X,Y),255-lum(X,Y))':cb='cb(X,Y)':cr='cr(X,Y)',"),
        ("tenth before.mp4", "setpts='PTS+gte(N,9)/30/TB',"),
    ] {
        let mut film = film(&d, &Recipe { name, ..PLAIN });
        film.m.vcodec = name.into();
        fake_card(&film.m.path, card);
        desk.compare(&d, &film, &trimmed(&film, THIRTY).0);
        let _ = std::fs::remove_file(proxy_file(&film.m));
    }
    desk.done(&d);
}

/// One edit by chance, done to the project and to its pieces. What it was, or nothing when it does not fit there.
fn edit(case: &mut Case, dice: &mut Dice) -> Option<String> {
    let (p, i) = (&mut case.p, dice.below(case.pieces.len()));
    let (c, id, fps) = (case.pieces[i], p.tracks[0].clips[i].id, p.fps.f64());
    let part = |from: i64, len: i64| {
        let k = if c.speed < 0.0 { c.len - from - len } else { from };
        Piece { start: c.start + from, len, low: c.low + k as f64 / fps * c.speed.abs(), ..c }
    };
    if c.len < 24 {
        return None;
    }
    let k = 8 + dice.below(c.len as usize - 16) as i64;
    let push = |all: &mut Vec<Piece>, by: i64| all[i + 1..].iter_mut().for_each(|c| c.start += by);
    Some(match dice.below(6) {
        0 if c.speed != 0.0 => {
            let speed = dice.pick(&[0.5, 0.75, 1.5, 2.0])?;
            p.set_speed(id, speed);
            let len = (c.len as f64 * c.speed.abs() / speed).round() as i64;
            let over = case.pieces.get(i + 1).map_or(0, |n| (c.start + len - n.start).max(0));
            push(&mut case.pieces, over);
            case.pieces[i] = Piece { len, speed: speed * c.speed.signum(), ..c };
            format!("{i} at {speed}x")
        }
        1 if c.speed != 0.0 => {
            p.clip_mut(id)?.turn_around();
            case.pieces[i].speed = -c.speed;
            format!("{i} turned")
        }
        2 => {
            p.split(id, c.start + k)?;
            case.pieces.splice(i..=i, [part(0, k), part(k, c.len - k)]);
            format!("{i} split at {k}")
        }
        3 if c.speed != 0.0 => {
            let low = case.secs(c.start + k)?;
            case.p.freeze(id, c.start + k, 12)?;
            push(&mut case.pieces, 12);
            let rest = Piece { start: c.start + k + 12, ..part(k, c.len - k) };
            case.pieces.splice(i..=i, [part(0, k), Piece { start: c.start + k, len: 12, low, speed: 0.0 }, rest]);
            format!("{i} frozen at {k}")
        }
        4 => {
            p.trim_start(id, c.start + k, false);
            case.pieces[i] = part(k, c.len - k);
            format!("{i} begins {k} later")
        }
        5 => {
            p.trim_end(id, c.start + k, false);
            case.pieces[i] = part(0, k);
            format!("{i} ends at {k}")
        }
        _ => return None,
    })
}

#[test]
fn edits_by_chance() {
    let d = dir("agree-chance");
    let mut desk = Desk::new();
    let ntsc = Recipe { name: "29.97.mp4", rate: (30000, 1001), when: |n| Some(n as f64 * 1001.0 / 30000.0), ..PLAIN };
    let films = [ONE_KEY, PHONE, ntsc].map(|r| film(&d, &r));
    for seed in 1..=9 {
        let (mut dice, film) = (Dice::new(seed), &films[seed as usize % films.len()]);
        let fps = dice.pick(&[THIRTY, Fps { num: 25, den: 1 }, Fps { num: 24000, den: 1001 }, Fps { num: 50, den: 1 }]).unwrap();
        let (mut case, _) = trimmed(film, fps);
        let mut words = vec![];
        for _ in 0..20 {
            if words.len() < 4 {
                words.extend(edit(&mut case, &mut dice));
            }
        }
        if dice.yes() {
            let all = case.p.tracks[0].clips.iter().map(|c| c.id).collect();
            case.p.make_compound(&all).unwrap();
            words.push("compound".into());
        }
        case.name = format!("seed {seed}, {} in {:.2}: {}", film.m.name, fps.f64(), words.join(", "));
        desk.compare(&d, film, &case);
    }
    films.iter().for_each(|f| _ = std::fs::remove_file(proxy_file(&f.m)));
    desk.done(&d);
}
