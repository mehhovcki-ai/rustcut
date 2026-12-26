//! Follows something from picture to picture. Knows nothing about files or projects, only grey pictures and where the thing is.
//!
//! Three things look at every picture, because each is wrong at other moments:
//! 1. A filter that has learned what the thing looks like among what is around it finds roughly where it went, also when it turns,
//!    changes or is smeared by its speed (correlation of edge directions, after Danelljan's DSST and Bolme's MOSSE).
//! 2. Points on it are followed one by one (Lucas and Kanade), most of them say how it moved, grew and turned (RANSAC).
//! 3. It is laid over pictures of it from before, the first one is the one a person marked. That makes it exact, and nothing adds up.
//!
//! The pictures of before are also what says whether it is still there.
use crate::model::plane::{Mat, P, at, corners, homography, mul, solve, undo};
use std::f64::consts::TAU;

/// moved, turned and grown
fn similar(a: &[P], b: &[P]) -> Option<Mat> {
    let n = a.len() as f64;
    let mid = |p: &[P]| [0, 1].map(|i| p.iter().map(|p| p[i]).sum::<f64>() / n);
    let (ma, mb) = (mid(a), mid(b));
    let (mut re, mut im, mut all) = (0.0, 0.0, 0.0);
    for (a, b) in a.iter().zip(b) {
        let (p, q) = ([a[0] - ma[0], a[1] - ma[1]], [b[0] - mb[0], b[1] - mb[1]]);
        re += p[0] * q[0] + p[1] * q[1];
        im += p[0] * q[1] - p[1] * q[0];
        all += p[0] * p[0] + p[1] * p[1];
    }
    if all < 1e-9 {
        return None;
    }
    let (c, s) = (re / all, im / all);
    Some([[c, -s, mb[0] - c * ma[0] + s * ma[1]], [s, c, mb[1] - s * ma[0] - c * ma[1]], [0.0, 0.0, 1.0]])
}

/// a grey picture, 0 to 255
pub struct Grey {
    pub w: usize,
    pub h: usize,
    data: Vec<f32>,
}

impl Grey {
    pub fn new(w: usize, h: usize, data: Vec<f32>) -> Grey {
        assert_eq!(data.len(), w * h);
        Grey { w, h, data }
    }
    /// Between four pixels. Pixel 0 goes from 0 to 1, over the edge the last one goes on.
    #[inline]
    fn at(&self, x: f32, y: f32) -> f32 {
        let (x, y) = ((x - 0.5).clamp(0.0, (self.w - 1) as f32 - 0.001), (y - 0.5).clamp(0.0, (self.h - 1) as f32 - 0.001));
        let (ix, iy) = (x as usize, y as usize);
        let (fx, fy) = (x - ix as f32, y - iy as f32);
        let i = iy * self.w + ix;
        let (a, b) = (&self.data[i..i + 2], &self.data[i + self.w..i + self.w + 2]);
        (a[0] * (1.0 - fx) + a[1] * fx) * (1.0 - fy) + (b[0] * (1.0 - fx) + b[1] * fx) * fy
    }
    fn half(&self) -> Grey {
        let (w, h) = (self.w / 2, self.h / 2);
        let mut data = Vec::with_capacity(w * h);
        for y in 0..h {
            let (a, b) = (&self.data[y * 2 * self.w..][..self.w], &self.data[(y * 2 + 1) * self.w..][..self.w]);
            data.extend((0..w).map(|x| (a[2 * x] + a[2 * x + 1] + b[2 * x] + b[2 * x + 1]) / 4.0));
        }
        Grey { w, h, data }
    }
}

/// a picture and smaller ones of it, each half as large
pub struct Views(Vec<Grey>);

impl Views {
    pub fn new(first: Grey) -> Views {
        let mut all = vec![first];
        while all.len() < 6 && all[all.len() - 1].w.min(all[all.len() - 1].h) >= 32 {
            all.push(all[all.len() - 1].half());
        }
        Views(all)
    }
    pub fn size(&self) -> [f64; 2] {
        [self.0[0].w as f64, self.0[0].h as f64]
    }
    /// The picture to look at in steps of so many pixels, and how much smaller it is.
    fn level(&self, step: f64) -> (&Grey, f64) {
        let i = (step.max(1.0).log2().round() as usize).min(self.0.len() - 1);
        (&self.0[i], 0.5f64.powi(i as i32))
    }
}

/// how long the sides of the box are in pixels, around its middle
fn sides(m: &Mat) -> [f64; 2] {
    let q = corners(m);
    let far = |a: P, b: P| (a[0] - b[0]).hypot(a[1] - b[1]);
    [(far(q[0], q[1]) + far(q[3], q[2])) / 2.0, (far(q[0], q[3]) + far(q[1], q[2])) / 2.0]
}

/// What the thing looks like in a picture, laid flat: as even grey steps over its box.
#[derive(Clone)]
struct Patch {
    w: usize,
    h: usize,
    v: Vec<f32>,
}

/// samples along the longer side of a patch, from coarse to fine. The last one is for surfaces, their corners have to be exact
const FINE: [usize; 4] = [14, 28, 48, 112];

