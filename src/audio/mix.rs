use crate::audio::Spot; // the model has another one
use crate::audio::*;
use crate::model::*;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

/// The mix is made in pieces of this size, whatever size is asked for. Gains and effects then never
/// depend on how the player or the export cut up the time.
pub const CHUNK: usize = 256;
const STEP: i64 = CHUNK as i64;

/// a level that counts as sounding, for ducking
const HEARD: f32 = 0.008;

/// The way from a strip to the main mix or to a bus. Its sound waits here for others that take longer.
struct Way {
    /// 0 for the main mix
    to: Id,
    gain: Glide,
    waits: VecDeque<Box<Pairs>>,
}

/// the sound of one track or bus with everything it remembers
struct Strip {
    buf: Box<Pairs>,
    /// before fader and pan, for sends that want it
    pre: Box<Pairs>,
    /// how many pairs of speakers are in use
    pairs: usize,
    /// None: start with fresh effects
    chain: Option<Chain>,
    clips: ClipChains,
    /// left, right and what is in the middle, from fader and pan
    gain: [Glide; 3],
    placer: Placer,
    ways: Vec<Way>,
    /// goes to 0 and back while the effects are exchanged
    fade: Glide,
    /// dB taken off by ducking
    duck: f32,
    /// samples since the tracks it ducks under were heard
    calm: i64,
    /// samples since anything came out
    quiet: usize,
    peak: f32,
    fresh: bool,
    /// nothing went through it this time
    idle: bool,
    /// what came in, only for a bus
    input: Box<Pairs>,
    fed: bool,
}

impl Default for Strip {
    fn default() -> Self {
        Strip {
            buf: silence(),
            pre: silence(),
            pairs: 1,
            chain: None,
            clips: ClipChains::default(),
            gain: [Glide(0.0); 3],
            placer: Placer::default(),
            ways: vec![],
            fade: Glide(1.0),
            duck: f32::NAN,
            calm: i64::MAX / 2,
            quiet: usize::MAX / 2,
            peak: 0.0,
            fresh: true,
            idle: true,
            input: silence(),
            fed: false,
        }
    }
}

/// How many chunks ahead of the mix everything runs, because effects further down give the sound out later.
#[derive(Default, PartialEq, Clone)]
struct Plan {
    /// of what comes out of each strip
    lead: Vec<usize>,
    /// of what goes into each bus
    into: Vec<usize>,
    order: Vec<usize>,
    longest: usize,
    /// to run before anything is heard
    warm: usize,
}

impl Plan {
    fn new(p: &Project) -> Plan {
        let n = p.tracks.len();
        let mut plan = Plan { lead: vec![0; n + p.buses.len()], into: vec![0; p.buses.len()], order: p.bus_order(), longest: 0, warm: 0 };
        for &b in plan.order.iter().rev() {
            plan.lead[n + b] = plan.needs(p, &p.buses[b]);
            plan.into[b] = plan.lead[n + b] + chain_late(&p.buses[b].effects);
        }
        for (i, t) in p.tracks.iter().enumerate() {
            plan.lead[i] = plan.needs(p, t);
            plan.longest = plan.longest.max(plan.lead[i] + chain_late(&t.effects));
        }
        plan.warm = p.strips().map(|t| chain_warm(&t.effects)).max().unwrap_or(0);
        plan.longest = plan.into.iter().fold(plan.longest, |a, b| a.max(*b));
        plan
    }
    fn at(&self, p: &Project, to: Id) -> usize {
        p.bus(to).map_or(0, |b| self.into[b])
    }
    fn needs(&self, p: &Project, t: &Track) -> usize {
        if p.buses.is_empty() { 0 } else { t.goes().map(|to| self.at(p, to)).max().unwrap_or(0) }
    }
}

