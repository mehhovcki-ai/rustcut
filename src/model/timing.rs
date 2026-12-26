//! What happens to the keys of a clip when it gets longer or shorter.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Timing {
    /// they stay on the picture they were set on
    #[default]
    Picture,
    /// they come closer together or move apart like the clip
    Stretch,
    /// Those in the first and the last frames keep their distance to the start and the end, what is between them stretches.
    Ends { intro: i64, outro: i64 },
}

impl Timing {
    /// where frame `t` goes when a clip of `old` frames gets `new`
    fn map(self, t: i64, old: i64, new: i64) -> i64 {
        let Timing::Ends { intro, outro } = self else { return (t as f64 * new as f64 / old.max(1) as f64).round() as i64 };
        let Timing::Ends { intro: a, outro: b } = self.fit(new) else { return t };
        let part = |x: i64, from: i64, to: i64| if from == to { x } else { (x as f64 * to as f64 / from as f64).round() as i64 };
        match t {
            t if t <= intro => part(t, intro, a),
            t if t >= old - outro => new - part(old - t, outro, b),
            t => a + part(t - intro, old - outro - intro, new - b - a),
        }
    }
    /// both ends together are never longer than the clip
    pub(super) fn fit(self, len: i64) -> Timing {
        match self {
            Timing::Ends { intro, outro } => {
                let (intro, outro) = (intro.clamp(0, FAR), outro.clamp(0, FAR));
                let k = (len as f64 / (intro + outro).max(1) as f64).min(1.0);
                let intro = (intro as f64 * k).round() as i64;
                Timing::Ends { intro, outro: ((outro as f64 * k).round() as i64).min(len - intro) }
            }
            t => t,
        }
    }
    /// for the two parts of a clip of `len` frames that is cut at `at`
    pub(super) fn cut(self, at: i64, len: i64) -> [Timing; 2] {
        match self {
            Timing::Ends { intro, outro } => [(intro.min(at), (at - (len - outro)).max(0)), ((intro - at).max(0), outro.min(len - at))]
                .map(|(intro, outro)| Timing::Ends { intro, outro }),
            t => [t; 2],
        }
    }
}

impl Clip {
    /// The keys before and after the widest gap are what belongs to the start and to the end.
    pub fn ends(&self) -> Timing {
        let time = self.params.get(&Param::Time);
        let keys = self.anims().filter(|a| time.is_none_or(|t| !std::ptr::eq(*a, t))).flat_map(|a| &a.keys);
        let t: BTreeSet<i64> = keys.map(|k| k.t.clamp(0, self.len)).chain([0, self.len]).collect();
        let t: Vec<i64> = t.into_iter().collect();
        let gap = t.windows(2).max_by_key(|w| w[1] - w[0]).unwrap_or(&[0, 0]);
        Timing::Ends { intro: gap[0], outro: self.len - gap[1] }
    }

    /// Give the keys their places after the clip was `old` frames long. Those of the time are how it plays, they stay.
    pub(super) fn fit_keys(&mut self, old: i64) {
        let (new, timing) = (self.len, self.timing);
        let time = self.params.remove(&Param::Time);
        for a in self.anims_mut() {
            a.keys.iter_mut().for_each(|k| k.t = timing.map(k.t, old, new));
            a.keys.dedup_by_key(|k| k.t);
        }
        self.params.extend(time.map(|a| (Param::Time, a)));
        self.timing = timing.fit(new);
    }
}
