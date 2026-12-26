//! The mix in parts, one for each track or for each strip that goes into the main mix. Together they are the mix again, up to the
//! limiter of the master, which only knows what to do about the sum.
use crate::audio::*;
use crate::model::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum By {
    /// Every track alone, also through the groups and shared effects it goes to.
    Track,
    /// What arrives at the main mix: groups, shared effects, and the tracks that are in no group.
    Group,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Stem {
    pub name: String,
    strip: usize,
}

/// does the sound of strip `i` get into strip `to`, or is it that one
fn reaches(p: &Project, i: usize, to: usize) -> bool {
    i == to || p.strip(i).is_some_and(|t| t.goes().any(|id| p.bus(id).is_some_and(|b| reaches(p, p.tracks.len() + b, to))))
}

/// What there is a stem of: all that has something to say in the mix.
pub fn stems(p: &Project, by: By) -> Vec<Stem> {
    let brings = |t: &Track| p.hears(t) && t.clips.iter().any(|c| p.sounds(c));
    let some = |i: usize| match by {
        By::Track => p.tracks.get(i).is_some_and(brings),
        By::Group => {
            let t = p.strip(i).unwrap();
            let ends = t.goes().any(|to| p.bus(to).is_none());
            ends && p.hears(t) && (0..p.tracks.len()).any(|k| brings(&p.tracks[k]) && reaches(p, k, i))
        }
    };
    (0..p.strips().count()).filter(|i| some(*i)).map(|i| Stem { name: p.strip(i).unwrap().name.clone(), strip: i }).collect()
}

/// Groups that several tracks go through and whose effects treat them together, a compressor for example. Track by track these do
/// something else, so the stems of the tracks are only close to the mix. The stem of the group is exact.
pub fn bent(p: &Project, stems: &[Stem]) -> Vec<String> {
    let several = |i: usize| stems.iter().filter(|s| s.strip != i && reaches(p, s.strip, i)).count() > 1;
    let bends = |t: &Track| t.effects.iter().any(|e| !e.off && !e.fx.adds_up());
    let n = p.tracks.len();
    p.buses.iter().enumerate().filter(|(b, t)| bends(t) && several(n + b)).map(|(_, t)| t.name.clone()).collect()
}

/// Mixes all stems at once.
pub struct Splitter {
    /// All of the mix, only to know what is lowered under what. None when nothing is.
    whole: Option<Mixer>,
    each: Vec<Mixer>,
}

impl Splitter {
    /// `boost` is what the mix gets for its loudness, all parts get the same.
    pub fn new(p: &Project, stems: &[Stem], by: By, boost: f32) -> Splitter {
        let all = p.strips().count();
        let part = |s: &Stem| match by {
            By::Track => {
                Share { runs: (0..all).map(|i| i == s.strip || i >= p.tracks.len() && reaches(p, s.strip, i)).collect(), only: None }
            }
            By::Group => Share { runs: (0..all).map(|i| reaches(p, i, s.strip)).collect(), only: Some(s.strip) },
        };
        let ducks = p.strips().any(|t| !t.duck.by.is_empty());
        Splitter { whole: ducks.then(Mixer::telling), each: stems.iter().map(|s| Mixer::of(part(s), boost)).collect() }
    }

    /// The next piece from sample `at` on, as many `channels` as `Mixer::mix_to` takes. `out` has one buffer for each stem.
    pub fn mix(&mut self, p: &Project, bank: &Bank, at: i64, out: &mut [Vec<f32>], channels: usize) {
        if let (Some(w), Some(first)) = (&mut self.whole, out.first()) {
            w.mix_to(p, bank, at, 1, &mut first.clone(), channels);
            self.each.iter_mut().for_each(|m| m.ducks.extend(w.ducks.iter().cloned()));
            w.ducks.clear();
        }
        std::thread::scope(|s| {
            for (m, out) in self.each.iter_mut().zip(out) {
                s.spawn(move || m.mix_to(p, bank, at, 1, out, channels));
            }
        });
    }
}
