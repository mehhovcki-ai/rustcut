//! Finds people in a video: Robust Video Matting by Lin, Yang, Saleemi and Sengupta (GPL-3.0), the small one with MobileNetV3.
//! It looks at one picture after the other and remembers what it saw, so the edges hold still.
//!
//! Only the sums are here, no library is needed for them: folds with small kernels, and a few functions between. The weights
//! come from the file its authors publish. Numbers lie as rows of places, all channels of a place side by side.
use crate::lock::Mutex;
use crate::model::unhalf;
use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Arc, Barrier};

/// so many channels are worked out at once, two registers of most processors
const LANE: usize = 16;

/// a picture with any number of channels
#[derive(Default)]
struct Map {
    w: usize,
    h: usize,
    c: usize,
    d: Vec<f32>,
}

/// Large pieces of memory are used again, the system would have to clear them each time.
static SPARE: Mutex<Vec<Vec<f32>>> = Mutex::new(vec![]);

impl Map {
    fn new(w: usize, h: usize, c: usize) -> Map {
        let len = w * h * c;
        let mut spare = SPARE.lock().unwrap();
        let fits = (0..spare.len()).filter(|i| spare[*i].capacity() >= len).min_by_key(|i| spare[*i].capacity());
        let mut d = fits.map(|i| spare.swap_remove(i)).unwrap_or_default();
        drop(spare);
        d.resize(len, 0.0);
        Map { w, h, c, d }
    }
}
impl Drop for Map {
    fn drop(&mut self) {
        let mut spare = SPARE.lock().unwrap();
        if spare.len() < 32 && !self.d.is_empty() {
            spare.push(std::mem::take(&mut self.d));
        }
    }
}

