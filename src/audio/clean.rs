//! Repairs that do not need a spectrum: hum, clicks and wind.
use crate::audio::*;
use crate::model::*;

/// a narrow dip for the hum and each of its overtones
pub struct HumDsp {
    dips: Vec<Biquad>,
    of: Option<Hum>,
}

impl HumDsp {
    pub fn new(_: &Hum, _: i64) -> HumDsp {
        HumDsp { dips: vec![], of: None }
    }
    pub fn run(&mut self, h: &Hum, _: &Levels, buf: &mut Chunk) -> Work {
        if self.of != Some(*h) {
            self.of = Some(*h);
            self.dips.resize(h.tones.round() as usize + 1, Biquad::default());
            for (i, d) in self.dips.iter_mut().enumerate() {
                let freq = h.freq * (i + 1) as f32;
                // 2 Hz wide, a little more higher up, mains power is never quite steady
                let q = freq / (2.0 + freq * 0.003);
                d.c = design(Shape::Peak, &Band { on: true, freq, gain: -h.amount, q: q * from_db(h.amount / 2.0) });
            }
        }
        if h.amount > 0.0 {
            for d in &mut self.dips {
                buf.iter_mut().for_each(|v| *v = d.step(v.map(f64::from)).map(|x| x as f32));
                d.settle();
            }
        }
        NO_WORK
    }
}

/// what counts as a click
#[derive(Clone, Copy)]
pub struct Hunt {
    /// how far it stands out of what else can not be foretold
    over: f32,
    longest: usize,
}

impl From<Clicks> for Hunt {
    fn from(c: Clicks) -> Hunt {
        Hunt { over: 7.0 * 0.25f32.powf(c.amount), longest: (c.longest * 0.001 * SR as f32) as usize }
    }
}
impl From<Mouth> for Hunt {
    fn from(m: Mouth) -> Hunt {
        Hunt { over: 5.0 * 0.25f32.powf(m.amount), longest: SR as usize * 4 / 1000 }
    }
}

/// Every sample can nearly be foretold from the ones before it, a click can not. It is cut out, and the gap is filled
/// with what fits both ends best (Janssen, Veldhuis and Vries, 1986).
pub struct ClickDsp {
    sides: [Vec<f64>; 2],
    /// how badly the last pieces of 128 samples could be foretold, without the clicks
    past: [[f32; PAST]; 2],
}

/// 64 ms, several beats of a low voice
const PAST: usize = 24;
const PART: usize = 128;

const ORDER: usize = 24;
const LOOK: usize = 4 * CHUNK;

impl ClickDsp {
    /// one chunk to look at what follows, one for clicks that reach into the next
    pub const LATE: usize = 2;

    pub fn new<T>(_: &T, _: i64) -> ClickDsp {
        ClickDsp { sides: std::array::from_fn(|_| vec![0.0; LOOK]), past: [[0.0; PAST]; 2] }
    }
    pub fn run(&mut self, hunt: &(impl Copy + Into<Hunt>), _: &Levels, buf: &mut Chunk) -> Work {
        let hunt: Hunt = (*hunt).into();
        let mut found = 0;
        for (c, x) in self.sides.iter_mut().enumerate() {
            x.copy_within(CHUNK.., 0);
            x[LOOK - CHUNK..].iter_mut().zip(buf.iter()).for_each(|(x, v)| *x = v[c] as f64);
        }
        // most voices are the same on both sides
        let same = self.sides[0] == self.sides[1];
        for c in 0..if same { 1 } else { 2 } {
            found += repair(&mut self.sides[c], &mut self.past[c], hunt);
        }
        if same {
            let [a, b] = &mut self.sides;
            b.copy_from_slice(a);
            self.past[1] = self.past[0];
        }
        for (i, v) in buf.iter_mut().enumerate() {
            *v = [0, 1].map(|c| self.sides[c][CHUNK + i] as f32);
        }
        // a flash on the meter for every repair
        (NO_WORK.0, if found > 0 { 12.0 } else { 0.0 })
    }
}

