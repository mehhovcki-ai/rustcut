//! Effects that have to hear a sound before they can work on it: what its noise is like, whether it hums, how loud a
//! voice is. This runs in the background, the answer is kept in the project.
use crate::audio::*;
use crate::model::*;
use std::sync::atomic::AtomicBool;

/// more is not needed to know a noise or a voice, in seconds, evenly spread
const ENOUGH: usize = 90;

/// A project in which nothing sounds but what reaches one effect.
fn before(p: &Project, whose: Whose, fx: usize) -> Option<Project> {
    let mut q = p.clone();
    q.master = Master { limiter: false, ..Default::default() };
    q.speakers = Speakers::Stereo;
    let bare = |t: &mut Track| {
        t.effects.truncate(fx);
        (t.volume, t.pan, t.mute, t.out, t.auto) = (1.0, 0.0, false, 0, Auto::default());
        t.sends.clear();
        t.duck.by.clear();
    };
    match whose {
        Whose::Strip(i) if i < p.tracks.len() => {
            let mut t = q.tracks.swap_remove(i);
            bare(&mut t);
            t.solo = false;
            (q.tracks, q.buses) = (vec![t], vec![]);
        }
        Whose::Strip(i) => {
            q.tracks.iter_mut().chain(&mut q.buses).for_each(|t| t.solo = false);
            let t = q.strip_mut(i)?;
            bare(t);
            t.solo = true;
        }
        Whose::Clip(id) => {
            let mut c = q.clip(id)?.clone();
            c.sound_effects.truncate(fx);
            (c.fade_in, c.fade_out, c.trans, c.muted, c.off) = (0, 0, None, false, false);
            c.params.clear();
            let clips = vec![c];
            (q.tracks, q.buses) = (vec![Track { clips, ..Track::new(TrackKind::Audio, String::new()) }], vec![]);
        }
    }
    Some(q)
}

/// seconds that are listened to at once
const PART: i64 = 3;

/// The sound between two frames, or all of it, piece by piece without the silence where there is nothing. When it is
/// longer than `enough` seconds only so much of it: its loudest places, or some that are evenly spread. With more than
/// two speakers every pair is heard for itself.
fn listen(
    p: &Project,
    bank: &Bank,
    range: Option<(i64, i64)>,
    enough: usize,
    loudest: bool,
    stop: &AtomicBool,
    mut hear: impl FnMut(&[Frame]),
) {
    let clips = || p.tracks.iter().flat_map(|t| &t.clips);
    let all = (clips().map(|c| c.start).min().unwrap_or(0), clips().map(|c| c.end()).max().unwrap_or(0));
    let (a, b) = range.unwrap_or(all);
    let (a, b) = (p.fps.sample(a), p.fps.sample(b));
    let part = SR * PART;
    let count = ((b - a) / part).max(1);
    let many = enough / PART as usize;
    let chosen: Vec<i64> = if count as usize <= many {
        (0..count).collect()
    } else if loudest {
        let mut by: Vec<(f32, i64)> = (0..count).map(|k| (highest(p, bank, a + k * part, part), k)).collect();
        by.sort_by(|a, b| b.0.total_cmp(&a.0));
        by.truncate(many);
        by.into_iter().map(|b| b.1).collect()
    } else {
        (0..count).step_by((count as usize).div_ceil(many)).collect()
    };
    let mut mixer = Mixer::new(None);
    for k in chosen {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let from = a + k * part;
        let to = if k + 1 == count { b } else { from + part };
        let n = p.speakers.channels().max(2);
        let mut piece = vec![0f32; (to - from).clamp(0, 2 * part) as usize * n];
        mixer.mix_to(p, bank, from, 1, &mut piece, n);
        for pair in 0..n / 2 {
            let own: Vec<Frame> = piece.chunks_exact(n).map(|v| [v[2 * pair], v[2 * pair + 1]]).collect();
            hear(&own.chunks(CHUNK).filter(|c| peak(c) > 1e-5).flatten().copied().collect::<Vec<_>>());
        }
    }
}

