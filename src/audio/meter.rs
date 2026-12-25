use crate::audio::{Frame, Work};
use crate::model::SR;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering::Relaxed};

/// samples one entry of the meters covers
const SPAN: i64 = 1024;
const SLOTS: usize = 64;
/// ponytail: tracks beyond this many sound but show no level
const LANES: usize = 129;

/// Levels of the last second, written by the mixing thread and read by the window. The mixer runs ahead
/// of what is heard, so levels are kept by time and read for the moment that is playing.
pub struct Meters {
    slots: Vec<Slot>,
    /// track and effect whose work should be written down, `track * 256 + effect`
    watch: AtomicU32,
}

struct Slot {
    /// which span of the project it holds, -1 for none
    span: AtomicI64,
    /// lane 0 is the master, lane n + 1 track n. Bits of floats: for positive ones the larger
    /// float is the larger number too.
    peaks: [[AtomicU32; 2]; LANES],
    limited: AtomicU32,
    level: AtomicU32,
    cut: AtomicU32,
}

/// what one meter shows for a stretch of time
#[derive(Clone, Copy, Default, Debug)]
pub struct Reading {
    pub peak: Frame,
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
        Meters { slots: (0..SLOTS).map(|_| slot()).collect(), watch: AtomicU32::new(u32::MAX) }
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
    pub fn peak(&self, at: i64, lane: usize, v: Frame) {
        if let Some(p) = self.slot(at).peaks.get(lane) {
            p[0].fetch_max(v[0].to_bits(), Relaxed);
            p[1].fetch_max(v[1].to_bits(), Relaxed);
        }
    }
    pub fn limited(&self, at: i64, db: f32) {
        self.slot(at).limited.fetch_max(db.max(0.0).to_bits(), Relaxed);
    }
    pub fn work(&self, at: i64, track: usize, fx: usize, work: Work) {
        if self.watch.load(Relaxed) == (track * 256 + fx) as u32 {
            let s = self.slot(at);
            s.level.fetch_max(crate::model::from_db(work.0).to_bits(), Relaxed);
            s.cut.fetch_max(work.1.max(0.0).to_bits(), Relaxed);
        }
    }
    pub fn watch(&self, what: Option<(usize, usize)>) {
        self.watch.store(what.map_or(u32::MAX, |(t, f)| (t * 256 + f) as u32), Relaxed);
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
                r.peak = [r.peak[0].max(get(&p[0])), r.peak[1].max(get(&p[1]))];
            }
            r.limited = r.limited.max(get(&s.limited));
            r.level = r.level.max(get(&s.level));
            r.cut = r.cut.max(get(&s.cut));
        }
        r
    }
}
