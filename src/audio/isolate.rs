//! A voice out of everything else. This is RNNoise 0.1 by Jean-Marc Valin (Mozilla, Xiph.Org) written anew: a small
//! network that has learned from many voices and noises how much voice there is in each of 22 bands, 100 times a second.
//! Its weights are in assets/rnnoise.bin (tools/rnnoise.sh), the licence is in assets/RNNoise-LICENSE.txt.
//! J.-M. Valin, "A Hybrid DSP/Deep Learning Approach to Real-Time Full-Band Speech Enhancement", 2018.
use crate::audio::*;
use crate::model::*;
use std::collections::VecDeque;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::LazyLock;

/// 10 ms, a piece is two of them
const FRAME: usize = 480;
const PIECE: usize = 2 * FRAME;
/// the beat of the vocal cords is looked for between these, in samples
const SHORTEST: usize = 60;
const LONGEST: usize = 768;
/// what has to be remembered of the sound
const PAST: usize = LONGEST + PIECE;

const BANDS: usize = 22;
/// where bands have their middle, in bins of 50 Hz: finer below, like the ear
const MIDDLES: [usize; BANDS] = [0, 4, 8, 12, 16, 20, 24, 28, 32, 40, 48, 56, 64, 80, 96, 112, 136, 160, 192, 240, 312, 400];
type Bands = [f32; BANDS];

/// the sum over each band, every bin goes to the two bands it lies between
fn bands(f: impl Fn(usize) -> f32) -> Bands {
    let mut out = [0.0; BANDS];
    for (i, w) in MIDDLES.windows(2).enumerate() {
        for k in w[0]..w[1] {
            let (x, v) = ((k - w[0]) as f32 / (w[1] - w[0]) as f32, f(k));
            out[i] += (1.0 - x) * v;
            out[i + 1] += x * v;
        }
    }
    out[0] *= 2.0;
    out[BANDS - 1] *= 2.0;
    out
}
/// a value for every bin out of one for every band
fn bins(b: &Bands) -> Vec<f32> {
    let mut out = vec![b[BANDS - 1]; FRAME + 1];
    for (i, w) in MIDDLES.windows(2).enumerate() {
        for k in w[0]..w[1] {
            let x = (k - w[0]) as f32 / (w[1] - w[0]) as f32;
            out[k] = b[i] * (1.0 - x) + b[i + 1] * x;
        }
    }
    out
}
/// the slow part of a curve first, seen as waves
fn cosines(b: &Bands) -> Bands {
    static WAVES: LazyLock<[Bands; BANDS]> = LazyLock::new(|| {
        std::array::from_fn(|i| {
            let k = (if i == 0 { 1.0 } else { 2.0 } / BANDS as f32).sqrt();
            std::array::from_fn(|j| k * ((j as f32 + 0.5) * i as f32 * PI / BANDS as f32).cos())
        })
    });
    WAVES.each_ref().map(|w| dot(w, b))
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    // in eight sums, so that the processor adds eight at a time
    let mut sums = [0f32; 8];
    for (a, b) in a.chunks_exact(8).zip(b.chunks_exact(8)) {
        (0..8).for_each(|i| sums[i] += a[i] * b[i]);
    }
    let rest = a.len() / 8 * 8;
    sums.iter().sum::<f32>() + a[rest..].iter().zip(&b[rest..]).map(|(a, b)| a * b).sum::<f32>()
}

// the network

/// weights of a layer: for each input one per cell, and one more per cell that is always there
struct Layer {
    from: Vec<f32>,
    /// what the cells had before, only for those that remember
    own: Vec<f32>,
    always: Vec<f32>,
}

/// three layers that remember between two that do not, and one that says whether somebody speaks, which nobody asks
struct Net {
    first: Layer,
    voice: Layer,
    noise: Layer,
    gains: Layer,
    last: Layer,
}

static NET: LazyLock<Net> = LazyLock::new(|| {
    let mut all = include_bytes!("../../assets/rnnoise.bin").iter().map(|b| *b as i8 as f32 / 256.0);
    let mut layer = |inputs: usize, cells: usize, gates: usize| {
        let mut take = |n: usize| all.by_ref().take(n).collect();
        let own = if gates == 3 { cells * cells * 3 } else { 0 };
        Layer { from: take(inputs * cells * gates), own: take(own), always: take(cells * gates) }
    };
    Net { first: layer(42, 24, 1), voice: layer(24, 24, 3), noise: layer(90, 48, 3), gains: layer(114, 96, 3), last: layer(96, 22, 1) }
});