/// Makes the sound of a project, for the player and the export alike. Asked for any other place than
/// the one after the last block it starts from scratch, that is a seek.
pub struct Mixer {
    next: i64,
    /// where the next chunk starts, ahead of `next` by what the limiter holds back
    at: i64,
    /// 1, or -1 backwards
    way: i64,
    /// for the speakers of the project, then the same for fewer ones if only those are there
    out: Vec<Chunk>,
    used: usize,
    /// channels asked for
    channels: usize,
    speakers: Speakers,
    strips: Vec<Strip>,
    plan: Plan,
    /// the last sample of the sum, to go on from without a step
    last: [Frame; PAIRS],
    volume: Glide,
    limiter: Limiter,
    /// brings an export to its loudness, with it the limiter is always on
    pub boost: f32,
    meters: Option<Arc<Meters>>,
    /// by compound clip and what is listened to: the path of its sound, and its voices alone
    voices: HashMap<(Id, Vec<Id>), (PathBuf, Option<Arc<(Project, Media)>>)>,
    /// None: everything, as it is heard
    part: Option<Share>,
    /// How far each strip was lowered under others, chunk by chunk. A mixer with `tells` writes it, the ones for a part read it:
    /// they do not run what they are lowered under.
    pub(super) ducks: VecDeque<Vec<(f32, f32)>>,
    tells: bool,
}

/// What a stem is made of.
#[derive(Clone)]
pub(super) struct Share {
    /// the strips that run, by number
    pub runs: Vec<bool>,
    /// only what this one gives to the main mix is heard
    pub only: Option<usize>,
}

impl Mixer {
    pub fn new(meters: Option<Arc<Meters>>) -> Mixer {
        Mixer {
            next: i64::MIN,
            at: 0,
            way: 1,
            out: vec![],
            used: CHUNK,
            channels: 2,
            speakers: Speakers::Stereo,
            strips: vec![],
            plan: Plan::default(),
            last: [[0.0; 2]; PAIRS],
            volume: Glide(1.0),
            limiter: Limiter::default(),
            boost: 1.0,
            meters,
            voices: HashMap::new(),
            part: None,
            ducks: VecDeque::new(),
            tells: false,
        }
    }

    pub(super) fn telling() -> Mixer {
        Mixer { tells: true, ..Mixer::new(None) }
    }
    pub(super) fn of(part: Share, boost: f32) -> Mixer {
        Mixer { part: Some(part), boost, ..Mixer::new(None) }
    }

    /// Mix the project from sample `at` into `out`, going forwards (`way` 1) or backwards (-1), for two speakers.
    /// False when a sound was not decoded yet.
    #[cfg(test)]
    pub fn mix(&mut self, p: &Project, bank: &Bank, at: i64, way: i64, out: &mut [Frame]) -> bool {
        self.mix_to(p, bank, at, way, bytemuck::cast_slice_mut(out), 2)
    }

    /// The same for any number of channels, one moment after the other. Two channels get a surround project folded
    /// down.
    pub fn mix_to(&mut self, p: &Project, bank: &Bank, at: i64, way: i64, out: &mut [f32], channels: usize) -> bool {
        let mut ready = true;
        // the last chunk is still in the shape the project had then
        if at != self.next || way != self.way || channels != self.channels || p.speakers != self.speakers {
            *self = Mixer {
                at,
                way,
                channels,
                speakers: p.speakers,
                boost: self.boost,
                volume: Glide(p.master.volume),
                part: self.part.take(),
                ducks: std::mem::take(&mut self.ducks),
                tells: self.tells,
                ..Mixer::new(self.meters.take())
            };
            if let Some(m) = &self.meters {
                m.clear();
            }
            ready &= self.warm_up(p, bank, Plan::new(p));
            ready &= self.chunk(p, bank);
            self.used = LATE;
        }
        self.next = at + (out.len() / channels) as i64 * way;
        let mut out = out;
        while !out.is_empty() {
            if self.used == CHUNK {
                ready &= self.chunk(p, bank);
            }
            let n = (out.len() / channels).min(CHUNK - self.used);
            let (now, rest) = out.split_at_mut(n * channels);
            self.give(p.speakers, self.used, now);
            self.used += n;
            out = rest;
        }
        ready
    }

    /// what is asked for out of the finished chunk
    fn give(&self, speakers: Speakers, from: usize, out: &mut [f32]) {
        let first = if speakers.wide() && self.channels < speakers.channels() { speakers.pairs() } else { 0 };
        let pairs = &self.out[first..];
        for (i, all) in out.chunks_exact_mut(self.channels).enumerate() {
            for (c, o) in all.iter_mut().enumerate() {
                *o = pairs.get(c / 2).map_or(0.0, |p| p[from + i][c % 2]);
            }
        }
    }

    /// run the effects on what came before, until those that look at spectra are full
    fn warm_up(&mut self, p: &Project, bank: &Bank, plan: Plan) -> bool {
        self.strips.clear();
        let n = 2 * plan.longest + plan.warm;
        self.plan = plan;
        let mut ready = true;
        for k in (1..=n as i64).rev() {
            ready &= self.sum(p, bank, self.at - k * STEP * self.way, false);
        }
        ready
    }