/// Threads that stay: a picture has a hundred steps, starting some for each would take longer than the sums.
struct Crew {
    /// what to do, a line where all begin, one where all have ended, and what went wrong on the way
    job: Arc<(Mutex<Option<Job>>, Barrier, Barrier, Mutex<Option<Box<dyn Any + Send>>>)>,
    one: Mutex<()>,
    n: usize,
    /// The processor can multiply eight numbers and add them in one go. Those from before 2013 go a slower way.
    quick: bool,
}
#[derive(Clone, Copy)]
struct Job(&'static (dyn Fn() + Sync));

impl Crew {
    fn new(n: usize) -> Crew {
        let job = Arc::new((Mutex::new(None::<Job>), Barrier::new(n), Barrier::new(n), Mutex::new(None)));
        for _ in 1..n {
            let job = job.clone();
            std::thread::spawn(move || {
                loop {
                    job.1.wait();
                    let Some(work) = *job.0.lock().unwrap() else { return };
                    let wrong = catch_unwind(AssertUnwindSafe(work.0)).err();
                    if wrong.is_some() {
                        *job.3.lock().unwrap() = wrong;
                    }
                    job.2.wait();
                }
            });
        }
        #[cfg(target_arch = "x86_64")]
        let quick = is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma");
        #[cfg(not(target_arch = "x86_64"))]
        let quick = cfg!(target_arch = "aarch64");
        // to see how an old processor does
        #[cfg(test)]
        let quick = quick && std::env::var_os("SLOW").is_none();
        Crew { job, one: Mutex::new(()), n, quick }
    }
    /// Everybody does `work`, over when all are done. A panic of anybody comes out here, once nobody works any more.
    fn all(&self, work: &(dyn Fn() + Sync)) {
        let _one = self.one.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: the threads use it only between the two barriers. We do not get out of here, not even by a panic, before
        // all of them have passed the second one, and until then what `work` borrows is there.
        let long = unsafe { std::mem::transmute::<&(dyn Fn() + Sync), &'static (dyn Fn() + Sync)>(work) };
        *self.job.0.lock().unwrap() = Some(Job(long));
        self.job.1.wait();
        let mine = catch_unwind(AssertUnwindSafe(work)).err();
        self.job.2.wait();
        let theirs = self.job.3.lock().unwrap().take();
        if let Some(wrong) = mine.or(theirs) {
            resume_unwind(wrong);
        }
    }
    /// `work` for every row of `to`, each done by whoever is free.
    fn rows(&self, to: &mut Map, work: impl Fn(usize, &mut [f32]) + Sync) {
        let (h, row) = (to.h, to.w * to.c);
        // a few rows at a time, or they would only wait for each other
        let some = (h / (self.n * 4)).max(1);
        let left = Mutex::new(to.d.chunks_mut(row * some).enumerate());
        self.all(&|| {
            loop {
                let next = left.lock().unwrap().next();
                let Some((i, rows)) = next else { return };
                rows.chunks_mut(row).enumerate().for_each(|(k, r)| work(i * some + k, r));
            }
        });
    }
}
impl Drop for Crew {
    fn drop(&mut self) {
        *self.job.0.lock().unwrap() = None;
        self.job.1.wait();
    }
}

/// what comes after a fold
#[derive(Clone, Copy, PartialEq)]
enum Then {
    Nothing,
    Relu,
    HardSwish,
    Sigmoid,
    HardSigmoid,
    Tanh,
}
impl Then {
    #[inline(always)]
    fn of(self, v: &mut [f32]) {
        match self {
            Then::Nothing => {}
            Then::Relu => v.iter_mut().for_each(|v| *v = v.max(0.0)),
            Then::HardSwish => v.iter_mut().for_each(|v| *v *= (*v / 6.0 + 0.5).clamp(0.0, 1.0)),
            Then::HardSigmoid => v.iter_mut().for_each(|v| *v = (*v / 6.0 + 0.5).clamp(0.0, 1.0)),
            Then::Sigmoid => v.iter_mut().for_each(|v| *v = sigmoid(*v)),
            Then::Tanh => v.iter_mut().for_each(|v| *v = 2.0 * sigmoid(2.0 * *v) - 1.0),
        }
    }
}
/// The one of the system takes one number at a time, that was a tenth of all the work. Off by less than a millionth.
#[inline(always)]
fn sigmoid(v: f32) -> f32 {
    // 2 to the power of a whole number is only its exponent, the rest is between -0.5 and 0.5
    let x = (-v * std::f32::consts::LOG2_E).clamp(-126.0, 126.0);
    let whole = (x + 126.5) as i32 - 126;
    let r = (x - whole as f32) * std::f32::consts::LN_2;
    let e = 1.0 + r * (1.0 + r * (0.5 + r * (1.0 / 6.0 + r * (1.0 / 24.0 + r * (1.0 / 120.0 + r / 720.0)))));
    1.0 / (1.0 + e * f32::from_bits(((whole + 127) << 23) as u32))
}

struct Fold {
    out: usize,
    from: usize,
    k: usize,
    /// every channel for itself
    alone: bool,
    /// for `LANE` channels of the result at a time: rows, columns, channels of the source
    weights: Vec<f32>,
    bias: Vec<f32>,
}

impl Fold {
    fn new([out, from, k, _]: [usize; 4], w: &[f32], bias: &[f32]) -> Fold {
        let alone = from == 1 && out > 1;
        let lanes = out.next_multiple_of(LANE);
        let mut weights = vec![0.0; if alone { k * k * lanes } else { lanes * from * k * k }];
        for (i, v) in w.iter().enumerate() {
            let (o, c, at) = (i / (from * k * k), i / (k * k) % from, i % (k * k));
            let to = if alone { at * lanes + o } else { (o / LANE * k * k * from + at * from + c) * LANE + o % LANE };
            weights[to] = *v;
        }
        let mut bias = bias.to_vec();
        bias.resize(lanes, 0.0);
        Fold { out, from: if alone { out } else { from }, k, alone, weights, bias }
    }

    fn run(&self, crew: &Crew, x: &Map, step: usize, wide: usize, then: Then) -> Map {
        assert_eq!(x.c, self.from);
        let mut to = Map::new(x.w.div_ceil(step), x.h.div_ceil(step), self.out);
        crew.rows(&mut to, |y, row| {
            #[cfg(target_arch = "x86_64")]
            if crew.quick {
                // SAFETY: the crew has asked for both
                return unsafe { self.row_avx2(x, y, step, wide, then, row) };
            }
            #[cfg(target_arch = "aarch64")]
            if crew.quick {
                return self.row::<true>(x, y, step, wide, then, row);
            }
            self.row::<false>(x, y, step, wide, then, row)
        });
        to
    }
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    fn row_avx2(&self, x: &Map, y: usize, step: usize, wide: usize, then: Then, row: &mut [f32]) {
        self.row::<true>(x, y, step, wide, then, row)
    }

    /// One row of the result. `FMA` for processors that multiply and add in one go.
    #[inline(always)]
    fn row<const FMA: bool>(&self, x: &Map, y: usize, step: usize, wide: usize, then: Then, row: &mut [f32]) {
        let (w, reach) = (row.len() / self.out, self.k / 2 * wide);
        // what lies outside of the picture is 0, so it is left out
        let inside = |at: usize, size: usize| {
            let from = reach.saturating_sub(at).div_ceil(wide);
            from..self.k.min((size + reach - at).div_ceil(wide))
        };
        let ys = inside(y * step, x.h);
        let at = |px: usize, ky: usize, kx: usize| ((y * step + ky * wide - reach) * x.w + px * step + kx * wide - reach) * self.from;
        if self.alone {
            row.chunks_exact_mut(self.out).for_each(|p| p.copy_from_slice(&self.bias[..self.out]));
            for ky in ys {
                for kx in 0..self.k {
                    let k = &self.weights[(ky * self.k + kx) * self.bias.len()..][..self.out];
                    let from = (reach.saturating_sub(kx * wide)).div_ceil(step);
                    let to = w.min((x.w + reach).saturating_sub(kx * wide).div_ceil(step));
                    let places = x.d[at(from, ky, kx)..].chunks(self.out * step);
                    for (p, v) in row[from * self.out..to * self.out].chunks_exact_mut(self.out).zip(places) {
                        p.iter_mut().zip(v).zip(k).for_each(|((p, v), k)| *p = add::<FMA>(*v, *k, *p));
                    }
                }
            }
            return then.of(row);
        }
        // here all columns are inside
        let calm = reach.div_ceil(step)..((x.w - 1).saturating_sub(reach) / step + 1).min(w);
        let mut px = 0;
        while px < w {
            let many = if calm.contains(&px) && px + 4 <= calm.end { 4 } else { 1 };
            let xs = if many > 1 { 0..self.k } else { inside(px * step, x.w) };
            for lane in 0..self.out.div_ceil(LANE) {
                let mut sums = [[0f32; LANE]; 4];
                for s in &mut sums {
                    s.copy_from_slice(&self.bias[lane * LANE..][..LANE]);
                }
                for ky in ys.clone() {
                    for kx in xs.clone() {
                        let k = &self.weights[(lane * self.k * self.k + ky * self.k + kx) * self.from * LANE..][..self.from * LANE];
                        if many == 4 {
                            let v = std::array::from_fn::<_, 4, _>(|p| &x.d[at(px + p, ky, kx)..][..self.from]);
                            mix::<FMA, 4>(v, k, &mut sums);
                        } else {
                            let one = sums.first_chunk_mut().unwrap();
                            mix::<FMA, 1>([&x.d[at(px, ky, kx)..][..self.from]], k, one);
                        }
                    }
                }
                let n = LANE.min(self.out - lane * LANE);
                for (p, s) in sums.iter_mut().enumerate().take(many) {
                    then.of(s);
                    row[(px + p) * self.out + lane * LANE..][..n].copy_from_slice(&s[..n]);
                }
            }
            px += many;
        }
    }
}

#[inline(always)]
fn add<const FMA: bool>(a: f32, b: f32, c: f32) -> f32 {
    if FMA { a.mul_add(b, c) } else { a * b + c }
}
/// one place of the kernel, for `P` places of the picture side by side
#[inline(always)]
fn mix<const FMA: bool, const P: usize>(v: [&[f32]; P], k: &[f32], sums: &mut [[f32; LANE]; P]) {
    let mut s = *sums;
    for (c, k) in k.as_chunks::<LANE>().0.iter().enumerate() {
        for p in 0..P {
            let v = v[p][c];
            for i in 0..LANE {
                s[p][i] = add::<FMA>(v, k[i], s[p][i]);
            }
        }
    }
    *sums = s;
}

/// one after the other in the file
struct Parts<'a>(&'a [u8]);
enum Part<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}
/// The file is an ONNX one, those are written as Protocol Buffers: a number for the field and its kind, then what is in it.
impl<'a> Iterator for Parts<'a> {
    type Item = (u64, Part<'a>);
    fn next(&mut self) -> Option<Self::Item> {
        let tag = self.number()?;
        let part = match tag & 7 {
            0 => Part::Number(self.number()?),
            2 => {
                let n = self.number()? as usize;
                let (a, b) = self.0.split_at_checked(n)?;
                self.0 = b;
                Part::Bytes(a)
            }
            kind => {
                self.0 = self.0.get(if kind == 1 { 8 } else { 4 }..)?;
                Part::Number(0)
            }
        };
        Some((tag >> 3, part))
    }
}
impl Parts<'_> {
    fn number(&mut self) -> Option<u64> {
        let mut n = 0;
        for i in 0..10 {
            let (b, rest) = self.0.split_first()?;
            self.0 = rest;
            n |= ((b & 127) as u64) << (7 * i);
            if b & 128 == 0 {
                return Some(n);
            }
        }
        None
    }
}

