//! The clips of a track: their place in the source, fades, gain, and effects of their own.
use crate::audio::stretch::{Sound, Stretch};
use crate::audio::*;
use crate::model::*;
use std::collections::HashMap;

/// clip edges with silence next to them fade this many samples, a cut through a wave clicks
const EDGE: i64 = 128;
const STEP: i64 = CHUNK as i64;

/// a clip on the time of the project, in samples
struct Piece<'a> {
    p: &'a Project,
    c: &'a Clip,
    from: i64,
    end: i64,
    /// transitions let it begin before its start, and play on after its end
    early: i64,
    last: i64,
    /// Frames of the transition at the start and of the one after it, each before and after the cut.
    lead: Option<(i64, i64)>,
    next: Option<(i64, i64)>,
    open: bool,
    shut: bool,
    fps: Fps,
    /// sample of the source at the start
    first: i64,
}

impl<'a> Piece<'a> {
    fn new(p: &'a Project, track: &'a Track, i: usize) -> Piece<'a> {
        let c = &track.clips[i];
        let after = track.clips.get(i + 1).filter(|n| n.start == c.end() && !n.off);
        let some = |t: (i64, i64)| Some(t).filter(|t| t.0 + t.1 > 0);
        let next = after.and_then(|_| some(track.around(i + 1)));
        let before = track.touching(i);
        let lead = before.and_then(|_| some(track.around(i)));
        // without footage there is no sound either, it begins and ends where the file does
        let missing = p.missing(track, i);
        let (early, late) = (lead.map_or(0, |t| t.0 - missing.0), next.map_or(0, |t| t.1 - p.missing(track, i + 1).1));
        // A timeline that is heard from its first moment, or to its last, has the short fades at its edges in it already.
        let whole = p.media_of(c).filter(|m| m.is_line() && !c.remapped()).map_or([false; 2], |m| {
            let (a, b) = c.part(p.fps);
            let ends = [a < 1e-4, b > m.dur - 1e-4];
            if c.reverse { [ends[1], ends[0]] } else { ends }
        });
        Piece {
            p,
            c,
            from: p.fps.sample(c.start),
            end: p.fps.sample(c.end()),
            early: p.fps.sample(c.start - early),
            last: p.fps.sample(c.end() + late),
            lead,
            next,
            open: !whole[0] && (missing.0 > 0 || lead.is_none() && !before.is_some_and(|b| p.sounds(b))),
            shut: !whole[1] && (next.is_some_and(|t| late < t.1) || next.is_none() && !after.is_some_and(|n| p.sounds(n))),
            fps: p.fps,
            first: (c.src_in * SR as f64).round() as i64,
        }
    }
    /// left, right and what is in the middle, from volume, pan and fades
    fn gain(&self, s: i64) -> [f32; 3] {
        let c = self.c;
        let t = (s - self.from) as f64 / SR as f64 * self.fps.f64();
        // no ears here: a sound that is not decoded yet would change the result, see `Slot::heard`
        let value = |v| self.p.value(c, v, t, &|_, _| None);
        let mut g = value(Param::Volume) * c.fade(t.clamp(0.0, c.len as f64));
        if let Some((a, b)) = self.lead.filter(|l| t < l.1 as f64) {
            g *= ((t + a as f64) as f32 / (a + b) as f32 * std::f32::consts::FRAC_PI_2).sin().max(0.0);
        }
        if let Some((a, b)) = self.next.filter(|n| t >= (c.len - n.0) as f64) {
            g *= ((t - (c.len - a) as f64) as f32 / (a + b) as f32 * std::f32::consts::FRAC_PI_2).cos().max(0.0);
        }
        if self.open {
            g *= ((s - self.early) as f32 / EDGE as f32).min(1.0);
        }
        if self.shut {
            g *= ((self.last - s) as f32 / EDGE as f32).clamp(0.0, 1.0);
        }
        if c.remapped() {
            // held on one moment there is nothing to hear
            g *= (c.rate(t, self.fps).abs() as f32 / 0.08).min(1.0);
        }
        let [l, r] = pan(value(Param::Pan));
        [l * g, r * g, g]
    }
    /// `f` gets every sample of the clip in the chunk at `at`, with its gain
    fn each(&self, at: i64, mut f: impl FnMut(i64, [f32; 3])) {
        let (a, b) = (self.early.max(at), self.last.min(at + STEP));
        // gain once per short step counted from the start of the clip, straight lines between
        let mut s = self.from + (a - self.from).div_euclid(64) * 64;
        if s >= b {
            return;
        }
        let mut g0 = self.gain(s);
        while s < b {
            let e = (s + 64).min(self.last);
            let g1 = self.gain(e);
            for j in s.max(a)..e.min(b) {
                let x = (j - s) as f32 / (e - s) as f32;
                f(j, std::array::from_fn(|k| g0[k] + (g1[k] - g0[k]) * x));
            }
            (s, g0) = (e, g1);
        }
    }
    /// which sample of the file plays at `j` at normal speed
    fn source(&self, j: i64) -> i64 {
        self.first + if self.c.reverse { self.end - 1 - j } else { j - self.from }
    }
    /// the same at any speed, between two samples too
    fn place(&self, j: f64) -> f64 {
        self.c.moment((j - self.from as f64) / SR as f64 * self.fps.f64(), self.fps) * SR as f64
    }
}

