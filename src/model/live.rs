//! A clip as it is at one moment, with everything written into it that does not come from its own keys.
//! Whoever draws asks for this first and then works with plain numbers. Nothing depends on what was drawn before.
use super::drives::Asked;
use crate::model::*;
use std::borrow::Cow;

impl Project {
    /// `c` at frame `t` of itself, only right for this moment. Volume and pan are left to the mixer.
    pub fn live<'a>(&self, c: &'a Clip, t: f64, ears: Ears) -> Cow<'a, Clip> {
        let beats = c.anim_loop.iter().any(|m| m.beat > 0 || m.listen.is_some());
        if c.drives.is_empty() && !c.orient && !beats && !c.is_stuck() {
            return Cow::Borrowed(c);
        }
        let q = Asked::new(ears);
        let mut now = c.clone();
        for s in c.drives.iter().filter_map(|d| c.slot(&d.what)).filter(|s| !s.heard()) {
            let v = self.ask(c, s, t, &q);
            if let Some(a) = now.anim_mut(s) {
                *a = Anim { v, ..Default::default() };
            }
        }
        for m in &mut now.anim_loop {
            if let Some(l) = m.listen.take() {
                self.react(m, &l, t, c.start as f64 + t, &q);
                m.beat = 0;
            }
        }
        for m in now.anim_loop.iter_mut().filter(|m| m.beat > 0) {
            // while no beats are known it runs by itself
            let Some((since, next)) = self.beat_around(Hear::Mix, m.beat as u32, c.start as f64 + t) else { continue };
            let round = if next.is_finite() { since + next } else { m.len as f64 };
            if since < round && round.is_finite() {
                (m.len, m.done) = (round.round().max(1.0) as i64, (since - t).round() as i64 + m.wait);
            } else {
                const LONG: i64 = 1 << 20;
                (m.len, m.done) = (LONG, LONG - 1 - t.round() as i64 + m.wait);
            }
        }
        if c.is_stuck() {
            // after the drives, which may move the same values
            self.unstick(c, &mut now, t);
            self.keep_in_view(c, &mut now, t);
        }
        // the path as drawn, formulas included
        let at = |t: f64| [Param::X, Param::Y].map(|p| self.value(c, p, t, ears));
        if let Some(turn) = c.heading((self.w as f32, self.h as f32), t, &at) {
            let v = now.get(Param::Rotation, t) + turn;
            *now.anim(Param::Rotation) = Anim { v, ..Default::default() };
        }
        Cow::Owned(now)
    }
}

impl Clip {
    /// Degrees from "to the right" to where the clip is going at frame `t`. None when it does not turn along its path.
    /// `at` gives its x and y.
    pub fn heading(&self, canvas: (f32, f32), t: f64, at: &dyn Fn(f64) -> [f32; 2]) -> Option<f32> {
        if !self.orient {
            return None;
        }
        let at = |t: f64| Some(at(t)).map(|[x, y]| [x * canvas.0, y * canvas.1]).unwrap();
        let way = |a: f64, b: f64| {
            let (a, b) = (at(a), at(b));
            let d = [b[0] - a[0], b[1] - a[1]];
            // less than this is no movement but rounding
            (d[0].hypot(d[1]) > canvas.1 * 1e-5).then(|| d[1].atan2(d[0]).to_degrees())
        };
        // no movement here: look back, then forward, in growing steps
        let long = self.len as f64 + 1.0;
        let steps = || std::iter::successors(Some(0.5), |h| Some(h * 1.2)).take_while(|h| *h < long * 1.2);
        let back = || steps().find_map(|h| way(t - h, t));
        let on = || steps().find_map(|h| way(t, t + h));
        way(t - 0.25, t + 0.25).or_else(back).or_else(on).or(Some(0.0))
    }
}
