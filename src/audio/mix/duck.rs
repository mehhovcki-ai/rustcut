//! Listen after the fader, before ducking. A voice can lower several backgrounds at different thresholds.
use super::*;

#[derive(Default)]
pub(super) struct Speech {
    filters: Vec<[Biquad; 2]>,
    /// Require three successive chunks (16 ms) so a click does not lower a whole passage.
    recent: [f32; 3],
}

impl Strip {
    pub(super) fn listen(&mut self, p: &Project, t: &Track) {
        let listens = |k: &Track| k.duck.how.speech && k.duck.active() && k.duck.by.contains(&t.id);
        if self.peak == 0.0 || t.id == 0 || !p.strips().any(listens) {
            self.speech.filters.clear();
            self.speech.recent.fill(0.0);
            return;
        }

        // Keep rumble and hiss out of the detector only. The voice itself goes through unchanged.
        self.speech.filters.resize_with(self.pairs, || {
            let cut = |shape, freq| Biquad::new(design(shape, &Band { on: true, freq, gain: 0.0, q: 0.707 }));
            [cut(Shape::LowCut, 180.0), cut(Shape::HighCut, 4500.0)]
        });
        let mut loudest = 0.0_f64;
        for ([low, high], buf) in self.speech.filters.iter_mut().zip(self.buf.iter()) {
            let mut power = [0.0; 2];
            for v in buf {
                let [l, r] = high.step(low.step(v.map(f64::from)));
                power[0] += l * l;
                power[1] += r * r;
            }
            low.settle();
            high.settle();
            loudest = loudest.max(power[0]).max(power[1]);
        }
        self.speech.recent.rotate_right(1);
        self.speech.recent[0] = (loudest / CHUNK as f64).sqrt() as f32;
    }
}

pub(super) fn heard(p: &Project, strips: &[Strip], d: &Duck) -> bool {
    if !d.active() {
        return false;
    }
    let threshold = if d.how.speech { from_db(d.how.threshold) } else { 0.008 };
    p.strips().zip(strips).any(|(t, s)| {
        t.id != 0 && d.by.contains(&t.id) && if d.how.speech { s.speech.recent.iter().all(|v| *v > threshold) } else { s.peak > threshold }
    })
}

#[derive(Default)]
pub(super) struct Envelope {
    /// Samples to stay down between words.
    remaining: usize,
    /// dB taken off at the end of the last chunk.
    reduction: Option<f32>,
}

impl Envelope {
    /// Both ends of the gain ramp, shared by every speaker.
    pub(super) fn gain(&mut self, d: &Duck, heard: bool) -> (f32, f32) {
        if !d.active() {
            // Fade out bypassed ducking in one chunk, even with a long release.
            self.remaining = 0;
            let from = self.reduction.replace(0.0).unwrap_or_default();
            return if from == 0.0 { (1.0, 1.0) } else { (from_db(-from), 1.0) };
        }
        self.remaining = if heard { (d.how.hold * SR as f32) as usize } else { self.remaining.saturating_sub(CHUNK) };
        let to = if heard || self.remaining > 0 { -d.how.amount } else { 0.0 };
        let from = self.reduction.unwrap_or(to);
        let time = if to > from { d.how.down } else { d.how.up };
        // Three time constants bring the reduction to 95% of the requested change.
        let mut end = to + (from - to) * (-(CHUNK as f32) * 3.0 / (time * SR as f32)).exp();
        if (end - to).abs() < 0.01 {
            end = to;
        }
        self.reduction = Some(end);
        (from_db(-from), from_db(-end))
    }
}
