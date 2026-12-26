//! What is heard while the playhead is moved by hand: a short piece of sound for every place it gets to, and silence
//! as soon as it rests. Pieces that follow each other quickly are laid over each other where their waves fit, so a slow
//! drag sounds like slow playing and not like a machine gun.
use crate::audio::*;
use crate::model::*;
use std::collections::VecDeque;

/// samples a piece takes to come and to go
pub(super) const FADE: usize = 384;
/// a piece may begin this much later, to fit to the end of the one before: one beat of a deep voice
const REACH: usize = 480;
/// shorter ones have no pitch, 40 ms
const LEAST: i64 = 1920;
const MOST: i64 = 4800;
/// So much longer while the mouse keeps moving: it is asked for its place 60 times a second, and the next one may come late.
const MORE: usize = 768;

/// the sound of one frame, as it is to be mixed
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Piece {
    /// first sample, `way` -1 goes backwards from there
    pub at: i64,
    pub way: i64,
    len: usize,
}

impl Piece {
    pub fn new(fps: Fps, frame: i64, way: i64) -> Piece {
        let (from, to) = (fps.sample(frame), fps.sample(frame + 1));
        Piece { at: if way < 0 { to - 1 } else { from }, way, len: (to - from).clamp(LEAST, MOST) as usize }
    }
    /// samples to mix for it
    pub fn needs(&self) -> usize {
        self.len + MORE + REACH
    }
}

#[derive(Default)]
pub(super) struct Scrub {
    /// where the playhead got to, until it is mixed. Only the last place counts
    want: Option<Piece>,
    /// ready for the sound card, always ends in silence
    ring: VecDeque<Wide>,
    /// the end of the last piece before it was faded
    end: Vec<Wide>,
}

/// from 0 to 1, both halves of a crossfade add up to 1
fn fade(i: usize) -> f32 {
    0.5 - 0.5 * (std::f32::consts::PI * (i as f32 + 0.5) / FADE as f32).min(std::f32::consts::PI).cos()
}

impl Scrub {
    pub fn go(&mut self, p: Piece) {
        self.want = Some(p);
    }
    /// The next piece to mix, once the sound card is so close to the end of the last one that it is needed. The card
    /// takes `lump` samples at a time.
    pub fn due(&mut self, lump: usize) -> Option<Piece> {
        self.want.take_if(|_| self.ring.len() <= FADE + 480 + lump.max(480))
    }
    pub fn sounds(&self) -> bool {
        !self.ring.is_empty()
    }
    pub fn take(&mut self) -> Option<Wide> {
        self.ring.pop_front()
    }
    /// `raw` is what `Piece::needs`
    pub fn put(&mut self, p: Piece, raw: &[Wide]) {
        let left = self.ring.len().min(FADE);
        let from = self.ring.len() - left;
        let lag = if left == FADE { fit(&self.end, raw) } else { 0 };
        let len = if left > 0 { p.len + MORE } else { p.len };
        let raw = &raw[lag..lag + len];
        self.ring.resize(from + len, Wide::default());
        for (i, (o, v)) in self.ring.range_mut(from..).zip(raw).enumerate() {
            let g = fade(i) * fade(len - 1 - i);
            o.iter_mut().zip(v).for_each(|(o, v)| *o += v * g);
        }
        self.end = raw[len - FADE..].to_vec();
    }
    /// What was playing ends softly instead of in the middle of a wave.
    pub fn let_go(&mut self, playing: &VecDeque<Wide>) {
        let sum = |i: usize| -> Wide {
            let get = |r: &VecDeque<Wide>| r.get(i).copied().unwrap_or_default();
            let (a, b) = (get(playing), get(&self.ring));
            std::array::from_fn(|c| a[c] + b[c])
        };
        let n = self.ring.len().max(playing.len()).min(FADE);
        self.end = (0..n).map(sum).collect();
        self.ring = self.end.iter().enumerate().map(|(i, v)| v.map(|v| v * fade(FADE - 1 - i))).collect();
        self.want = None;
    }
}

/// how much later `next` goes on best from `end`
fn fit(end: &[Wide], next: &[Wide]) -> usize {
    let mono = |v: &[Wide]| v.iter().map(|v| v.iter().sum()).collect::<Vec<f32>>();
    let (a, b) = (mono(end), mono(next));
    let like = |lag: usize| {
        let b = &b[lag..lag + a.len()];
        let (ab, bb) = a.iter().zip(b).fold((0.0, 1e-9), |(ab, bb), (a, b)| (ab + a * b, bb + b * b));
        ab / f32::sqrt(bb)
    };
    (0..=REACH).max_by(|x, y| like(*x).total_cmp(&like(*y)).then(y.cmp(x))).unwrap_or(0)
}