/// All folds of the file in the order they are used.
fn folds(file: &[u8]) -> Option<Vec<Fold>> {
    let bytes = |p: Part| if let Part::Bytes(b) = p { b.to_vec() } else { vec![] };
    let graph = Parts(file).find_map(|(n, p)| (n == 7).then(|| bytes(p)))?;
    let mut tables = std::collections::HashMap::new();
    for (_, p) in Parts(&graph).filter(|p| p.0 == 5) {
        let (mut dims, mut name, mut data) = (vec![], vec![], vec![]);
        for (n, p) in Parts(&bytes(p)) {
            match (n, p) {
                (1, Part::Number(d)) => dims.push(d as usize),
                (1, Part::Bytes(b)) => {
                    let mut b = Parts(b);
                    dims.extend(std::iter::from_fn(|| b.number()).map(|d| d as usize));
                }
                (8, p) => name = bytes(p),
                (9, Part::Bytes(b)) => data = b.as_chunks().0.iter().map(|b| unhalf(u16::from_le_bytes(*b))).collect::<Vec<f32>>(),
                _ => {}
            }
        }
        tables.insert(name, (dims, data));
    }
    let mut all = vec![];
    for (_, p) in Parts(&graph).filter(|p| p.0 == 1) {
        let node = bytes(p);
        if !Parts(&node).any(|(n, p)| n == 4 && bytes(p) == b"Conv") {
            continue;
        }
        let of: Vec<_> = Parts(&node).filter(|p| p.0 == 1).map(|(_, p)| tables.get(&bytes(p))).collect();
        let (dims, w) = (*of.get(1)?)?;
        let dims: [usize; 4] = dims[..].try_into().ok()?;
        if w.len() != dims.iter().product::<usize>() || dims[2] != dims[3] {
            return None;
        }
        all.push(Fold::new(dims, w, of.get(2).copied().flatten().map_or(&[], |b| &b.1)));
    }
    (all.len() == FOLDS).then_some(all)
}
const FOLDS: usize = 85;

