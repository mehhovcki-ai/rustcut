use crate::audio::*;
use crate::model::*;

/// Mix the project from sample `at` into `out`. False when a sound was not decoded yet.
pub fn mix(p: &Project, bank: &Bank, at: i64, out: &mut [[f32; 2]]) -> bool {
    out.fill([0.0; 2]);
    let to = at + out.len() as i64;
    let mut ready = true;
    for track in p.tracks.iter().filter(|t| !t.mute) {
        for (i, c) in track.clips.iter().enumerate() {
            // a transition keeps the clip before it playing underneath
            let next = track.clips.get(i + 1).filter(|n| n.start == c.end()).and_then(|n| n.trans.map(|t| t.len.min(n.len)));
            let (from, end) = (p.fps.sample(c.start), p.fps.sample(c.end()));
            let last = p.fps.sample(c.end() + next.unwrap_or(0));
            if last <= at || from >= to || c.muted || c.freeze {
                continue;
            }
            let Some(m) = p.media_of(c).filter(|m| m.audio) else { continue };
            if track.kind == TrackKind::Audio || m.video || !m.still {
                let Some(pcm) = bank.get(m, c.speed) else {
                    ready &= bank.error(m, c.speed).is_some();
                    continue;
                };
                let pcm = pcm.samples();
                let first = (c.src_in * SR as f64 / c.speed).round() as i64;
                let lead = if track.before(i).is_some() { c.trans.map_or(0, |t| t.len) } else { 0 };
                let gain = |s: i64| {
                    let t = (s - from) as f64 / SR as f64 * p.fps.f64();
                    let mut g = c.get(Param::Volume, t);
                    if t < c.len as f64 {
                        g *= c.fade(t);
                    }
                    if t < lead as f64 {
                        g *= (t as f32 / lead as f32 * std::f32::consts::FRAC_PI_2).sin();
                    }
                    if let Some(n) = next.filter(|_| s >= end) {
                        g *= ((t - c.len as f64) as f32 / n as f32 * std::f32::consts::FRAC_PI_2).cos().max(0.0);
                    }
                    let pan = c.get(Param::Pan, t);
                    [g * (1.0 - pan).min(1.0) / 32768.0, g * (1.0 + pan).min(1.0) / 32768.0]
                };
                let (a, b) = (from.max(at), last.min(to));
                let mut s = a;
                while s < b {
                    // gain once per short step, straight lines between
                    let n = (b - s).min(64);
                    let (g0, g1) = (gain(s), gain(s + n));
                    for j in 0..n {
                        let k = s + j - from;
                        let k = first + if c.reverse { end - from - 1 - k } else { k };
                        let Some(v) = usize::try_from(k).ok().and_then(|k| pcm.get(k)) else { continue };
                        let x = j as f32 / n as f32;
                        let o = &mut out[(s + j - at) as usize];
                        o[0] += v[0] as f32 * (g0[0] + (g1[0] - g0[0]) * x);
                        o[1] += v[1] as f32 * (g0[1] + (g1[1] - g0[1]) * x);
                    }
                    s += n;
                }
            }
        }
    }
    ready
}
