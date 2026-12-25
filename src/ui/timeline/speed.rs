//! The speed of a clip as a line on it, to bend right there.
use super::Lanes;
use super::drag::BAR;
use crate::model::*;
use crate::ui::inspector::ramp::{at_height, ceiling, height};
use crate::ui::theme;
use eframe::egui::{Painter, Pos2, Rect, Shape, Stroke, pos2};

/// where the speed line of a clip is on the screen
pub(super) struct Speed {
    left: f32,
    scale: f32,
    top: f32,
    bottom: f32,
    most: f64,
}

impl Speed {
    /// `rect` is the clip on screen. Small ones have no line, and only those with a curve have one.
    pub fn new(rect: Rect, l: &Lanes, c: &Clip) -> Option<Speed> {
        let r = c.ramp.as_ref().filter(|_| !c.freeze && !c.remapped())?;
        let on = Speed { left: l.x(c.start), scale: l.scale, top: rect.top() + BAR + 5.0, bottom: rect.bottom() - 6.0, most: ceiling(r) };
        (on.bottom - on.top > 14.0 && c.len as f32 * l.scale > 40.0).then_some(on)
    }
    pub fn y(&self, v: f64) -> f32 {
        self.bottom - height(v, self.most) * (self.bottom - self.top)
    }
    pub fn value(&self, y: f32) -> f64 {
        at_height((self.bottom - y) / (self.bottom - self.top), self.most)
    }
    /// speed that is seen at a point of the screen
    pub fn at(&self, c: &Clip, x: f32, fps: Fps) -> f64 {
        c.rate(((x - self.left) / self.scale) as f64, fps).abs()
    }
    /// the points of the curve that lie on the clip, by their number in its shape
    pub fn points(&self, c: &Clip, fps: Fps) -> Vec<(usize, Pos2)> {
        let Some(r) = &c.ramp else { return vec![] };
        let part = c.part(fps);
        let place = |p: &(f64, f64, Ease)| {
            let k = c.frame_at(part.0 + p.0 * (part.1 - part.0), fps)?;
            Some(pos2(self.left + k as f32 * self.scale, self.y(p.1 * c.speed)))
        };
        r.shape(part).iter().enumerate().filter_map(|(i, p)| Some((i, place(p)?))).collect()
    }
    pub fn paint(&self, paint: &Painter, seen: Rect, c: &Clip, fps: Fps, selected: bool) {
        let n = (seen.width() / 3.0).ceil().max(1.0) as usize;
        let line: Vec<Pos2> = (0..=n)
            .map(|i| seen.left() + seen.width() * i as f32 / n as f32)
            .map(|x| pos2(x, self.y(self.at(c, x, fps)).clamp(self.top, self.bottom)))
            .collect();
        // it has to be seen on any picture
        paint.add(Shape::line(line.clone(), theme::edge(1.5)));
        paint.add(Shape::line(line, Stroke::new(1.5, if selected { theme::TEXT } else { theme::DIM })));
        for (_, at) in self.points(c, fps).into_iter().filter(|_| selected) {
            paint.circle(at, 4.0, theme::KEY, Stroke::new(1.0, theme::BACK));
        }
    }
}