/// add up what comes in, each times its weights
fn feed(sums: &mut [f32], weights: &[f32], stride: usize, input: impl Iterator<Item = f32>) {
    for (w, x) in weights.chunks_exact(stride).zip(input) {
        sums.iter_mut().zip(w).for_each(|(s, w)| *s += w * x);
    }
}
fn sigmoid(x: f32) -> f32 {
    0.5 + 0.5 * (0.5 * x).tanh()
}

impl Layer {
    fn plain(&self, input: &[f32], f: fn(f32) -> f32) -> Vec<f32> {
        let mut out = self.always.clone();
        feed(&mut out, &self.from, self.always.len(), input.iter().copied());
        out.iter_mut().for_each(|v| *v = f(*v));
        out
    }
    /// one gate says how much of the old is kept, one how much of it is looked at
    fn remember(&self, cells: &mut [f32], input: &[f32]) {
        let n = cells.len();
        let mut sums = self.always.clone();
        feed(&mut sums, &self.from, 3 * n, input.iter().copied());
        let (gates, new) = sums.split_at_mut(2 * n);
        feed(gates, &self.own, 3 * n, cells.iter().copied());
        gates.iter_mut().for_each(|v| *v = sigmoid(*v));
        let (keep, look) = gates.split_at(n);
        for (w, (c, l)) in self.own.chunks_exact(3 * n).zip(cells.iter().zip(look)) {
            new.iter_mut().zip(&w[2 * n..]).for_each(|(s, w)| *s += w * c * l);
        }
        for ((c, k), new) in cells.iter_mut().zip(keep).zip(new) {
            *c = k * *c + (1.0 - k) * new.max(0.0);
        }
    }
}

struct Mind {
    voice: [f32; 24],
    noise: [f32; 48],
    gains: [f32; 96],
}

impl Mind {
    /// how much of every band is voice, out of 42 numbers about this moment
    fn think(&mut self, about: &[f32]) -> Bands {
        let first = NET.first.plain(about, f32::tanh);
        NET.voice.remember(&mut self.voice, &first);
        NET.noise.remember(&mut self.noise, &[&first, &self.voice[..], about].concat());
        NET.gains.remember(&mut self.gains, &[&self.voice[..], &self.noise, about].concat());
        NET.last.plain(&self.gains, sigmoid).try_into().unwrap()
    }
}

// the beat of the vocal cords

/// half the sample rate, and flat, so that only the beat stands out
fn flat(x: &[f32]) -> Vec<f32> {
    let at = |i: usize| if i == 0 { 0.0 } else { x[i - 1] };
    let half: Vec<f32> = (0..x.len() / 2).map(|i| 0.25 * (at(2 * i) + x[2 * i + 1]) + 0.5 * x[2 * i]).collect();
    let mut like: [f32; 5] = std::array::from_fn(|k| dot(&half[k..], &half[..half.len() - k]) * (1.0 - (0.008 * k as f32).powi(2)));
    like[0] *= 1.0001;
    // weights that foretell a sample from the four before it
    let (mut w, mut left) = ([0f32; 4], like[0]);
    for i in 0..4 {
        if left <= 0.001 * like[0] {
            break;
        }
        let r = -((0..i).map(|j| w[j] * like[i - j]).sum::<f32>() + like[i + 1]) / left;
        let old = w;
        w[i] = r;
        (0..i).for_each(|j| w[j] = old[j] + r * old[i - 1 - j]);
        left -= r * r * left;
    }
    let w: [f32; 4] = std::array::from_fn(|i| w[i] * 0.9f32.powi(i as i32 + 1));
    let w = [w[0] + 0.8, w[1] + 0.8 * w[0], w[2] + 0.8 * w[1], w[3] + 0.8 * w[2], 0.8 * w[3]];
    (0..half.len()).map(|i| half[i] + w.iter().enumerate().take(i).map(|(k, w)| w * half[i - 1 - k]).sum::<f32>()).collect()
}

/// where `y` is most like something, the best two places
fn best(like: &[f32], y: &[f32], len: usize) -> [usize; 2] {
    let mut power = 1.0 + dot(&y[..len], &y[..len]);
    let mut top = [(-1.0, 0.0, 0), (-1.0, 0.0, 1)];
    for (i, l) in like.iter().enumerate() {
        if *l > 0.0 {
            let n = (l * 1e-12).powi(2);
            let over = |t: (f32, f32, usize)| n * t.1 > t.0 * power;
            if over(top[1]) {
                top = if over(top[0]) { [(n, power, i), top[0]] } else { [top[0], (n, power, i)] };
            }
        }
        power = (power + y[i + len].powi(2) - y[i].powi(2)).max(1.0);
    }
    top.map(|t| t.2)
}