/// The blocks of MobileNetV3: is there a look at the whole picture in it, hard swish instead of relu, step, how far apart the
/// kernel looks
const BLOCKS: [(bool, bool, usize, usize); 15] = [
    (false, false, 1, 1),
    (false, false, 2, 1),
    (false, false, 1, 1),
    (true, false, 2, 1),
    (true, false, 1, 1),
    (true, false, 1, 1),
    (false, true, 2, 1),
    (false, true, 1, 1),
    (false, true, 1, 1),
    (false, true, 1, 1),
    (true, true, 1, 1),
    (true, true, 1, 1),
    (true, true, 1, 2),
    (true, true, 1, 2),
    (true, true, 1, 2),
];

pub struct Net {
    crew: Crew,
    folds: Vec<Fold>,
    /// what it remembers of the pictures before, at four sizes, the smallest first
    seen: [Map; 4],
}

/// the folds one after the other
struct Walk<'a>(&'a Crew, std::slice::Iter<'a, Fold>);
impl Walk<'_> {
    fn go(&mut self, x: &Map, then: Then) -> Map {
        self.step(x, 1, 1, then)
    }
    fn step(&mut self, x: &Map, step: usize, wide: usize, then: Then) -> Map {
        self.1.next().unwrap().run(self.0, x, step, wide, then)
    }
    /// how it all is on average
    fn mean(&self, x: &Map) -> Map {
        let mut to = Map::new(1, 1, x.c);
        to.d.fill(0.0);
        let sum = Mutex::new(&mut to);
        let rows = Mutex::new(x.d.chunks((x.w * x.c * 8).max(1)));
        self.0.all(&|| {
            let mut mine = vec![0f32; x.c];
            loop {
                let next = rows.lock().unwrap().next();
                let Some(part) = next else { break };
                part.chunks_exact(x.c).for_each(|p| mine.iter_mut().zip(p).for_each(|(m, p)| *m += p));
            }
            sum.lock().unwrap().d.iter_mut().zip(mine).for_each(|(s, m)| *s += m);
        });
        to.d.iter_mut().for_each(|v| *v /= (x.w * x.h) as f32);
        to
    }
    /// every channel as strong as `by` says
    fn scale(&self, x: &mut Map, by: &Map) {
        self.0.rows(x, |_, row| row.chunks_exact_mut(by.c).for_each(|p| p.iter_mut().zip(&by.d).for_each(|(p, b)| *p *= b)));
    }
    /// a value for each place of the result out of those of the sources
    fn zip<const N: usize>(&self, from: [&Map; N], f: impl Fn([f32; N]) -> f32 + Sync) -> Map {
        let a = from[0];
        let mut to = Map::new(a.w, a.h, a.c);
        let n = a.w * a.c;
        self.0.rows(&mut to, |y, row| {
            let from = from.map(|m| &m.d[y * n..][..n]);
            for (i, v) in row.iter_mut().enumerate() {
                *v = f(from.map(|m| m[i]));
            }
        });
        to
    }
    /// channels side by side, only some of each
    fn join<const N: usize>(&self, of: [(&Map, std::ops::Range<usize>); N]) -> Map {
        let a = of[0].0;
        let c = of.iter().map(|o| o.1.len()).sum();
        let mut to = Map::new(a.w, a.h, c);
        self.0.rows(&mut to, |y, row| {
            let mut from = 0;
            for (m, some) in &of {
                let source = m.d[y * m.w * m.c..][..m.w * m.c].chunks_exact(m.c);
                for (p, s) in row.chunks_exact_mut(c).zip(source) {
                    // so few numbers that asking the system to copy them takes longer
                    p[from..].iter_mut().zip(&s[some.clone()]).for_each(|(p, s)| *p = *s);
                }
                from += some.len();
            }
        });
        to
    }
    /// half as large
    fn less(&self, x: &Map) -> Map {
        let mut to = Map::new(x.w / 2, x.h / 2, x.c);
        self.0.rows(&mut to, |y, row| {
            let at = |px: usize, c: usize, dx: usize, dy: usize| x.d[((y * 2 + dy) * x.w + px * 2 + dx) * x.c + c];
            for (i, v) in row.iter_mut().enumerate() {
                let (px, c) = (i / x.c, i % x.c);
                *v = (at(px, c, 0, 0) + at(px, c, 1, 0) + at(px, c, 0, 1) + at(px, c, 1, 1)) / 4.0;
            }
        });
        to
    }
    /// twice as large, smooth between
    fn more(&self, x: &Map) -> Map {
        let mut to = Map::new(x.w * 2, x.h * 2, x.c);
        self.0.rows(&mut to, |y, row| {
            let near = |i: usize, size: usize| {
                let other = if i.is_multiple_of(2) { (i / 2).saturating_sub(1) } else { (i / 2 + 1).min(size - 1) };
                (i / 2, other)
            };
            let line = |y: usize| &x.d[y * x.w * x.c..][..x.w * x.c];
            let (a, b) = near(y, x.h);
            let (a, b) = (line(a), line(b));
            for (px, to) in row.chunks_exact_mut(x.c).enumerate() {
                let (l, r) = near(px, x.w);
                let of = |m: usize| (&a[m * x.c..][..x.c], &b[m * x.c..][..x.c]);
                let ((la, lb), (ra, rb)) = (of(l), of(r));
                for c in 0..x.c {
                    to[c] = (la[c] * 3.0 + lb[c]) * 0.1875 + (ra[c] * 3.0 + rb[c]) * 0.0625;
                }
            }
        });
        to
    }
    /// The second half of the channels meets what was seen there before.
    fn remember(&mut self, x: &Map, seen: &mut Map) -> Map {
        let n = x.c / 2;
        if (seen.w, seen.h) != (x.w, x.h) {
            *seen = Map::new(x.w, x.h, n);
            seen.d.fill(0.0);
        }
        let gates = self.go(&self.join([(x, n..x.c), (seen, 0..n)]), Then::Sigmoid);
        let old = self.zip([seen, &self.join([(&gates, 0..n)])], |[h, r]| h * r);
        let new = self.go(&self.join([(x, n..x.c), (&old, 0..n)]), Then::Tanh);
        *seen = self.zip([seen, &self.join([(&gates, n..n * 2)]), &new], |[h, z, c]| (1.0 - z) * h + z * c);
        self.join([(x, 0..n), (seen, 0..n)])
    }
}