    fn chunk(&mut self, p: &Project, bank: &Bank) -> bool {
        let pairs = p.speakers.pairs();
        let plan = Plan::new(p);
        let mut ready = true;
        // an effect that takes longer came or went: everything has to run at another distance
        let moved = plan != self.plan;
        if moved {
            let late = |a: &Plan, b: &Plan| a.lead != b.lead || a.into != b.into || a.longest != b.longest;
            if late(&plan, &self.plan) && plan.longest + self.plan.longest > 0 {
                ready &= self.warm_up(p, bank, plan);
                ready &= self.sum(p, bank, self.at, true);
                for (b, last) in self.out.iter_mut().zip(self.last) {
                    let step = [0, 1].map(|c| last[c] - b[0][c]);
                    for (i, v) in b.iter_mut().enumerate() {
                        let x = (1.0 - i as f32 / CHUNK as f32).powi(2);
                        *v = [v[0] + step[0] * x, v[1] + step[1] * x];
                    }
                }
            } else {
                self.plan = plan;
                ready &= self.sum(p, bank, self.at, true);
            }
        } else {
            ready &= self.sum(p, bank, self.at, true);
        }
        self.last.iter_mut().zip(&self.out).for_each(|(l, b)| *l = b[CHUNK - 1]);

        let at = self.time(self.at);
        let volume = self.volume.to(p.master.volume);
        for b in &mut self.out {
            for (i, v) in b.iter_mut().enumerate() {
                let g = ramp(volume, i) * self.boost;
                *v = v.map(|x| x * g);
            }
        }
        if p.speakers == Speakers::Mono {
            self.out[0].iter_mut().for_each(|v| *v = [(v[0] + v[1]) * 0.5; 2]);
        }
        // the limiter looks at both, so neither the file nor what is heard while editing gets too loud
        if p.speakers.wide() && self.channels < p.speakers.channels() {
            if self.channels == 6 {
                let mut five = self.out[..3].to_vec();
                five[2].iter_mut().zip(&self.out[3]).for_each(|(b, s)| *b = [b[0] + s[0], b[1] + s[1]]);
                self.out.extend(five);
            } else {
                let mut two = fold(&self.out);
                if self.channels == 1 {
                    two.iter_mut().for_each(|v| *v = [(v[0] + v[1]) * 0.5; 2]);
                }
                self.out.push(two);
            }
        }
        // what it does depends on the sum, no part can have its share of that
        let limits = self.part.is_none() && (p.master.limiter || self.boost != 1.0);
        let low = self.limiter.run(limits, from_db(p.master.ceiling), &mut self.out);
        if let Some(m) = &self.meters {
            m.peak(at, 0, &tops(&self.out[..pairs])[..2 * pairs]);
            m.limited(at, -to_db(low));
        }
        self.at += STEP * self.way;
        self.used = 0;
        ready
    }

    /// the first sample of a chunk that starts at `at` for the ear: backwards the clips are taken from the other side
    fn time(&self, at: i64) -> i64 {
        if self.way < 0 { at - STEP + 1 } else { at }
    }

