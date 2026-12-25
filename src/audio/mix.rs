use crate::audio::stretch::{Stretch, between};
use crate::audio::*;
use crate::model::*;
use std::collections::HashMap;
use std::sync::Arc;

/// The mix is made in pieces of this size, whatever size is asked for. Gains and effects then never
/// depend on how the player or the export cut up the time.
pub const CHUNK: usize = 256;

/// clip edges with silence next to them fade this many samples, a cut through a wave clicks
const EDGE: i64 = 128;

/// a level that counts as sounding, for ducking
const HEARD: f32 = 0.008;

/// the sound of one track with everything it remembers
struct Strip {
    buf: Box<Chunk>,
    /// None: start with fresh effects
    chain: Option<Vec<Stage>>,
    /// clips that keep their pitch at another speed
    voices: HashMap<Id, Stretch>,
    /// left and right, from fader and pan
    gain: [Glide; 2],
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
}

impl Default for Strip {
    fn default() -> Self {
        Strip {
            buf: Box::new([[0.0; 2]; CHUNK]),
            chain: None,
            voices: HashMap::new(),
            gain: [Glide(0.0); 2],
            fade: Glide(1.0),
            duck: f32::NAN,
            calm: i64::MAX / 2,
            quiet: usize::MAX / 2,
            peak: 0.0,
            fresh: true,
        }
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
    out: Box<Chunk>,
    used: usize,
    strips: Vec<Strip>,
    volume: Glide,
    limiter: Limiter,
    /// brings an export to its loudness, with it the limiter is always on
    pub boost: f32,
    meters: Option<Arc<Meters>>,
}

impl Mixer {
    pub fn new(meters: Option<Arc<Meters>>) -> Mixer {
        Mixer {
            next: i64::MIN,
            at: 0,
            way: 1,
            out: Box::new([[0.0; 2]; CHUNK]),
            used: CHUNK,
            strips: vec![],
            volume: Glide(1.0),
            limiter: Limiter::default(),
            boost: 1.0,
            meters,
        }
    }

    /// Mix the project from sample `at` into `out`, going forwards (`way` 1) or backwards (-1).
    /// False when a sound was not decoded yet.
    pub fn mix(&mut self, p: &Project, bank: &Bank, at: i64, way: i64, out: &mut [Frame]) -> bool {
        let mut ready = true;
        if at != self.next || way != self.way {
            *self = Mixer { at, way, boost: self.boost, volume: Glide(p.master.volume), ..Mixer::new(self.meters.take()) };
            if let Some(m) = &self.meters {
                m.clear();
            }
            ready &= self.chunk(p, bank);
            self.used = LATE;
        }
        self.next = at + out.len() as i64 * way;
        let mut out = out;
        while !out.is_empty() {
            if self.used == CHUNK {
                ready &= self.chunk(p, bank);
            }
            let n = out.len().min(CHUNK - self.used);
            let (now, rest) = out.split_at_mut(n);
            now.copy_from_slice(&self.out[self.used..self.used + n]);
            self.used += n;
            out = rest;
        }
        ready
    }

