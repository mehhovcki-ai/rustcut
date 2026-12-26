//! How the camera of a video moves and how bright its pictures are, found once in the background and kept in the cache.
//! "Shake reduction" and "Flicker removal" take the quick part of that away again.
use crate::media::*;
use crate::model::*;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

/// Where the picture stands compared to the first one: moved right and down in heights of the picture, turned in radians, and the
/// logarithm of how much larger it got.
pub type Pose4 = [f32; 4];

/// ends every file, change it when anything about them changes
const MAGIC: u64 = u64::from_le_bytes(*b"rcsteady");
/// lines of the pictures that are compared
const SIDE: u32 = 180;

/// The way of the camera, one entry for every frame of the source at its usual rate.
pub struct Way {
    pub fps: Fps,
    at: Vec<Pose4>,
    /// mean brightness, 0 to 255
    light: Vec<f32>,
    /// a new shot begins here, so what was before says nothing about it
    cuts: Vec<usize>,
}

#[derive(Clone)]
enum Stage {
    Looking(f32),
    Done(Arc<Way>),
    Failed,
}

/// held by the one that looks, several at a time would only be in each other's way
static TURN: Mutex<()> = Mutex::new(());

/// The same for the preview, exports and the panels. A file is only looked at once.
static ALL: LazyLock<Mutex<HashMap<PathBuf, Stage>>> = LazyLock::new(Default::default);

