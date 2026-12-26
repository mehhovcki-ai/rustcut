//! What a sound does at a moment, for pictures and values that move with it. Everything comes from the
//! decoded files and the project, never from what is playing, so preview and export see the same.
//! ponytail: clip and track volumes count, track effects and ducking do not. Measure the mixed track if someone misses them
use crate::audio::*;
use crate::model::*;
use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// parts of the spectrum that are kept, evenly spaced for the ear between `Tones::LOWEST` and `HIGHEST`
pub const BANDS: usize = 48;
/// samples between two looks, 10 ms
const HOP: i64 = SR / 100;
const SIZE: usize = 2048;
/// dB that become 0 and 1
const QUIET: f32 = -54.0;
const LOUD: f32 = -10.0;

/// one byte for -96 to 0 dB
static POWER: LazyLock<[f32; 256]> =
    LazyLock::new(|| std::array::from_fn(|i| if i == 0 { 0.0 } else { 10f32.powf((i as f32 / 255.0 - 1.0) * 9.6) }));

/// the power in every band, every 10 ms
pub type Bands = Vec<[u8; BANDS]>;

/// band edges in Hz
fn edge(b: usize) -> f32 {
    Tones::LOWEST * (Tones::HIGHEST / Tones::LOWEST).powf(b as f32 / BANDS as f32)
}

/// `done` counts the looks
pub(super) fn bands(s: &[[i16; 2]], done: &AtomicUsize) -> Bands {
    let bin = SR as f32 / SIZE as f32;
    let edges: Vec<f32> = (0..=BANDS).map(|b| edge(b) / bin).collect();
    each(s.len().div_ceil(HOP as usize), SIZE, |l, i| {
        done.fetch_add(1, Ordering::Relaxed);
        // what lies above the highest band is not needed
        let mut m = [0f32; (Tones::HIGHEST as usize * SIZE) / SR as usize + 2];
        let at = i as i64 * HOP - SIZE as i64 / 2;
        l.look(|i| mono(s, at + i as i64), &mut m);
        std::array::from_fn(|b| {
            // a sine leaks into its neighbours, together they have 1.5 times its power
            let power = |i: usize| m[i] * m[i] / 1.5;
            let (from, to) = (edges[b], edges[b + 1]);
            let sum: f32 = if to - from < 1.0 {
                let (i, x) = (from as usize, from.fract());
                (power(i) * (1.0 - x) + power(i + 1) * x) * (to - from)
            } else {
                let share = |i: usize| ((i as f32 + 1.0).min(to) - (i as f32).max(from)).clamp(0.0, 1.0);
                (from as usize..=to as usize).map(|i| power(i) * share(i)).sum()
            };
            ((sum.max(1e-12).log10() / 9.6 + 1.0) * 255.0).round().clamp(0.0, 255.0) as u8
        })
    })
}

/// a clip that sounds at a moment: the sound, the sample in it, how loud, and how many times higher than in the file
type Source = (Arc<Pcm>, i64, f32, f32);

/// a sound is not decoded or looked through yet
pub struct Wait;

impl Bank {
    /// How strong a sound is at a moment, 0 to 1. `t` counts project frames and may lie between two of them.
    /// It rises at once and takes about `smooth` seconds to fall. With `wait` it blocks until the sound is
    /// decoded, without it says `Wait` for as long as that takes.
    pub fn level(&self, p: &Project, what: Hear, band: Tones, smooth: f32, t: f64, wait: bool) -> Result<f32, Wait> {
        let (from, to) = band.hz();
        let pos = |hz: f32| (hz / Tones::LOWEST).ln() / (Tones::HIGHEST / Tones::LOWEST).ln() * BANDS as f32;
        let (from, to) = (pos(from), pos(to));
        let inside = |b: usize| ((b as f32 + 1.0).min(to) - (b as f32).max(from)).clamp(0.0, 1.0);
        self.fall(p, what, smooth, t, wait, |x: [f32; BANDS]| [x.iter().enumerate().map(|(b, x)| x * inside(b)).sum()])
            .map(|x: [f32; 1]| x[0])
    }

    /// the same for all bands from low to high, evened out so that music fills the whole width
    pub fn levels(&self, p: &Project, what: Hear, smooth: f32, t: f64, wait: bool) -> Result<[f32; BANDS], Wait> {
        // music gets quieter towards the top, and one band is less than all
        static TILT: LazyLock<[f32; BANDS]> = LazyLock::new(|| std::array::from_fn(|b| 10f32.powf(0.4 + b as f32 / BANDS as f32 * 1.4)));
        self.fall(p, what, smooth, t, wait, |mut x: [f32; BANDS]| {
            x.iter_mut().zip(&*TILT).for_each(|(x, t)| *x *= t);
            x
        })
    }

