use super::{DIAMOND, Line, ROW, RULER, View, What, color, ops, shape, text};
use crate::model::*;
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align2, Color32, CursorIcon, PointerButton, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use ops::Sel;

type Key3 = (Id, Param, i64);

/// a drag that is going on in the plot
pub struct Drag {
    what: Grab,
    from: Pos2,
    /// the selected keys when it began
    sel: Sel,
    /// a press only becomes a drag after some pixels
    moved: bool,
}

#[derive(Clone, Copy)]
enum Grab {
    /// all selected keys, held at this one, which was on this frame of the timeline
    Keys(Key3, i64),
    /// the left or right edge of the selection
    Edge(bool, i64),
    Handle {
        key: Key3,
        out: bool,
        t: f64,
        v: f32,
    },
    /// draws a box, the old selection stays or not
    Box(bool),
}

/// a key on screen
struct Dot {
    key: Key3,
    /// frame on the timeline
    t: i64,
    ease: Ease,
    at: Pos2,
}

/// frames of the timeline and numbers to pixels, and back
#[derive(Clone, Copy)]
struct Axes {
    area: Rect,
    scale: f64,
    first: f64,
    low: f32,
    /// numbers per pixel
    per: f32,
}

impl Axes {
    fn x(&self, t: f64) -> f32 {
        self.area.left() + ((t - self.first) * self.scale) as f32
    }
    fn t(&self, x: f32) -> f64 {
        self.first + (x - self.area.left()) as f64 / self.scale
    }
    fn y(&self, v: f32) -> f32 {
        self.area.bottom() - (v - self.low) / self.per
    }
}

impl View {
    /// the number a curve shows at a frame of its clip
    fn number(&self, c: &Clip, param: Param, t: f64, fps: f64) -> f32 {
        let show = param.info().show;
        if !self.speed {
            return c.get(param, t) * show;
        }
        // look a little ahead, but never across a key, where a value may jump
        const H: f64 = 1.0 / 128.0;
        let t = (t * 64.0).floor() / 64.0;
        ((c.get(param, t + H) - c.get(param, t)) as f64 / H * fps) as f32 * show
    }

