//! When something is hit in a part of the spectrum, for movements that start with it.
//! Everything is worked out from the bands of the files and the project around the moment, see drive.rs.
use super::drive::POWER;
use crate::audio::*;
use crate::model::*;
use std::ops::Range;

const RATE: f64 = 100.0;
const BACK: usize = 400;
const AROUND: usize = 100;
const WIDE: usize = 300;
const JUMP: f32 = 4.0;
const QUICK: usize = 5;
const SILENCE: f32 = -55.0;
const FAINT: f32 = 26.0;
const SPAN: f32 = 18.0;
const FALL: f32 = 50.0;

/// how much of each band is in a part of the spectrum
pub(super) fn share(tones: Tones) -> [f32; BANDS] {
    let (from, to) = tones.hz();
    let pos = |hz: f32| (hz / Tones::LOWEST).ln() / (Tones::HIGHEST / Tones::LOWEST).ln() * BANDS as f32;
    let (from, to) = (pos(from), pos(to));
    std::array::from_fn(|b| ((b as f32 + 1.0).min(to) - (b as f32).max(from)).clamp(0.0, 1.0))
}

fn db(power: f32) -> f32 {
    10.0 * power.max(1e-10).log10()
}

struct Course {
    db: Vec<f32>,
    sums: Vec<(f64, u32)>,
}

impl Course {
    fn new(db: Vec<f32>) -> Course {
        let mut sum = (0.0, 0);
        let add = |v: &f32| {
            if *v > SILENCE {
                sum = (sum.0 + *v as f64, sum.1 + 1);
            }
            sum
        };
        let sums = [(0.0, 0)].into_iter().chain(db.iter().map(add)).collect();
        Course { db, sums }
    }
    fn around(&self, i: usize, by: usize) -> Range<usize> {
        i.saturating_sub(by)..(i + by + 1).min(self.db.len())
    }
    /// the usual level around a step, or before it when that was higher
    fn usual(&self, i: usize) -> f32 {
        let mean = |r: Range<usize>| {
            let (a, b) = (self.sums[r.start], self.sums[r.end]);
            if b.1 > a.1 { ((b.0 - a.0) / (b.1 - a.1) as f64) as f32 } else { SILENCE }
        };
        mean(self.around(i, AROUND)).max(mean(i.saturating_sub(AROUND)..i.saturating_sub(QUICK)))
    }
    fn loudest(&self, i: usize) -> f32 {
        self.db[self.around(i, WIDE)].iter().fold(SILENCE, |a, v| a.max(*v))
    }
    /// what a hit has to reach
    fn line(&self, i: usize, rise: f32) -> f32 {
        (self.usual(i) + rise).max(self.loudest(i) - FAINT).max(SILENCE)
    }
    fn comes(&self, i: usize, rise: f32) -> bool {
        let before = &self.db[i.saturating_sub(QUICK)..=i];
        self.db[i] - before.iter().fold(f32::MAX, |a, v| a.min(*v)) >= JUMP && self.db[i] >= self.line(i, rise)
    }
    /// does a hit begin here, not in the steps right after one
    fn hit(&self, i: usize, rise: f32) -> bool {
        self.comes(i, rise) && !(1..=3).any(|d| i >= d && self.comes(i - d, rise))
    }
    fn top(&self, i: usize) -> f32 {
        self.db[i..(i + 6).min(self.db.len())].iter().fold(SILENCE, |a, v| a.max(*v))
    }
}

impl Bank {
    pub fn ask(&self, p: &Project, what: Ask, t: f64, wait: bool) -> Result<Sounding, Wait> {
        match what {
            Ask::Level(hear, tones, smooth) => self.level(p, hear, tones, smooth, t, wait).map(Sounding::level),
            Ask::Hit(hear, tones, rise) => self.last_hit(p, hear, tones, rise, t, wait),
        }
    }

    fn part(&self, p: &Project, hear: Hear, tones: Tones, from: i64, count: usize, wait: bool) -> Result<Course, Wait> {
        let share = share(tones);
        let mut power = vec![0f32; count];
        self.course(p, hear, from, count, wait, &mut |i, bands, gain| {
            power[i] += bands.iter().zip(&share).map(|(v, s)| if *s > 0.0 { POWER[*v as usize] * s } else { 0.0 }).sum::<f32>() * gain;
        })?;
        Ok(Course::new(power.into_iter().map(db).collect()))
    }