    fn chunk(&mut self, p: &Project, bank: &Bank) -> bool {
        let way = self.way;
        // backwards the clips are taken from the other side, effects always run with the ear
        let at = if way < 0 { self.at - CHUNK as i64 + 1 } else { self.at };
        let meters = self.meters.as_deref();
        let mut ready = true;
        self.out.fill([0.0; 2]);
        self.strips.resize_with(p.tracks.len(), Strip::default);
        for (i, (t, s)) in p.tracks.iter().zip(&mut self.strips).enumerate() {
            s.run(p, t, bank, (at, way), &mut ready, |fx, work| {
                if let Some(m) = meters {
                    m.work(at, i, fx, work);
                }
            });
        }
        for (i, t) in p.tracks.iter().enumerate() {
            let heard = !t.duck.by.is_empty()
                && p.tracks.iter().zip(&self.strips).any(|(k, s)| k.id != 0 && s.peak > HEARD && t.duck.by.contains(&k.id));
            let s = &mut self.strips[i];
            let duck = s.ducked(&t.duck, heard);
            if s.peak == 0.0 {
                continue;
            }
            let mut top = [0f32; 2];
            for (j, (v, o)) in s.buf.iter().zip(self.out.iter_mut()).enumerate() {
                let g = ramp(duck, j);
                for c in 0..2 {
                    let x = v[c] * g;
                    top[c] = top[c].max(x.abs());
                    o[c] += x;
                }
            }
            if let Some(m) = meters {
                m.peak(at, i + 1, top);
            }
        }
        let volume = self.volume.to(p.master.volume);
        for (i, v) in self.out.iter_mut().enumerate() {
            let g = ramp(volume, i) * self.boost;
            *v = v.map(|x| x * g);
        }
        let low = self.limiter.run(p.master.limiter || self.boost != 1.0, from_db(p.master.ceiling), &mut self.out);
        if let Some(m) = meters {
            let top = self.out.iter().fold([0f32; 2], |m, v| [m[0].max(v[0].abs()), m[1].max(v[1].abs())]);
            m.peak(at, 0, top);
            m.limited(at, -to_db(low));
        }
        self.at += CHUNK as i64 * way;
        self.used = 0;
        ready
    }
}

impl Strip {
    /// clips, effects, fader and pan of one track into `buf`
    fn run(&mut self, p: &Project, t: &Track, bank: &Bank, (at, way): (i64, i64), ready: &mut bool, work: impl Fn(usize, Work)) {
        let volume = if p.hears(t) { t.volume } else { 0.0 };
        let gain = pan(t.pan).map(|g| g * volume);
        if self.fresh {
            self.fresh = false;
            self.gain = gain.map(Glide);
        }
        self.peak = 0.0;
        let gain = [self.gain[0].to(gain[0]), self.gain[1].to(gain[1])];
        if gain == [(0.0, 0.0); 2] {
            self.chain = None;
            self.quiet = usize::MAX / 2;
            return;
        }
        self.buf.fill([0.0; 2]);
        if clips(p, t, bank, (at, way), &mut self.buf, &mut self.voices, ready) {
            self.quiet = 0;
        } else if self.quiet > SR as usize * 5 / 2 {
            return; // the longest echo is over too
        }
        if way < 0 {
            self.buf.reverse();
        }
        let fresh = || t.effects.iter().map(Stage::new).collect();
        let chain: &mut Vec<Stage> = self.chain.get_or_insert_with(fresh);
        let fits = chain.len() == t.effects.len() && chain.iter().zip(&t.effects).all(|(s, e)| s.fits(e));
        for (i, s) in chain.iter_mut().enumerate() {
            let e = if fits { t.effects[i] } else { s.now };
            let w = s.run(&e, &mut self.buf);
            work(i, w);
        }
        let fade = if fits { self.fade.to(1.0) } else { (std::mem::replace(&mut self.fade.0, 0.0), 0.0) };
        if !fits {
            *chain = fresh();
        }
        if peak(&self.buf[..]) > 1e-5 {
            self.quiet = 0;
        } else {
            self.quiet += CHUNK;
        }
        if gain != [(1.0, 1.0); 2] || fade != (1.0, 1.0) {
            for (i, v) in self.buf.iter_mut().enumerate() {
                let f = ramp(fade, i);
                *v = [v[0] * ramp(gain[0], i) * f, v[1] * ramp(gain[1], i) * f];
            }
        }
        self.peak = peak(&self.buf[..]);
    }