    /// all strips together into `out`. Without `heard` nothing is shown on the meters.
    fn sum(&mut self, p: &Project, bank: &Bank, at: i64, heard: bool) -> bool {
        let pairs = p.speakers.pairs();
        let way = self.way;
        let shown = self.time(at);
        let meters = self.meters.clone().filter(|_| heard);
        let meters = meters.as_deref();
        let mut ready = true;
        self.out.clear();
        self.out.resize(pairs, [[0.0; 2]; CHUNK]);
        let tracks = p.tracks.len();
        self.strips.resize_with(tracks + p.buses.len(), Strip::default);
        // frames of the project at what comes out of a strip
        let ducks = if self.part.is_some() { self.ducks.pop_front() } else { None };
        let part = self.part.clone();
        let runs = |i: usize| part.as_ref().is_none_or(|p| p.runs[i]);
        let mut told = vec![];
        let frame = |lead: usize| (shown + lead as i64 * STEP * way) as f64 / SR as f64 * p.fps.f64();
        for (i, (t, s)) in p.tracks.iter().zip(&mut self.strips).enumerate().filter(|(i, _)| runs(*i)) {
            let lead = self.plan.lead[i];
            let ahead = (lead + chain_late(&t.effects)) as i64 * STEP * way;
            let work = |whose, fx, work| {
                if let Some(m) = meters {
                    m.work(shown, whose, fx, work);
                }
            };
            let mut clips = std::mem::take(&mut s.clips);
            s.run(p, t, frame(lead), &|fx, w| work(Whose::Strip(i), fx, w), |buf, used| {
                let any = clips.add(p, t, bank, (shown + ahead, way), buf, used, &mut ready, &|id, fx, w| work(Whose::Clip(id), fx, w));
                if way < 0 {
                    buf[..*used].iter_mut().for_each(|b| b.reverse());
                }
                any
            });
            s.clips = clips;
        }
        let leads = self.plan.lead.clone();
        let mut lower = |me: &mut Mixer, i: usize, ready: &mut bool| {
            if part.is_some() {
                return ducks.as_ref().map_or((1.0, 1.0), |d| d[i]);
            }
            let by = &p.strip(i).unwrap().duck.by;
            // all of them are asked, so what is not decoded yet begins to be
            let heard = (0..if by.is_empty() { 0 } else { p.strips().count() }).fold(false, |any, k| {
                let t = p.strip(k).unwrap();
                let own = t.id != 0 && by.contains(&t.id) && me.strips[k].peak > HEARD;
                let inside = p.tracks.get(k).filter(|_| k != i).and_then(|t| me.inside(p, bank, t, frame(leads[k]), by, ready));
                inside.unwrap_or(own) || any
            });
            let duck = me.strips[i].ducked(&p.strip(i).unwrap().duck, heard);
            if me.tells {
                told.resize(p.strips().count(), (1.0, 1.0));
                told[i] = duck;
            }
            duck
        };
        for i in (0..tracks).filter(|i| runs(*i)) {
            let duck = lower(self, i, &mut ready);
            self.pass(p, i, shown, duck, meters);
        }
        for k in 0..self.plan.order.len() {
            let b = self.plan.order[k];
            if !runs(tracks + b) {
                continue;
            }
            let (t, s) = (&p.buses[b], &mut self.strips[tracks + b]);
            let (input, fed) = (std::mem::replace(&mut s.input, silence()), std::mem::take(&mut s.fed));
            let work = |fx, work| {
                if let Some(m) = meters {
                    m.work(shown, Whose::Strip(tracks + b), fx, work);
                }
            };
            s.run(p, t, frame(self.plan.lead[tracks + b]), &work, |buf, used| {
                *used = pairs;
                buf[..pairs].copy_from_slice(&input[..pairs]);
                fed
            });
            let duck = lower(self, tracks + b, &mut ready);
            self.pass(p, tracks + b, shown, duck, meters);
        }
        if self.tells {
            self.ducks.push_back(told);
        }
        ready
    }

    /// Do the voices sound that are in the compound clip this track plays? None when it plays none, or there are none in it.
    /// ponytail: effects of the track itself do not count, a gate for example. Mix them on a strip of their own if anybody misses it
    fn inside(&mut self, p: &Project, bank: &Bank, t: &Track, frame: f64, by: &[Id], ready: &mut bool) -> Option<bool> {
        let s = t.showing(frame.floor() as i64)?;
        let mut out = None;
        for c in s.leaving.into_iter().chain([s.clip]).map(|i| &t.clips[i]) {
            let Some(m) = p.media_of(c).filter(|m| m.is_line()) else { continue };
            let known = self.voices.entry((m.id, by.to_vec())).or_default();
            if known.0 != m.path {
                *known = (m.path.clone(), p.voices(m, by).map(Arc::new));
            }
            let Some(v) = &known.1 else { continue };
            out = out.or(Some(false));
            if !p.hears(t) || !p.sounds(c) {
                continue;
            }
            let pcm = bank.start(&v.0, &v.1, Heard::plain(), &[]);
            *ready &= pcm.is_some() || bank.error(&v.1, Heard::plain()).is_some();
            let Some(pcm) = pcm.or_else(|| bank.before(&v.1, Heard::plain())) else { continue };
            let at = frame - c.start as f64;
            let gain = c.get(Param::Volume, at) * c.fade(at.clamp(0.0, c.len as f64)) * from_db(c.gain) * t.value(Lane::Volume, frame);
            // at another speed more or less of it, and backwards what lies before
            let ends = [at, at + p.fps.f64() * CHUNK as f64 / SR as f64].map(|t| c.sample_at(t, p.fps).max(0) as usize);
            let (from, to) = (ends[0].min(ends[1]), ends[0].max(ends[1]) + 1);
            let all = pcm.samples();
            let top = all[from.min(all.len())..to.min(all.len())].iter().flatten().map(|v| v.unsigned_abs()).max().unwrap_or(0);
            if top as f32 / 32768.0 * pcm.gain * gain > HEARD {
                out = Some(true);
            }
        }
        out
    }

