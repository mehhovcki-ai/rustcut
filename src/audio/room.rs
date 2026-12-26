//! The quiet of a room: finds moments of a recording in which nobody speaks and makes as much more of the same noise as
//! is needed. Nothing is played twice, only which tones it has and how loud they are is taken over.
use crate::audio::*;
use crate::model::*;
use std::path::{Path, PathBuf};

/// a level is measured over 20 ms
const BLOCK: usize = 960;
/// one piece of noise and the way to the next, four on top of each other are even
const SPAN: usize = 1 << 14;
const HOP: usize = SPAN / 4;
/// a second that is this far away is another room perhaps
const NEAR: usize = 120 * SR as usize;
/// more is not needed to know a noise
const ENOUGH: usize = 6 * SR as usize;
/// the way from the end of a word into the noise, 10 ms
const JOINT: usize = 480;
/// clip edges next to silence fade this long, see `clips.rs`
const EDGE: usize = 128;

/// The quiet moments of a recording, those closest to sample `near` first.
fn quiet(s: &[[i16; 2]], near: usize) -> Vec<Vec<Frame>> {
    let first = near.saturating_sub(NEAR).min(s.len()) / BLOCK;
    let last = (near + NEAR).min(s.len()) / BLOCK;
    let level = |k: usize| {
        let part = &s[k * BLOCK..(k + 1) * BLOCK];
        let sum: f64 = part.iter().flatten().map(|v| (*v as f64 / 32768.0).powi(2)).sum();
        10.0 * (sum / (2 * BLOCK) as f64).max(1e-14).log10()
    };
    let levels: Vec<f64> = (first..last).map(level).collect();
    let mut some: Vec<f64> = levels.iter().copied().filter(|l| *l > -100.0).collect();
    // A gate leaves nothing at all between the words. The quietest of what is left would be the voice.
    if some.is_empty() || (levels.len() - some.len()) * 10 > levels.len() {
        return vec![];
    }
    let k = some.len() / 20;
    let floor = *some.select_nth_unstable_by(k, f64::total_cmp).1;
    let mut runs = vec![];
    let mut from = 0;
    for k in 0..=levels.len() {
        if levels.get(k).is_some_and(|l| (floor - 10.0..floor + 6.0).contains(l)) {
            continue;
        }
        // the end of a word and the breath before the next are close by
        if k - from >= 5 {
            runs.push(((first + from + 1) * BLOCK, (first + k - 1) * BLOCK));
        }
        from = k + 1;
    }
    runs.sort_by_key(|(a, b)| near.clamp(*a, *b).abs_diff(near));
    let mut left = ENOUGH as i64;
    let some = runs.into_iter().take_while(|(a, b)| {
        left -= (b - a) as i64;
        left + (b - a) as i64 > 0
    });
    some.map(|(a, b)| s[a..b].iter().map(|v| v.map(|v| v as f32 / 32768.0)).collect()).collect()
}