    /// gain at both ends of this chunk
    fn ducked(&mut self, d: &Duck, heard: bool) -> (f32, f32) {
        self.calm = if heard { 0 } else { self.calm + CHUNK as i64 };
        // stay down between two words
        let to = if !d.by.is_empty() && self.calm < SR / 4 { -d.amount } else { 0.0 };
        let from = if self.duck.is_nan() { to } else { self.duck };
        let time = if to > from { d.down } else { d.up };
        // three times the constant is where the ear takes it as done
        self.duck = to + (from - to) * (-(CHUNK as f32) * 3.0 / (time * SR as f32)).exp();
        if (self.duck - to).abs() < 0.01 {
            self.duck = to;
        }
        (from_db(-from), from_db(-self.duck))
    }
}

/// add the clips of a track, true when there was one
fn clips(
    p: &Project,
    track: &Track,
    bank: &Bank,
    (at, way): (i64, i64),
    out: &mut Chunk,
    voices: &mut HashMap<Id, Stretch>,
    ready: &mut bool,
) -> bool {
    // as it is, bent like a tape, or put together anew
    let plain = |c: &Clip| c.speed == 1.0 && !c.bent();
    let stretched = |c: &Clip| !plain(c) && !c.tape;
    let mut heard = vec![];
    let to = at + CHUNK as i64;
    let mut any = false;
    let first = track.clips.partition_point(|c| p.fps.sample(c.end()) <= at).saturating_sub(1);
    for (i, c) in track.clips.iter().enumerate().skip(first) {
        let (from, end) = (p.fps.sample(c.start), p.fps.sample(c.end()));
        if from >= to {
            break;
        }
        // a transition keeps the clip before it playing underneath
        let after = track.clips.get(i + 1).filter(|n| n.start == c.end());
        let next = after.and_then(|n| n.trans.map(|t| t.len.min(n.len)));
        // the grains of two clips do not fit together, so one goes over into the other
        let over = next.is_none() && stretched(c) && after.is_some_and(|n| p.sounds(n));
        let last = p.fps.sample(c.end() + next.unwrap_or(0)) + if over { EDGE } else { 0 };
        if last <= at || !p.sounds(c) {
            continue;
        }
        let Some(m) = p.media_of(c) else { continue };
        any = true;
        let Some(pcm) = bank.get(m, Heard::by(c)) else {
            *ready &= bank.error(m, Heard::by(c)).is_some();
            continue;
        };
        let pcm = pcm.samples();
        let first = (c.src_in * SR as f64).round() as i64;
        let place = |j: f64| c.moment((j - from as f64) / SR as f64 * p.fps.f64(), p.fps) * SR as f64;
        let before = track.before(i);
        let lead = if before.is_some() { c.trans.map_or(0, |t| t.len) } else { 0 };
        let open = lead == 0 && !before.is_some_and(|b| p.sounds(b) && !stretched(b));
        let shut = next.is_none() && !after.is_some_and(|n| p.sounds(n));
        let gain = |s: i64| {
            let t = (s - from) as f64 / SR as f64 * p.fps.f64();
            let mut g = c.get(Param::Volume, t) * c.fade(t.min(c.len as f64));
            if t < lead as f64 {
                g *= (t as f32 / lead as f32 * std::f32::consts::FRAC_PI_2).sin();
            }
            if let Some(n) = next.filter(|_| s >= end) {
                g *= ((t - c.len as f64) as f32 / n as f32 * std::f32::consts::FRAC_PI_2).cos().max(0.0);
            }
            if open {
                g *= ((s - from) as f32 / EDGE as f32).min(1.0);
            }
            if shut || over {
                g *= ((last - s) as f32 / EDGE as f32).clamp(0.0, 1.0);
            }
            if c.remapped() {
                // held on one moment there is nothing to hear
                g *= (c.rate(t, p.fps).abs() as f32 / 0.08).min(1.0);
            }
            pan(c.get(Param::Pan, t)).map(|x| x * g / 32768.0)
        };
        let (a, b) = (from.max(at), last.min(to));
        let mut voice = [[0f32; 2]; CHUNK];
        if stretched(c) {
            // in the order it is heard, which is the other way round when it is played backwards
            let voice = &mut voice[..(b - a) as usize];
            voices.entry(c.id).or_default().fill(pcm, if way < 0 { 1 - b } else { a }, voice, |x| place(x * way as f64));
            if way < 0 {
                voice.reverse();
            }
            heard.push(c.id);
        }
        // gain once per short step counted from the start of the clip, straight lines between
        let mut s = from + (a - from) / 64 * 64;
        let mut g0 = gain(s);
        while s < b {
            let e = (s + 64).min(last);
            let g1 = gain(e);
            let (p0, rate) =
                if plain(c) || !c.tape { (0.0, 0.0) } else { (place(s as f64), (place(e as f64) - place(s as f64)) / (e - s) as f64) };
            for j in s.max(a)..e.min(b) {
                let [l, r] = if plain(c) {
                    let k = first + if c.reverse { end - 1 - j } else { j - from };
                    let Some(v) = usize::try_from(k).ok().and_then(|k| pcm.get(k)) else { continue };
                    v.map(f32::from)
                } else if c.tape {
                    between(pcm, p0 + rate * (j - s) as f64, rate)
                } else {
                    voice[(j - a) as usize]
                };
                let v = match c.side {
                    Channel::Both => [l, r],
                    Channel::Left => [l, l],
                    Channel::Right => [r, r],
                };
                let x = (j - s) as f32 / (e - s) as f32;
                let o = &mut out[(j - at) as usize];
                o[0] += v[0] * (g0[0] + (g1[0] - g0[0]) * x);
                o[1] += v[1] * (g0[1] + (g1[1] - g0[1]) * x);
            }
            (s, g0) = (e, g1);
        }
    }
    voices.retain(|id, _| heard.contains(id));
    any
}