/// about how high the wave gets in `len` samples from `at` on, without mixing them
fn highest(p: &Project, bank: &Bank, at: i64, len: i64) -> f32 {
    let frame = |s: i64| s as f64 / SR as f64 * p.fps.f64();
    let (from, to) = (frame(at), frame(at + len));
    let mut top = 0f32;
    for c in p.tracks.iter().flat_map(|t| &t.clips).filter(|c| (c.start as f64) < to && c.end() as f64 > from && p.sounds(c)) {
        let Some(pcm) = p.media_of(c).and_then(|m| bank.sound(p, m, c, true)) else { continue };
        let place = |f: f64| (c.moment((f - c.start as f64).clamp(0.0, c.len as f64), p.fps) * SR as f64 / PEAK as f64).max(0.0) as usize;
        let (x, y) = (place(from), place(to));
        let (x, y) = (x.min(y), x.max(y).min(pcm.peaks.len().saturating_sub(1)));
        let own = pcm.peaks.get(x..=y).and_then(|v| v.iter().max()).copied().unwrap_or(0);
        top = top.max(own as f32 * from_db(c.gain));
    }
    top
}

/// Let an effect hear what reaches it and give it back with what it learned. `range` is a piece with nothing but noise,
/// without it the quietest moments are looked for. An error says in plain words what was missing.
pub fn learn(p: &Project, bank: &Bank, whose: Whose, fx: usize, range: Option<(i64, i64)>, stop: &AtomicBool) -> Result<Fx, String> {
    let gone = || t!("the effect is gone").to_string();
    let mut new = whose.effects(p).and_then(|l| l.get(fx)).ok_or_else(gone)?.fx;
    let q = before(p, whose, fx).ok_or_else(gone)?;
    bank.wait_all(&q, stop)?;
    let mut sound = vec![];
    listen(&q, bank, range, ENOUGH, false, stop, |v| sound.extend_from_slice(v));
    if sound.len() < 2 * SPAN {
        return Err(t!("there is no sound to listen to here").into());
    }
    // somebody may shout once in an hour
    let limit = || {
        // where the wave was cut off can only be seen before the speakers are put together
        let q = Project { speakers: p.speakers, ..q.clone() };
        let mut tops = Tops::default();
        listen(&q, bank, None, 2 * ENOUGH, true, stop, |v| tops.listen(v));
        tops.limit()
    };
    match &mut new {
        Fx::Noise(n) => n.profile = profile(&sound, range.is_some()),
        Fx::Hum(h) => {
            h.found = true;
            match hum(&sound) {
                Some(f) => (h.freq, h.amount) = (f, if h.amount == 0.0 { 40.0 } else { h.amount }),
                None => h.amount = 0.0,
            }
        }
        Fx::Enhance(e) => {
            if range.is_none() {
                e.cut = limit();
            }
            enhance(e, &sound, range.is_some());
        }
        Fx::Declip(d) => (d.cut, d.found) = (limit(), true),
        _ => {}
    }
    Ok(new)
}

/// power in every band at every moment
fn bands(sound: &[Frame]) -> Vec<[f32; Profile::BANDS]> {
    let fft = Fft::new(SPAN);
    let window: Vec<f32> = hann(SPAN).into_iter().map(f32::sqrt).collect();
    let bin = |b: f32| Profile::freq(b) * SPAN as f32 / SR as f32;
    let step = HOP.max(sound.len() / 2500);
    let pieces = (0..sound.len().saturating_sub(SPAN)).step_by(step);
    pieces
        .map(|at| {
            let mut z: Vec<C> = sound[at..at + SPAN].iter().zip(&window).map(|(v, w)| [v[0] * w, v[1] * w]).collect();
            fft.run(&mut z);
            let p = powers(&z);
            std::array::from_fn(|b| {
                let (from, to) = (bin(b as f32 - 0.5).max(0.0).round() as usize, bin(b as f32 + 0.5).round() as usize);
                let all = &p[from.min(SPAN / 2)..(to + 1).clamp(from + 1, SPAN / 2 + 1)];
                all.iter().sum::<f32>() / all.len() as f32
            })
        })
        .collect()
}