/// The way of the camera of a file. The first question starts looking, `wait` stays until that is done.
pub fn camera_way(m: &Media, wait: bool) -> Option<Arc<Way>> {
    loop {
        {
            let mut all = ALL.lock().unwrap();
            match all.get(&m.path) {
                Some(Stage::Done(w)) => return Some(w.clone()),
                Some(Stage::Failed) => return None,
                Some(Stage::Looking(_)) => {}
                None => {
                    all.insert(m.path.clone(), Stage::Looking(0.0));
                    let m = m.clone();
                    std::thread::spawn(move || {
                        let find = || {
                            load(&m).or_else(|| {
                                let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
                                look(&m, |x| _ = ALL.lock().unwrap().insert(m.path.clone(), Stage::Looking(x)))
                            })
                        };
                        // an export waits for the answer, so there has to be one whatever happens
                        let way = std::panic::catch_unwind(std::panic::AssertUnwindSafe(find)).ok().flatten();
                        ALL.lock().unwrap().insert(m.path.clone(), way.map_or(Stage::Failed, |w| Stage::Done(Arc::new(w))));
                    });
                }
            }
        }
        if !wait {
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// how far looking is, None when nobody does. Err when the file can not be read.
pub fn camera_progress(path: &Path) -> Option<Result<f32, ()>> {
    match ALL.lock().unwrap().get(path)? {
        Stage::Looking(x) => Some(Ok(*x)),
        Stage::Failed => Some(Err(())),
        Stage::Done(_) => None,
    }
}

fn spec(m: &Media) -> Spec {
    let w = (m.w as f64 * SIDE as f64 / m.h.max(1) as f64 / 2.0).round() as u32 * 2;
    Spec {
        path: m.path.clone(),
        src_in: 0.0,
        speed: 1.0,
        fps: Fps::nearest(m.fps),
        reverse: None,
        hold: false,
        still: false,
        w: w.clamp(32, 640),
        h: SIDE,
        alpha: false,
        hdr: m.hdr,
        matrix: m.matrix.clone(),
        vcodec: m.vcodec.clone(),
        dur: m.dur,
    }
}

fn file(s: &Spec) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let meta = std::fs::metadata(&s.path).ok()?;
    let mut h = std::hash::DefaultHasher::new();
    (MAGIC, format!("{s:?}"), meta.len(), meta.modified().ok()).hash(&mut h);
    Some(cache_dir().join(format!("{:016x}.steady", h.finish())))
}

fn load(m: &Media) -> Option<Way> {
    let s = spec(m);
    let data = std::fs::read(file(&s)?).ok()?;
    let (magic, rest) = data.split_at_checked(8)?;
    let all: Vec<[f32; 6]> = rest.chunks_exact(24).map(bytemuck::pod_read_unaligned).collect();
    let good = magic == MAGIC.to_le_bytes() && !all.is_empty() && all.iter().flatten().all(|v| v.is_finite());
    good.then(|| Way::new(s.fps, &all))
}

/// Go through the whole file and compare every picture with the one before.
fn look(m: &Media, mut progress: impl FnMut(f32)) -> Option<Way> {
    let s = spec(m);
    let (w, h) = (s.w as usize, s.h as usize);
    let mut c = s.filtered(ffmpeg(), 0, false, None, ":out_range=pc,format=gray");
    c.args(["-f", "rawvideo", "pipe:1"]);
    let mut child = gentle(c).stdout(Stdio::piped()).spawn().ok()?;
    let mut pipe = std::io::BufReader::with_capacity(1 << 20, child.stdout.take()?);
    // moved, light, and whether it is the first after a cut
    let mut all: Vec<[f32; 6]> = vec![];
    let mut before: Option<Views> = None;
    let whole = (m.dur * s.fps.f64()).max(1.0);
    loop {
        let mut data = vec![0u8; w * h];
        if pipe.read_exact(&mut data).is_err() {
            break;
        }
        let light = data.iter().map(|v| *v as u64).sum::<u64>() as f32 / data.len() as f32;
        let now = Views::new(&data, w, h, light);
        let last = all.last().copied().unwrap_or_default();
        // after a cut there is nothing to compare, the way just goes on from there
        let step = before.as_ref().and_then(|b| moved(b, &now));
        let m = step.unwrap_or_default();
        all.push([last[0] + m[0], last[1] + m[1], last[2] + m[2], last[3] + m[3], light, step.is_none() as u8 as f32]);
        before = Some(now);
        if all.len().is_multiple_of(16) {
            progress((all.len() as f64 / whole).min(1.0) as f32);
        }
    }
    let _ = child.wait();
    if all.is_empty() {
        return None;
    }
    if let Some(f) = file(&s) {
        let data = [&MAGIC.to_le_bytes()[..], bytemuck::cast_slice(&all)].concat();
        let _ = replace_file(&f, &data);
    }
    Some(Way::new(s.fps, &all))
}

/// a picture and smaller ones of it, each half as large
struct Views(Vec<(usize, usize, Vec<f32>)>);

impl Views {
    /// `light` is how bright the picture is on average. All are compared at the same brightness, a lamp that flickers is no cut.
    fn new(data: &[u8], w: usize, h: usize, light: f32) -> Views {
        let gain = 110.0 / light.max(25.0);
        let mut all = vec![(w, h, data.iter().map(|v| *v as f32 * gain).collect::<Vec<_>>())];
        while all.len() < 4 {
            let (w, h, p) = all.last().unwrap();
            let (nw, nh) = (w / 2, h / 2);
            let at = |x: usize, y: usize| p[y * w + x];
            let half = |i: usize| {
                let (x, y) = (i % nw * 2, i / nw * 2);
                (at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1)) / 4.0
            };
            all.push((nw, nh, (0..nw * nh).map(half).collect()));
        }
        Views(all)
    }
}

/// How `b` moved against `a`, None when they have nothing to do with each other. First the whole picture is tried in many places at
/// its smallest, then the movement is made exact from small to large (Lucas and Kanade, for the picture as one).
fn moved(a: &Views, b: &Views) -> Option<Pose4> {
    let (w, h, small) = a.0.last()?;
    let (_, _, other) = b.0.last()?;
    let mut best = (f32::MAX, 0i32, 0i32);
    let far = (*h as i32 / 4).max(2);
    for dy in -far..=far {
        for dx in -far..=far {
            let (mut sum, mut n) = (0.0, 0);
            for y in dy.max(0)..(*h as i32 + dy).min(*h as i32) {
                for x in dx.max(0)..(*w as i32 + dx).min(*w as i32) {
                    let (p, q) = (other[y as usize * w + x as usize], small[(y - dy) as usize * w + (x - dx) as usize]);
                    sum += (p - q).abs().min(40.0);
                    n += 1;
                }
            }
            // of two equal ones the shorter way
            let off = sum / n.max(1) as f32 + 0.02 * (dx.abs() + dy.abs()) as f32;
            if off < best.0 {
                best = (off, dx, dy);
            }
        }
    }
    // from here on in heights of the picture
    let mut m = [best.1 as f32 / *h as f32, best.2 as f32 / *h as f32, 0.0, 0.0];
    let mut left = 0.0;
    for level in (0..a.0.len()).rev() {
        for _ in 0..if level == 0 { 4 } else { 8 } {
            let (step, off) = refine(&a.0[level], &b.0[level], m)?;
            left = off;
            m = std::array::from_fn(|i| m[i] + step[i]);
            if step.iter().all(|s| s.abs() < 2e-5) {
                break;
            }
        }
    }
    // a cut: too much is different, or the picture would have to jump further than any hand can shake
    // Real cuts leave 59 and more, a shot in which somebody throws her head around at most 27.
    (left < 40.0 && m[0].abs() < 0.4 && m[1].abs() < 0.4 && m[2].abs() < 0.35 && m[3].abs() < 0.25).then_some(m)
}

/// one step closer: what has to be added to `m`, and how different the pictures are now
fn refine((w, h, a): &(usize, usize, Vec<f32>), (_, _, b): &(usize, usize, Vec<f32>), m: Pose4) -> Option<(Pose4, f32)> {
    let size = *h as f32;
    let (cx, cy) = (*w as f32 / 2.0, size / 2.0);
    let (sin, cos) = m[2].sin_cos();
    let grow = m[3].exp();
    let mut sums = [[0f64; 5]; 4];
    let (mut off, mut n) = (0f64, 0f64);
    // a quarter of a large picture says as much as all of it
    let step = if *w > 200 { 2 } else { 1 };
    for y in (1..h - 1).step_by(step) {
        for x in (1..w - 1).step_by(step) {
            // a place of the picture before, and where that is now
            let (px, py) = ((x as f32 + 0.5 - cx) / size, (y as f32 + 0.5 - cy) / size);
            let (rx, ry) = (grow * (px * cos - py * sin), grow * (px * sin + py * cos));
            let (qx, qy) = ((rx + m[0]) * size + cx - 0.5, (ry + m[1]) * size + cy - 0.5);
            if !(1.0..(*w - 2) as f32).contains(&qx) || !(1.0..(*h - 2) as f32).contains(&qy) {
                continue;
            }
            let (ix, iy) = (qx as usize, qy as usize);
            let (fx, fy) = (qx - ix as f32, qy - iy as f32);
            let at = |x: usize, y: usize| b[y * w + x];
            let mix = |x: usize, y: usize| {
                (at(x, y) * (1.0 - fx) + at(x + 1, y) * fx) * (1.0 - fy) + (at(x, y + 1) * (1.0 - fx) + at(x + 1, y + 1) * fx) * fy
            };
            let gx = (mix(ix + 1, iy) - mix(ix - 1, iy)) * 0.5 * size;
            let gy = (mix(ix, iy + 1) - mix(ix, iy - 1)) * 0.5 * size;
            let d = a[y * w + x] - mix(ix, iy);
            // people walk through the picture, what does not fit counts less and then nothing (Tukey)
            const LIMIT: f32 = 24.0;
            let t = (d / LIMIT).powi(2);
            off += d.abs() as f64;
            n += 1.0;
            if t >= 1.0 {
                continue;
            }
            let k = ((1.0 - t) * (1.0 - t)) as f64;
            let j = [gx, gy, -gx * ry + gy * rx, gx * rx + gy * ry].map(|v| v as f64);
            for (r, sum) in sums.iter_mut().enumerate() {
                for c in r..4 {
                    sum[c] += k * j[r] * j[c];
                }
                sum[4] += k * j[r] * d as f64;
            }
        }
    }
    if n < 0.2 * (w * h / step / step) as f64 {
        return None;
    }
    // the other half is the same, and something flat must not run away
    for r in 0..4 {
        for c in 0..r {
            sums[r][c] = sums[c][r];
        }
        sums[r][r] += 1e-3 * n * size as f64;
    }
    solve(sums).map(|s| (s.map(|v| v as f32), (off / n) as f32))
}

/// four equations with four unknowns
fn solve(mut m: [[f64; 5]; 4]) -> Option<[f64; 4]> {
    for i in 0..4 {
        let best = (i..4).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs()))?;
        m.swap(i, best);
        if m[i][i].abs() < 1e-12 {
            return None;
        }
        for r in 0..4 {
            if r != i {
                let k = m[r][i] / m[i][i];
                let line = m[i];
                m[r].iter_mut().zip(line).for_each(|(v, l)| *v -= k * l);
            }
        }
    }
    Some(std::array::from_fn(|i| m[i][4] / m[i][i]))
}

