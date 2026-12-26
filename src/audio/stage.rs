//! One effect with its memory, and chains of them. An effect may need to hear what comes: it then gives the sound out
//! some whole chunks later, and whoever runs the chain feeds it that much earlier.
use crate::audio::*;
use crate::model::*;

/// level going in and dB taken off, for the settings on screen
pub type Work = (f32, f32);
pub const NO_WORK: Work = (-200.0, 0.0);

/// the loudest of all speakers every STEP samples, so that levels move together
pub type Levels = [f32; CHUNK / STEP];

/// chunks an effect that looks at spectra is fed before it is used, so its windows are full
pub const WARM: usize = 8;

/// chunks the sound comes out later
pub fn late(fx: &Fx) -> usize {
    match fx {
        Fx::Distortion(_) | Fx::Exciter(_) => 1,
        Fx::Clicks(_) | Fx::Mouth(_) => ClickDsp::LATE,
        Fx::Noise(_) | Fx::Echo(_) | Fx::Voice(_) => Stft::LATE,
        Fx::Declip(_) => DeclipDsp::LATE,
        Fx::Isolate(_) => IsolateDsp::LATE,
        Fx::Aged(_) => TapeDsp::LATE,
        Fx::Enhance(e) => e.chain().iter().map(late).sum(),
        _ => 0,
    }
}
pub fn chain_late(effects: &[Effect]) -> usize {
    effects.iter().map(|e| late(&e.fx)).sum()
}

/// Chunks an effect has to run before it is heard. One that takes a hum out needs half a second to swing in.
fn warm(fx: &Fx) -> usize {
    match fx {
        Fx::Hum(h) if h.amount > 0.0 => 120,
        Fx::Enhance(e) if e.hum > 0.0 => 120,
        // the network remembers what it heard
        Fx::Isolate(_) => 120,
        // what lies on the tape already, and its filters
        Fx::Aged(_) => 60,
        _ if late(fx) > 0 => WARM,
        _ => 0,
    }
}
pub fn chain_warm(effects: &[Effect]) -> usize {
    effects.iter().filter(|e| !e.off).map(|e| warm(&e.fx)).max().unwrap_or(0)
}

/// how much of the effect is mixed in here, some do that themselves
fn wet(fx: &Fx) -> f32 {
    match fx {
        Fx::Distortion(d) => d.mix,
        Fx::Exciter(e) => e.mix,
        Fx::Chorus(c) => c.mix,
        Fx::Flanger(f) => f.mix,
        Fx::Phaser(p) => p.mix,
        Fx::Aged(t) if t.age == 0.0 => 0.0,
        _ => 1.0,
    }
}

/// what treats every speaker by itself or all alike, and so may touch the subwoofer
fn plain(fx: &Fx) -> bool {
    matches!(fx, Fx::Eq(_) | Fx::Compressor(_) | Fx::Gate(_) | Fx::Expander(_) | Fx::Transients(_))
}

macro_rules! dsps {
    ($($v:ident: $t:ty),* $(,)?) => {
        enum Dsp { $($v(Box<$t>)),* }
        impl Dsp {
            /// `at` is the sample it starts at, so that slow waves are the same wherever playing began
            fn new(fx: &Fx, at: i64) -> Dsp {
                match fx { $(Fx::$v(s) => Dsp::$v(Box::new(<$t>::new(s, at)))),* }
            }
            fn run(&mut self, fx: &Fx, levels: &Levels, buf: &mut Chunk) -> Work {
                match (self, fx) {
                    $((Dsp::$v(d), Fx::$v(s)) => d.run(s, levels, buf),)*
                    _ => NO_WORK,
                }
            }
        }
    };
}

dsps! {
    Eq: EqDsp, Compressor: CompDsp, Gate: GateDsp, DeEsser: EssDsp, Reverb: ReverbDsp, Delay: DelayDsp,
    Expander: ExpandDsp, Transients: HitDsp, Exciter: ExciteDsp, Width: WidthDsp,
    Chorus: ChorusDsp, Flanger: FlangeDsp, Phaser: PhaseDsp, Tremolo: TremoloDsp, Distortion: DirtDsp,
    Voice: VoiceDsp, Noise: NoiseDsp, Hum: HumDsp, Clicks: ClickDsp, Mouth: ClickDsp, Echo: EchoDsp, Wind: WindDsp,
    Enhance: EnhanceDsp, Declip: DeclipDsp, Isolate: IsolateDsp, Aged: TapeDsp,
}

pub struct Stage {
    /// what it was set to last time
    now: Fx,
    off: bool,
    /// one for each pair of speakers in use
    dsp: Vec<Dsp>,
    on: Glide,
    /// the sound as it came in, for as long as the effect holds it back
    dry: std::collections::VecDeque<Box<Pairs>>,
    /// chunks until it may be heard after it was switched on
    warm: usize,
    at: i64,
}