impl Patch {
    fn new(pic: &Views, m: &Mat, w: usize, h: usize) -> Patch {
        let size = sides(m);
        let (from, k) = pic.level((size[0] / w as f64).max(size[1] / h as f64));
        let mut v = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let p = at(m, [(x as f64 + 0.5) / w as f64 - 0.5, (y as f64 + 0.5) / h as f64 - 0.5]);
                v.push(from.at((p[0] * k) as f32, (p[1] * k) as f32));
            }
        }
        Patch { w, h, v }
    }
    /// around 0 and with an even contrast, so more light changes nothing. False when there is nothing to see on it
    fn even(&mut self, weight: &[f32]) -> bool {
        let all: f32 = weight.iter().sum();
        let mean = self.v.iter().zip(weight).map(|(v, w)| v * w).sum::<f32>() / all;
        let far = (self.v.iter().zip(weight).map(|(v, w)| (v - mean) * (v - mean) * w).sum::<f32>() / all).sqrt();
        self.v.iter_mut().for_each(|v| *v = (*v - mean) / far.max(1.5));
        far > 1.5
    }
}

/// what of a patch counts: a face is round, what is in the corners of its box is behind it
fn counts(w: usize, h: usize, flat: bool) -> Vec<f32> {
    let one = |x: usize, y: usize| {
        let [x, y] = [(x as f32 + 0.5) / w as f32 * 2.0 - 1.0, (y as f32 + 0.5) / h as f32 * 2.0 - 1.0];
        if flat { 1.0 } else { ((1.15 - x.hypot(y)) * 4.0).clamp(0.0, 1.0) }
    };
    (0..w * h).map(|i| one(i % w, i / w)).collect()
}

/// The thing as it once looked, in three sizes.
#[derive(Clone)]
struct Key {
    sizes: Vec<(Patch, Vec<f32>)>,
}

/// a thing is looked at in so many parts along each side, to see which are covered
const PARTS: usize = 5;
type Parts = [bool; PARTS * PARTS];

impl Key {
    fn new(pic: &Views, m: &Mat, flat: bool) -> Key {
        let [w, h] = sides(m);
        let long = w.max(h);
        let side = |v: f64, n: usize| ((v / long * n as f64).round() as usize).max(8);
        let sizes = FINE.iter().take(if flat { 4 } else { 3 }).filter(|n| **n == FINE[0] || long > **n as f64 * 0.6).map(|n| {
            let (w, h) = (side(w, *n), side(h, *n));
            let weight = counts(w, h, flat);
            let mut p = Patch::new(pic, m, w, h);
            p.even(&weight);
            (p, weight)
        });
        Key { sizes: sizes.collect() }
    }

    /// Lay it over a picture near `m`: exactly where. Of a surface only the parts in `open` count.
    fn lay(&self, pic: &Views, m: &Mat, flat: bool, from: usize, open: &Parts) -> Mat {
        let mut m = *m;
        for (key, weight) in self.sizes.iter().skip(from.min(self.sizes.len() - 1)) {
            let some = flat && open.contains(&false);
            let seen = |i: usize| weight[i] * open[i / key.w * PARTS / key.h * PARTS + i % key.w * PARTS / key.w] as u8 as f32;
            let weight = &if some { (0..weight.len()).map(seen).collect() } else { weight.clone() };
            let mut went = [0.0; 8];
            for _ in 0..10 {
                let step = if flat { closer::<8>(key, weight, pic, &m, &mut went) } else { closer::<4>(key, weight, pic, &m, &mut went) };
                let Some((next, far)) = step else { break };
                m = next;
                if far < 0.02 {
                    break;
                }
            }
        }
        m
    }

    /// How alike the edges are, 1 for the same and 0 for something else, which part of it does not fit at all, and where it does.
    fn like(&self, pic: &Views, m: &Mat) -> (f64, f64, Parts) {
        let (key, weight) = &self.sizes[1.min(self.sizes.len() - 1)];
        let now = Patch::new(pic, m, key.w, key.h);
        let mut part = [[0f32; 4]; PARTS * PARTS];
        for y in 1..key.h - 1 {
            for x in 1..key.w - 1 {
                let i = y * key.w + x;
                let s = |p: &Patch| [p.v[i + 1] - p.v[i - 1], p.v[i + key.w] - p.v[i - key.w]];
                let (a, b, w) = (s(key), s(&now), weight[i]);
                let p = &mut part[y * PARTS / key.h * PARTS + x * PARTS / key.w];
                p[0] += (a[0] * b[0] + a[1] * b[1]) * w;
                p[1] += (a[0] * a[0] + a[1] * a[1]) * w;
                p[2] += (b[0] * b[0] + b[1] * b[1]) * w;
                p[3] += w;
            }
        }
        let all = part.iter().fold([1e-6f32; 4], |s, p| [0, 1, 2, 3].map(|i| s[i] + p[i]));
        // the first one has an even contrast, this one has that of the picture
        let k = all[1] / all[2];
        let floor = 0.1 * all[1] / all[3];
        let fits = |p: &&[f32; 4]| 2.0 * p[0] * k.sqrt() >= 0.6 * (p[1] + p[2] * k) - floor * p[3];
        let rest = part.iter().filter(fits).fold([1e-6f32; 4], |s, p| [0, 1, 2, 3].map(|i| s[i] + p[i]));
        let same = |s: &[f32; 4]| (s[0] / (s[1] * s[2]).sqrt()) as f64;
        let bad = (1.0 - rest[3] / all[3]).max(0.0) as f64;
        // when one part is covered and the other one is as before, it is still there
        let covered = if bad < 0.55 { same(&rest) * (1.0 - 0.8 * bad) } else { 0.0 };
        (same(&all).max(covered), bad, part.each_ref().map(|p| fits(&p)))
    }
}