/// a decoded sound and where its channels go
struct Source<'a> {
    sound: Sound<'a>,
    side: Channel,
    /// channel of the file and speaker, for more than plain stereo
    wide: Vec<(usize, usize)>,
}

impl<'a> Source<'a> {
    fn new(p: &Project, c: &Clip, pcm: &'a Pcm) -> Source<'a> {
        let n = pcm.channels;
        let wide = if !c.route.is_empty() {
            let mono = p.speakers == Speakers::Mono;
            // the single speaker is both sides until the end
            let to = |i: usize| if mono { vec![0, 1] } else { vec![i] };
            let ways = c.route.iter().take(p.speakers.channels()).enumerate().filter(|(_, from)| (1..=n).contains(&(**from as usize)));
            ways.flat_map(|(i, from)| to(i).into_iter().map(|to| (*from as usize - 1, to))).collect()
        } else if n > 2 {
            // the only surround speakers of 5.1 stand where 7.1 has its sides
            let to = |s: usize| match p.speakers {
                Speakers::Seven if n < 8 && s >= 4 => s + 2,
                Speakers::Five if s >= 6 => s - 2,
                _ => s,
            };
            home(n).iter().enumerate().map(|(i, s)| (i, to(*s))).collect()
        } else {
            vec![]
        };
        Source { sound: Sound { all: pcm.all(), channels: n }, side: c.side, wide }
    }
    fn plain(&self) -> bool {
        self.sound.channels == 2 && self.wide.is_empty()
    }
    /// what goes to the two speakers of a plain sound
    fn stereo(&self, v: &[f32]) -> [f32; 2] {
        match self.side {
            Channel::Both => [v[0], v[1]],
            Channel::Left => [v[0]; 2],
            Channel::Right => [v[1]; 2],
        }
    }

    /// What pieces that were cut from one play in the chunk at `at`, all channels of a moment after the other, before
    /// any gain. Nothing before `start`. `voice` belongs to these pieces and remembers how their sound is put together.
    fn line(&self, voice: &mut Stretch, pieces: &[Piece], at: i64, start: i64, way: i64) -> Vec<f32> {
        let n = self.sound.channels;
        let mut out = vec![0f32; STEP as usize * n];
        let (a, b) = (start.max(at), pieces[pieces.len() - 1].last.min(at + STEP));
        if a >= b {
            return out;
        }
        if pieces[0].c.pitch() == Pitch::Kept {
            let piece = |j: f64| &pieces[pieces.partition_point(|x| x.from as f64 <= j).max(1) - 1];
            let part = &mut out[(a - at) as usize * n..(b - at) as usize * n];
            // in the order it is heard, which is the other way round when it is played backwards
            voice.fill(self.sound, if way < 0 { 1 - b } else { a }, part, |x| piece(x * way as f64).place(x * way as f64));
            if way < 0 {
                let all = part.len() / n;
                (0..all / 2).for_each(|i| (0..n).for_each(|c| part.swap(i * n + c, (all - 1 - i) * n + c)));
            }
            return out;
        }
        for (i, x) in pieces.iter().enumerate() {
            let from = if i == 0 { a } else { a.max(x.from) };
            let to = pieces.get(i + 1).map_or(b, |n| b.min(n.from));
            let mut bent = (i64::MIN, 0.0, 0.0);
            for j in from..to {
                let o = &mut out[(j - at) as usize * n..][..n];
                if x.c.pitch() == Pitch::Plain {
                    if let Some(v) = self.sound.moment(x.source(j)) {
                        o.iter_mut().zip(v).for_each(|(o, v)| *o = *v as f32);
                    }
                    continue;
                }
                // a straight line for a short step, counted from the start of the clip
                let s = x.from + (j - x.from).div_euclid(64) * 64;
                if bent.0 != s {
                    let p = x.place(s as f64);
                    bent = (s, p, (x.place(s as f64 + 64.0) - p) / 64.0);
                }
                self.sound.read(bent.1 + bent.2 * (j - s) as f64, bent.2, o);
            }
        }
        out
    }
    /// pairs of speakers it needs
    fn pairs(&self) -> usize {
        self.wide.iter().map(|(_, to)| to / 2 + 1).max().unwrap_or(1)
    }
}

/// the effects of one clip, or of several that were cut from one
struct Running {
    /// the first of them
    id: Id,
    chain: Chain,
    used: bool,
    pairs: usize,
}

/// what the clips of a track remember from one chunk to the next
#[derive(Default)]
pub struct ClipChains {
    chains: Vec<Running>,
    /// how the sound of clips is put together that keep their pitch at another speed, by the first of those cut from one
    voices: HashMap<Id, (Stretch, bool)>,
}

/// does `b` go on where `a` ends as if there was no cut, so its effects can too
fn joined(a: &Clip, b: &Clip, fps: Fps) -> bool {
    let same = a.end() == b.start && a.kind == b.kind && a.speed == b.speed && a.reverse == b.reverse && a.tape == b.tape;
    let same = same && a.ramp == b.ramp && a.remapped() == b.remapped();
    let sound = a.sound == b.sound
        && a.side == b.side
        && a.route == b.route
        && a.muted == b.muted
        && a.off == b.off
        && a.repairs == b.repairs
        && b.trans.is_none();
    let goes_on = (a.moment(a.len as f64, fps) - b.moment(0.0, fps)).abs() < 0.001;
    let kinds = |c: &Clip| c.sound_effects.iter().map(|e| std::mem::discriminant(&e.fx)).collect::<Vec<_>>();
    same && sound && goes_on && kinds(a) == kinds(b)
}

impl ClipChains {
    /// Add the clips of a track, true when there was one. Backwards the chunk is still the way it lies in the project.
    #[allow(clippy::too_many_arguments)]
    pub fn add(
        &mut self,
        p: &Project,
        track: &Track,
        bank: &Bank,
        (at, way): (i64, i64),
        out: &mut Pairs,
        pairs: &mut usize,
        ready: &mut bool,
        work: &impl Fn(Id, usize, Work),
    ) -> bool {
        let to = at + STEP;
        let mut any = false;
        self.chains.iter_mut().for_each(|r| r.used = false);
        self.voices.values_mut().for_each(|v| v.1 = false);
        let first = track.clips.partition_point(|c| p.fps.sample(c.end()) <= at);
        // ponytail: the echo of a clip is lost once 16 more have ended after it
        let mut i = first.saturating_sub(if track.clips.iter().any(|c| !c.sound_effects.is_empty()) { 16 } else { 1 });
        while let Some(c) = track.clips.get(i) {
            let k = i;
            i += 1;
            if p.fps.sample(c.start - track.lead(k)) >= to {
                break;
            }
            if !p.sounds(c) {
                continue;
            }
            let Some(m) = p.media_of(c) else { continue };
            let mut head = k;
            if !c.sound_effects.is_empty() || c.pitch() == Pitch::Kept {
                // all that was cut from one piece at once
                let clips = &track.clips;
                while head > 0 && joined(&clips[head - 1], &clips[head], p.fps) {
                    head -= 1;
                }
                while clips.get(i).is_some_and(|n| joined(&clips[i - 1], n, p.fps)) {
                    i += 1;
                }
            }
            if !c.sound_effects.is_empty() {
                any |= self.through(p, track, bank, m, head..i, (at, way), out, pairs, ready, work);
                continue;
            }
            let pieces: Vec<Piece> = (head..i).map(|i| Piece::new(p, track, i)).collect();
            if pieces[pieces.len() - 1].last <= at {
                continue;
            }
            any = true;
            let how = Heard::mixed(p, m, c);
            let Some(pcm) = bank.start(p, m, how, &c.repairs).or_else(|| bank.before(m, how)) else {
                *ready &= bank.error(m, how).is_some();
                continue;
            };
            let source = Source::new(p, c, &pcm);
            *pairs = (*pairs).max(source.pairs());
            let voice = self.voices.entry(pieces[0].c.id).or_default();
            voice.1 = true;
            let n = source.sound.channels;
            let line = source.line(&mut voice.0, &pieces, at, pieces[0].early, way);
            for x in &pieces {
                let level = if x.c.gain == 0.0 { 1.0 } else { from_db(x.c.gain) } * pcm.gain / 32768.0;
                if source.plain() {
                    let out = &mut out[0];
                    x.each(at, |j, g| {
                        let i = (j - at) as usize;
                        let (v, o) = (source.stereo(&line[i * n..]), &mut out[i]);
                        *o = [o[0] + v[0] * (g[0] * level), o[1] + v[1] * (g[1] * level)];
                    });
                } else {
                    x.each(at, |j, g| {
                        let i = (j - at) as usize;
                        for &(from, to) in &source.wide {
                            let g = if to / 2 == 1 { g[2] } else { g[to % 2] };
                            out[to / 2][i][to % 2] += line[i * n + from] * (g * level);
                        }
                    });
                }
            }
        }
        self.chains.retain(|r| r.used);
        self.voices.retain(|_, v| v.1);
        any
    }