    /// the values that have a curve
    fn curves<'a>(&'a self, p: &'a Project, lines: &'a [Line]) -> impl Iterator<Item = (&'a Clip, Param, &'a Anim)> {
        lines.iter().filter_map(|l| {
            let param = l.param().filter(|v| !self.hidden.contains(v))?;
            let c = p.clip(l.clip)?;
            Some((c, param, c.params.get(&param).filter(|a| !a.keys.is_empty())?))
        })
    }

    fn fit_range(&self, p: &Project, lines: &[Line]) -> (f32, f32) {
        let fps = p.fps.f64();
        let n = (6000 / self.curves(p, lines).count().max(1)).clamp(12, 400);
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for (c, param, a) in self.curves(p, lines) {
            let samples = (0..=n).map(|i| c.len as f64 * i as f64 / n as f64);
            for t in samples.chain(a.keys.iter().map(|k| k.t as f64)) {
                let v = self.number(c, param, t, fps);
                (lo, hi) = (lo.min(v), hi.max(v));
            }
        }
        if lo > hi {
            return (0.0, 100.0);
        }
        // a flat line belongs in the middle
        let extra = if hi - lo < 1e-3 { (hi.abs() * 0.2).max(1.0) } else { (hi - lo) * 0.12 };
        (lo - extra, hi + extra)
    }

    fn dots(&self, p: &Project, lines: &[Line], ax: &Axes) -> Vec<Dot> {
        let fps = p.fps.f64();
        let mut out = vec![];
        for (i, l) in lines.iter().enumerate() {
            let Some(param) = l.param() else { continue };
            if self.curves && self.hidden.contains(&param) {
                continue;
            }
            let Some(c) = p.clip(l.clip) else { continue };
            for k in c.params.get(&param).map_or(&[][..], |a| &a.keys) {
                let y = match (self.curves, self.speed) {
                    (false, _) => ax.area.top() + (i as f32 + 0.5) * ROW - self.top,
                    (true, false) => ax.y(k.v * param.info().show),
                    (true, true) => ax.y(self.number(c, param, k.t as f64, fps)),
                };
                let t = c.start + k.t;
                out.push(Dot { key: (l.clip, param, k.t), t, ease: k.ease, at: pos2(ax.x(t as f64), y) });
            }
        }
        out
    }

    /// Bezier handles of the selected keys: key, side, frame and value in the clip, place on screen
    fn handles(&self, p: &Project, dots: &[Dot], ax: &Axes) -> Vec<(Key3, bool, f64, f32, [Pos2; 2])> {
        let mut out = vec![];
        if !self.curves || self.speed {
            return out;
        }
        for d in dots.iter().filter(|d| self.sel.contains(&d.key)) {
            let (id, param, t) = d.key;
            let Some(c) = p.clip(id) else { continue };
            let Some(a) = c.params.get(&param) else { continue };
            let Ok(i) = a.keys.binary_search_by_key(&t, |k| k.t) else { continue };
            for side in [false, true] {
                let near = if side { a.keys.get(i + 1) } else { i.checked_sub(1).map(|i| &a.keys[i]) };
                // no room to grab anything
                if near.is_none_or(|k| ((k.t - t).abs() as f64 * ax.scale) < 24.0) {
                    continue;
                }
                let Some((ht, hv)) = ops::handle(a, i, side) else { continue };
                let at = pos2(ax.x(ht + c.start as f64), ax.y(hv * param.info().show));
                // far up or down it stays in reach
                let y = at.y.clamp(ax.area.top() + 5.0, ax.area.bottom() - 5.0);
                out.push((d.key, side, ht, hv, [d.at, pos2(at.x, y)]));
            }
        }
        out
    }

    /// around the selected keys, when they can be stretched
    fn bounds(&self, dots: &[Dot]) -> Option<Rect> {
        let mut r = Rect::NOTHING;
        dots.iter().filter(|d| self.sel.contains(&d.key)).for_each(|d| r.extend_with(d.at));
        (r.width() > 0.5).then(|| r.expand2(vec2(11.0, 10.0)))
    }

    /// what is under the mouse
    fn hit(&self, p: &Project, dots: &[Dot], ax: &Axes, at: Pos2) -> Option<Grab> {
        let near = |d: Pos2| (d - at).length();
        let dot = dots.iter().map(|d| (near(d.at), d)).filter(|d| d.0 <= 8.0).min_by(|a, b| a.0.total_cmp(&b.0));
        let handles = self.handles(p, dots, ax);
        let handle = handles.iter().map(|h| (near(h.4[1]), h)).filter(|h| h.0 <= 8.0).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((far, h)) = handle
            && dot.is_none_or(|d| far < d.0)
        {
            return Some(Grab::Handle { key: h.0, out: h.1, t: h.2, v: h.3 });
        }
        if let Some((_, d)) = dot {
            return Some(Grab::Keys(d.key, d.t));
        }
        let b = self.bounds(dots).filter(|b| b.y_range().contains(at.y))?;
        let (lo, hi) = ops::span(p, &self.sel)?;
        let left = (at.x - b.left()).abs() < (at.x - b.right()).abs();
        let edge = if left { b.left() } else { b.right() };
        ((at.x - edge).abs() <= 5.0).then_some(Grab::Edge(left, if left { lo } else { hi }))
    }

    /// the value whose row or curve is under the mouse
    fn under(&self, p: &Project, lines: &[Line], ax: &Axes, at: Pos2) -> Option<(Id, Param)> {
        if !self.curves {
            let l = lines.get(((at.y - ax.area.top() + self.top) / ROW) as usize)?;
            return Some((l.clip, l.param()?));
        }
        let far = |c: &Clip, v: Param| (ax.y(self.number(c, v, ax.t(at.x) - c.start as f64, p.fps.f64())) - at.y).abs();
        let all = self.curves(p, lines).map(|(c, v, _)| (far(c, v), c.id, v));
        all.filter(|c| c.0 <= 12.0).min_by(|a, b| a.0.total_cmp(&b.0)).map(|c| (c.1, c.2))
    }

    pub(super) fn plot(&mut self, ed: &mut Editor, ui: &mut Ui, area: Rect, lines: &[Line]) {
        let (ruler, body) = area.split_top_bottom_at_y(area.top() + RULER);
        let r = ui.interact(body, ui.scope_id().with("plot"), Sense::click_and_drag());
        let scrub = ui.interact(ruler, ui.scope_id().with("ruler"), Sense::click_and_drag());
        let mut p = ed.p.clone();
        let from = lines.iter().map(|l| l.start).min().unwrap_or(0);
        let to = lines.iter().map(|l| l.start + l.len).max().unwrap_or(1);

        if !self.zoomed || self.scale <= 0.0 {
            // room for the numbers of the curves
            let left = if body.width() > 400.0 { 40.0 } else { 18.0 };
            self.scale = (body.width() - left - 18.0).max(20.0) / (to - from) as f32;
            self.scroll = -left as f64 / self.scale as f64;
        }
        let (wheel, zoom, mods) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.modifiers));
        let mouse = ui.input(|i| i.pointer.latest_pos()).unwrap_or(body.center());
        if (r.contains_pointer() || scrub.contains_pointer()) && (wheel != egui::Vec2::ZERO || zoom != 1.0) {
            let px = (mouse.x - body.left()) as f64;
            let at = self.scroll + px / self.scale as f64;
            self.scale = (self.scale * zoom * (wheel.y / 240.0).exp()).clamp(0.005, 80.0);
            self.scroll = at - (px + wheel.x as f64) / self.scale as f64;
            self.zoomed = true;
        }
        if r.dragged_by(PointerButton::Middle) || scrub.dragged_by(PointerButton::Middle) {
            self.scroll -= (r.drag_delta().x + scrub.drag_delta().x) as f64 / self.scale as f64;
            self.top = (self.top - r.drag_delta().y).clamp(0.0, (lines.len() as f32 * ROW - body.height()).max(0.0));
            self.zoomed = true;
        }
        let scrubbing = scrub.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) || scrub.clicked();
        // a drag that leaves the picture takes it along, the right end is often the end of the screen too
        let wide = body.width() as f64 / self.scale as f64;
        let room = 40.0 / self.scale as f64;
        let mut view = self.scroll;
        if scrubbing || self.drag.is_some() {
            let over = (mouse.x - body.right() + 24.0).max(0.0) * 3.0 - (body.left() - mouse.x).max(0.0);
            if over != 0.0 {
                let dt = ui.input(|i| i.stable_dt.min(0.1));
                view += (over.clamp(-120.0, 120.0) * 12.0 * dt / self.scale) as f64;
                ui.request_repaint();
            }
        } else if ed.head() != self.seen {
            view = ops::page(view, wide, (ed.head() - from) as f64, (to - from) as f64);
        }
        self.seen = ed.head();
        if view != self.scroll {
            // never further than a little past the clip, but a view that is out there already may stay
            let (low, high) = ((-room).min(self.scroll), ((to - from) as f64 + room - wide).max(self.scroll));
            let to = view.clamp(low, high);
            if let Some(d) = &mut self.drag {
                d.from.x -= ((to - self.scroll) * self.scale as f64) as f32; // what was grabbed there moved
            }
            self.scroll = to;
            self.zoomed = true;
        }
        if self.drag.is_none() && self.curves {
            self.range = self.fit_range(&p, lines);
        }
        let ax = Axes {
            area: body,
            scale: self.scale as f64,
            first: from as f64 + self.scroll,
            low: self.range.0,
            per: ((self.range.1 - self.range.0) / body.height()).max(1e-9),
        };

        // the mouse in the plot
        let mut dots = self.dots(&p, lines, &ax);
        if scrubbing {
            // sticks to keys, so the next change lands on them instead of making a new one beside
            let t = ax.t(mouse.x.clamp(body.left(), body.right()));
            let targets = dots.iter().map(|d| d.t).chain([from, to]).filter(|_| ed.snap && !mods.shift);
            let t = ops::snap(t, targets, 7.0 / ax.scale).unwrap_or(t.round() as i64);
            if t.max(0) != ed.head() {
                ed.seek(t);
            }
        }

        if !self.sel.is_empty() {
            // keys that are gone after an undo or not on screen any more must not be changed unseen
            self.sel = dots.iter().map(|d| d.key).filter(|k| self.sel.contains(k)).collect();
        }
        let hit = r.contains_pointer().then(|| self.hit(&p, &dots, &ax, mouse)).flatten();
        let (press, second, down) =
            ui.input(|i| (i.pointer.primary_pressed(), i.pointer.button_pressed(PointerButton::Secondary), i.pointer.primary_down()));
        let more = mods.command || mods.shift;
        // a quick click can go down and up within one frame
        if press && r.contains_pointer() {
            let mut what = Some(hit.unwrap_or(Grab::Box(more)));
            if let Some(Grab::Keys(k, _)) = hit {
                if mods.command && self.sel.remove(&k) {
                    what = None;
                } else if !self.sel.contains(&k) {
                    if !more {
                        self.sel.clear();
                    }
                    self.sel.insert(k);
                }
            }
            self.drag = what.map(|what| Drag { what, from: mouse, sel: self.sel.clone(), moved: false });
        }
        if second && r.contains_pointer() {
            self.target = self.under(&p, lines, &ax, mouse);
            if let Some(Grab::Keys(k, _)) = hit {
                self.target = Some((k.0, k.1));
                if !self.sel.contains(&k) {
                    self.sel = [k].into();
                }
            }
        }
        let mut snapped = None;
        let mut readout = None;
        if let Some(mut d) = self.drag.take() {
            d.moved |= d.from.distance(mouse) > 3.0;
            if d.moved {
                (snapped, readout) = self.drag_to(ed, &d, &dots, &ax, mouse, mods, (from, to));
                p = ed.p.clone();
                dots = self.dots(&p, lines, &ax);
            }
            if down {
                self.drag = Some(d);
            } else if !d.moved && !more {
                match d.what {
                    Grab::Keys(k, _) => self.sel = [k].into(),
                    Grab::Box(_) => self.sel.clear(),
                    _ => {}
                }
            }
        }
        if r.double_clicked()
            && hit.is_none()
            && let Some((id, param)) = self.under(&p, lines, &ax, mouse)
            && let Some(c) = ops::open(ed.edit(), id)
        {
            let t = ax.t(mouse.x).round() as i64 - c.start;
            let v = c.get(param, t as f64);
            ops::add(c.anim(param), t, v);
            self.sel = [(id, param, t)].into();
            p = ed.p.clone();
            dots = self.dots(&p, lines, &ax);
        }
        let cursor = match self.drag.as_ref().map(|d| d.what).or(hit) {
            Some(Grab::Keys(..)) if mods.alt => CursorIcon::Copy,
            Some(Grab::Keys(..) | Grab::Handle { .. }) if self.drag.is_some() => CursorIcon::Grabbing,
            Some(Grab::Keys(..) | Grab::Handle { .. }) => CursorIcon::Grab,
            Some(Grab::Edge(..)) => CursorIcon::ResizeHorizontal,
            _ => CursorIcon::Default,
        };
        if r.contains_pointer() || self.drag.is_some() {
            ui.ctx().set_cursor_icon(cursor);
        }

        self.paint(ui, &p, lines, &ax, &dots, ruler, (from, to));
        let paint = ui.painter_at(area.intersect(ui.clip_rect()));
        if let Some(t) = snapped {
            paint.vline(ax.x(t as f64), body.y_range(), Stroke::new(1.0, theme::SNAP));
        }
        let head = ax.x(ed.head() as f64);
        paint.vline(head, area.y_range(), Stroke::new(1.0, theme::ACCENT));
        paint.add(shape(pos2(head, ruler.bottom() - 5.0), 5.0, &[(-1.0, -1.0), (1.0, -1.0), (0.0, 1.0)], theme::ACCENT, Stroke::NONE));
        if let Some(Drag { what: Grab::Box(_), from, moved: true, .. }) = &self.drag {
            let b = Rect::from_two_pos(*from, mouse);
            paint.rect(b, 0.0, theme::ACCENT.gamma_multiply(0.12), Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
        }
        if let Some(s) = readout {
            let g = paint.layout_no_wrap(s, egui::FontId::proportional(11.5), theme::TEXT);
            let at = mouse + vec2(14.0, -26.0);
            let at = body.shrink(4.0).clamp(at).min(body.max - g.size() - vec2(8.0, 6.0));
            paint.rect_filled(Rect::from_min_size(at, g.size()).expand2(vec2(5.0, 3.0)), 3.0, theme::BACK);
            paint.galley(at, g, theme::TEXT);
        }
        r.context_menu(|ui| self.menu(ed, ui));
    }

    /// Apply a drag from its start to `mouse`. Gives the frame it snapped to and what to write next to the mouse.
    #[allow(clippy::too_many_arguments)]
    fn drag_to(
        &mut self,
        ed: &mut Editor,
        d: &Drag,
        dots: &[Dot],
        ax: &Axes,
        mouse: Pos2,
        mods: egui::Modifiers,
        clip: (i64, i64),
    ) -> (Option<i64>, Option<String>) {
        let by = mouse - d.from;
        let fps = ed.p.fps.f64().round().max(1.0) as i64;
        let head = ed.head();
        let ends: Vec<i64> = self.clips.iter().filter_map(|id| ed.p.clip(*id)).flat_map(|c| [c.start, c.end()]).collect();
        let on = ed.snap;
        let snap = |t: f64| {
            let keys = dots.iter().filter(|d| !self.sel.contains(&d.key)).map(|d| d.t);
            let s = ops::snap(t, keys.chain(ends.iter().copied()).chain([head]).filter(|_| on), 7.0 / ax.scale);
            (s.unwrap_or(t.round() as i64), s)
        };
        let name = |t: i64| ops::time_name(t - clip.0, fps);
        match d.what {
            Grab::Keys(key, start) => {
                let free = self.curves && !self.speed;
                // with Shift only the longer way counts
                let (across, up) = (by.x.abs() >= by.y.abs(), !mods.shift || by.x.abs() < by.y.abs());
                let (to, s) = if free && mods.shift && !across { (start, None) } else { snap(start as f64 + by.x as f64 / ax.scale) };
                let dv = if free && up { -by.y * ax.per } else { 0.0 };
                let mut sel = Sel::new();
                ed.redo_drag(|p| sel = ops::shift(p, &d.sel, mods.alt, to - start, dv));
                self.sel = sel;
                let i = key.1.info();
                let v = ed.p.clip(key.0).map_or(0.0, |c| c.get(key.1, (key.2 + to - start) as f64)) * i.show;
                (s, Some(format!("{}   {v:.1}{}", name(to), i.unit)))
            }
            Grab::Edge(left, start) => {
                let (to, s) = snap(start as f64 + by.x as f64 / ax.scale);
                let mut sel = Sel::new();
                ed.redo_drag(|p| sel = ops::stretch(p, &d.sel, left, to));
                self.sel = sel;
                let len = ops::span(&ed.p, &self.sel).map_or(0, |s| s.1 - s.0);
                (s, Some(format!("{}   {len} frames long", name(to))))
            }
            Grab::Handle { key, out, t, v } => {
                let lock = |on: bool, by: f32| if mods.shift && !on { 0.0 } else { by };
                let across = by.x.abs() >= by.y.abs();
                let t = t + lock(across, by.x) as f64 / ax.scale;
                let v = v - lock(!across, by.y) * ax.per / key.1.info().show;
                ed.redo_drag(|p| {
                    if let Some(a) = ops::open(p, key.0).and_then(|c| c.params.get_mut(&key.1))
                        && let Ok(i) = a.keys.binary_search_by_key(&key.2, |k| k.t)
                    {
                        ops::bend(a, i, out, t, v, mods.alt);
                    }
                });
                (None, None)
            }
            Grab::Box(keep) => {
                let b = Rect::from_two_pos(d.from, mouse);
                self.sel = dots.iter().filter(|x| b.contains(x.at)).map(|x| x.key).collect();
                if keep {
                    self.sel.extend(&d.sel);
                }
                (None, None)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(&self, ui: &Ui, p: &Project, lines: &[Line], ax: &Axes, dots: &[Dot], ruler: Rect, clip: (i64, i64)) {
        let body = ax.area;
        let paint = ui.painter_at(body.intersect(ui.clip_rect()));
        let fps = p.fps.f64().round().max(1.0) as i64;
        paint.rect_filled(body, 0.0, theme::BACK);
        let inside = Rect::from_x_y_ranges(ax.x(clip.0 as f64)..=ax.x(clip.1 as f64), body.y_range());
        paint.rect_filled(inside, 0.0, theme::PANEL);

        // time
        let step = ops::ruler_step(self.scale, fps, 54.0);
        let rel = |x: f32| ax.t(x) - clip.0 as f64;
        let mut t = (rel(body.left()) / step as f64).floor() as i64 * step;
        while (t as f64) <= rel(body.right()) {
            let x = ax.x((t + clip.0) as f64);
            let whole = t % fps == 0;
            paint.vline(x, body.y_range(), Stroke::new(1.0, theme::LINE.gamma_multiply(if whole { 0.6 } else { 0.3 })));
            ui.painter_at(ruler).vline(x, ruler.bottom() - 5.0..=ruler.bottom(), Stroke::new(1.0, theme::LINE));
            let c = if whole { theme::TEXT } else { theme::DIM };
            text(ui, ruler, pos2(x + 4.0, ruler.center().y - 1.0), Align2::LEFT_CENTER, ops::frame_name(t, fps), c);
            t += step;
        }

        if self.curves {
            self.paint_curves(ui, p, lines, ax);
        } else {
            self.paint_rows(ui, p, lines, ax);
        }

        if let Some(b) = self.bounds(dots) {
            paint.rect_filled(b, 2.0, theme::ACCENT.gamma_multiply(0.07));
            for x in [b.left(), b.right()] {
                paint.vline(x, b.y_range(), Stroke::new(2.0, theme::ACCENT.gamma_multiply(0.7)));
            }
        }
        for (.., [from, to]) in self.handles(p, dots, ax) {
            paint.line_segment([from, to], Stroke::new(1.0, theme::DIM));
            paint.circle(to, 3.5, theme::BACK, Stroke::new(1.5, theme::TEXT));
        }

        let seen = body.expand(8.0);
        let shown = dots.iter().filter(|d| seen.contains(d.at)).count();
        let values = lines.iter().filter(|l| l.param().is_some()).count();
        // smaller where they would only make one thick bar
        let size = (body.width() * values as f32 / shown.max(1) as f32 / 10.0).clamp(0.5, 1.0);
        let mut last: Option<(Pos2, bool)> = None;
        for d in dots.iter().filter(|d| seen.contains(d.at)) {
            let on = self.sel.contains(&d.key);
            // thousands of keys on a few pixels look the same with one of them drawn
            if last.is_some_and(|(at, was)| was == on && at.distance(d.at) < 1.0) {
                continue;
            }
            last = Some((d.at, on));
            let fill = if on { theme::KEY } else { theme::KEY.gamma_multiply(0.65) };
            paint.add(mark(d.at, d.ease, size * if on { 1.15 } else { 0.95 }, fill, on));
        }
    }

    fn paint_rows(&self, ui: &Ui, p: &Project, lines: &[Line], ax: &Axes) {
        let body = ax.area;
        let paint = ui.painter_at(body.intersect(ui.clip_rect()));
        let mut keyed = false;
        for (i, l) in lines.iter().enumerate() {
            let row = Rect::from_min_size(pos2(body.left(), body.top() + i as f32 * ROW - self.top), vec2(body.width(), ROW));
            let a = l.param().and_then(|v| p.clip(l.clip)?.params.get(&v)).filter(|a| !a.keys.is_empty());
            keyed |= a.is_some();
            if !row.intersects(body) {
                continue;
            }
            paint.hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, theme::LINE.gamma_multiply(0.5)));
            if matches!(l.what, What::Clip(_)) {
                let c = ax.x(l.start as f64)..=ax.x((l.start + l.len) as f64);
                paint.rect_filled(Rect::from_x_y_ranges(c, row.y_range()).shrink2(vec2(0.0, 4.0)), 2.0, theme::RAISED);
            }
            let Some(a) = a else { continue };
            let x = |t: i64| ax.x((l.start + t) as f64);
            let (first, last) = (a.keys[0].t, a.keys[a.keys.len() - 1].t);
            let y = row.center().y;
            paint.hline(x(first)..=x(last), y, Stroke::new(1.0, theme::DIM.gamma_multiply(0.6)));
            if a.after == After::Hold || last >= l.len || first == last {
                continue;
            }
            // what goes on after the last key
            let faint = theme::KEY.gamma_multiply(0.28);
            let from = (ax.t(body.left()).floor() as i64 - l.start).max(last);
            let to = (ax.t(body.right()).ceil() as i64 - l.start).min(l.len);
            let end = match a.after {
                After::Times(n) => last + (last - first) * (n as i64 - 1),
                _ => l.len,
            };
            paint.hline(x(last)..=x(end.min(l.len)), y, Stroke::new(1.0, theme::LINE));
            if a.after == After::Continue {
                paint.add(shape(pos2(x(l.len) - 5.0, y), 4.0, &[(-0.7, -1.0), (0.8, 0.0), (-0.7, 1.0)], faint, Stroke::NONE));
            }
            if ((last - first) as f64 * ax.scale) < 8.0 {
                paint.hline(x(last)..=x(end.min(l.len)), y, Stroke::new(5.0, faint));
                continue;
            }
            let mut before = f32::MIN;
            for t in ops::echoes(a, from, to) {
                if x(t) - before >= 2.0 {
                    before = x(t);
                    paint.add(mark(pos2(x(t), y), Ease::Linear, 0.75, faint, false));
                }
            }
        }
        if !keyed {
            hint(ui, body, "Double click on a row to add a key, or press the stopwatch of a value.");
        }
    }

    fn paint_curves(&self, ui: &Ui, p: &Project, lines: &[Line], ax: &Axes) {
        let body = ax.area;
        let paint = ui.painter_at(body.intersect(ui.clip_rect()));
        let fps = p.fps.f64();
        let mut units: Vec<&str> = self.curves(p, lines).map(|c| c.1.info().unit).collect();
        units.sort();
        units.dedup();
        if units.is_empty() {
            let any = lines.iter().any(|l| l.param().is_some_and(|v| self.hidden.contains(&v)));
            let s = if any { "Every curve is hidden." } else { "Press the stopwatch of a value to give it keys and a curve." };
            return hint(ui, body, s);
        }

        // more curves, bigger steps, so a selection of the whole project stays fast
        let pixel = (units.len().max(self.curves(p, lines).count()) as f32 * body.width() / 24000.0).clamp(1.0, 6.0);
        for (c, param, a) in self.curves(p, lines) {
            let (first, last) = (a.keys[0].t, a.keys[a.keys.len() - 1].t);
            let part = |from: i64, to: i64, stroke: Stroke| {
                let (l, r) = (ax.x((c.start + from) as f64).max(body.left() - 2.0), ax.x((c.start + to) as f64).min(body.right() + 2.0));
                if l < r {
                    let n = ((r - l) / pixel).ceil() as usize;
                    let at = |x: f32| pos2(x, ax.y(self.number(c, param, ax.t(x) - c.start as f64, fps)));
                    paint.add(Shape::line((0..=n).map(|i| at((l + i as f32 * pixel).min(r))).collect(), stroke));
                }
            };
            let dim = Stroke::new(1.2, color(param).gamma_multiply(0.4));
            part(0, first, dim);
            part(last, c.len, dim);
            part(first, last, Stroke::new(1.8, color(param)));
        }

        // numbers on top of the curves, the plot may be narrow
        let step = ops::value_step(ax.per * 34.0);
        let mut n = (ax.low / step).ceil();
        let unit = if units.len() == 1 { units[0] } else { "" };
        while ax.y(n * step) > body.top() + 8.0 {
            let (v, y) = (n * step, ax.y(n * step));
            n += 1.0;
            if y > body.bottom() - 6.0 {
                continue;
            }
            paint.hline(body.x_range(), y, Stroke::new(1.0, theme::LINE.gamma_multiply(if v == 0.0 { 0.9 } else { 0.4 })));
            let v = v + 0.0; // -0 looks odd
            let v = if step < 1.0 { format!("{v:.2}") } else { format!("{v:.0}") };
            let s = format!("{v}{unit}{}", if self.speed { "/s" } else { "" });
            text(ui, body, pos2(body.left() + 4.0, y - 1.0), Align2::LEFT_BOTTOM, s, theme::DIM);
        }
    }
}

/// a key: its shape says how the value leaves it
fn mark(at: Pos2, ease: Ease, size: f32, fill: Color32, ring: bool) -> Shape {
    let line = if ring { Stroke::new(if size < 0.8 { 1.0 } else { 2.0 }, theme::ACCENT) } else { Stroke::NONE };
    match ease {
        Ease::Hold | Ease::Steps(_) => {
            const SQUARE: [(f32, f32); 4] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
            shape(at, 4.0 * size, &SQUARE, fill, line)
        }
        Ease::Linear => shape(at, 5.5 * size, &DIAMOND, fill, line),
        _ => egui::epaint::CircleShape { center: at, radius: 4.6 * size, fill, stroke: line }.into(),
    }
}

fn hint(ui: &Ui, area: Rect, s: &str) {
    let g = ui.painter().layout(s.into(), egui::FontId::proportional(12.5), theme::DIM, area.width() - 24.0);
    ui.painter_at(area).galley(area.center() - g.size() / 2.0, g, theme::DIM);
}
