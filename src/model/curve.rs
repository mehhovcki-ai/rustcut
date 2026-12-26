//! Curves drawn with the mouse that say what becomes of a tone. One is a value of an effect with sixteen numbers, x and y of
//! up to eight points, so keyframes, copying and saving know nothing new. What `tidy_effects` leaves of a value is as much.
use crate::model::*;

/// points a curve can have
pub const BENDS: usize = 8;
/// x and y of a point that is not in use lie out here
pub const NOWHERE: f32 = 2.0;
/// points keep this much room between them, two on one spot have no order
const APART: f32 = 0.01;

/// all numbers of a curve at one moment
pub type Bends = [f32; 2 * BENDS];

/// The points that count, from left to right.
pub fn bends(all: &Bends) -> Vec<[f32; 2]> {
    let mut out: Vec<[f32; 2]> = all.chunks(2).filter(|p| p[0] <= 1.0).map(|p| [p[0], p[1].min(1.0)]).collect();
    // a file can have them in any order, and an easing that overshoots can turn two around
    out.sort_by(|a, b| a[0].total_cmp(&b[0]));
    out.dedup_by(|b, a| b[0] - a[0] < 1e-4);
    out
}

/// Every tone stays what it is.
pub fn straight(all: &Bends) -> bool {
    let all = bends(all);
    // beside the ends a curve goes on level, so it has to reach both
    all.iter().all(|p| p[0] == p[1]) && all.first().is_some_and(|p| p[0] == 0.0) && all.last().is_some_and(|p| p[0] == 1.0)
}

/// The height of a curve at these places. It goes softly through its points and never beyond them, where a common spline would
/// swing over: a highlight that is pulled down must not make the tones beside it brighter (Fritsch and Carlson).
pub fn heights(points: &[[f32; 2]], at: impl Iterator<Item = f32>) -> Vec<f32> {
    let [first, .., last] = points else { return at.map(|x| points.first().map_or(x, |p| p[1])).collect() };
    let rise: Vec<f32> = points.windows(2).map(|w| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0])).collect();
    let slope = |i: usize| match (i.checked_sub(1).map(|i| rise[i]), rise.get(i)) {
        (Some(a), Some(&b)) if a * b <= 0.0 => 0.0,
        // the harmonic mean, weighted by how far away the neighbours are
        (Some(a), Some(&b)) => {
            let (l, r) = (points[i][0] - points[i - 1][0], points[i + 1][0] - points[i][0]);
            3.0 * (l + r) / ((2.0 * r + l) / a + (r + 2.0 * l) / b)
        }
        (a, b) => a.or(b.copied()).unwrap_or(0.0),
    };
    let slopes: Vec<f32> = (0..points.len()).map(slope).collect();
    at.map(|x| {
        if x <= first[0] || x >= last[0] {
            return if x <= first[0] { first[1] } else { last[1] };
        }
        let i = points.partition_point(|p| p[0] <= x) - 1;
        let ([x0, y0], [x1, y1]) = (points[i], points[i + 1]);
        let (w, t) = (x1 - x0, (x - x0) / (x1 - x0));
        let (a, b) = (w * slopes[i] - (y1 - y0), (y1 - y0) - w * slopes[i + 1]);
        // the line between the two, and what bends it
        (y0 + t * (y1 - y0) + t * (1.0 - t) * ((1.0 - t) * a + t * b)).clamp(0.0, 1.0)
    })
    .collect()
}

impl Clip {
    /// the numbers of a curve at frame `t`, `s` is its first part
    pub fn bends(&self, s: Slot, t: f64) -> Bends {
        let parts = s.parts();
        std::array::from_fn(|i| self.get(parts[i], t))
    }

    /// Change the points of a curve in every key and in what it is without any, so all keys always have the same points.
    fn all_bends(&mut self, s: Slot, change: impl Fn(&mut Vec<[f32; 2]>)) {
        let mut frames: Vec<i64> = s.parts().iter().filter_map(|s| self.anim_at(*s)).flat_map(|a| &a.keys).map(|k| k.t).collect();
        frames.sort();
        frames.dedup();
        let new = |old: Bends| -> Bends {
            let mut all = bends(&old);
            change(&mut all);
            all.resize(BENDS, [NOWHERE; 2]);
            std::array::from_fn(|i| all[i / 2][i % 2])
        };
        let rest = new(std::array::from_fn(|i| self.anim_at(s.parts()[i]).map_or(s.parts()[i].info().default, |a| a.v)));
        let keys: Vec<(i64, Bends)> = frames.iter().map(|t| (*t, new(self.bends(s, *t as f64)))).collect();
        for (i, part) in s.parts().into_iter().enumerate() {
            let Some(a) = self.anim_mut(part) else { return };
            a.v = rest[i];
            keys.iter().for_each(|(t, new)| a.key(*t, new[i]));
        }
    }

    /// One more point on the curve at `x`, which keeps its form there and in all keys. Gives its number, None when it has as many
    /// as it can or there is one already.
    pub fn add_bend(&mut self, s: Slot, t: f64, x: f32) -> Option<usize> {
        let now = bends(&self.bends(s, t));
        let i = now.partition_point(|p| p[0] < x);
        let close = |i: usize| now.get(i).is_some_and(|p| (p[0] - x).abs() < 2.0 * APART);
        if now.len() >= BENDS || close(i) || i > 0 && close(i - 1) {
            return None;
        }
        self.all_bends(s, |all| {
            let from = if i > 0 { all[i - 1][0] } else { 0.0 };
            let to = all.get(i).map_or(1.0, |p| p[0]);
            let x = if x > from && x < to { x } else { (from + to) / 2.0 };
            let y = heights(all, [x].into_iter())[0];
            all.insert(i, [x, y]);
        });
        Some(i)
    }