/// One step closer (Gauss and Newton, with the slopes of both pictures as in Benhimane's ESM), and how far it was in samples.
fn closer<const N: usize>(key: &Patch, weight: &[f32], pic: &Views, m: &Mat, went: &mut [f64; 8]) -> Option<(Mat, f64)> {
    let (w, h) = (key.w, key.h);
    let mut now = Patch::new(pic, m, w, h);
    if !now.even(weight) {
        return None;
    }
    // What does not fit is something else in front of it, and does not count (Tukey). Up to half of it may be covered, so what
    // is usual comes from the better part.
    let mut fits = vec![0f32; w * h];
    for _ in 0..2 {
        let mut off: Vec<f32> = key.v.iter().zip(&now.v).map(|(a, b)| (a - b).abs()).collect();
        // a face changes all over, a surface does not
        let (good, much, least) = if N == 8 { (off.len() / 4, 9.0, 0.4) } else { (off.len() / 2, 6.0, 0.5) };
        let limit = (*off.select_nth_unstable_by(good, f32::total_cmp).1 * much).max(least);
        for (i, f) in fits.iter_mut().enumerate() {
            let t = ((key.v[i] - now.v[i]) / limit).powi(2);
            *f = if t >= 1.0 { 0.0 } else { (1.0 - t) * (1.0 - t) * weight[i] };
        }
        // the light of that part alone, what covers the rest may be black
        let mut s = [1e-6f32; 5];
        for (i, k) in fits.iter().enumerate() {
            let (a, b) = (now.v[i], key.v[i]);
            s = [s[0] + k, s[1] + k * a, s[2] + k * b, s[3] + k * a * a, s[4] + k * a * b];
        }
        let far = s[3] - s[1] * s[1] / s[0];
        let gain = if far > 1e-3 * s[0] { ((s[4] - s[1] * s[2] / s[0]) / far).clamp(0.5, 2.0) } else { 1.0 };
        let more = (s[2] - gain * s[1]) / s[0];
        now.v.iter_mut().for_each(|v| *v = *v * gain + more);
    }
    let (mut sum, mut to) = ([[0f64; N]; N], [0f64; N]);
    let half = [w as f64 / 2.0, h as f64 / 2.0];
    let unit = half[0].max(half[1]);
    let slope = |p: &Patch, i: usize| [(p.v[i + 1] - p.v[i - 1]) / 2.0, (p.v[i + w] - p.v[i - w]) / 2.0];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            let d = key.v[i] - now.v[i];
            let k = fits[i] as f64;
            if k == 0.0 {
                continue;
            }
            let (a, b) = (slope(key, i), slope(&now, i));
            let [gx, gy] = [0, 1].map(|n| ((a[n] + b[n]) / 2.0) as f64 * unit);
            let [px, py] = [(x as f64 + 0.5 - half[0]) / unit, (y as f64 + 0.5 - half[1]) / unit];
            let j = [gx, gy, gx * px + gy * py, gy * px - gx * py, gx * px - gy * py, gx * py + gy * px];
            let bend = -(gx * px + gy * py);
            let j = [j[0], j[1], j[2], j[3], j[4], j[5], bend * px, bend * py];
            for r in 0..N {
                (0..N).for_each(|c| sum[r][c] += k * j[r] * j[c]);
                to[r] += k * j[r] * d as f64;
            }
        }
    }
    // How a surface leans is hard to see on the part of it that is not covered, so it holds on a little to what its points said.
    let hold = 0.5 * fits.iter().sum::<f32>() as f64;
    for i in 3..N {
        sum[i][i] += hold;
        to[i] -= hold * went[i];
    }
    let much = (0..N).map(|i| sum[i][i]).fold(0.0, f64::max);
    (0..N).for_each(|i| sum[i][i] += 1e-3 * much + 1e-9);
    let s = solve(sum, to)?;
    let s: [f64; 8] = std::array::from_fn(|i| s.get(i).copied().unwrap_or(0.0));
    // more than this at once is a mistake
    let far = s.iter().map(|v| v.abs()).fold(0.0, f64::max);
    let s = s.map(|v| v * (0.35 / far).min(1.0));
    went.iter_mut().zip(s).for_each(|(w, s)| *w += s);
    let step = [[1.0 + s[2] + s[4], s[5] - s[3], s[0]], [s[5] + s[3], 1.0 + s[2] - s[4], s[1]], [s[6], s[7], 1.0]];
    // from the box to these units and back
    let [bx, by] = [w as f64 / unit, h as f64 / unit];
    let into = [[bx, 0.0, 0.0], [0.0, by, 0.0], [0.0, 0.0, 1.0]];
    let back = [[1.0 / bx, 0.0, 0.0], [0.0, 1.0 / by, 0.0], [0.0, 0.0, 1.0]];
    Some((mul(m, &mul(&back, &mul(&step, &into))), far * unit))
}

type C = [f32; 2];

/// Cells along each side of the window the filter looks at, and samples in one of them
const CELLS: usize = 32;
const CELL: usize = 4;
/// directions of edges, and the brightness
const KINDS: usize = 10;

/// a Fourier transform in place, rows and columns
fn fft(a: &mut [C], turn: &[C], back: bool) {
    let mut line = [[0f32; 2]; CELLS];
    for across in [true, false] {
        for n in 0..CELLS {
            let place = |i: usize| if across { n * CELLS + i } else { i * CELLS + n };
            let bits = CELLS.trailing_zeros();
            (0..CELLS).for_each(|i| line[i.reverse_bits() >> (usize::BITS - bits)] = a[place(i)]);
            let mut size = 2;
            while size <= CELLS {
                let skip = CELLS / size;
                for from in (0..CELLS).step_by(size) {
                    for k in 0..size / 2 {
                        let w = turn[k * skip];
                        let w = [w[0], if back { -w[1] } else { w[1] }];
                        let (x, y) = (line[from + k], line[from + k + size / 2]);
                        let y = [y[0] * w[0] - y[1] * w[1], y[0] * w[1] + y[1] * w[0]];
                        line[from + k] = [x[0] + y[0], x[1] + y[1]];
                        line[from + k + size / 2] = [x[0] - y[0], x[1] - y[1]];
                    }
                }
                size *= 2;
            }
            (0..CELLS).for_each(|i| a[place(i)] = line[i]);
        }
    }
}

