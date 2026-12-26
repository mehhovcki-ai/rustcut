//! Handles for what stands in space: arrows along its three ways, rings to turn it, and a camera that goes along with the mouse.
use super::handles::View;
use super::mask::say;
use crate::model::*;
use crate::render::{Aff, Eye, Leads, carry_in_space, eye, stands_in_space};
use crate::ui::inspector::space::dragged;
use crate::ui::widgets::icons;
use crate::ui::{Editor, theme};
use eframe::egui::{CursorIcon, Painter, PointerButton, Pos2, Rect, Response, Shape, Stroke, Ui, Vec2, vec2};

/// Where something stands and how it is seen, in canvas pixels.
pub struct Deep {
    pub eye: Eye,
    /// from around its anchor to the world
    world: Aff,
    /// what following does to it
    carry: Aff,
    /// `Param::TurnY`
    turn: f64,
}

/// what the mouse can hold besides the thing itself
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hold {
    /// 0 across, 1 up and down, 2 away
    Arrow(usize),
    /// `Param::TurnX` or `TurnY`
    Ring(Param),
}

const WAYS: [Param; 3] = [Param::X, Param::Y, Param::Z];
/// where the way to the viewer is drawn, from the front
const TOWARDS: Vec2 = vec2(-0.7, 0.7);
/// lengths on the screen, in points
const ARROW: f32 = 62.0;
const RING: f32 = 44.0;

fn long(a: [f64; 3]) -> f64 {
    a.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-9)
}