/// -1, 0 or 1 for a top that lies beside the middle of three
fn beside([a, b, c]: [f32; 3]) -> isize {
    (c - a > 0.7 * (b - a)) as isize - (a - c > 0.7 * (b - c)) as isize
}

/// samples from one beat to the next, and how sure that is, from what it was before
fn beat(sound: &[f32], (before, sure): (usize, f32)) -> (usize, f32) {
    const N: usize = PIECE / 2;
    const MOST: usize = LONGEST / 2;
    const LEAST: usize = SHORTEST / 2;
    let x = flat(sound);
    let now = &x[MOST..];

    // roughly first, then exactly around the best two
    let places = MOST - 3 * LEAST;
    let other = |v: &[f32]| v.iter().step_by(2).copied().collect::<Vec<_>>();
    let (now4, x4) = (other(now), other(&x));
    let rough: Vec<f32> = (0..places / 2).map(|i| dot(&now4, &x4[i..i + N / 2])).collect();
    let rough = best(&rough, &x4, N / 2);
    let near = |i: usize| rough.iter().any(|r| i.abs_diff(2 * r) <= 2);
    let like: Vec<f32> = (0..places).map(|i| if near(i) { dot(now, &x[i..i + N]).max(-1.0) } else { 0.0 }).collect();
    let [top, _] = best(&like, &x, N);
    let more = if top > 0 && top < places - 1 { beside([like[top - 1], like[top], like[top + 1]]) } else { 0 };
    let first = (LONGEST - (2 * top).saturating_add_signed(-more)) / 2;

    // Twice or three times the beat fits as well, so look whether a part of it does.
    let first = first.min(MOST - 1);
    let old = |t: usize| dot(now, &x[MOST - t..][..N]);
    let mut powers = vec![dot(now, now)];
    for i in 1..=MOST {
        powers.push(powers[i - 1] + x[MOST - i].powi(2) - x[MOST + N - i].powi(2));
    }
    let power = |t: usize| powers[t].max(0.0);
    let fits = |xy: f32, yy: f32| xy / (1.0 + powers[0] * yy).sqrt();
    let whole = fits(old(first), power(first));
    let mut found = (first, old(first), power(first), whole);
    for k in 2..=15 {
        let t = (2 * first + k) / (2 * k);
        if t < LEAST {
            break;
        }
        const SECOND: [usize; 16] = [0, 0, 3, 2, 3, 2, 5, 2, 3, 2, 3, 2, 5, 2, 3, 2];
        let second = match k {
            2 if t + first > MOST => first,
            2 => first + t,
            _ => (2 * SECOND[k] * first + k) / (2 * k),
        };
        let (xy, yy) = ((old(t) + old(second)) / 2.0, (power(t) + power(second)) / 2.0);
        let goes_on = match t.abs_diff(before / 2) {
            0 | 1 => sure,
            2 if 5 * k * k < first => sure / 2.0,
            _ => 0.0,
        };
        let (least, share) = if t < 3 * LEAST { (0.4, 0.85) } else { (0.3, 0.7) };
        let g = fits(xy, yy);
        if g > (share * whole - goes_on).max(least) {
            found = (t, xy, yy, g);
        }
    }
    let (t, xy, yy, g) = found;
    let xy = xy.max(0.0);
    let sure = if yy <= xy { 1.0 } else { xy / (yy + 1.0) }.min(g);
    let t = (2 * t).saturating_add_signed(beside([old(t - 1), old(t), old(t + 1)]));
    (t.max(SHORTEST), sure)
}

// the effect

/// 960 is no power of two: fifteen transforms of 64 put together
struct Wide {
    small: Fft,
    turn: Vec<C>,
}

impl Wide {
    fn new() -> Wide {
        let turn = (0..PIECE).map(|i| (TAU * i as f32 / PIECE as f32).sin_cos()).map(|(s, c)| [c, -s]).collect();
        Wide { small: Fft::new(64), turn }
    }
    fn run(&self, z: &[C]) -> Vec<C> {
        let mut out = vec![[0f32; 2]; PIECE];
        for r in 0..15 {
            let mut p: Vec<C> = z[r..].iter().step_by(15).copied().collect();
            self.small.run(&mut p);
            let mut at = 0;
            for round in out.chunks_exact_mut(64) {
                for (o, p) in round.iter_mut().zip(&p) {
                    let v = mul(*p, self.turn[at]);
                    *o = [o[0] + v[0], o[1] + v[1]];
                    at = if at + r < PIECE { at + r } else { at + r - PIECE };
                }
            }
        }
        out
    }
}

