use crate::audio::{Wide, Work};
use crate::model::{Effect, Id, Project, SR};
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering::Relaxed};

/// samples one entry of the meters covers
const SPAN: i64 = 1024;
const SLOTS: usize = 64;
/// ponytail: tracks beyond this many sound but show no level
const LANES: usize = 129;

/// Levels of the last second, written by the mixing thread and read by the window. The mixer runs ahead
/// of what is heard, so levels are kept by time and read for the moment that is playing.
pub struct Meters {
    slots: Vec<Slot>,
    /// the effect whose work should be written down
    watch: AtomicU64,
}

struct Slot {
    /// which span of the project it holds, -1 for none
    span: AtomicI64,
    /// lane 0 is the master, lane n + 1 strip n. Bits of floats: for positive ones the larger
    /// float is the larger number too.
    peaks: [[AtomicU32; 8]; LANES],
    limited: AtomicU32,
    level: AtomicU32,
    cut: AtomicU32,
}

/// what an effect belongs to
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Whose {
    Strip(usize),
    Clip(Id),
}

impl Whose {
    pub fn effects(self, p: &Project) -> Option<&Vec<Effect>> {
        match self {
            Whose::Strip(i) => Some(&p.strip(i)?.effects),
            Whose::Clip(id) => Some(&p.clip(id)?.sound_effects),
        }
    }
    pub fn effects_mut(self, p: &mut Project) -> Option<&mut Vec<Effect>> {
        match self {
            Whose::Strip(i) => Some(&mut p.strip_mut(i)?.effects),
            Whose::Clip(id) => Some(&mut p.clip_mut(id)?.sound_effects),
        }
    }
    fn number(self, fx: usize) -> u64 {
        let (n, clip) = match self {
            Whose::Strip(i) => (i as u64, 0),
            Whose::Clip(id) => (id, 1 << 63),
        };
        clip | (n << 8) | fx as u64
    }
}

/// what one meter shows for a stretch of time
#[derive(Clone, Copy, Default, Debug)]
pub struct Reading {
    /// for every speaker
    pub peak: Wide,
    /// dB the master limiter takes off
    pub limited: f32,
    /// for the watched effect: level going in, 0..1, and dB it takes off
    pub level: f32,
    pub cut: f32,
}

impl Default for Meters {
    fn default() -> Self {
        let slot = || Slot {
            span: AtomicI64::new(-1),
            peaks: std::array::from_fn(|_| Default::default()),
            limited: AtomicU32::new(0),
            level: AtomicU32::new(0),
            cut: AtomicU32::new(0),
        };
        Meters { slots: (0..SLOTS).map(|_| slot()).collect(), watch: AtomicU64::new(u64::MAX) }
    }
}

impl Meters {
    pub fn clear(&self) {
        self.slots.iter().for_each(|s| s.span.store(-1, Relaxed));
    }

    /// only the mixing thread calls this, so there is one writer
    fn slot(&self, at: i64) -> &Slot {
        let span = at.max(0) / SPAN;
        let s = &self.slots[span as usize % SLOTS];
        if s.span.load(Relaxed) != span {
            s.span.store(-1, Relaxed);
            s.peaks.iter().flatten().chain([&s.limited, &s.level, &s.cut]).for_each(|v| v.store(0, Relaxed));
            s.span.store(span, Relaxed);
        }
        s
    }
    /// `v` for as many speakers as there are
    pub fn peak(&self, at: i64, lane: usize, v: &[f32]) {
        if let Some(p) = self.slot(at).peaks.get(lane) {
            p.iter().zip(v).for_each(|(p, v)| _ = p.fetch_max(v.to_bits(), Relaxed));
        }
    }
    pub fn limited(&self, at: i64, db: f32) {
        self.slot(at).limited.fetch_max(db.max(0.0).to_bits(), Relaxed);
    }
    pub fn work(&self, at: i64, whose: Whose, fx: usize, work: Work) {
        if self.watch.load(Relaxed) == whose.number(fx) {
            let s = self.slot(at);
            s.level.fetch_max(crate::model::from_db(work.0).to_bits(), Relaxed);
            s.cut.fetch_max(work.1.max(0.0).to_bits(), Relaxed);
        }
    }
    pub fn watch(&self, what: Option<(Whose, usize)>) {
        self.watch.store(what.map_or(u64::MAX, |(w, f)| w.number(f)), Relaxed);
    }

    /// the loudest of a lane between two samples of the project
    pub fn read(&self, lane: usize, from: i64, to: i64) -> Reading {
        let mut r = Reading::default();
        let (to, from) = (to.max(0) / SPAN, from.max(to - SR / 2).max(0) / SPAN);
        for span in from..=to {
            let s = &self.slots[span as usize % SLOTS];
            if s.span.load(Relaxed) != span {
                continue;
            }
            let get = |v: &AtomicU32| f32::from_bits(v.load(Relaxed));
            if let Some(p) = s.peaks.get(lane) {
                r.peak.iter_mut().zip(p).for_each(|(r, p)| *r = r.max(get(p)));
            }
            r.limited = r.limited.max(get(&s.limited));
            r.level = r.level.max(get(&s.level));
            r.cut = r.cut.max(get(&s.cut));
        }
        r
    }
}