/// what one gets over in so many of all moments
fn usual(all: &[[f32; Profile::BANDS]], share: f32) -> [f32; Profile::BANDS] {
    std::array::from_fn(|b| {
        let mut v: Vec<f32> = all.iter().map(|m| m[b]).collect();
        let k = (v.len() as f32 * share) as usize;
        let k = k.min(v.len() - 1);
        *v.select_nth_unstable_by(k, f32::total_cmp).1
    })
}

/// The noise in every band. Speech has gaps in every band, so the level a band stays under for a sixth of the time is
/// the noise. How far that is under the mean of the noise is found out with real noise.
fn profile(sound: &[Frame], only_noise: bool) -> Profile {
    let share = if only_noise { 0.5 } else { 0.16 };
    let mut dice = 1u32;
    let mut roll = || {
        dice = dice.wrapping_mul(1664525).wrapping_add(1013904223);
        dice as f32 / u32::MAX as f32 - 0.5
    };
    let test: Vec<Frame> = (0..SR as usize * 4).map(|_| [roll(), roll()]).collect();
    let test = bands(&test);
    let low = usual(&test, share);
    let mut out = Profile::default();
    for (b, v) in usual(&bands(sound), share).into_iter().enumerate() {
        let mean = test.iter().map(|m| m[b]).sum::<f32>() / test.len() as f32;
        let db = 10.0 * (v * mean / low[b]).max(1e-16).log10();
        out.0[b / 32][b % 32] = (db * 10.0).round() / 10.0;
    }
    out
}

/// The frequency of mains hum, found by its overtones, None when there is none.
fn hum(sound: &[Frame]) -> Option<f32> {
    const N: usize = 1 << 16;
    let bins = N as f32 / SR as f32;
    let mut look = Looker::new(N);
    let mut sum = vec![0f32; (1100.0 * bins) as usize];
    let mut now = sum.clone();
    let count = (sound.len() / N).clamp(1, 24);
    for k in 0..count {
        let at = k * sound.len().saturating_sub(N) / count.max(1);
        look.look(|i| sound.get(at + i).map_or(0.0, |v| (v[0] + v[1]) * 0.5), &mut now);
        // the mean of the logarithm: what is always there wins over what is loud for a moment
        sum.iter_mut().zip(&now).for_each(|(s, v)| *s += to_db(*v) / count as f32);
    }
    // how far a tone stands out of what is around it
    let out = |f: f32| {
        let i = (f * bins).round() as usize;
        let near = |d: std::ops::Range<usize>| d.flat_map(|d| [i - d, i + d]).map(|i| sum[i]);
        let top = near(0..2).fold(f32::MIN, f32::max);
        let around = near(6..16);
        (top - around.sum::<f32>() / 20.0).clamp(0.0, 30.0)
    };
    let score = |f: f32| (1..=14).map(|k| (out(f * k as f32) - 6.0).max(0.0)).sum::<f32>();
    let all = [50.0, 60.0].into_iter().flat_map(|f| (-50..=50).map(move |d| f + d as f32 * 0.02));
    let best = all.clone().map(score).fold(0.0, f32::max);
    let near = all.max_by(|a, b| score(*a).total_cmp(&score(*b))).filter(|_| best > 24.0)?;
    // the top of every overtone lies between bins, high ones tell the most
    let (mut total, mut weight) = (0.0, 0.0);
    for k in (1..=14).filter(|k| out(near * *k as f32) > 12.0) {
        let i = (near * k as f32 * bins).round() as usize;
        let i = (i - 1..=i + 1).max_by(|a, b| sum[*a].total_cmp(&sum[*b])).unwrap();
        let (a, b, c) = (sum[i - 1], sum[i], sum[i + 1]);
        let peak = i as f32 + (a - c) / (2.0 * (a - 2.0 * b + c)).min(-1e-6);
        (total, weight) = (total + peak / bins, weight + k as f32);
    }
    if weight == 0.0 { Some(near) } else { Some((total / weight * 100.0).round() / 100.0) }
}

