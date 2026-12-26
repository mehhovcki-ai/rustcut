//! A clip as it is at one moment, with everything written into it that does not come from its own keys.
//! Whoever draws asks for this first and then works with plain numbers. Nothing depends on what was drawn before.
use crate::model::*;
use std::borrow::Cow;

impl Project {
    /// `c` at frame `t` of itself. Its numbers are only right for this moment.
    pub fn live<'a>(&self, c: &'a Clip, t: f64) -> Cow<'a, Clip> {
        let Some(turn) = c.heading((self.w as f32, self.h as f32), t) else { return Cow::Borrowed(c) };
        let mut now = c.clone();
        let v = c.get(Param::Rotation, t) + turn;
        *now.anim(Param::Rotation) = Anim { v, ..Default::default() };
        Cow::Owned(now)
    }
}

impl Clip {
    /// Degrees from "to the right" to where the clip is going at frame `t`. None when it does not turn along its path.
    pub fn heading(&self, canvas: (f32, f32), t: f64) -> Option<f32> {
        if !self.orient {
            return None;
        }
        let at = |t: f64| [self.get(Param::X, t) * canvas.0, self.get(Param::Y, t) * canvas.1];
        let way = |a: f64, b: f64| {
            let (a, b) = (at(a), at(b));
            let d = [b[0] - a[0], b[1] - a[1]];
            // less than this is no movement but rounding
            (d[0].hypot(d[1]) > canvas.1 * 1e-5).then(|| d[1].atan2(d[0]).to_degrees())
        };
        // Standing still it looks where it last went, and before it starts where it will go. The steps grow, so the
        // longest pause takes a few dozen looks and the direction is still that of the end of the way.
        let long = self.len as f64 + 1.0;
        let steps = || std::iter::successors(Some(0.5), |h| Some(h * 1.2)).take_while(|h| *h < long * 1.2);
        let back = || steps().find_map(|h| way(t - h, t));
        let on = || steps().find_map(|h| way(t, t + h));
        way(t - 0.25, t + 0.25).or_else(back).or_else(on).or(Some(0.0))
    }
}