    /// Clips with effects of their own. The volume and the fades come before the first effect that echoes, so echoes
    /// ring on after the end, and after all the others, so a quieter clip is not squeezed less.
    #[allow(clippy::too_many_arguments)]
    fn through(
        &mut self,
        p: &Project,
        track: &Track,
        bank: &Bank,
        m: &Media,
        clips: std::ops::Range<usize>,
        (at, way): (i64, i64),
        out: &mut Pairs,
        pairs: &mut usize,
        ready: &mut bool,
        work: &impl Fn(Id, usize, Work),
    ) -> bool {
        let pieces: Vec<Piece> = clips.map(|i| Piece::new(p, track, i)).collect();
        let (head, end) = (pieces[0].c, &pieces[pieces.len() - 1]);
        let tail = (end.c.tail() * SR as f64) as i64;
        if end.last + tail <= at {
            return false;
        }
        let how = Heard::mixed(p, m, head);
        let Some(pcm) = bank.start(p, m, how, &head.repairs).or_else(|| bank.before(m, how)) else {
            *ready &= bank.error(m, how).is_some();
            return true;
        };
        let source = Source::new(p, head, &pcm);
        // the settings are those of the clip that is heard
        let now = pieces.iter().rev().find(|x| x.from <= at).unwrap_or(&pieces[0]).c;
        let effects = &now.sound_effects;
        let frame = at as f64 / SR as f64 * p.fps.f64() - now.start as f64;
        let split = effects.iter().position(|e| e.fx.tail() > 0.0).unwrap_or(effects.len());
        let (late, after) = (chain_late(effects) as i64, chain_late(&effects[split..]) as i64);

        let found = self.chains.iter().position(|r| r.id == head.id && r.chain.fits(effects));
        let n = found.unwrap_or_else(|| {
            self.chains.retain(|r| r.id != head.id);
            // what runs before it is heard counts, so that chance and slow waves are where they belong
            let first = at - (late + chain_warm(effects) as i64) * STEP;
            self.chains.push(Running { id: head.id, chain: Chain::new(effects, first), used: true, pairs: source.pairs() });
            self.chains.len() - 1
        });
        let run = &mut self.chains[n];
        run.used = true;
        let voice = self.voices.entry(head.id).or_default();
        voice.1 = true;
        // `k` chunks later for the ear
        let mut one = |k: i64, shown: bool| -> Box<Pairs> {
            let turn = |b: &mut Pairs| {
                if way < 0 {
                    b.iter_mut().for_each(|b| b.reverse());
                }
            };
            let mut b = silence();
            let from = at + (k + late) * STEP * way;
            // before the first one the file goes on, effects that have to swing in hear that
            let start = if k < 0 { i64::MIN } else { pieces[0].early };
            let n = source.sound.channels;
            let line = source.line(&mut voice.0, &pieces, from, start, way);
            for (x, piece) in pieces.iter().enumerate() {
                let level = if piece.c.gain == 0.0 { 1.0 } else { from_db(piece.c.gain) } * pcm.gain / 32768.0;
                for j in if x == 0 { start } else { piece.from }.max(from)..piece.last.min(from + STEP) {
                    let i = (j - from) as usize;
                    if source.plain() {
                        let v = source.stereo(&line[i * n..]);
                        b[0][i] = [b[0][i][0] + v[0] * level, b[0][i][1] + v[1] * level];
                    } else {
                        for &(c, to) in &source.wide {
                            b[to / 2][i][to % 2] += line[i * n + c] * level;
                        }
                    }
                }
            }
            turn(&mut b);
            let show = |fx, w| {
                if shown {
                    work(now.id, fx, w);
                }
            };
            run.chain.run(effects, frame, &mut b[..run.pairs], 0..split, &show);
            turn(&mut b);
            let mut quiet = silence();
            let from = at + (k + after) * STEP * way;
            for x in &pieces {
                x.each(from, |j, g| {
                    let i = (j - from) as usize;
                    for (pair, (o, b)) in quiet.iter_mut().zip(b.iter()).enumerate().take(run.pairs) {
                        let g = if pair == 1 { [g[2]; 2] } else { [g[0], g[1]] };
                        o[i] = [o[i][0] + b[i][0] * g[0], o[i][1] + b[i][1] * g[1]];
                    }
                });
            }
            turn(&mut quiet);
            run.chain.run(effects, frame, &mut quiet[..run.pairs], split..effects.len(), &show);
            turn(&mut quiet);
            quiet
        };
        let warm = chain_warm(effects) as i64;
        // one that is off still holds the sound back
        if found.is_none() {
            (-(late + warm)..0).for_each(|k| _ = one(k, false));
        }
        let mut done = one(0, true);
        let left = end.last + tail - at;
        if left < STEP && split < effects.len() {
            // whatever is left of the echo ends here
            done.iter_mut()
                .flat_map(|b| b.iter_mut().enumerate())
                .for_each(|(i, v)| *v = v.map(|x| x * (1.0 - i as f32 / left as f32).max(0.0)));
        }
        let used = run.pairs;
        *pairs = (*pairs).max(used);
        for (o, b) in out.iter_mut().zip(done.iter()).take(used) {
            o.iter_mut().zip(b).for_each(|(o, v)| *o = [o[0] + v[0], o[1] + v[1]]);
        }
        true
    }
}