/// look for clicks that start in the second chunk and repair them
fn repair(x: &mut [f64], past: &mut [f32; PAST], hunt: Hunt) -> usize {
    past.rotate_left(CHUNK / PART);
    past[PAST - CHUNK / PART..].fill(0.0);
    let Some(a) = foretell::<{ ORDER + 1 }>(x) else { return 0 };
    let wrong = |x: &[f64], i: usize| a.iter().enumerate().map(|(k, a)| a * x[i - k]).sum::<f64>().abs() as f32;
    let mut e: Vec<f32> = (0..LOOK).map(|i| if i < ORDER { 0.0 } else { wrong(x, i) }).collect();
    let mut found = 0;
    let mut i = CHUNK;
    // most samples are nowhere near, so the exact comparison is rare
    let maybe = (hunt.over * rest(&e, 0, 0) * 0.5).max(1e-5);
    while let Some(from) = (i..2 * CHUNK).find(|i| e[*i] > maybe) {
        let limit = hunt.over * rest(&e, from, hunt.longest + ORDER).max(beats(&e, past, from, hunt.longest + ORDER) * 0.5).max(1e-5);
        i = from + 1;
        if e[from] <= limit {
            continue;
        }
        let mut to = from + 1;
        while let Some(more) = (to..(to + ORDER / 2).min(LOOK)).rev().find(|i| e[*i] > limit) {
            to = more + 1;
            if to - from > hunt.longest + ORDER {
                break;
            }
        }
        i = to;
        if to - from > hunt.longest + ORDER || to + 2 * ORDER > LOOK {
            continue;
        }
        fill(x, &a, &(from - 2..to + 1).collect::<Vec<_>>());
        (from - 2..(to + ORDER + 1).min(LOOK)).for_each(|i| e[i] = wrong(x, i));
        found += 1;
    }
    for (k, p) in past[PAST - CHUNK / PART..].iter_mut().enumerate() {
        *p = e[CHUNK + k * PART..][..PART].iter().fold(0.0, |a, b| a.max(*b));
    }
    found
}

/// The second highest peak around a place. The vocal cords beat again and again with about the same force, a click
/// comes alone.
fn beats(e: &[f32], past: &[f32; PAST], near: usize, gap: usize) -> f32 {
    let see = |top: [f32; 2], v: f32| if v > top[0] { [v, top[0]] } else { [top[0], top[1].max(v)] };
    let mut top = past.iter().fold([0.0; 2], |t, v| see(t, *v));
    // only peaks count, not everything around them, or one beat would be two
    for i in (CHUNK..e.len() - 1).filter(|i| *i + 48 < near || *i > near + gap) {
        let around = &e[i.saturating_sub(48)..(i + 48).min(e.len())];
        if e[i] > top[1] && around.iter().all(|v| *v <= e[i]) {
            top = see(top, e[i]);
        }
    }
    top[1]
}

/// the level only one in 30 samples gets over, without those around a place. Beats of the vocal cords are rarer than
/// that in a voice, but not by much, so they do not count as clicks.
fn rest(e: &[f32], near: usize, gap: usize) -> f32 {
    let mut v: Vec<f32> =
        e.iter().enumerate().skip(ORDER).filter(|(i, _)| gap == 0 || *i + 8 < near || *i > near + gap).map(|(_, e)| *e).collect();
    let k = v.len() - v.len() / 30 - 1;
    *v.select_nth_unstable_by(k, f32::total_cmp).1
}

/// the weights that foretell a sample from the ones before it (Levinson and Durbin), None in silence
pub(super) fn foretell<const N: usize>(x: &[f64]) -> Option<[f64; N]> {
    let n = x.len() as f64;
    let w: Vec<f64> = x.iter().enumerate().map(|(i, x)| x * (0.5 - 0.5 * (std::f64::consts::TAU * (i as f64 + 0.5) / n).cos())).collect();
    let r: [f64; N] = std::array::from_fn(|k| w.iter().zip(&w[k..]).map(|(a, b)| a * b).sum());
    if r[0] < 1e-9 {
        return None;
    }
    let mut a = [0.0; N];
    a[0] = 1.0;
    let mut left = r[0] * (1.0 + 1e-9);
    for k in 1..N {
        let m = -(0..k).map(|j| a[j] * r[k - j]).sum::<f64>() / left;
        let old = a;
        for j in 1..=k {
            a[j] = old[j] + m * old[k - j];
        }
        left *= 1.0 - m * m;
        if left <= 0.0 {
            return None;
        }
    }
    Some(a)
}