/// As much noise like these pieces as wanted. A piece only gives its spectrum, the phases are rolled, the same for both
/// sides so that they belong together as before.
fn more(pieces: &[Vec<Frame>], len: usize) -> Vec<Frame> {
    let fft = Fft::new(SPAN);
    let wide = hann(SPAN);
    let mut dice = 0x2545_f491u32;
    let mut roll = || {
        dice ^= dice << 13;
        dice ^= dice >> 17;
        dice ^= dice << 5;
        dice as f32 / u32::MAX as f32
    };
    let all: usize = pieces.iter().map(Vec::len).sum();
    let mut out = vec![[0f32; 2]; len + 2 * SPAN];
    for at in (0..len + SPAN).step_by(HOP) {
        // a longer piece knows more, so it comes more often
        let mut n = (roll() * all as f32) as usize;
        let piece = pieces
            .iter()
            .find(|p| {
                n < p.len() || {
                    n -= p.len();
                    false
                }
            })
            .unwrap_or(&pieces[0]);
        let long = piece.len().min(SPAN);
        let from = (roll() * (piece.len() - long) as f32) as usize;
        let window = hann(long);
        let k = (SPAN as f32 / (long as f32 * 0.375)).sqrt();
        let mut z = vec![[0.0; 2]; SPAN];
        for ((z, v), w) in z.iter_mut().zip(&piece[from..from + long]).zip(&window) {
            *z = v.map(|x| x * w * k);
        }
        fft.run(&mut z);
        z[0] = [0.0; 2];
        z[SPAN / 2] = [0.0; 2];
        for i in 1..SPAN / 2 {
            let (s, c) = (roll() * std::f32::consts::TAU).sin_cos();
            z[i] = mul(z[i], [c, s]);
            z[SPAN - i] = mul(z[SPAN - i], [c, -s]);
        }
        fft.back(&mut z);
        for (i, (v, w)) in z.iter().zip(&wide).enumerate() {
            if let Some(o) = out.get_mut(at + i) {
                // four squared windows on top of each other make 1.5
                *o = [0, 1].map(|c| o[c] + v[c] * w * 0.816_496_6);
            }
        }
    }
    out.drain(..SPAN);
    out.truncate(len);
    out
}

/// How a sound would have gone on after its last sample, if nothing new had come: it dies away.
fn goes_on(end: &[Frame], count: usize) -> Vec<Frame> {
    let mut out = vec![[0f32; 2]; count];
    for c in 0..2 {
        let mut x: Vec<f64> = end.iter().map(|v| v[c] as f64).collect();
        let Some(a) = foretell::<33>(&x) else { continue };
        for o in &mut out {
            let next = -a[1..].iter().zip(x.iter().rev()).map(|(a, x)| a * x).sum::<f64>();
            x.push(next);
            o[c] = next.clamp(-1.0, 1.0) as f32;
        }
    }
    out
}

/// What a clip plays right before one of its ends, straight from its file, and turned around for its start. None when it
/// is not played as it is.
fn end_of(p: &Project, c: &Clip, pcm: &Pcm, start: bool) -> Option<Vec<Frame>> {
    if c.pitch() != Pitch::Plain || c.reverse {
        return None;
    }
    let at = (c.moment(if start { 0.0 } else { c.len as f64 }, p.fps) * SR as f64).round() as i64;
    let get = |i: i64| usize::try_from(i).ok().and_then(|i| pcm.samples().get(i)).map_or([0.0; 2], |v| v.map(|v| v as f32 / 32768.0));
    Some((0..1024).map(|k| get(if start { at + 1023 - k } else { at - 1024 + k })).collect())
}