/// Knows what the thing looks like among what is around it, and finds it again near where it was.
struct Filter {
    turn: Vec<C>,
    window: Vec<f32>,
    /// the answer it learns to give: a peak in the middle
    want: Vec<C>,
    /// the parts of the filter, above the line one for each kind
    top: Vec<Vec<C>>,
    low: Vec<f32>,
    /// how large its window is compared to the box
    wide: [f64; 2],
}

impl Filter {
    fn new(pic: &Views, m: &Mat) -> Filter {
        let [w, h] = sides(m);
        let more = 1.6 * (w * h).sqrt();
        let wide = [(w + more) / w, (h + more) / h];
        let turn = (0..CELLS / 2).map(|i| (TAU * i as f64 / CELLS as f64).sin_cos()).map(|(s, c)| [c as f32, -s as f32]).collect();
        let fade = |i: usize| (0.5 - 0.5 * (TAU * (i as f64 + 0.5) / CELLS as f64).cos()) as f32;
        let window = (0..CELLS * CELLS).map(|i| fade(i % CELLS) * fade(i / CELLS)).collect();
        let mut f = Filter { turn, window, want: vec![], top: vec![], low: vec![], wide };
        let spread = CELLS as f64 / wide[0].max(wide[1]) / 9.0;
        let off = |i: usize| ((i + CELLS / 2) % CELLS) as f64 - (CELLS / 2) as f64;
        let peak = |i: usize| (-0.5 * (off(i % CELLS).powi(2) + off(i / CELLS).powi(2)) / spread.powi(2)).exp();
        f.want = (0..CELLS * CELLS).map(|i| [peak(i) as f32, 0.0]).collect();
        fft(&mut f.want, &f.turn, false);
        (f.top, f.low) = f.learned(pic, m);
        f
    }

    /// Edge directions in each cell of the window around `m`, ready for the filter.
    fn see(&self, pic: &Views, m: &Mat) -> Vec<Vec<C>> {
        const N: usize = CELLS * CELL;
        let all = mul(m, &[[self.wide[0], 0.0, 0.0], [0.0, self.wide[1], 0.0], [0.0, 0.0, 1.0]]);
        let p = Patch::new(pic, &all, N, N);
        let mut cells = vec![[0f32; KINDS]; CELLS * CELLS];
        let mut light = 0.0;
        for y in 0..N {
            for x in 0..N {
                let v = |x: usize, y: usize| p.v[y * N + x];
                let gx = v((x + 1).min(N - 1), y) - v(x.saturating_sub(1), y);
                let gy = v(x, (y + 1).min(N - 1)) - v(x, y.saturating_sub(1));
                let cell = &mut cells[y / CELL * CELLS + x / CELL];
                let much = gx.hypot(gy);
                // a direction and its opposite are the same: a dark thing may have a bright or a black background
                let way = (gy.atan2(gx) / std::f32::consts::PI + 1.0).fract() * (KINDS - 1) as f32;
                let (i, part) = (way as usize % (KINDS - 1), way.fract());
                cell[i] += much * (1.0 - part);
                cell[(i + 1) % (KINDS - 1)] += much * part;
                cell[KINDS - 1] += v(x, y);
                light += v(x, y);
            }
        }
        let mean = light / (N * N) as f32;
        let power: Vec<f32> = cells.iter().map(|c| c[..KINDS - 1].iter().map(|v| v * v).sum()).collect();
        let around = |i: usize| {
            let (x, y) = ((i % CELLS) as i32, (i / CELLS) as i32);
            let near = |d: i32, v: i32| (v + d).clamp(0, CELLS as i32 - 1) as usize;
            (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))).map(|(dx, dy)| power[near(dy, y) * CELLS + near(dx, x)]).sum::<f32>()
        };
        let scale: Vec<f32> = (0..CELLS * CELLS).map(|i| 1.0 / (around(i) / 9.0 + 400.0).sqrt()).collect();
        let mut out = vec![vec![[0f32; 2]; CELLS * CELLS]; KINDS];
        for (k, out) in out.iter_mut().enumerate() {
            let of = |i: usize| {
                if k == KINDS - 1 { (cells[i][k] / (CELL * CELL) as f32 - mean) / 100.0 } else { (cells[i][k] * scale[i]).min(0.6) }
            };
            let mid = if k == KINDS - 1 { 0.0 } else { (0..CELLS * CELLS).map(of).sum::<f32>() / (CELLS * CELLS) as f32 };
            out.iter_mut().enumerate().for_each(|(i, o)| *o = [(of(i) - mid) * self.window[i], 0.0]);
            fft(out, &self.turn, false);
        }
        out
    }

    fn learned(&self, pic: &Views, m: &Mat) -> (Vec<Vec<C>>, Vec<f32>) {
        let see = self.see(pic, m);
        // the answer times the opposite of what is seen
        let top = see.iter().map(|s| {
            let one = |(g, s): (&C, &C)| [g[0] * s[0] + g[1] * s[1], g[1] * s[0] - g[0] * s[1]];
            self.want.iter().zip(s).map(one).collect()
        });
        let low = (0..CELLS * CELLS).map(|i| see.iter().map(|s| s[i][0] * s[i][0] + s[i][1] * s[i][1]).sum()).collect();
        (top.collect(), low)
    }

    fn learn(&mut self, pic: &Views, m: &Mat, much: f32) {
        let (top, low) = self.learned(pic, m);
        for (old, new) in self.top.iter_mut().flatten().zip(top.iter().flatten()) {
            *old = [0, 1].map(|i| old[i] + much * (new[i] - old[i]));
        }
        self.low.iter_mut().zip(low).for_each(|(o, n)| *o += much * (n - *o));
    }

    /// Where in the box the thing is now when one looks around `m`, and how clear that is: the height of the peak over the rest, in
    /// spreads of the rest. Under 5 it is chance.
    fn find(&self, pic: &Views, m: &Mat) -> (P, f64) {
        let see = self.see(pic, m);
        let mut out = vec![[0f32; 2]; CELLS * CELLS];
        for (top, see) in self.top.iter().zip(&see) {
            for ((o, t), s) in out.iter_mut().zip(top).zip(see) {
                *o = [o[0] + t[0] * s[0] - t[1] * s[1], o[1] + t[0] * s[1] + t[1] * s[0]];
            }
        }
        let much = self.low.iter().sum::<f32>() / self.low.len() as f32;
        out.iter_mut().zip(&self.low).for_each(|(o, l)| *o = o.map(|v| v / (l + 0.05 * much + 1e-6)));
        fft(&mut out, &self.turn, true);
        let best = (0..out.len()).max_by(|a, b| out[*a][0].total_cmp(&out[*b][0])).unwrap();
        let (bx, by) = (best % CELLS, best / CELLS);
        let v = |x: usize, y: usize| out[y % CELLS * CELLS + x % CELLS][0] as f64;
        let (mut sum, mut two, mut n) = (0.0, 0.0, 0.0);
        for (i, v) in out.iter().enumerate() {
            let far =
                |a: usize, b: usize| (a as i32 - b as i32).rem_euclid(CELLS as i32).min((b as i32 - a as i32).rem_euclid(CELLS as i32));
            if far(i % CELLS, bx) > 4 || far(i / CELLS, by) > 4 {
                (sum, two, n) = (sum + v[0] as f64, two + (v[0] as f64).powi(2), n + 1.0);
            }
        }
        let mean = sum / n;
        let clear = (v(bx, by) - mean) / (two / n - mean * mean).max(1e-12).sqrt();
        // a parabola through the peak and its neighbours
        let top =
            |a: f64, b: f64, c: f64| if a + c - 2.0 * b < -1e-12 { (0.5 * (a - c) / (a + c - 2.0 * b)).clamp(-0.5, 0.5) } else { 0.0 };
        let fine = [
            top(v(bx + CELLS - 1, by), v(bx, by), v(bx + 1, by)), //
            top(v(bx, by + CELLS - 1), v(bx, by), v(bx, by + 1)),
        ];
        let off = |b: usize| ((b + CELLS / 2) % CELLS) as f64 - (CELLS / 2) as f64;
        ([(off(bx) + fine[0]) / CELLS as f64 * self.wide[0], (off(by) + fine[1]) / CELLS as f64 * self.wide[1]], clear)
    }
}