    /// Lower a strip by `duck`, then hand its sound to where it goes.
    fn pass(&mut self, p: &Project, i: usize, at: i64, duck: (f32, f32), meters: Option<&Meters>) {
        let t = p.strip(i).unwrap();
        let s = &mut self.strips[i];
        if s.peak > 0.0 {
            let some = if duck == (1.0, 1.0) { 0 } else { s.pairs };
            for b in &mut s.buf[..some] {
                for (j, v) in b.iter_mut().enumerate() {
                    let g = ramp(duck, j);
                    *v = [v[0] * g, v[1] * g];
                }
            }
            if let Some(m) = meters {
                m.peak(at, i + 1, &tops(&s.buf[..s.pairs])[..2 * s.pairs]);
            }
        }
        let mut s = std::mem::take(&mut self.strips[i]);
        s.follow_ways(p, t);
        let only = self.part.as_ref().and_then(|p| p.only);
        for w in &mut s.ways {
            if p.bus(w.to).is_none() && only.is_some_and(|o| o != i) {
                continue;
            }
            let send = t.sends.iter().find(|x| x.to == w.to).filter(|_| w.to != t.out);
            let target = match send {
                _ if !t.goes().any(|to| to == w.to) || !p.passes(t, w.to) => 0.0,
                Some(x) => x.level.at(at as f64 / SR as f64 * p.fps.f64()).clamp(0.0, LOUDEST),
                None => 1.0,
            };
            let gain = if s.fresh { (target, target) } else { w.gain.to(target) };
            w.gain.0 = gain.1;
            let from = if send.is_some_and(|x| x.pre) { &s.pre } else { &s.buf };
            let silent = s.idle || (s.peak == 0.0 && !send.is_some_and(|x| x.pre)) || gain == (0.0, 0.0);
            let waits = self.plan.lead[i] - self.plan.at(p, w.to).min(self.plan.lead[i]);
            if silent && w.waits.is_empty() {
                continue;
            }
            let mut nobody = false;
            let (out, fed) = match p.bus(w.to) {
                Some(b) => {
                    let s = &mut self.strips[p.tracks.len() + b];
                    (&mut s.input[..], &mut s.fed)
                }
                None => (&mut self.out[..], &mut nobody),
            };
            *fed = true;
            let late = if waits > 0 {
                let mut now = silence();
                if !silent {
                    now[..s.pairs].copy_from_slice(&from[..s.pairs]);
                }
                w.waits.push_back(now);
                if w.waits.len() <= waits {
                    continue;
                }
                w.waits.pop_front()
            } else {
                w.waits.clear();
                None
            };
            if waits == 0 && silent {
                continue;
            }
            let from = late.as_ref().unwrap_or(from);
            for (o, b) in out.iter_mut().zip(&from[..s.pairs]) {
                if gain == (1.0, 1.0) {
                    o.iter_mut().zip(b).for_each(|(o, v)| *o = [o[0] + v[0], o[1] + v[1]]);
                } else {
                    for (j, (o, v)) in o.iter_mut().zip(b).enumerate() {
                        let g = ramp(gain, j);
                        *o = [o[0] + v[0] * g, o[1] + v[1] * g];
                    }
                }
            }
        }
        s.fresh = false;
        self.strips[i] = s;
    }
}

/// the loudest sample of every speaker
fn tops(b: &[Chunk]) -> Wide {
    let mut top = [0.0; 2 * PAIRS];
    for (p, b) in b.iter().enumerate() {
        for v in b {
            top[2 * p] = v[0].abs().max(top[2 * p]);
            top[2 * p + 1] = v[1].abs().max(top[2 * p + 1]);
        }
    }
    top
}

