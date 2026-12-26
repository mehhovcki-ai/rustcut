//! The same animation on several clips, one after the other.
use crate::model::*;
use std::collections::{BTreeMap, BTreeSet};

/// who begins, by where the clips are on the canvas
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Order {
    #[default]
    Left,
    Right,
    Middle,
    Random,
}

impl Order {
    pub const ALL: [(Order, &'static str); 4] =
        [(Order::Left, "Left"), (Order::Right, "Right"), (Order::Middle, "Middle"), (Order::Random, "Random")];
}

impl Project {
    /// How many others go before each of these clips. From the middle two go at a time.
    pub fn in_line(&self, ids: &BTreeSet<Id>, order: Order) -> BTreeMap<Id, i64> {
        let mut all: Vec<(f32, f32, i64, usize, Id)> = vec![];
        for (t, track) in self.tracks.iter().enumerate() {
            for c in track.clips.iter().filter(|c| ids.contains(&c.id)) {
                let at = |p| c.get(p, c.calm());
                all.push((at(Param::X), at(Param::Y), c.start, t, c.id));
            }
        }
        // those that sit on top of each other go by height, then by time and track, so there always is an order
        all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)).then((a.2, a.3).cmp(&(b.2, b.3))));
        let n = all.len() as i64;
        if order == Order::Random {
            // always the same for the same clips
            all.sort_by_key(|c| c.4.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23).wrapping_mul(0xD1B5_4A32_D192_ED03));
        }
        let step = |i: i64| match order {
            Order::Left | Order::Random => i,
            Order::Right => n - 1 - i,
            Order::Middle => (2 * i - (n - 1)).abs() / 2,
        };
        all.iter().enumerate().map(|(i, c)| (c.4, step(i as i64))).collect()
    }

    /// Animation number `nth` of each clip waits `by` frames longer than on the one before. Who comes first leaves first.
    pub fn stagger(&mut self, ids: &BTreeSet<Id>, when: When, nth: usize, by: i64, order: Order) {
        let line = self.in_line(ids, order);
        let last = line.values().copied().max().unwrap_or(0);
        for (id, step) in line {
            let step = if when == When::Out { last - step } else { step };
            if let Some(m) = self.clip_mut(id).and_then(|c| c.moves_mut(when).get_mut(nth)) {
                m.wait = step * by.max(0);
            }
        }
    }
}