impl Deep {
    /// None for what lies flat on the canvas
    pub fn new(p: &Project, c: &Clip, head: i64, natural: (f32, f32), leads: &Leads) -> Option<Deep> {
        c.space?;
        let frame = head as f64;
        let eye = eye(p, frame, (p.w as f32, p.h as f32), leads);
        let world = stands_in_space(p, c, frame, leads)?;
        let turn = leads.live(p, c, frame - c.start as f64).get(Param::TurnY, frame - c.start as f64) as f64;
        Some(Deep { eye, world, carry: carry_in_space(p, c, natural, frame, leads).unwrap_or(Aff::ONE), turn })
    }
    pub fn anchor(&self) -> [f64; 3] {
        self.world.axis(3)
    }
    fn show(&self, at: [f64; 3], v: View) -> Option<Pos2> {
        let ([x, y], far) = self.eye.see(at);
        (far > 0.03).then(|| v.show(vec2(x as f32, y as f32)))
    }
    /// how many pixels of the world one point of the screen is there
    fn scale(&self, v: View) -> f64 {
        self.eye.see(self.anchor()).1.max(0.03) / v.k as f64
    }
    /// The way a value goes, as long as a pixel of its own is in the world.
    fn way(&self, i: usize) -> [f64; 3] {
        self.carry.axis(i)
    }
    fn tip(&self, i: usize, v: View) -> Option<Pos2> {
        let way = self.way(i);
        // the end towards the viewer is what one can take, the other one would hide behind the thing
        let k = if i == 2 { -1.0 } else { 1.0 } * ARROW as f64 * self.scale(v) / long(way);
        let (mid, tip) = (self.show(self.anchor(), v)?, self.show([0, 1, 2].map(|r| self.anchor()[r] + way[r] * k), v)?);
        // one that points at the viewer has no length, so it is drawn as people draw it on paper: to the lower left
        Some(if (tip - mid).length() < 18.0 { mid + TOWARDS * ARROW * 0.7 } else { tip })
    }
    /// A ring around the axis it turns. Seen from its side it would be a line, so it always is a little open.
    fn ring(&self, of: Param, v: View) -> Vec<Pos2> {
        let Some(mid) = self.show(self.anchor(), v) else { return vec![] };
        // turning around the upright axis comes last, so the other one goes along with it
        let axis = if of == Param::TurnY { self.way(1) } else { self.carry.of(Aff::turned(0.0, self.turn, 0.0)).axis(0) };
        let k = RING as f64 * self.scale(v) / long(axis);
        let end = self.show([0, 1, 2].map(|r| self.anchor()[r] + axis[r] * k), v).unwrap_or(mid);
        let up = (end - mid) / RING;
        let open = (1.0 - up.length_sq()).max(0.0).sqrt().max(0.3);
        let up = if up.length() > 0.05 { up.normalized() } else { Vec2::Y };
        let at = |i: i32| {
            let (sin, cos) = (i as f32 / 48.0 * std::f32::consts::TAU).sin_cos();
            mid + (up.rot90() * cos + up * sin * open) * RING
        };
        (0..=48).map(at).collect()
    }
    pub fn at(&self, p: Pos2, v: View) -> Option<Hold> {
        let tip = |i: &usize| self.tip(*i, v).is_some_and(|t| t.distance(p) < 10.0);
        if let Some(i) = (0..3).find(tip) {
            return Some(Hold::Arrow(i));
        }
        let near = |of: &Param| {
            let r = self.ring(*of, v);
            r.windows(2).any(|w| {
                let (a, b) = (w[0], w[1]);
                let x = ((p - a).dot(b - a) / (b - a).length_sq().max(1e-3)).clamp(0.0, 1.0);
                a.lerp(b, x).distance(p) < 5.0
            })
        };
        [Param::TurnY, Param::TurnX].into_iter().find(near).map(Hold::Ring)
    }
    /// New values when the mouse went from one place on the canvas to another.
    pub fn pulled(&self, c: &Clip, t: f64, canvas: Vec2, hold: Hold, from: Vec2, to: Vec2) -> Vec<(Param, f32)> {
        match hold {
            Hold::Arrow(i) => {
                // how far the thing goes on the screen for a pixel of its own
                let a = self.anchor();
                let (p, _) = self.eye.see(a);
                let (q, _) = self.eye.see([0, 1, 2].map(|r| a[r] + self.way(i)[r]));
                let way = vec2((q[0] - p[0]) as f32, (q[1] - p[1]) as f32);
                // seen from its end it goes where it is drawn
                let way = if way.length() < 18.0 / ARROW { TOWARDS * -0.5 } else { way };
                let by = (to - from).dot(way) / way.length_sq();
                let size = [canvas.x, canvas.y, canvas.y][i];
                vec![(WAYS[i], c.get(WAYS[i], t) + by / size)]
            }
            Hold::Ring(of) => {
                let v = (to - from) * 0.35 * (720.0 / canvas.y);
                let by = if of == Param::TurnY { v.x } else { -v.y };
                vec![(of, c.get(of, t) + by)]
            }
        }
    }
    /// The thing goes where the mouse goes, on the upright plane one looks at the most. That is the one of the canvas for a camera
    /// that is not far around to the side.
    pub fn moved(&self, c: &Clip, t: f64, canvas: Vec2, from: Vec2, to: Vec2) -> Vec<(Param, f32)> {
        let on = self.anchor();
        let (px, _) = self.eye.see(on);
        let sight = self.eye.look(px);
        let l = long(sight);
        let n = if (sight[2] / l).abs() > 0.4 {
            [0.0, 0.0, 1.0]
        } else if (sight[0] / l).abs() > 0.4 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let find = |p: Vec2| self.eye.meet([p.x as f64, p.y as f64], on, n);
        let (Some(a), Some(b)) = (find(from), find(to)) else { return vec![] };
        // into its own numbers
        let back = self.carry.undo();
        let (a, b) = (back.at(a), back.at(b));
        let size = [canvas.x, canvas.y, canvas.y];
        (0..3).filter(|i| (b[*i] - a[*i]).abs() > 1e-9).map(|i| (WAYS[i], c.get(WAYS[i], t) + ((b[i] - a[i]) as f32) / size[i])).collect()
    }

    pub fn paint(&self, c: &Clip, held: Option<Hold>, v: View, over: Option<Hold>, painter: &Painter) {
        let Some(mid) = self.show(self.anchor(), v) else { return };
        let strong = |h: Hold| held == Some(h) || held.is_none() && over == Some(h);
        if c.light().is_none() {
            for of in [Param::TurnY, Param::TurnX] {
                let h = Hold::Ring(of);
                if held.is_some_and(|x| x != h) {
                    continue;
                }
                let line = self.ring(of, v);
                let color = theme::AXES[(of == Param::TurnY) as usize];
                painter.add(Shape::line(line.clone(), theme::edge(if strong(h) { 3.0 } else { 1.5 })));
                painter.add(Shape::line(line, Stroke::new(if strong(h) { 3.0 } else { 1.5 }, color)));
            }
        }
        for i in 0..3 {
            let h = Hold::Arrow(i);
            let Some(tip) = self.tip(i, v).filter(|_| held.is_none_or(|x| x == h)) else { continue };
            let wide = if strong(h) { 4.0 } else { 2.0 };
            painter.line_segment([mid, tip], theme::edge(wide));
            painter.line_segment([mid, tip], Stroke::new(wide, theme::AXES[i]));
            painter.circle(tip, if strong(h) { 7.0 } else { 5.5 }, theme::AXES[i], Stroke::new(1.0, theme::BACK));
        }
        self.lamp(c, v, painter);
    }
    /// where a light is, nothing else shows it
    pub fn lamp(&self, c: &Clip, v: View, painter: &Painter) {
        if let (Some(l), Some(mid)) = (c.light(), self.show(self.anchor(), v)) {
            painter.circle(mid, 13.0, theme::PANEL, Stroke::new(1.5, theme::TEXT));
            let sign = if l.kind == "light_sun" { icons::SUN } else { icons::LIGHTBULB };
            icons::paint(painter, mid, sign, 16.0, theme::TEXT, true);
        }
    }
}