    /// how loud it is every 10 ms around `t`, the line a hit has to reach, and whether there is a hit.
    pub fn hits_around(&self, p: &Project, hear: Hear, tones: Tones, rise: f32, t: f64, secs: f64) -> Result<Vec<(f32, f32, bool)>, Wait> {
        let (now, half) = ((t / p.fps.f64() * RATE).floor() as i64, (secs / 2.0 * RATE) as i64);
        let from = (now - half - WIDE as i64).max(0);
        let c = self.part(p, hear, tones, from, (now + half + WIDE as i64 + 1 - from).max(1) as usize, false)?;
        let one = |i: usize| (c.db[i], c.line(i, rise), c.hit(i, rise));
        let none = (SILENCE, SILENCE, false);
        Ok((now - half..=now + half).map(|k| usize::try_from(k - from).ok().filter(|_| k >= 0).map_or(none, one)).collect())
    }

    fn last_hit(&self, p: &Project, hear: Hear, tones: Tones, rise: f32, t: f64, wait: bool) -> Result<Sounding, Wait> {
        let now = (t / p.fps.f64() * RATE).floor() as i64;
        let from = (now - (BACK + WIDE) as i64).max(0);
        let c = self.part(p, hear, tones, from, (now + WIDE as i64 + 1 - from).max(1) as usize, wait)?;
        let i = (now - from).max(0) as usize;
        let mut out = Sounding { loud: c.db[i], line: c.line(i, rise), ..Sounding::level(0.0) };
        if let Some(h) = (i.saturating_sub(BACK)..=i).rev().find(|h| c.hit(*h, rise)) {
            out.since = (t / p.fps.f64() - (from + h as i64) as f64 / RATE).max(0.0) as f32;
            out.strength = 10f32.powf((c.top(h) - c.loudest(h)) / 50.0);
        }
        let env = (0..=60.min(i)).map(|d| c.db[i - d] - FALL * d as f32 / RATE as f32).fold(SILENCE, f32::max);
        out.level = ((env - (c.loudest(i).max(SILENCE + SPAN) - SPAN)) / SPAN).clamp(0.0, 1.0);
        Ok(out)
    }