/// where a point of picture `a` is in `b`, starting from a guess
fn point(a: &Views, b: &Views, p: P, guess: P) -> Option<P> {
    const R: i32 = 5;
    const N: usize = (2 * R as usize + 1) * (2 * R as usize + 1);
    let mut d = [guess[0] - p[0], guess[1] - p[1]];
    // a guess is right to about a third of the thing
    for level in (0..a.0.len().min(4)).rev() {
        let (a, b) = (&a.0[level], &b.0[level]);
        let k = 0.5f64.powi(level as i32);
        let (x, y) = ((p[0] * k) as f32, (p[1] * k) as f32);
        let mut was = [(0f32, 0f32, 0f32); N];
        let (mut xx, mut xy, mut yy) = (0f32, 0f32, 0f32);
        for (i, w) in was.iter_mut().enumerate() {
            let (dx, dy) = ((i as i32 % (2 * R + 1) - R) as f32, (i as i32 / (2 * R + 1) - R) as f32);
            let (px, py) = (x + dx, y + dy);
            let gx = (a.at(px + 1.0, py) - a.at(px - 1.0, py)) / 2.0;
            let gy = (a.at(px, py + 1.0) - a.at(px, py - 1.0)) / 2.0;
            *w = (a.at(px, py), gx, gy);
            (xx, xy, yy) = (xx + gx * gx, xy + gx * gy, yy + gy * gy);
        }
        let det = xx * yy - xy * xy;
        if det < 1e-3 * (xx + yy).powi(2) + 1.0 {
            continue; // on a smaller picture there may be nothing to hold on to
        }
        for _ in 0..12 {
            let (qx, qy) = (x + (d[0] * k) as f32, y + (d[1] * k) as f32);
            let mut now = [0f32; N];
            let mut mean = 0.0;
            for (i, v) in now.iter_mut().enumerate() {
                let (dx, dy) = ((i as i32 % (2 * R + 1) - R) as f32, (i as i32 / (2 * R + 1) - R) as f32);
                *v = b.at(qx + dx, qy + dy);
                mean += was[i].0 - *v;
            }
            // brighter or darker all over is light and not movement
            mean /= N as f32;
            let (mut ex, mut ey) = (0f32, 0f32);
            for (w, v) in was.iter().zip(&now) {
                let e = w.0 - v - mean;
                (ex, ey) = (ex + e * w.1, ey + e * w.2);
            }
            let (sx, sy) = ((yy * ex - xy * ey) / det, (xx * ey - xy * ex) / det);
            d = [d[0] + sx as f64 / k, d[1] + sy as f64 / k];
            if sx.hypot(sy) < 0.01 {
                break;
            }
        }
    }
    let to = [p[0] + d[0], p[1] + d[1]];
    let size = b.size();
    (to[0] > 0.0 && to[1] > 0.0 && to[0] < size[0] && to[1] < size[1]).then_some(to)
}