/// The selected camera under the playhead, when it is the one that films.
pub fn filming(ed: &Editor) -> Option<Id> {
    let sel = ed.selected();
    let c = ed.p.camera_at(ed.head()).filter(|c| sel.contains(&c.id) && sel.len() == 1)?;
    let (t, _) = ed.p.find(c.id)?;
    (!ed.p.tracks[t].lock).then_some(c.id)
}

/// A camera is moved by dragging what it sees: around it, to the side with the right button or Shift, and closer with the wheel.
/// True while it has the mouse.
pub fn film(ed: &mut Editor, from: &mut Option<[f64; 5]>, r: &Response, v: View, ui: &Ui) -> bool {
    let Some(id) = filming(ed) else {
        *from = None;
        return false;
    };
    let head = ed.head();
    let base = ed.base.clone();
    let Some(c) = base.clip(id) else { return false };
    let at = head - c.start;
    let t = at as f64;
    if r.hovered() {
        ui.ctx().set_cursor_icon(if from.is_some() { CursorIcon::Grabbing } else { CursorIcon::Grab });
        let by = ui.input(|i| if i.modifiers.is_none() { i.smooth_scroll_delta.y } else { 0.0 });
        if by != 0.0
            && let Some(s) = c.effect(STAGE).and_then(|e| e.slot("distance", 0))
            && let Some(a) = ed.edit().clip_mut(id)
        {
            let v = a.get(s, t) * (-by * 0.0025).exp();
            a.anim_mut(s).into_iter().for_each(|a| a.set(at, v.clamp(0.02, 20.0)));
        }
    }
    let shift = ui.input(|i| i.modifiers.shift);
    let turns = r.dragged_by(PointerButton::Primary) && !shift;
    let slides = r.dragged_by(PointerButton::Secondary) || r.dragged_by(PointerButton::Primary) && shift;
    if !turns && !slides {
        *from = None;
        return false;
    }
    if ed.rate != 0.0 {
        ed.play(0.0);
    }
    let now = [Param::TurnX, Param::TurnY, Param::X, Param::Y, Param::Z].map(|p| c.get(p, t) as f64);
    // the exact way of this drag, counted from where it began
    let mut to = from.unwrap_or(now);
    let by = r.drag_delta();
    if turns {
        [to[0], to[1]] = dragged([to[0], to[1]], by * 0.35, true);
    } else {
        let leads = ed.renderer.leads(&base, c);
        let (w, h) = (base.w as f64, base.h as f64);
        let eye = eye(&base, head as f64, (base.w as f32, base.h as f32), &leads);
        let mid = [w * (0.5 + to[2]), h * (0.5 + to[3]), h * to[4]];
        let far = eye.see(mid).1.max(0.02) / v.k as f64;
        let side = Aff::turned(to[0], to[1], now_roll(c, t));
        for (i, size) in [w, h, h].into_iter().enumerate() {
            to[2 + i] -= (side.axis(0)[i] * by.x as f64 + side.axis(1)[i] * by.y as f64) * far / size;
        }
    }
    *from = Some(to);
    ed.redo_drag(|p| {
        let Some(c) = p.clip_mut(id) else { return };
        for (p, (v, was)) in [Param::TurnX, Param::TurnY, Param::X, Param::Y, Param::Z].into_iter().zip(to.into_iter().zip(now)) {
            if (v - was).abs() > 1e-9 {
                c.anim(p).set(at, v as f32);
            }
        }
    });
    true
}

fn now_roll(c: &Clip, t: f64) -> f64 {
    c.get(Param::Rotation, t) as f64
}

/// what to do with the camera, at the lower edge
pub fn hint(ed: &Editor, area: Rect, painter: &Painter) {
    if filming(ed).is_some() && ed.rate == 0.0 {
        say("Drag to go around, right button or Shift to go sideways, wheel to go closer", area, painter);
    }
}