    /// Everything heard in `count` steps from `from`: `add` gets each step, the bands of one sound and its power gain.
    /// ponytail: a crossfade counts as a cut, and track effects do not count
    fn course(
        &self,
        p: &Project,
        what: Hear,
        from: i64,
        count: usize,
        wait: bool,
        add: &mut dyn FnMut(usize, &[u8; BANDS], f32),
    ) -> Result<(), Wait> {
        let frame = |step: i64| step as f64 / RATE * p.fps.f64();
        let (first, last) = (frame(from), frame(from + count as i64));
        for track in &p.tracks {
            let Some(volume) = loudness_of(p, what, track) else { continue };
            for c in track.clips.iter().filter(|c| (c.start as f64) < last && c.end() as f64 > first) {
                if !means(what, c) || c.freeze {
                    continue;
                }
                let Some(m) = p.media_of(c).filter(|m| m.audio) else { continue };
                let Some(pcm) = self.sound(p, m, c, wait) else {
                    if self.error(m, Heard::by(c)).is_some() {
                        continue;
                    }
                    return Err(Wait);
                };
                let bands = pcm.bands(wait).ok_or(Wait)?;
                let steps = ((c.start as f64 - first) / p.fps.f64() * RATE).ceil().max(0.0) as usize;
                for i in steps..count {
                    let t = frame(from + i as i64) - c.start as f64;
                    if t >= c.len as f64 {
                        break;
                    }
                    let Some(row) = usize::try_from(c.sample_at(t, p.fps) / (SR / RATE as i64)).ok().and_then(|k| bands.get(k)) else {
                        continue;
                    };
                    let own = if matches!(what, Hear::Clip(_)) { 1.0 } else { volume * c.get(Param::Volume, t) * c.fade(t) };
                    let gain = (own * pcm.gain).powi(2);
                    // on a tape that runs faster every tone moves up some bands
                    let high = if c.pitch() == Pitch::Along { c.rate(t, p.fps).abs().clamp(0.01, 100.0) as f32 } else { 1.0 };
                    match (high.ln() / (Tones::HIGHEST / Tones::LOWEST).ln() * BANDS as f32).round() as i32 {
                        0 => add(i, row, gain),
                        up => {
                            let moved =
                                std::array::from_fn(|b| usize::try_from(b as i32 - up).ok().and_then(|b| row.get(b)).copied().unwrap_or(0));
                            add(i, &moved, gain)
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// The part of the spectrum where hits stand out most between two frames, and half of how far they do. None when nothing does. Waits for the sound.
    pub fn stands_out(&self, p: &Project, what: Hear, (a, b): (i64, i64)) -> Option<(Tones, f32)> {
        let step = |f: i64| (p.fps.secs(f) * RATE) as i64;
        // ten minutes of a song say enough
        let (from, count) = (step(a).max(0), (step(b) - step(a).max(0)).clamp(0, 60_000) as usize);
        let mut power = vec![[0f32; BANDS]; count];
        self.course(p, what, from, count, true, &mut |i, bands, gain| {
            power[i].iter_mut().zip(bands).for_each(|(o, v)| *o += POWER[*v as usize] * gain);
        })
        .ok()?;
        let course = |r: Range<usize>| Course::new(power.iter().map(|x| db(x[r.clone()].iter().sum())).collect());
        let mix = course(0..BANDS);
        let look = |r: &Range<usize>| stand(&course(r.clone()), &mix);
        // about an octave
        const PART: usize = 5;
        let all = (0..=BANDS - PART).map(|b| b..b + PART).map(|r| (look(&r), r));
        let ((mut score, mut out), mut r) = all.max_by(|a, b| a.0.0.total_cmp(&b.0.0))?;
        if score <= 0.0 {
            return None;
        }
        for _ in 0..12 {
            let wider = [r.start.saturating_sub(1)..r.end, r.start..(r.end + 1).min(BANDS)];
            let best = wider.into_iter().filter(|w| *w != r).map(|w| (look(&w), w)).max_by(|a, b| a.0.0.total_cmp(&b.0.0));
            match best {
                Some(((s, o), w)) if s >= score * 1.005 => ((score, out), r) = ((s, o), w),
                _ => break,
            }
        }
        let hz = |b: usize| Tones::LOWEST * (Tones::HIGHEST / Tones::LOWEST).powf(b as f32 / BANDS as f32);
        Some((Tones::From(hz(r.start).round(), hz(r.end).round()), (out / 2.0).clamp(4.0, 15.0).round()))
    }
}

/// How good the hits of a part of the spectrum are to move by, and by how many dB they stand out. `mix` is all that sounds.
fn stand(c: &Course, mix: &Course) -> (f32, f32) {
    let hits: Vec<usize> = (0..c.db.len()).filter(|i| c.hit(*i, 6.0)).collect();
    if hits.len() < 4 {
        return (0.0, 0.0);
    }
    let middle = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    };
    let out = middle(hits.iter().map(|i| c.top(*i) - c.usual(*i)).collect());
    // hats stand out more, but count as the beat only when nothing heavier has hits
    let heavy = 10f32.powf((middle(hits.iter().map(|i| c.top(*i) - mix.loudest(*i)).collect()) + 10.0).min(0.0) / 20.0);
    let mut on = vec![false; c.db.len() + 1];
    hits.iter().flat_map(|i| i.saturating_sub(2)..=(i + 2).min(c.db.len())).for_each(|i| on[i] = true);
    let again = |lag: usize| hits.iter().filter(|i| on.get(*i + lag) == Some(&true)).count() as f32 / hits.len() as f32;
    let regular = (20..200).map(again).fold(0.0, f32::max);
    let rate = hits.len() as f32 / (c.db.len() as f32 / 100.0);
    let often = (rate / 0.4).min(2.5 / rate).min(1.0);
    (out.min(30.0) * (0.2 + 0.8 * regular * regular) * often * heavy, out)
}

/// the volume of a track for whoever listens, None when it is not meant
pub(super) fn loudness_of(p: &Project, what: Hear, track: &Track) -> Option<f32> {
    match what {
        Hear::Mix => p.hears(track).then(|| track.volume * p.master.volume),
        Hear::Track(id) => (track.id == id && id != 0).then_some(1.0),
        Hear::Clip(_) => Some(1.0),
    }
}

pub(super) fn means(what: Hear, c: &Clip) -> bool {
    match what {
        // all pieces of one that was cut
        Hear::Clip(id) => c.id == id || c.family() == id,
        _ => !c.muted && !c.off,
    }
}