/// Places on the thing that can be told from their neighbours, spread over it.
fn good_points(pic: &Views, m: &Mat, flat: bool) -> Vec<P> {
    let across = if flat { 11 } else { 9 };
    let [w, h] = sides(m);
    let (g, k) = pic.level((w.max(h) / 100.0).max(1.0));
    let size = pic.size();
    let mut out = vec![];
    for i in 0..across * across {
        let cell = [(i % across) as f64, (i / across) as f64];
        let mut best = (0f32, [0.0; 2]);
        // three by three places in each cell
        for n in 0..9 {
            let u = [0, 1].map(|a| (cell[a] + ([n % 3, n / 3][a] as f64 + 0.5) / 3.0) / across as f64 - 0.5);
            if !flat && u[0].hypot(u[1]) > 0.47 {
                continue;
            }
            let p = at(m, u);
            if !(4.0..size[0] - 4.0).contains(&p[0]) || !(4.0..size[1] - 4.0).contains(&p[1]) {
                continue;
            }
            let (x, y) = ((p[0] * k) as f32, (p[1] * k) as f32);
            let (mut xx, mut xy, mut yy) = (0f32, 0f32, 0f32);
            for j in 0..25 {
                let (px, py) = (x + (j % 5) as f32 - 2.0, y + (j / 5) as f32 - 2.0);
                let (gx, gy) = (g.at(px + 1.0, py) - g.at(px - 1.0, py), g.at(px, py + 1.0) - g.at(px, py - 1.0));
                (xx, xy, yy) = (xx + gx * gx, xy + gx * gy, yy + gy * gy);
            }
            // the weaker of the two directions
            let weak = (xx + yy) / 2.0 - (((xx - yy) / 2.0).powi(2) + xy * xy).sqrt();
            if weak > best.0 {
                best = (weak, p);
            }
        }
        out.push(best);
    }
    let most = out.iter().map(|p| p.0).fold(0.0, f32::max);
    out.retain(|p| p.0 > (most * 0.01).max(30.0));
    out.into_iter().map(|p| p.1).collect()
}

/// How most of the points moved, and which part of them agrees. `ends` are the corners of what they lie on.
fn agreed(a: &[P], b: &[P], ends: [P; 4], flat: bool, near: f64) -> Option<(Mat, f64)> {
    let n = a.len();
    let need = if flat { 4 } else { 2 };
    if n < need * 2 {
        return None;
    }
    // always the same dice, so the same video gives the same answer
    let mut dice = 0x2545_F491u32;
    let mut roll = || {
        dice ^= dice << 13;
        dice ^= dice >> 17;
        dice ^= dice << 5;
        dice as usize % n
    };
    let fit = |a: &[P], b: &[P]| if flat { homography(a, b, |_| 1.0) } else { similar(a, b) };
    let off = |m: &Mat, i: usize| {
        let p = at(m, a[i]);
        (p[0] - b[i][0]).hypot(p[1] - b[i][1])
    };
    let mut best: (f64, Vec<usize>) = (0.0, vec![]);
    for _ in 0..if flat { 200 } else { 80 } {
        let some: Vec<usize> = (0..need).map(|_| roll()).collect();
        if (1..need).any(|i| some[..i].contains(&some[i])) {
            continue;
        }
        let pick = |of: &[P]| some.iter().map(|i| of[*i]).collect::<Vec<P>>();
        let Some(m) = fit(&pick(a), &pick(b)) else { continue };
        let score: f64 = (0..n).map(|i| (1.0 - (off(&m, i) / near).powi(2)).max(0.0)).sum();
        if score > best.0 {
            best = (score, (0..n).filter(|i| off(&m, *i) < near).collect());
        }
    }
    let mut keep = best.1;
    let mut m = None;
    for _ in 0..3 {
        if keep.len() < need {
            break;
        }
        let pick = |of: &[P]| keep.iter().map(|i| of[*i]).collect::<Vec<P>>();
        m = fit(&pick(a), &pick(b)).or(m);
        keep = m.map_or(vec![], |m| (0..n).filter(|i| off(&m, *i) < near).collect());
    }
    if flat && m.is_some() {
        // Where no point is left, because something covers it, it goes on as the rest of it, and not wherever the lines meet.
        let pick = |of: &[P]| keep.iter().map(|i| of[*i]).collect::<Vec<P>>();
        let (mut from, mut to) = (pick(a), pick(b));
        let (points, all) = (from.len(), similar(&from, &to)?);
        from.extend(ends);
        to.extend(ends.map(|p| at(&all, p)));
        m = homography(&from, &to, |i| if i < points { 1.0 } else { 0.02 * points as f64 });
    }
    m.map(|m| (m, keep.len() as f64 / n as f64))
}