/// The noise for a hole, as long as the clip that `Project::fill_hole` makes for it.
/// ponytail: of a sound with more than two channels it is made in stereo, quieter than the middle speaker alone. Do every
/// pair for itself once somebody cuts speech in 5.1
pub fn room(p: &Project, bank: &Bank, h: &Hole) -> Result<Vec<Frame>, String> {
    let c = p.clip(h.like).ok_or(t!("The clip is gone."))?;
    let (t, _) = p.find(h.like).ok_or(t!("The clip is gone."))?;
    let sound = |c: &Clip| p.media_of(c).and_then(|m| bank.sound(p, m, c, true));
    let pcm = sound(c).ok_or(t!("Its sound can not be read."))?;
    let near = c.moment((h.from - c.start).clamp(0, c.len) as f64, p.fps) * SR as f64;
    let pieces = quiet(pcm.samples(), near.max(0.0) as usize);
    if pieces.iter().map(Vec::len).sum::<usize>() < SR as usize / 5 {
        return Err(t!("There is no moment in this recording in which only the room is heard.").into());
    }
    let edge = !h.joined as i64;
    let (from, to) = (p.fps.sample((h.from - edge).max(0)), p.fps.sample(h.to + edge));
    let mut out = more(&pieces, (to - from) as usize);
    let n = out.len();
    let track = &p.tracks[t];
    if h.joined {
        // a clip that ends in the middle of a wave swings out, and the noise comes in under it
        let there = |at: i64| track.clips.iter().filter(|c| p.sounds(c)).find(|c| c.start < at && c.end() > at || c.end() == at);
        let next = |at: i64| track.clips.iter().filter(|c| p.sounds(c)).find(|c| c.start <= at && c.end() > at);
        for (side, found) in [(false, there(h.from)), (true, next(h.to))] {
            let Some(own) = found else { continue };
            // cut there first, when the hole is a part of a longer clip
            let (mut own, at) = (own.clone(), if side { h.to } else { h.from });
            let within = (at - own.start).clamp(0, own.len);
            let secs = own.moment(within as f64, p.fps);
            if own.pitch() == Pitch::Plain && !own.reverse {
                if side { own.src_in = secs } else { own.len = within.max(1) }
            }
            let Some(end) = sound(&own).and_then(|s| end_of(p, &own, &s, side)) else { continue };
            for (i, v) in goes_on(&end, JOINT.min(n)).into_iter().enumerate() {
                let (s, c) = ((i as f32 + 0.5) / JOINT as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
                let o = &mut out[if side { n - 1 - i } else { i }];
                *o = [0, 1].map(|k| o[k] * s + v[k] * c);
            }
        }
        return Ok(out);
    }
    // as loud as the voice is not, both together are always the same room
    let covered = track.clips.iter().any(|c| c.start < h.from && c.end() > h.to);
    let own: Vec<&Clip> = track.clips.iter().filter(|c| p.sounds(c) && c.end() >= h.from - 1 && c.start <= h.to + 1).collect();
    let part = |c: &Clip, s: i64| -> f32 {
        let (mut a, mut b) = (p.fps.sample(c.start), p.fps.sample(c.end()));
        if covered {
            // what lies in the hole will be muted
            let (x, y) = (p.fps.sample(h.from), p.fps.sample(h.to));
            if s < (x + y) / 2 { b = b.min(x) } else { a = a.max(y) }
        }
        let sharp = ((s - a) as f32 / EDGE as f32).min((b - s) as f32 / EDGE as f32).clamp(0.0, 1.0);
        let cut = |at: i64| own.iter().any(|o| o.id != c.id && (p.fps.sample(o.end()) == at || p.fps.sample(o.start) == at));
        // two clips that touch have no edge between them
        let sharp = if (s - a < EDGE as i64 && cut(a) || b - s <= EDGE as i64 && cut(b)) && (a..b).contains(&s) { 1.0 } else { sharp };
        sharp * c.fade((s - p.fps.sample(c.start)) as f64 / SR as f64 * p.fps.f64())
    };
    for (i, v) in out.iter_mut().enumerate() {
        let s = from + i as i64;
        let there: f32 = own.iter().map(|c| part(c, s).powi(2)).sum();
        let g = (1.0 - there).max(0.0).sqrt();
        *v = v.map(|x| x * g);
    }
    Ok(out)
}

/// Write it down as a sound file with a free name.
pub fn write_sound(sound: &[Frame], dir: &Path, name: &str) -> Result<PathBuf, String> {
    let bad = |e: std::io::Error| tf!("Could not write into {}: {}", dir.display(), plain(&e));
    std::fs::create_dir_all(dir).map_err(bad)?;
    let free = (1..100_000).map(|n| dir.join(format!("{name} {n}.wav"))).find(|p| !p.exists()).ok_or(t!("This folder is full."))?;
    let file = std::fs::File::options().write(true).create_new(true).open(&free).map_err(bad)?;
    let write = || -> std::io::Result<()> {
        let mut wav = record::Wav::new(file, SR as u32, false)?;
        wav.push(sound)?;
        wav.finish()
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&free);
        bad(e)
    })?;
    Ok(free)
}