    /// Two are always left.
    pub fn drop_bend(&mut self, s: Slot, i: usize) {
        self.all_bends(s, |all| {
            if all.len() > 2 && i < all.len() {
                all.remove(i);
            }
        });
    }

    /// Put point `i` somewhere at frame `t`, between its neighbours.
    pub fn move_bend(&mut self, s: Slot, i: usize, t: i64, [x, y]: [f32; 2]) {
        let mut all = bends(&self.bends(s, t as f64));
        if i >= all.len() {
            return;
        }
        let from = if i > 0 { all[i - 1][0] + APART } else { 0.0 };
        let to = all.get(i + 1).map_or(1.0, |p| p[0] - APART);
        all[i] = [x.clamp(from.min(to), to), y.clamp(0.0, 1.0)];
        all.resize(BENDS, [NOWHERE; 2]);
        for (part, v) in s.parts().into_iter().zip(all.into_iter().flatten()) {
            self.anim_mut(part).into_iter().for_each(|a| a.set(t, v));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(points: &[[f32; 2]], x: f32) -> f32 {
        heights(points, [x].into_iter())[0]
    }

    #[test]
    fn a_curve_goes_through_its_points_and_never_beyond() {
        assert!((0..=100).map(|i| i as f32 / 100.0).all(|x| (at(&[[0.0, 0.0], [1.0, 1.0]], x) - x).abs() < 1e-6));
        // known values: the slopes are 2, 0.75 and 0.4 here
        let s = [[0.0, 0.0], [0.25, 0.5], [1.0, 0.8]];
        let mid = 3.0 / ((1.75 / 2.0 + 1.25 / 0.4) / 1.0);
        let t = 0.4;
        let (w, y0, y1) = (0.25, 0.0, 0.5);
        let known =
            w * 2.0 * (t * t * t - 2.0 * t * t + t) + y0 + (y1 - y0) * (3.0 * t * t - 2.0 * t * t * t) + w * mid * (t * t * t - t * t);
        assert!((at(&s, 0.1) - known).abs() < 1e-6, "{} {known}", at(&s, 0.1));
        let mut d = fuzz::Dice::new(5);
        for _ in 0..500 {
            let mut all: Bends = std::array::from_fn(|_| d.below(1000) as f32 / 999.0);
            all[14] = NOWHERE;
            let p = bends(&all);
            assert!(p.iter().all(|p1| (at(&p, p1[0]) - p1[1]).abs() < 1e-5));
            for w in p.windows(2) {
                let (low, high) = (w[0][1].min(w[1][1]), w[0][1].max(w[1][1]));
                let ys = heights(&p, (0..=20).map(|i| w[0][0] + (w[1][0] - w[0][0]) * i as f32 / 20.0));
                assert!(ys.iter().all(|y| *y > low - 1e-5 && *y < high + 1e-5), "{p:?}");
            }
        }
        // beside its ends it is level
        assert_eq!((at(&[[0.2, 0.1], [0.8, 0.9]], 0.0), at(&[[0.2, 0.1], [0.8, 0.9]], 1.0)), (0.1, 0.9));
    }

    #[test]
    fn all_keys_of_a_curve_have_the_same_points() {
        let mut c = Clip::new(1, Kind::Adjust, 0, 100);
        let id = c.add_effect(EffectKind::find("curves").unwrap());
        let s = c.effect(id).unwrap().slot("all", 0).unwrap();
        assert!(straight(&c.bends(s, 0.0)));
        assert!(c.effects_at(0.0).is_empty());
        assert_eq!(c.add_bend(s, 0.0, 0.5), Some(1));
        assert!(straight(&c.bends(s, 0.0)), "a new point changes nothing");
        c.move_bend(s, 1, 0, [0.4, 0.7]);
        assert_eq!(bends(&c.bends(s, 50.0)), [[0.0, 0.0], [0.4, 0.7], [1.0, 1.0]]);
        // it can not get past the next one, or out of the picture
        c.move_bend(s, 1, 0, [5.0, 3.0]);
        assert_eq!(bends(&c.bends(s, 0.0))[1], [1.0 - APART, 1.0]);

        for part in s.parts() {
            let v = c.get(part, 0.0);
            c.anim_mut(part).unwrap().key(0, v);
        }
        c.move_bend(s, 1, 40, [0.4, 0.2]);
        let before = c.bends(s, 40.0);
        assert_eq!(c.add_bend(s, 20.0, 0.2), Some(1));
        for t in [0.0, 40.0] {
            assert_eq!(bends(&c.bends(s, t)).len(), 4);
        }
        // and is still the same curve where it was made
        let line = |b: &Bends| heights(&bends(b), (0..20).map(|i| i as f32 / 19.0));
        let off = line(&before).iter().zip(line(&c.bends(s, 40.0))).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(off < 0.03, "{off}");
        assert!(s.parts().iter().all(|s| c.anim_at(*s).unwrap().keys.len() == 2));
        c.drop_bend(s, 1);
        assert_eq!(bends(&c.bends(s, 40.0)), bends(&before));

        while c.add_bend(s, 0.0, 0.03 + bends(&c.bends(s, 0.0)).len() as f32 * 0.06).is_some() {}
        assert_eq!(bends(&c.bends(s, 0.0)).len(), BENDS);
        (0..20).for_each(|_| c.drop_bend(s, 0));
        assert_eq!(bends(&c.bends(s, 0.0)).len(), 2);
    }
}