/// How the thing went from `m` in picture `a` to picture `b`, by its points, and which part of them said so.
fn flowed(a: &Views, b: &Views, m: &Mat, guess: &Mat, flat: bool, open: &Parts) -> Option<(Mat, f64)> {
    let [w, h] = sides(m);
    let size = (w * h).sqrt();
    let back = undo(m)?;
    let mut points = good_points(a, m, flat);
    if flat {
        // those on a hand in front of a screen go with the hand
        let part = |v: f64| ((v + 0.5) * PARTS as f64).clamp(0.0, PARTS as f64 - 1.0) as usize;
        points.retain(|p| Some(at(&back, *p)).is_some_and(|[x, y]| open[part(y) * PARTS + part(x)]));
    }
    let all = points.len();
    let (mut from, mut to) = (vec![], vec![]);
    for p in points {
        let g = at(guess, at(&back, p));
        let Some(q) = point(a, b, p, g) else { continue };
        // back again, or it holds on to something else now
        let Some(r) = point(b, a, q, [q[0] - g[0] + p[0], q[1] - g[1] + p[1]]) else { continue };
        if (r[0] - p[0]).hypot(r[1] - p[1]) < (size * 0.01).clamp(0.5, 2.0) {
            from.push(p);
            to.push(q);
        }
    }
    let (step, part) = agreed(&from, &to, corners(m), flat, (size * 0.015).clamp(0.6, if flat { 0.6 } else { 3.0 }))?;
    Some((mul(&step, m), part * from.len() as f64 / all as f64))
}

/// where the thing is in a picture
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub m: Mat,
    /// 0 to 1. At 0 it was not found, and `m` is where it was last
    pub sure: f64,
}

/// pictures of it from before besides the first one
const KEYS: usize = 5;
/// So long it may look like nothing from before, then something else is there.
const WEAK: usize = 12;

pub struct Tracker {
    flat: bool,
    m: Mat,
    before: Views,
    filter: Filter,
    /// the first one is what a person said
    keys: Vec<Key>,
    /// how it moved last, in pixels
    way: P,
    /// pictures since it was last seen
    gone: usize,
    /// how large the box was at first, in pixels
    first: f64,
    /// how clear the filter usually finds it
    usual: f64,
    /// pictures it was hardly recognised for
    weak: usize,
    /// the key that fitted best last time
    fits: usize,
    /// which part of its points usually agrees where it went
    agree: f64,
    /// which parts of it were not covered in the last picture
    open: Parts,
    /// how alike it usually is
    alike: f64,
}

