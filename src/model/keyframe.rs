use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Ease {
    Linear,
    Hold,
    In,
    Out,
    InOut,
}

/// `t` is in frames from the start of the clip. `ease` shapes the way to the next key.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Key {
    pub t: i64,
    pub v: f32,
    pub ease: Ease,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Anim {
    pub v: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<Key>,
}

impl Anim {
    pub fn at(&self, t: f64) -> f32 {
        let next = self.keys.partition_point(|k| k.t as f64 <= t);
        if self.keys.is_empty() {
            return self.v;
        }
        if next == 0 {
            return self.keys[0].v;
        }
        let a = self.keys[next - 1];
        let Some(b) = self.keys.get(next) else { return a.v };
        let x = ((t - a.t as f64) / (b.t - a.t) as f64) as f32;
        let x = match a.ease {
            Ease::Linear => x,
            Ease::Hold => 0.0,
            Ease::In => x * x * x,
            Ease::Out => 1.0 - (1.0 - x).powi(3),
            Ease::InOut => x * x * (3.0 - 2.0 * x),
        };
        a.v + (b.v - a.v) * x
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