pub struct IsolateDsp {
    wide: Wide,
    /// fades a piece in and out, two that overlap add up to one
    window: Vec<f32>,
    /// takes away what is below any sound
    low: Biquad,
    /// waiting for a whole frame, and frames that are done
    coming: Vec<Frame>,
    done: VecDeque<Frame>,
    past: Vec<Frame>,
    /// second half of the last piece
    tail: Vec<Frame>,
    /// shape of the last eight spectra, the newest first
    shapes: VecDeque<Bands>,
    beat: (usize, f32),
    mind: Mind,
    gains: Bands,
    /// dB that were taken off last
    cut: f32,
}

impl IsolateDsp {
    /// A piece is complete one frame later, and frames do not end where chunks do.
    pub const LATE: usize = 4;

    pub fn new(_: &Isolate, _: i64) -> IsolateDsp {
        let rise = |i: usize| (FRAC_PI_2 * (FRAC_PI_2 * (i as f32 + 0.5) / FRAME as f32).sin().powi(2)).sin();
        IsolateDsp {
            wide: Wide::new(),
            window: (0..PIECE).map(|i| rise(i.min(PIECE - 1 - i))).collect(),
            low: Biquad::new([1.0, -2.0, 1.0, -1.99599, 0.996]),
            coming: vec![],
            done: vec![[0.0; 2]; Self::LATE * CHUNK - FRAME].into(),
            past: vec![[0.0; 2]; PAST],
            tail: vec![[0.0; 2]; FRAME],
            shapes: vec![[0.0; BANDS]; 8].into(),
            beat: (0, 0.0),
            mind: Mind { voice: [0.0; 24], noise: [0.0; 48], gains: [0.0; 96] },
            gains: [0.0; BANDS],
            cut: 0.0,
        }
    }
    pub fn run(&mut self, s: &Isolate, _: &Levels, buf: &mut Chunk) -> Work {
        // it learned from 16 bit samples
        self.coming.extend(buf.iter().map(|v| self.low.step(v.map(f64::from)).map(|x| x as f32 * 32768.0)));
        self.low.settle();
        if self.coming.len() >= FRAME {
            self.frame(from_db(-s.amount));
        }
        buf.iter_mut().zip(self.done.drain(..CHUNK)).for_each(|(o, v)| *o = v.map(|x| x / 32768.0));
        (NO_WORK.0, self.cut)
    }

    /// both sides of a piece of what was heard, as spectra
    fn look(&self, from: usize) -> [Vec<C>; 2] {
        let z: Vec<C> = self.past[from..][..PIECE].iter().zip(&self.window).map(|(v, w)| v.map(|x| x * w / PIECE as f32)).collect();
        let z = self.wide.run(&z);
        let (mut l, mut r) = (vec![], vec![]);
        for k in 0..=FRAME {
            let (a, b) = (z[k], z[(PIECE - k) % PIECE]);
            l.push([(a[0] + b[0]) / 2.0, (a[1] - b[1]) / 2.0]);
            r.push([(a[1] + b[1]) / 2.0, (b[0] - a[0]) / 2.0]);
        }
        [l, r]
    }

