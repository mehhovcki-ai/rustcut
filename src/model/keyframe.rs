use super::time::FAR;
use crate::model::*;
use serde::{Deserialize, Serialize};

/// `t` is in frames from the start of the clip. `ease` shapes the way to the next key.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Key {
    pub t: i64,
    pub v: f32,
    pub ease: Ease,
}

/// what a value does once its last key is over
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum After {
    #[default]
    Hold,
    /// back to where it began, with the frame after the last key
    Start,
    Loop,
    /// there and back again
    PingPong,
    /// play this many times in total, then hold
    Times(u32),
    /// go on at the speed it had at the last key
    Continue,
}

impl After {
    pub const ALL: [(After, &'static str); 6] = [
        (After::Hold, "Hold"),
        (After::Start, "Reset to the first key"),
        (After::Loop, "Loop"),
        (After::PingPong, "Ping-pong"),
        (After::Times(2), "Repeat"),
        (After::Continue, "Continue"),
    ];
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Anim {
    pub v: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<Key>,
    #[serde(default)]
    pub after: After,
}

impl Anim {
    pub fn at(&self, t: f64) -> f32 {
        self.walk(t, false)
    }

    /// the same for values with nothing in between: they jump when the next key is reached
    pub fn step(&self, t: f64) -> f32 {
        self.walk(t, true)
    }

    fn walk(&self, t: f64, step: bool) -> f32 {
        let [first, .., last] = &self.keys[..] else { return self.keys.first().map_or(self.v, |k| k.v) };
        let (from, len) = (first.t as f64, (last.t - first.t) as f64);
        if len <= 0.0 {
            return last.v;
        }
        let over = t - from;
        if over < len {
            return self.between(t, step);
        }
        match self.after {
            After::Start if over >= len + 1.0 => first.v,
            After::Hold | After::Start => last.v,
            After::Loop => self.between(from + over % len, step),
            After::Times(n) if over < len * n as f64 => self.between(from + over % len, step),
            After::Times(_) => last.v,
            After::PingPong => {
                let x = over % (2.0 * len);
                self.between(from + if x > len { 2.0 * len - x } else { x }, step)
            }
            After::Continue if step => last.v,
            After::Continue => {
                let a = self.keys[self.keys.len() - 2];
                last.v + (last.v - a.v) * a.ease.end_speed() * ((over - len) / (last.t - a.t).max(1) as f64) as f32
            }
        }
    }

    fn between(&self, t: f64, step: bool) -> f32 {
        let next = self.keys.partition_point(|k| k.t as f64 <= t);
        if next == 0 {
            return self.keys[0].v;
        }
        let a = self.keys[next - 1];
        let Some(b) = self.keys.get(next).filter(|_| !step) else { return a.v };
        a.v + (b.v - a.v) * a.ease.at(((t - a.t as f64) / (b.t - a.t) as f64) as f32)
    }

    /// numbers from a file may be anything and come in any order
    pub(super) fn tidy(&mut self) {
        if let After::Times(n) = &mut self.after {
            *n = (*n).clamp(1, 1000);
        }
        self.keys.retain(|k| k.v.is_finite() && (-FAR..FAR).contains(&k.t));
        self.keys.iter_mut().for_each(|k| k.ease.tidy());
        self.keys.sort_by_key(|k| k.t);
        self.keys.dedup_by_key(|k| k.t);
    }

    pub fn set(&mut self, t: i64, v: f32) {
        if self.keys.is_empty() {
            self.v = v;
        } else {
            self.key(t, v);
        }
    }

    pub fn key(&mut self, t: i64, v: f32) {
        match self.keys.binary_search_by_key(&t, |k| k.t) {
            Ok(i) => self.keys[i].v = v,
            Err(i) => self.keys.insert(i, Key { t, v, ease: Ease::InOut }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_keeps_the_last_frame_then_returns_to_the_first_value() {
        let mut a = Anim { v: 50.0, after: After::Start, ..Default::default() };
        a.key(-5, 2.0);
        a.key(4, 7.0);
        assert_eq!([4.0, 4.99, 5.0, 100.0].map(|t| a.at(t)), [7.0, 7.0, 2.0, 2.0]);
        assert_eq!([4.0, 5.0].map(|t| a.step(t)), [7.0, 2.0]);
    }

    #[test]
    fn extreme_key_times_and_repeat_counts_do_not_overflow_the_timeline() {
        let mut a = Anim { after: After::Times(u32::MAX), ..Default::default() };
        a.key(i64::MIN, 0.0);
        a.key(-5, 0.0);
        a.key(5, 1.0);
        a.key(FAR, 0.0);
        a.key(i64::MAX, 1.0);
        a.tidy();
        assert_eq!(a.after, After::Times(1000));
        assert_eq!(a.keys.iter().map(|k| k.t).collect::<Vec<_>>(), [-5, 5]);
        assert_eq!(a.at(0.0), 0.5);
        assert_eq!(a.at(5.0), 0.0);
        assert_eq!(a.at(FAR as f64), 1.0);
    }
}