impl Strip {
    /// Effects, fader and pan of one strip into `buf`. `fill` puts its sound there and says whether there was any.
    fn run(&mut self, p: &Project, t: &Track, frame: f64, work: &impl Fn(usize, Work), fill: impl FnOnce(&mut Pairs, &mut usize) -> bool) {
        let heard = p.hears(t);
        let volume = if heard { t.value(Lane::Volume, frame) } else { 0.0 };
        let side = t.value(Lane::Pan, frame);
        let [l, r] = pan(side).map(|g| g * volume);
        let gain = [l, r, volume];
        if self.fresh {
            self.gain = gain.map(Glide);
        }
        self.peak = 0.0;
        self.idle = true;
        let gain: [(f32, f32); 3] = std::array::from_fn(|i| self.gain[i].to(gain[i]));
        let pre = heard && t.sends.iter().any(|s| s.pre);
        if gain == [(0.0, 0.0); 3] && !pre {
            self.chain = None;
            self.quiet = usize::MAX / 2;
            return;
        }
        self.buf[..self.pairs].fill([[0.0; 2]; CHUNK]);
        self.pairs = 1;
        let speaks = || t.effects.iter().any(|e| !e.off && e.at(frame).speaks());
        if fill(&mut self.buf, &mut self.pairs) || speaks() {
            self.quiet = 0;
        } else if self.quiet > SR as usize * 5 / 2 {
            // The longest echo is over too. Effects begin anew, or what goes by the time would go on from here later.
            self.chain = None;
            return;
        }
        self.idle = false;
        let at = (frame / p.fps.f64() * SR as f64).round() as i64;
        let chain = self.chain.get_or_insert_with(|| Chain::new(&t.effects, at));
        let fade = if chain.fits(&t.effects) {
            chain.run(&t.effects, frame, &mut self.buf[..self.pairs], 0..t.effects.len(), work);
            self.fade.to(1.0)
        } else {
            chain.run_old(&mut self.buf[..self.pairs]);
            *chain = Chain::new(&t.effects, at);
            (std::mem::replace(&mut self.fade.0, 0.0), 0.0)
        };
        if self.buf[..self.pairs].iter().any(|b| peak(b) > 1e-5) {
            self.quiet = 0;
        } else {
            self.quiet += CHUNK;
        }
        if pre {
            self.pre = self.buf.clone();
        }
        if gain != [(1.0, 1.0); 3] || fade != (1.0, 1.0) {
            for (k, b) in self.buf[..self.pairs].iter_mut().enumerate() {
                let [l, r] = if k == 1 { [gain[2]; 2] } else { [gain[0], gain[1]] };
                for (i, v) in b.iter_mut().enumerate() {
                    let f = ramp(fade, i);
                    *v = [v[0] * ramp(l, i) * f, v[1] * ramp(r, i) * f];
                }
            }
        }
        if p.speakers.wide() {
            // zero what the last chunk left there
            self.buf[self.pairs..].fill([[0.0; 2]; CHUNK]);
            self.pairs = p.speakers.pairs();
            let place = Place { back: t.value(Lane::Back, frame), ..t.place };
            self.placer.run(Spot::new(place, side, p.speakers), &mut self.buf);
        }
        self.peak = self.buf[..self.pairs].iter().fold(0.0, |m, b| m.max(peak(b)));
    }

    /// Keep one way for the bus and each send. One that is no longer wanted fades out first.
    fn follow_ways(&mut self, p: &Project, t: &Track) {
        self.ways.retain(|w| {
            let wanted = t.goes().any(|to| to == w.to);
            wanted || (w.gain.0 > 0.0 && (w.to == 0 || p.bus(w.to).is_some()))
        });
        for to in t.goes() {
            if !self.ways.iter().any(|w| w.to == to) {
                self.ways.push(Way { to, gain: Glide(0.0), waits: VecDeque::new() });
            }
        }
    }

    /// gain at both ends of this chunk
    fn ducked(&mut self, d: &Duck, heard: bool) -> (f32, f32) {
        self.calm = if heard { 0 } else { self.calm + STEP };
        // stay down between two words
        let to = if !d.by.is_empty() && self.calm < SR / 4 { -d.how.amount } else { 0.0 };
        let from = if self.duck.is_nan() { to } else { self.duck };
        let time = if to > from { d.how.down } else { d.how.up };
        // three times the constant is where the ear takes it as done
        self.duck = to + (from - to) * (-(CHUNK as f32) * 3.0 / (time * SR as f32)).exp();
        if (self.duck - to).abs() < 0.01 {
            self.duck = to;
        }
        (from_db(-from), from_db(-self.duck))
    }
}