impl Stage {
    pub fn new(fx: &Fx, off: bool, at: i64) -> Stage {
        let on = Glide(if off { 0.0 } else { wet(fx) });
        Stage { now: *fx, off, dsp: vec![], on, dry: Default::default(), warm: 0, at }
    }
    /// can it take over these settings and keep its memory
    pub fn fits(&self, fx: &Fx) -> bool {
        std::mem::discriminant(&self.now) == std::mem::discriminant(fx) && late(&self.now) == late(fx)
    }
    pub fn run(&mut self, fx: &Fx, off: bool, bufs: &mut [Chunk]) -> Work {
        let was_off = std::mem::replace(&mut self.off, off);
        (self.now, self.at) = (*fx, self.at + CHUNK as i64);
        let late = late(fx);
        if was_off && !off && self.on.0 == 0.0 {
            self.dsp.clear(); // no echoes from before it was switched off
            self.warm = late + warm(fx);
        }
        let waits = self.warm > 0;
        self.warm = self.warm.saturating_sub(1);
        let on = self.on.to(if off || waits { 0.0 } else { wet(fx) });

        let mut first = [[0.0; 2]; CHUNK];
        let mut old = None;
        if late > 0 {
            let mut now = silence();
            now[..bufs.len()].copy_from_slice(bufs);
            self.dry.push_back(now);
            old = Some(if self.dry.len() > late { self.dry.pop_front().unwrap() } else { silence() });
        } else if on != (1.0, 1.0) {
            if let [b] = bufs {
                first = *b;
            } else {
                let mut all = silence();
                all[..bufs.len()].copy_from_slice(bufs);
                old = Some(all);
            }
        }
        let dry = |p: usize| old.as_ref().map_or(&first, |o| &o[p]);
        if on == (0.0, 0.0) && !waits {
            if late > 0 {
                (0..bufs.len()).for_each(|p| bufs[p] = *dry(p));
            }
            return NO_WORK;
        }

        while self.dsp.len() < bufs.len() {
            self.dsp.push(Dsp::new(fx, self.at - CHUNK as i64));
        }
        let mut levels = [0f32; CHUNK / STEP];
        if plain(fx) {
            for b in bufs.iter() {
                levels.iter_mut().zip(b.chunks_exact(STEP)).for_each(|(l, part)| *l = l.max(peak(part)));
            }
        }
        let mut work = NO_WORK;
        for (p, (dsp, b)) in self.dsp.iter_mut().zip(bufs.iter_mut()).enumerate() {
            let low = (p == 1 && !plain(fx)).then(|| {
                // the subwoofer is not the other side of the middle speaker, it stays out of this
                let low = if late > 0 { dry(1).map(|v| v[1]) } else { b.map(|v| v[1]) };
                b.iter_mut().for_each(|v| v[1] = v[0]);
                low
            });
            let w = dsp.run(fx, &levels, b);
            work = (work.0.max(w.0), work.1.max(w.1));
            if let Some(low) = low {
                b.iter_mut().zip(low).for_each(|(v, low)| *v = [(v[0] + v[1]) * 0.5, low]);
            }
            if on != (1.0, 1.0) {
                for (i, (v, d)) in b.iter_mut().zip(dry(p)).enumerate() {
                    let x = ramp(on, i);
                    *v = [0, 1].map(|c| d[c] + (v[c] - d[c]) * x);
                }
            }
        }
        work
    }
}

/// effects one after the other
#[derive(Default)]
pub struct Chain(Vec<Stage>);

impl Chain {
    pub fn new(effects: &[Effect], at: i64) -> Chain {
        Chain(effects.iter().map(|e| Stage::new(&e.fx, e.off, at)).collect())
    }
    pub fn fits(&self, effects: &[Effect]) -> bool {
        self.0.len() == effects.len() && self.0.iter().zip(effects).all(|(s, e)| s.fits(&e.fx))
    }
    /// `t` is the moment in frames, for settings that change over time. `work` gets the number of each effect.
    pub fn run(&mut self, effects: &[Effect], t: f64, bufs: &mut [Chunk], part: std::ops::Range<usize>, work: &impl Fn(usize, Work)) {
        for (i, e) in effects.iter().enumerate().take(part.end).skip(part.start) {
            work(i, self.0[i].run(&e.at(t), e.off, bufs));
        }
    }
    /// go on as before, for effects that are about to be exchanged
    pub fn run_old(&mut self, bufs: &mut [Chunk]) {
        for s in &mut self.0 {
            let (fx, off) = (s.now, s.off);
            s.run(&fx, off, bufs);
        }
    }
}

/// a chain behind one amount
pub struct EnhanceDsp(Vec<Stage>);

impl EnhanceDsp {
    pub fn new(e: &Enhance, at: i64) -> EnhanceDsp {
        EnhanceDsp(e.chain().iter().map(|fx| Stage::new(fx, false, at)).collect())
    }
    pub fn run(&mut self, e: &Enhance, _: &Levels, buf: &mut Chunk) -> Work {
        let mut last = NO_WORK;
        for (s, fx) in self.0.iter_mut().zip(e.chain()) {
            last = s.run(&fx, false, std::slice::from_mut(buf));
        }
        last
    }
}