    fn fall<const N: usize>(
        &self,
        p: &Project,
        what: Hear,
        smooth: f32,
        t: f64,
        wait: bool,
        power: impl Fn([f32; BANDS]) -> [f32; N],
    ) -> Result<[f32; N], Wait> {
        let mut out = [0f32; N];
        let back = (smooth.clamp(0.0, 5.0) * 3.0 * 100.0) as i64;
        for i in 0..=back {
            let keep = if i == 0 { 1.0 } else { (-i as f32 / 100.0 / smooth).exp() };
            let t = t - i as f64 / 100.0 * p.fps.f64();
            if t < 0.0 {
                break;
            }
            let mut sum = [0f32; BANDS];
            for (pcm, at, gain, high) in self.heard(p, what, t, wait)? {
                let bands = pcm.bands(wait).ok_or(Wait)?;
                // on a tape that runs faster every tone moves up some bands
                let up = (high.ln() / (Tones::HIGHEST / Tones::LOWEST).ln() * BANDS as f32).round() as i32;
                let Some(v) = usize::try_from(at / HOP).ok().and_then(|k| bands.get(k)) else { continue };
                for (b, s) in sum.iter_mut().enumerate() {
                    let v = usize::try_from(b as i32 - up).ok().and_then(|b| v.get(b));
                    *s += v.map_or(0.0, |v| POWER[*v as usize] * gain * gain);
                }
            }
            for (o, x) in out.iter_mut().zip(power(sum)) {
                let db = 10.0 * x.max(1e-12).log10();
                *o = o.max(((db - QUIET) / (LOUD - QUIET)).clamp(0.0, 1.0) * keep);
            }
        }
        Ok(out)
    }

    /// `n` samples of the sound around a moment, `secs` long together, for drawing the wave itself
    pub fn wave(&self, p: &Project, what: Hear, t: f64, secs: f32, n: usize, wait: bool) -> Result<Vec<f32>, Wait> {
        let mut out = vec![0f32; n];
        let step = secs * SR as f32 / n as f32;
        for (pcm, at, gain, high) in self.heard(p, what, t, wait)? {
            let (s, step) = (pcm.samples(), step * high);
            for (i, o) in out.iter_mut().enumerate() {
                // the mean of what one point stands for, single samples would flicker
                let from = at + ((i as f32 - n as f32 / 2.0) * step) as i64;
                let many = (step as i64).max(1);
                *o += (from..from + many).map(|k| mono(s, k)).sum::<f32>() / many as f32 * gain;
            }
        }
        Ok(out)
    }

    fn heard(&self, p: &Project, what: Hear, t: f64, wait: bool) -> Result<Vec<Source>, Wait> {
        let frame = t.floor() as i64;
        let mut out = vec![];
        for track in &p.tracks {
            let volume = match what {
                Hear::Mix if !p.hears(track) => continue,
                Hear::Mix => track.volume * p.master.volume,
                Hear::Track(id) if track.id != id || id == 0 => continue,
                _ => 1.0,
            };
            let Some(s) = track.showing(frame) else { continue };
            // under a transition the clip before still sounds
            let before = s.leaving.map(|i| (&track.clips[i], 1.0 - s.turn.map_or(1.0, |t| t.0)));
            let own = (&track.clips[s.clip], 1.0 - before.map_or(0.0, |b| b.1));
            for (c, share) in before.into_iter().chain([own]) {
                let gain = match what {
                    // all pieces of one that was cut
                    Hear::Clip(id) if c.id != id && c.family() != id => continue,
                    Hear::Clip(_) => 1.0,
                    _ if c.muted || c.off => continue,
                    _ => volume * share * c.get(Param::Volume, t - c.start as f64) * c.fade((t - c.start as f64).min(c.len as f64)),
                };
                let Some(m) = p.media_of(c).filter(|m| m.audio && !c.freeze) else { continue };
                match self.sound(p, m, c, wait) {
                    Some(pcm) => {
                        let t = t - c.start as f64;
                        let high = if c.pitch() == Pitch::Along { c.rate(t, p.fps).abs().clamp(0.01, 100.0) } else { 1.0 };
                        out.push((pcm.clone(), c.sample_at(t, p.fps), gain * pcm.gain, high as f32))
                    }
                    None if self.error(m, Heard::by(c)).is_some() => {}
                    None => return Err(Wait),
                }
            }
        }
        Ok(out)
    }
}