fn moved(m: &Mat, by: P) -> Mat {
    mul(&[[1.0, 0.0, by[0]], [0.0, 1.0, by[1]], [0.0, 0.0, 1.0]], m)
}
fn scaled(m: &Mat, k: f64) -> Mat {
    mul(m, &[[k, 0.0, 0.0], [0.0, k, 0.0], [0.0, 0.0, 1.0]])
}
fn between(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Tracker {
    /// `m` lays the box onto the thing in this picture. `flat`: it is a surface seen in perspective.
    pub fn new(pic: Views, m: Mat, flat: bool) -> Tracker {
        let [w, h] = sides(&m);
        let (filter, keys) = (Filter::new(&pic, &m), vec![Key::new(&pic, &m, flat)]);
        Tracker {
            flat,
            m,
            before: pic,
            filter,
            keys,
            way: [0.0; 2],
            gone: 0,
            first: (w * h).sqrt(),
            usual: 20.0,
            weak: 0,
            fits: 0,
            agree: 0.0,
            alike: 0.8,
            open: [true; PARTS * PARTS],
        }
    }

    /// could this be the thing at all
    fn sane(&self, m: &Mat, size: [f64; 2]) -> bool {
        let q = corners(m);
        let c = at(m, [0.0; 2]);
        let cross = |i: usize| {
            let (a, b, c) = (q[i], q[(i + 1) % 4], q[(i + 2) % 4]);
            (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
        };
        let [w, h] = sides(m);
        q.iter().flatten().all(|v| v.is_finite())
            && (0..4).all(|i| cross(i) > 0.0)
            && (self.first * 0.08..self.first * 12.0).contains(&(w * h).sqrt())
            && (w * h).sqrt() > 5.0
            // its middle is in the picture
            && (0.0..size[0]).contains(&c[0])
            && (0.0..size[1]).contains(&c[1])
    }

    /// Lay the pictures of before over it, starting at `m`: where it is by the one that fits best, how alike that one is, and which
    /// part of it does not fit.
    fn check(&mut self, pic: &Views, m: &Mat, from: usize) -> (Mat, f64, f64) {
        let mut best = (*m, 0.0, 1.0);
        let open = self.open;
        let size = |m: &Mat| sides(m).iter().product::<f64>().sqrt();
        // Nothing gets much larger or smaller from one picture to the next. On a tiny spot everything looks alike
        let most = if self.gone == 0 { 1.15 } else { 1.6 };
        // the first one never drifted, and the one that fitted last most likely fits again
        let last = self.fits.min(self.keys.len() - 1);
        let rest = (1..self.keys.len()).rev().filter(|i| *i != last);
        for i in [0, last].into_iter().take(1 + (last > 0) as usize).chain(rest) {
            let to = self.keys[i].lay(pic, m, self.flat, from, &open);
            if !self.sane(&to, pic.size()) || !(1.0 / most..most).contains(&(size(&to) / size(&self.m))) {
                continue;
            }
            let (like, bad, fits) = self.keys[i].like(pic, &to);
            if like > best.1 {
                best = (to, like, bad);
                self.open = fits;
                self.fits = i;
            }
            if like > (self.alike - 0.08).min(0.8) {
                break;
            }
        }
        best
    }

    /// The next picture, before or after the last one.
    pub fn step(&mut self, pic: Views) -> Seen {
        let seen = if self.gone == 0 { self.go_on(&pic) } else { self.search(&pic) };
        let out = match seen {
            Some((m, sure)) => {
                let (a, b) = (at(&self.m, [0.0; 2]), at(&m, [0.0; 2]));
                self.way = if self.gone > 0 { [0.0; 2] } else { [b[0] - a[0], b[1] - a[1]] };
                self.m = m;
                self.gone = 0;
                Seen { m, sure }
            }
            None => {
                self.gone += 1;
                Seen { m: self.m, sure: 0.0 }
            }
        };
        self.before = pic;
        out
    }

    fn go_on(&mut self, pic: &Views) -> Option<(Mat, f64)> {
        let [w, h] = sides(&self.m);
        let size = (w * h).sqrt();
        // where it was, or where it would be if it went on like that
        let mut rough = (self.m, 0.0);
        for from in [self.m, moved(&self.m, self.way)] {
            let (p, clear) = self.filter.find(pic, &from);
            if clear > rough.1 {
                let (to, c) = (at(&from, p), at(&from, [0.0; 2]));
                rough = (moved(&from, [to[0] - c[0], to[1] - c[1]]), clear);
            }
            if self.way[0].hypot(self.way[1]) < size * 0.1 {
                break;
            }
        }
        let (rough, clear) = rough;
        let flow = flowed(&self.before, pic, &self.m, &rough, self.flat, &self.open).filter(|f| self.sane(&f.0, pic.size()));
        let mut exact = match flow {
            Some((m, _)) => self.check(pic, &m, 1),
            None => (rough, 0.0, 1.0),
        };
        if flow.is_none_or(|f| f.1 < 0.5 || between(at(&f.0, [0.0; 2]), at(&rough, [0.0; 2])) > size * 0.15) {
            let other = self.check(pic, &rough, 0);
            exact = if other.1 > exact.1 { other } else { exact };
        }
        let (mut m, mut like, bad) = exact;
        if like < 0.5
            && let Some((by_points, part)) = flow
            && part > 0.35
        {
            // it looks different now, but its points know where they went
            m = by_points;
            like = like.max(self.keys.iter().map(|k| k.like(pic, &m).0).fold(0.0, f64::max));
        }
        if !self.flat {
            // A head that turns away looks a little like one that leans. The less it looks like before, the less that is believed.
            let lean = |m: &Mat| m[1][0].atan2(m[0][0]);
            let by = (lean(&m) - lean(&self.m) + TAU * 1.5).rem_euclid(TAU) - TAU / 2.0;
            let (s, c) = (-by * (1.0 - ((like - 0.45) / 0.35).clamp(0.0, 1.0))).sin_cos();
            let [x, y] = at(&m, [0.0; 2]);
            m = mul(&[[c, -s, x - c * x + s * y], [s, c, y - s * x - c * y], [0.0, 0.0, 1.0]], &m);
        }
        // A surface does not change by itself. When it looks other from further away, its points and the filter still know it
        let known = self.flat && clear > 0.4 * self.usual && flow.is_some_and(|f| f.1 > 0.85);
        self.weak = if like < 0.45 && !known { self.weak + 1 } else { 0 };
        if !self.sane(&m, pic.size()) || like < 0.2 || self.weak > WEAK || clear < 0.3 * self.usual && like < 0.45 {
            return None;
        }
        if like > 0.5 && bad < 0.35 {
            self.filter.learn(pic, &m, 0.03);
            self.usual += 0.05 * (clear.min(self.usual * 1.5) - self.usual);
        }
        // in a noisy picture it never is quite the same
        self.alike += (like - self.alike) * if like > self.alike { 0.3 } else { 0.02 };
        let good = (self.alike - 0.06).min(0.85);
        // What covers it slowly must not become a part of it. The points on that go another way, so fewer of them agree.
        let part = flow.map_or(0.0, |f| f.1);
        let covered = part < 0.8 * self.agree;
        self.agree += (part - self.agree) * if part > self.agree { 0.3 } else { 0.06 };
        if like < good && !covered && bad < if self.flat { 0.06 } else { 0.2 } {
            if self.keys.len() > KEYS {
                self.keys.remove(1);
            }
            self.keys.push(Key::new(pic, &m, self.flat));
        }
        Some((m, like))
    }

    /// It was gone: look around where it was last, further with every picture.
    fn search(&mut self, pic: &Views) -> Option<(Mat, f64)> {
        let [w, h] = sides(&self.m);
        let step = [w * 0.6, h * 0.6];
        let far = (1 + self.gone / 3).min(4) as i32;
        let mut best = (self.m, 0.0);
        for y in -far..=far {
            for x in -far..=far {
                let from = moved(&self.m, [x as f64 * step[0], y as f64 * step[1]]);
                let c = at(&from, [0.0; 2]);
                if !(0.0..pic.size()[0]).contains(&c[0]) || !(0.0..pic.size()[1]).contains(&c[1]) {
                    continue;
                }
                let (p, clear) = self.filter.find(pic, &from);
                if clear > best.1 {
                    let to = at(&from, p);
                    best = (moved(&from, [to[0] - c[0], to[1] - c[1]]), clear);
                }
            }
        }
        if best.1 < 6.0 {
            return None;
        }
        self.open = [true; PARTS * PARTS];
        let sizes = [1.0, 0.85, 1.18].map(|k| self.check(pic, &scaled(&best.0, k), 0));
        let (m, like, bad) = sizes.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        self.weak = 0;
        // a wall has many places that look alike, and does not change as a face does
        let (enough, most) = if self.flat { (0.75, 0.25) } else { (0.6, 0.4) };
        (like > enough && bad < most && self.sane(&m, pic.size())).then_some((m, like))
    }
}