impl Net {
    pub fn new(file: &[u8], threads: usize) -> Option<Net> {
        Some(Net { crew: Crew::new(threads.max(1)), folds: folds(file)?, seen: Default::default() })
    }
    /// as on a processor from before 2013
    #[cfg(test)]
    pub fn slowly(&mut self) {
        self.crew.quick = false;
    }
    /// what comes now has nothing to do with what was before
    pub fn forget(&mut self) {
        self.seen = Default::default();
    }

    /// The next picture, red, green and blue. Both sides have to be multiples of 16.
    /// Gives a line for each place: how opaque a pixel there is by how bright it is, as what it grows by and where it begins.
    /// So the matte of a larger picture gets the edges and hairs of that one (`People`).
    pub fn look(&mut self, w: usize, h: usize, rgb: &[u8]) -> Vec<[f32; 2]> {
        assert!(w.is_multiple_of(16) && h.is_multiple_of(16) && rgb.len() == w * h * 3);
        let mut go = Walk(&self.crew, self.folds.iter());
        let mut src = Map::new(w, h, 3);
        src.d.iter_mut().zip(rgb).for_each(|(d, v)| *d = *v as f32 / 255.0);
        let mut x = Map::new(w, h, 3);
        for (x, s) in x.d.as_chunks_mut::<3>().0.iter_mut().zip(src.d.as_chunks::<3>().0) {
            *x = [(s[0] - 0.485) / 0.229, (s[1] - 0.456) / 0.224, (s[2] - 0.406) / 0.225];
        }

        x = go.step(&x, 2, 1, Then::HardSwish);
        let mut kept = vec![];
        for (i, (whole, swish, step, wide)) in BLOCKS.into_iter().enumerate() {
            let then = if swish { Then::HardSwish } else { Then::Relu };
            let grown = if i > 0 { go.go(&x, then) } else { go.join([(&x, 0..x.c)]) };
            let mut y = go.step(&grown, step, wide, then);
            if whole {
                let few = go.go(&go.mean(&y), Then::Relu);
                let by = go.go(&few, Then::HardSigmoid);
                go.scale(&mut y, &by);
            }
            y = go.go(&y, Then::Nothing);
            if step == 1 && y.c == x.c {
                y = go.zip([&x, &y], |[a, b]| a + b);
            }
            x = y;
            if [0, 2, 5].contains(&i) {
                kept.push(go.join([(&x, 0..x.c)]));
            }
        }
        x = go.go(&x, Then::HardSwish);
        let whole = go.mean(&x);
        x = go.go(&x, Then::Relu);
        let by = go.go(&whole, Then::Sigmoid);
        go.scale(&mut x, &by);

        // and back to the full size, each time with what was there on the way down
        let two = go.less(&src);
        let four = go.less(&two);
        let small = [go.less(&four), four, two];
        x = go.remember(&x, &mut self.seen[0]);
        for (i, small) in small.iter().enumerate() {
            let (up, old) = (go.more(&x), &kept[2 - i]);
            x = go.go(&go.join([(&up, 0..up.c), (old, 0..old.c), (small, 0..3)]), Then::Relu);
            x = go.remember(&x, &mut self.seen[i + 1]);
        }
        let up = go.more(&x);
        x = go.go(&go.join([(&up, 0..up.c), (&src, 0..3)]), Then::Relu);
        let hid = go.go(&x, Then::Relu);
        let y = go.go(&hid, Then::Nothing);

        // how colour and matte go together around each place: a guided filter that has learned
        let mut grey = Map::new(w, h, 4);
        for (g, s) in grey.d.as_chunks_mut::<4>().0.iter_mut().zip(src.d.as_chunks::<3>().0) {
            *g = [s[0], s[1], s[2], (s[0] + s[1] + s[2]) / 3.0];
        }
        let (mx, my) = (go.go(&grey, Then::Nothing), go.go(&y, Then::Nothing));
        let xy = go.go(&go.zip([&grey, &y], |[a, b]| a * b), Then::Nothing);
        let xx = go.go(&go.zip([&grey, &grey], |[a, b]| a * b), Then::Nothing);
        let cov = go.zip([&xy, &mx, &my], |[v, a, b]| v - a * b);
        let var = go.zip([&xx, &mx], |[v, a]| v - a * a);
        x = go.go(&go.join([(&cov, 0..4), (&var, 0..4), (&hid, 0..hid.c)]), Then::Relu);
        x = go.go(&x, Then::Relu);
        let a = go.go(&x, Then::Nothing);
        let of = |i: usize| [a.d[i], my.d[i] - a.d[i] * mx.d[i]];
        (0..w * h).map(|i| of(i * 4 + 3)).collect()
    }
}

#[test]
fn a_panic_waits_for_the_others() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let crew = Crew::new(4);
    for caller in [true, false] {
        let me = std::thread::current().id();
        let (begun, ended) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let r = catch_unwind(AssertUnwindSafe(|| {
            crew.all(&|| {
                begun.fetch_add(1, SeqCst);
                if (std::thread::current().id() == me) == caller {
                    panic!("on purpose");
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
                ended.fetch_add(1, SeqCst);
            })
        }));
        assert!(r.is_err());
        assert_eq!((begun.load(SeqCst), ended.load(SeqCst)), (4, if caller { 3 } else { 1 }), "somebody was still at it");
    }
    let sum = AtomicUsize::new(0);
    crew.all(&|| _ = sum.fetch_add(1, SeqCst));
    assert_eq!(sum.load(SeqCst), 4);
}