/// run a sound through an effect as the mixer would, without the delay
pub fn apply(fx: &Fx, sound: &[Frame]) -> Vec<Frame> {
    let mut stage = Stage::new(fx, false, 0);
    let late = late(fx) * CHUNK;
    let mut out = Vec::with_capacity(sound.len() + late + CHUNK);
    let get = |i: usize| sound.get(i).copied().unwrap_or_default();
    for at in (0..sound.len() + late).step_by(CHUNK) {
        let mut b: Chunk = std::array::from_fn(|i| get(at + i));
        stage.run(fx, false, std::slice::from_mut(&mut b));
        out.extend(b);
    }
    out.drain(..late);
    out.truncate(sound.len());
    out
}

fn loudness(sound: &[Frame]) -> f32 {
    let mut g = Gauge::default();
    g.push(sound);
    g.read().lufs
}

fn enhance(e: &mut Enhance, sound: &[Frame], only_noise: bool) {
    e.profile = profile(sound, only_noise);
    if only_noise {
        return; // the level was measured before, from the voice
    }
    e.hum = hum(sound).unwrap_or(0.0);
    e.voice = loudness(sound).max(-80.0);
    let mut gain = e.target - e.voice;
    // the chain changes the level itself, so look again
    for _ in 0..3 {
        if !gain.is_finite() {
            gain = 0.0;
            break;
        }
        let test = Enhance { gain: gain.clamp(-30.0, 40.0), amount: 1.0, ..*e };
        let miss = e.target - loudness(&apply(&Fx::Enhance(test), sound));
        e.gain = test.gain;
        if miss.abs() < 0.2 {
            break;
        }
        gain = test.gain + miss;
    }
    e.gain = (gain.clamp(-30.0, 40.0) * 10.0).round() / 10.0;
}

/// The gain in dB each of these clips needs so that all are equally loud, or have equal peaks. They meet in the middle.
pub fn even_out(p: &Project, bank: &Bank, ids: &[Id], peaks: bool, stop: &AtomicBool) -> Result<Vec<(Id, f32)>, String> {
    let level = |id: Id, gain: f32| -> Result<f32, String> {
        // as it is heard, with its volume and effects
        let mut c = p.clip(id).ok_or(t!("the clip is gone"))?.clone();
        c.trans = None;
        c.set_gain(gain);
        let range = (p.fps.sample(c.start), p.fps.sample(c.end()));
        let mut q = Project { fps: p.fps, media: p.media.clone(), tracks: vec![], ..Default::default() };
        q.master.limiter = false;
        q.tracks.push(Track { clips: vec![c], ..Track::new(TrackKind::Audio, String::new()) });
        bank.wait_all(&q, stop)?;
        let l = measure(&q, bank, range, 1.0, stop).ok_or("cancelled")?.read();
        Ok(if peaks { l.peak } else { l.lufs })
    };
    let mut all = vec![];
    for id in ids {
        let gain = p.clip(*id).map_or(0.0, |c| c.gain);
        let now = level(*id, gain)?;
        // silence can not be made loud
        if now > -70.0 {
            all.push((*id, gain, now));
        }
    }
    if all.is_empty() {
        return Err(t!("these clips are silent, or too short to measure").into());
    }
    let target = all.iter().map(|a| a.2).sum::<f32>() / all.len() as f32;
    for (id, gain, now) in &mut all {
        // a compressor takes some of every step back, how much shows after the first one
        let mut answer = 1.0;
        for _ in 0..8 {
            let (from, was) = (*gain, *now);
            *gain = (from + (target - was) / answer).clamp(-GAIN, GAIN);
            if (target - was).abs() < 0.1 || p.clip(*id).is_none_or(|c| c.sound_effects.is_empty()) {
                break;
            }
            *now = level(*id, *gain)?;
            if (*gain - from).abs() > 0.05 {
                answer = ((*now - was) / (*gain - from)).clamp(0.1, 1.0);
            }
        }
    }
    Ok(all.into_iter().map(|(id, gain, _)| (id, (gain * 100.0).round() / 100.0)).collect())
}