    fn frame(&mut self, floor: f32) {
        self.past.drain(..FRAME);
        self.past.extend(self.coming.drain(..FRAME));
        let mut now = self.look(PAST - PIECE);
        let middle: Vec<f32> = self.past.iter().map(|v| (v[0] + v[1]) / 2.0).collect();
        self.beat = beat(&middle, self.beat);
        let old = self.look(PAST - PIECE - self.beat.0);

        // One opinion for both sides, or a voice would wander from side to side.
        let mid = |z: &[Vec<C>; 2]| z[0].iter().zip(&z[1]).map(|(l, r)| [(l[0] + r[0]) / 2.0, (l[1] + r[1]) / 2.0]).collect::<Vec<C>>();
        let (energy, _, alike) = compare(&mid(&now), &mid(&old));
        let all: f32 = energy.iter().sum();
        self.cut = 0.0;
        if all >= 0.04 {
            let new = self.mind.think(&about(&energy, &alike, self.beat.0, &mut self.shapes));
            // a room dies away and is not cut off
            self.gains = std::array::from_fn(|i| new[i].max(self.gains[i] * 0.6));
            let (new, gains) = (new.map(|g| g.max(floor)), bins(&self.gains.map(|g| g.max(floor))));
            let left: f32 = energy.iter().zip(&self.gains).map(|(e, g)| e * g.max(floor).powi(2)).sum();
            self.cut = 10.0 * (all / left.max(1e-6)).log10();
            for (now, old) in now.iter_mut().zip(&old) {
                comb(now, old, &new);
                now.iter_mut().zip(&gains).for_each(|(v, g)| *v = v.map(|x| x * g));
            }
        }

        // back into one transform, with its real and imaginary part changed over it runs the other way
        let [l, r] = now;
        let z: Vec<C> = (0..PIECE)
            .map(|k| {
                let (i, s) = if k <= FRAME { (k, 1.0) } else { (PIECE - k, -1.0) };
                [l[i][1] * s + r[i][0], l[i][0] - r[i][1] * s]
            })
            .collect();
        let z = self.wide.run(&z);
        let mut out = z.iter().zip(&self.window).map(|(v, w)| [v[1] * w, v[0] * w]);
        self.done.extend(self.tail.iter().zip(out.by_ref()).map(|(a, b)| [a[0] + b[0], a[1] + b[1]]));
        self.tail = out.collect();
    }
}

/// energy of both in every band, and how alike they are
fn compare(x: &[C], p: &[C]) -> (Bands, Bands, Bands) {
    let both = |a: &[C], b: &[C]| bands(|k| a[k][0] * b[k][0] + a[k][1] * b[k][1]);
    let (ex, ep, xp) = (both(x, x), both(p, p), both(x, p));
    (ex, ep, std::array::from_fn(|i| xp[i] / (0.001 + ex[i] * ep[i]).sqrt()))
}

/// what the network is told: the shape of the spectrum, how it changes, how much of it goes with the beat
fn about(energy: &Bands, alike: &Bands, beat: usize, shapes: &mut VecDeque<Bands>) -> Vec<f32> {
    let (mut top, mut follow) = (-2f32, -2f32);
    let loud = energy.map(|e| {
        let l = (0.01 + e).log10().max(follow - 1.5).max(top - 7.0);
        (top, follow) = (top.max(l), l.max(follow - 1.5));
        l
    });
    let mut shape = cosines(&loud);
    shape[0] -= 12.0;
    shape[1] -= 4.0;
    shapes.pop_back();
    shapes.push_front(shape);
    let [a, b, c] = [0, 1, 2].map(|k| &shapes[k]);
    let mut all = shape.to_vec();
    (0..6).for_each(|i| all[i] = a[i] + b[i] + c[i]);
    all.extend((0..6).map(|i| a[i] - c[i]));
    all.extend((0..6).map(|i| a[i] - 2.0 * b[i] + c[i]));
    let mut alike = cosines(alike);
    alike[0] -= 1.3;
    alike[1] -= 0.9;
    all.extend(&alike[..6]);
    all.push(0.01 * (beat as f32 - 300.0));
    // how far each shape is from the closest other one
    let far = |i: usize, j: usize| shapes[i].iter().zip(&shapes[j]).map(|(a, b)| (a - b).powi(2)).sum::<f32>();
    let closest = |i: usize| (0..8).filter(|j| *j != i).map(|j| far(i, j)).fold(f32::MAX, f32::min);
    all.push((0..8).map(closest).sum::<f32>() / 8.0 - 2.1);
    all
}

/// Between the overtones of a voice there is only noise. The sound of one beat ago is added where little is voice, that
/// lifts the overtones, and the level is brought back.
fn comb(x: &mut [C], p: &[C], gains: &Bands) {
    let (ex, ep, alike) = compare(x, p);
    let much = bins(&std::array::from_fn(|i| {
        let (e, g) = (alike[i].powi(2), gains[i].powi(2));
        let r = if alike[i] > gains[i] { 1.0 } else { (e * (1.0 - g) / (0.001 + g * (1.0 - e))).clamp(0.0, 1.0).sqrt() };
        r * (ex[i] / (1e-8 + ep[i])).sqrt()
    }));
    for ((x, p), m) in x.iter_mut().zip(p).zip(much) {
        *x = [x[0] + m * p[0], x[1] + m * p[1]];
    }
    let new = bands(|k| x[k][0].powi(2) + x[k][1].powi(2));
    let level = bins(&std::array::from_fn(|i| (ex[i] / (1e-8 + new[i])).sqrt()));
    x.iter_mut().zip(level).for_each(|(v, l)| *v = v.map(|x| x * l));
}
