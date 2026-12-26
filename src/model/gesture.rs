//! Keys out of a movement that was made by hand while the video played.
use crate::model::*;

/// Values that belong together, one line for every frame that was seen: position is two numbers and one movement.
pub type Moment<const N: usize> = (i64, [f32; N]);

/// Few keys that follow `seen`, no number further off than `within`. All numbers get their keys on the same frames.
/// A hand trembles, so it is smoothed over about `calm` frames first. Pieces meet at the same speed, nothing has corners.
pub fn trace<const N: usize>(seen: &[Moment<N>], within: [f32; N], calm: f32) -> [Vec<Key>; N] {
    let (Some(first), Some(last)) = (seen.first(), seen.last()) else { return std::array::from_fn(|_| vec![]) };
    let len = (last.0 - first.0).max(0) as usize;
    // the window does not draw every frame of the project
    let mut raw = Vec::with_capacity(len + 1);
    let mut n = 0;
    for t in first.0..=first.0 + len as i64 {
        while n + 1 < seen.len() && seen[n + 1].0 <= t {
            n += 1;
        }
        let (a, b) = (&seen[n], seen.get(n + 1).unwrap_or(&seen[n]));
        let x = (t - a.0) as f32 / (b.0 - a.0).max(1) as f32;
        raw.push(std::array::from_fn::<f32, N, _>(|i| a.1[i] + (b.1[i] - a.1[i]) * x));
    }
    // beyond the ends it goes on as if turned around there, so both ends stay exactly where they are
    let end = raw.len() as i64 - 1;
    let at = |k: i64, i: usize| match k {
        k if k < 0 => 2.0 * raw[0][i] - raw[(-k).min(end) as usize][i],
        k if k > end => 2.0 * raw[end as usize][i] - raw[(2 * end - k).max(0) as usize][i],
        k => raw[k as usize][i],
    };
    let reach = (calm * 3.0).ceil() as i64;
    let weight = |d: i64| (-(d as f32 / calm.max(0.01)).powi(2) / 2.0).exp();
    let all: f32 = (-reach..=reach).map(weight).sum();
    let mut line: Vec<[f32; N]> =
        (0..=end).map(|k| std::array::from_fn(|i| (-reach..=reach).map(|d| at(k + d, i) * weight(d)).sum::<f32>() / all)).collect();
    (line[0], line[end as usize]) = (raw[0], raw[end as usize]);
    let speed = |k: usize, i: usize| {
        let (a, b) = (k.saturating_sub(1), (k + 1).min(line.len() - 1));
        (line[b][i] - line[a][i]) / (b - a).max(1) as f32
    };
    // with handles at a third and two thirds a Bezier curve is a cubic in time, and any speed at both ends can be set
    let ease = |a: usize, b: usize, i: usize| {
        let (dt, dv) = ((b - a) as f32 / 3.0, line[b][i] - line[a][i]);
        if dv.abs() < within[i] * 0.05 {
            return Ease::Linear;
        }
        let mut e = Ease::Bezier(1.0 / 3.0, speed(a, i) * dt / dv, 2.0 / 3.0, 1.0 - speed(b, i) * dt / dv);
        e.tidy();
        e
    };
    let mut stops = vec![0, line.len() - 1];
    let mut parts = vec![(0, line.len() - 1)];
    while let Some((a, b)) = parts.pop() {
        let eases: [Ease; N] = std::array::from_fn(|i| ease(a, b, i));
        let off = |k: usize| {
            let x = (k - a) as f32 / (b - a) as f32;
            let one = |i: usize| (line[a][i] + (line[b][i] - line[a][i]) * eases[i].at(x) - line[k][i]).abs() / within[i];
            (0..N).map(one).fold(0.0, f32::max)
        };
        if let Some(far) = (a + 1..b).max_by(|x, y| off(*x).total_cmp(&off(*y))).filter(|k| off(*k) > 1.0) {
            stops.push(far);
            parts.extend([(a, far), (far, b)]);
        }
    }
    stops.sort();
    stops.dedup();
    std::array::from_fn(|i| {
        let key = |(n, k): (usize, &usize)| Key {
            t: first.0 + *k as i64,
            v: line[*k][i],
            ease: stops.get(n + 1).map_or(Ease::InOut, |b| ease(*k, *b, i)),
        };
        stops.iter().enumerate().map(key).collect()
    })
}

impl Clip {
    /// Put a recorded movement into its keys, frames count from the start of the clip. What was there before and after stays.
    pub fn record<const N: usize>(&mut self, params: [Param; N], seen: &[Moment<N>], fps: Fps) {
        let (Some(first), Some(last)) = (seen.first(), seen.last()) else { return };
        // a pixel or two on a full screen, half a degree, a hundredth of the size
        let within = params.map(|p| match p {
            Param::X | Param::Y | Param::Z => 0.0015,
            Param::Rotation | Param::TurnX | Param::TurnY => 0.5,
            p => (p.info().max - p.info().min).min(1.0) * 0.005,
        });
        for (p, new) in params.into_iter().zip(trace(seen, within, fps.f64() as f32 * 0.05)) {
            // it stood still, and it did so before: a plain value stays a plain value
            if self.params.get(&p).is_none_or(|a| a.keys.is_empty()) && new.iter().all(|k| k.v == self.get(p, 0.0)) {
                continue;
            }
            let a = self.anim(p);
            a.keys.retain(|k| k.t < first.0 || k.t > last.0);
            a.keys.extend(new);
            a.keys.sort_by_key(|k| k.t);
        }
    }
}