/// New samples at these places, lowest first, so that all of them together are foretold as well as possible. None closer
/// to the ends than there are weights.
pub(super) fn fill<const N: usize>(x: &mut [f64], a: &[f64; N], places: &[usize]) {
    let n = places.len();
    let most = N - 1;
    let b: [f64; N] = std::array::from_fn(|k| (0..N - k).map(|j| a[j] * a[j + k]).sum());
    let weight = |d: usize| if d < N { b[d] } else { 0.0 };
    // what is known counts, what is looked for is 0 for now
    places.iter().for_each(|p| x[*p] = 0.0);
    // a band matrix, solved by Cholesky
    let mut l = vec![[0.0; N]; n];
    let mut y = vec![0.0; n];
    for i in 0..n {
        let at = places[i];
        y[i] = -(at - most..=at + most).map(|k| weight(k.abs_diff(at)) * x[k]).sum::<f64>();
        for j in i.saturating_sub(most)..=i {
            let sum: f64 = (i.saturating_sub(most)..j).map(|k| if j - k <= most { l[i][i - k] * l[j][j - k] } else { 0.0 }).sum();
            let v = weight(at - places[j]) + if i == j { 1e-9 } else { 0.0 } - sum;
            l[i][i - j] = if i == j { v.max(1e-12).sqrt() } else { v / l[j][0] };
        }
        let sum: f64 = (i.saturating_sub(most)..i).map(|k| l[i][i - k] * y[k]).sum();
        y[i] = (y[i] - sum) / l[i][0];
    }
    for i in (0..n).rev() {
        let sum: f64 = (i + 1..(i + N).min(n)).map(|k| l[k][k - i] * y[k]).sum();
        y[i] = (y[i] - sum) / l[i][0];
    }
    places.iter().zip(y).for_each(|(p, y)| x[*p] = y);
}

/// A steep cut below the voice, and a shelf that goes down while the bass is louder than a voice would make it.
pub struct WindDsp {
    cuts: [Biquad; 2],
    shelf: Biquad,
    /// what is heard below any voice, twice as steep, and well inside voices
    listen: [Biquad; 3],
    levels: [f32; 2],
    cut: f32,
}

impl WindDsp {
    pub fn new(_: &Wind, _: i64) -> WindDsp {
        WindDsp { cuts: Default::default(), shelf: Biquad::default(), listen: Default::default(), levels: [0.0; 2], cut: 0.0 }
    }
    pub fn run(&mut self, w: &Wind, _: &Levels, buf: &mut Chunk) -> Work {
        let band = |freq, q, gain| Band { on: true, freq, gain, q };
        let freq = 4.0 * (w.freq / 4.0).powf((w.amount * 3.0).min(1.0));
        // two of these make a fourth order filter that is flat up to its corner
        self.cuts[0].c = design(Shape::LowCut, &band(freq, 0.541, 0.0));
        self.cuts[1].c = design(Shape::LowCut, &band(freq, 1.307, 0.0));
        let below = design(Shape::HighCut, &band(w.freq * 0.6, 0.7, 0.0));
        (self.listen[0].c, self.listen[2].c) = (below, below);
        self.listen[1].c = design(Shape::LowCut, &band(w.freq * 5.0, 0.7, 0.0));
        let (slow, up, down) = (keep(40.0, STEP), keep(15.0, STEP), keep(150.0, STEP));
        let mut work = NO_WORK;
        for part in buf.chunks_exact_mut(STEP) {
            let mut power = [0f32; 2];
            for v in part.iter_mut() {
                let x = v.map(f64::from);
                let [low, rest, steep] = &mut self.listen;
                for (p, y) in power.iter_mut().zip([steep.step(low.step(x)), rest.step(x)]) {
                    *p += (y[0] * y[0] + y[1] * y[1]) as f32 / STEP as f32;
                }
            }
            self.levels.iter_mut().zip(power).for_each(|(l, p)| *l = p + (*l - p) * slow);
            let [low, rest] = self.levels.map(|l| 10.0 * l.max(1e-12).log10());
            let want = if low < -70.0 { 0.0 } else { ((low - rest + 8.0) * 1.2).clamp(0.0, 24.0) * w.amount };
            self.cut = want + (self.cut - want) * if want > self.cut { up } else { down };
            self.shelf.c = design(Shape::LowShelf, &band(w.freq * 1.7, 0.7, -self.cut));
            for v in part {
                let x = self.shelf.step(v.map(f64::from));
                let x = self.cuts[0].step(x);
                *v = self.cuts[1].step(x).map(|x| x as f32);
            }
            work = (work.0.max(low), work.1.max(self.cut));
        }
        self.cuts.iter_mut().chain(&mut self.listen).chain([&mut self.shelf]).for_each(Biquad::settle);
        work
    }
}