impl Way {
    fn new(fps: Fps, all: &[[f32; 6]]) -> Way {
        Way {
            fps,
            at: all.iter().map(|v| [v[0], v[1], v[2], v[3]]).collect(),
            light: all.iter().map(|v| v[4]).collect(),
            cuts: (0..all.len()).filter(|i| all[*i][5] > 0.5).collect(),
        }
    }
    /// the frame that is up `secs` into the file, one counts one millisecond early, as in `Spec`
    fn frame(&self, secs: f64) -> usize {
        (((secs + 0.001) * self.fps.f64()).max(0.0) as usize).min(self.at.len() - 1)
    }
    /// frames around `k` that belong to the same shot
    fn near(&self, k: usize, reach: usize) -> std::ops::Range<usize> {
        let i = self.cuts.partition_point(|c| *c <= k);
        let from = if i > 0 { self.cuts[i - 1] } else { 0 };
        let to = self.cuts.get(i).copied().unwrap_or(self.at.len());
        k.saturating_sub(reach).max(from)..(k + reach + 1).min(to)
    }
    /// How much brighter the picture has to be `secs` into the file so that it does not flicker, 1 for as it is.
    pub fn even_light(&self, secs: f64) -> f32 {
        let k = self.frame(secs);
        let near = self.near(k, (self.fps.f64() * 0.5).ceil() as usize);
        let mean = self.light[near.clone()].iter().sum::<f32>() / near.len() as f32;
        ((mean + 1.0) / (self.light[k] + 1.0)).clamp(0.5, 2.0)
    }
    /// where the camera would be at frame `k` if it moved calmly: a straight line through the frames around it, those
    /// close by count most. `wide` is how many frames that reaches.
    fn calm(&self, k: usize, wide: f64) -> Pose4 {
        let reach = (wide * 2.5).ceil() as usize;
        // the picture before and after counts for the same: weight, distance, its square
        let (mut s0, mut s1, mut s2) = (0f64, 0f64, 0f64);
        let (mut v0, mut v1) = ([0f64; 4], [0f64; 4]);
        for i in self.near(k, reach) {
            let x = i as f64 - k as f64;
            let g = (-0.5 * (x / wide).powi(2)).exp();
            (s0, s1, s2) = (s0 + g, s1 + g * x, s2 + g * x * x);
            for (n, v) in self.at[i].iter().enumerate() {
                v0[n] += g * *v as f64;
                v1[n] += g * x * *v as f64;
            }
        }
        let det = s0 * s2 - s1 * s1;
        std::array::from_fn(|n| (if det > 1e-9 { (s2 * v0[n] - s1 * v1[n]) / det } else { v0[n] / s0 }) as f32)
    }
    /// What has to be done to the picture `secs` into the file. `strength` from 0 to 1.
    pub fn fix(&self, secs: f64, strength: f32) -> Pose4 {
        let k = self.frame(secs);
        if strength <= 0.0 {
            return [0.0; 4];
        }
        let calm = self.calm(k, strength.powi(2) as f64 * 1.6 * self.fps.f64() + 0.5);
        std::array::from_fn(|i| calm[i] - self.at[k][i])
    }
    /// How much larger the picture has to be so that no edge shows between two moments of the file, and which part of the
    /// repair fits when it may only become `most` times as large.
    pub fn crop(&self, from: f64, to: f64, strength: f32, most: f32, aspect: f32) -> (f32, f32) {
        let fixes: Vec<Pose4> =
            (self.frame(from.min(to))..=self.frame(from.max(to))).map(|k| self.fix(k as f64 / self.fps.f64(), strength)).collect();
        let need = |part: f32| fixes.iter().map(|f| grown(f.map(|v| v * part), aspect)).fold(1.0, f32::max);
        if need(1.0) <= most {
            return (need(1.0), 1.0);
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..12 {
            let mid = (lo + hi) / 2.0;
            if need(mid) <= most { lo = mid } else { hi = mid }
        }
        (need(lo), lo)
    }
}

/// How much larger a picture has to be drawn so that it still covers its place after `fix`.
fn grown(fix: Pose4, aspect: f32) -> f32 {
    let half = [aspect / 2.0, 0.5];
    let (sin, cos) = (-fix[2]).sin_cos();
    let back = |x: f32, y: f32| [(x * cos - y * sin) * (-fix[3]).exp(), (x * sin + y * cos) * (-fix[3]).exp()];
    let by = back(fix[0], fix[1]);
    let mut most = 1f32;
    for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        // where a corner of the frame looks at the moved picture, that has to be inside of it
        let at = back(x * half[0], y * half[1]);
        for i in 0..2 {
            most = most.max(at[i].abs() / (half[i] + by[i] * at[i].signum()).max(1e-3));
        }
    }
    most
}

/// What the shader gets: moved, turned, and the logarithm of the size, with the picture `zoom` times as large.
pub fn steady_turn(fix: Pose4, zoom: f32) -> [f32; 4] {
    [fix[0] * zoom, fix[1] * zoom, fix[2], -fix[3] - zoom.ln()]
}

/// Looks at one file again, for judging: how many cuts it finds and how long it takes.
#[test]
#[ignore]
fn look_at_footage() {
    let m = probe(Path::new(&std::env::var("RUSTCUT_FOOTAGE").unwrap())).unwrap();
    let start = std::time::Instant::now();
    let way = look(&m, |_| {}).unwrap();
    println!("{} frames in {:.1} s, cuts at {:?}", way.at.len(), start.elapsed().as_secs_f64(), way.cuts);
}
