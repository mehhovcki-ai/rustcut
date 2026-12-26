//! Marking a thing in the player that is followed, seeing where it went, and putting it right.
use super::handles::View;
use super::mask::say;
use crate::model::*;
use crate::render::{Leads, Uniform, placed};
use crate::ui::tracing::Pick;
use crate::ui::{Editor, theme};
use eframe::egui::{Align2, CursorIcon, Painter, PointerButton, Pos2, Rect, Response, Shape, Stroke, StrokeKind, Ui, Vec2, vec2};

/// what a click without a drag marks, as a part of the height of the picture
const CLICK: f32 = 0.18;

/// how the picture of a clip lies on the screen
struct Place {
    u: Uniform,
    natural: (f32, f32),
    leads: Leads,
    clip: Id,
    v: View,
}

impl Place {
    fn new(ed: &mut Editor, id: Id, v: View) -> Option<Place> {
        let p = ed.p.clone();
        let c = p.clip(id).filter(|c| (c.start..c.end()).contains(&v.head))?;
        let (natural, leads) = (ed.renderer.natural(&p, c), ed.renderer.leads_with(&p, c, Some(c.family())));
        Some(Place { u: placed(&p, c, v.head, natural, &leads), natural, leads, clip: id, v })
    }
    /// `at` counts like the corners of a trace, 0 is the middle of the picture
    fn show(&self, at: [f32; 2]) -> Pos2 {
        let [x, y] = self.leads.steadied(self.clip, at, self.natural);
        self.v.show(self.u.at(0.5 + x, 0.5 + y).into())
    }
    fn find(&self, p: Pos2) -> Option<[f32; 2]> {
        let p = self.v.find(p);
        self.u.find(p.x, p.y).map(|[x, y]| self.leads.shaken(self.clip, [x - 0.5, y - 0.5], self.natural))
    }
    /// inside of the picture, a thing has to be there
    fn within(&self, p: Pos2) -> Option<[f32; 2]> {
        self.find(p).map(|p| p.map(|v| v.clamp(-0.5, 0.5)))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hold {
    All,
    Corner(usize),
}

pub struct Drag {
    hold: Hold,
    from: [f32; 2],
    was: Quad,
    now: Quad,
}

/// Where the thing is in the picture at the playhead, and how sure that is. While it is looked for that is what was found so far.
pub fn now(ed: &Editor, c: &Clip, trace: Id, head: i64) -> Option<(Quad, f32)> {
    let p = &ed.p;
    let t = p.trace(trace)?.1;
    let n = p.picture_at(c, head - c.start)?;
    let (q, sure) = match ed.tracing.watch(trace).and_then(|w| w.spot(n)) {
        Some(s) => (mirrored(&s.at, c.flip_h, c.flip_v), s.sure),
        None => (p.traced(c, trace, (head - c.start) as f64)?, t.trail.get(n).map_or(0.0, |s| s.sure)),
    };
    // a head that looks aside seems to lean, and as long as nothing leans with it nobody wants to see that
    let upright = !t.flat && !p.turned_by(trace);
    Some((if upright { straight(&q, p.picture_size(c)) } else { q }, sure))
}

/// the same box without its turn
fn straight(q: &Quad, size: [f32; 2]) -> Quad {
    let far = |a: [f32; 2], b: [f32; 2]| ((a[0] - b[0]) * size[0]).hypot((a[1] - b[1]) * size[1]);
    let (w, h) = (far(q[0], q[1]) / size[0] / 2.0, far(q[1], q[2]) / size[1] / 2.0);
    let ([x, y], ..) = about_quad(q);
    [[x - w, y - h], [x + w, y - h], [x + w, y + h], [x - w, y + h]]
}

/// A box in its own directions, or four corners, after one of them was pulled to `to`.
fn pulled(d: &Drag, to: [f32; 2], flat: bool, aspect: f32) -> Quad {
    let by = [to[0] - d.from[0], to[1] - d.from[1]];
    let mut q = d.was;
    match d.hold {
        Hold::All => q.iter_mut().for_each(|p| *p = [p[0] + by[0], p[1] + by[1]]),
        Hold::Corner(i) if flat => q[i] = [q[i][0] + by[0], q[i][1] + by[1]],
        Hold::Corner(i) => {
            // the opposite corner stays, the two beside it go along
            let real = |p: [f32; 2]| vec2(p[0] * aspect, p[1]);
            let (fix, a, b) = (real(d.was[(i + 2) % 4]), real(d.was[(i + 1) % 4]), real(d.was[(i + 3) % 4]));
            let mouse = real([d.was[i][0] + by[0], d.was[i][1] + by[1]]);
            let (x, y) = ((a - fix).normalized(), (b - fix).normalized());
            let long = |way: Vec2| (mouse - fix).dot(way).max(0.01);
            let back = |v: Vec2| [v.x / aspect, v.y];
            q[(i + 1) % 4] = back(fix + x * long(x));
            q[(i + 3) % 4] = back(fix + y * long(y));
            q[i] = back(fix + x * long(x) + y * long(y));
        }
    }
    q
}

/// Four points in any order as corners, clockwise from the upper left one.
fn sorted(all: &[[f32; 2]; 4]) -> Quad {
    let mid = [0, 1].map(|k| all.iter().map(|p| p[k]).sum::<f32>() / 4.0);
    let mut q = *all;
    q.sort_by(|a, b| (a[1] - mid[1]).atan2(a[0] - mid[0]).total_cmp(&(b[1] - mid[1]).atan2(b[0] - mid[0])));
    let first = (0..4).min_by(|a, b| (q[*a][0] + q[*a][1]).total_cmp(&(q[*b][0] + q[*b][1]))).unwrap();
    q.rotate_left(first);
    q
}

fn inside(q: &[Pos2; 4], p: Pos2) -> bool {
    let side = |i: usize| (q[(i + 1) % 4] - q[i]).rot90().dot(p - q[i]);
    let s = [0, 1, 2, 3].map(side);
    s.iter().all(|s| *s >= 0.0) || s.iter().all(|s| *s <= 0.0)
}

/// True when the mouse was for a thing that is followed, or for marking one.
pub fn edit(ed: &mut Editor, r: &Response, v: View, ui: &Ui) -> bool {
    if ed.tracing.pick.is_some() {
        return pick(ed, r, v, ui);
    }
    let Some((id, trace)) = ed.tracing.open else { return false };
    let flat = match (ed.p.clip(id), ed.p.trace(trace)) {
        (Some(c), Some((m, t))) if ed.sel.contains(&id) && c.media() == Some(m.id) => t.flat,
        // undone, removed, or something else was selected
        _ => {
            ed.tracing.drag = None;
            if ed.p.trace(trace).is_none() || ed.p.clip(id).is_none() {
                ed.tracing.open = None;
            }
            return false;
        }
    };
    let p = ed.p.clone();
    let aspect = p.media_of(p.clip(id).unwrap()).map_or(1.0, |m| m.w as f32 / m.h.max(1) as f32);
    let Some(place) = Place::new(ed, id, v).filter(|_| ed.rate == 0.0) else { return false };
    let Some((q, _)) = now(ed, p.clip(id).unwrap(), trace, v.head) else { return false };
    let on = q.map(|c| place.show(c));
    let small = (0..4).map(|i| on[i].distance(on[(i + 1) % 4])).fold(f32::MAX, f32::min);
    let reach = (small / 3.0).clamp(5.0, 10.0);
    let grab = |at: Pos2| {
        let corner = (0..4).find(|i| on[*i].distance(at) < reach).map(Hold::Corner);
        corner.or_else(|| inside(&on, at).then_some(Hold::All))
    };
    if r.drag_started_by(PointerButton::Primary)
        && let Some(at) = ui.input(|i| i.pointer.press_origin())
        && let (Some(hold), Some(from)) = (grab(at), place.find(at))
    {
        ed.tracing.drag = Some(Drag { hold, from, was: q, now: q });
    }
    if let (Some(d), Some(to)) = (&mut ed.tracing.drag, r.interact_pointer_pos().and_then(|p| place.find(p))) {
        d.now = pulled(d, to, flat, aspect);
    }
    if !r.dragged_by(PointerButton::Primary)
        && let Some(d) = ed.tracing.drag.take()
    {
        if d.now != d.was {
            ed.correct_thing(id, trace, d.now);
        }
        return true;
    }
    let hold = ed.tracing.drag.as_ref().map(|d| d.hold).or_else(|| grab(r.hover_pos()?));
    match hold {
        Some(Hold::All) => ui.ctx().set_cursor_icon(CursorIcon::Move),
        Some(Hold::Corner(i)) => ui.ctx().set_cursor_icon(super::handles::arrow(on[i] - on[(i + 2) % 4])),
        None => return false,
    }
    true
}

/// Somebody marks a new thing.
fn pick(ed: &mut Editor, r: &Response, v: View, ui: &Ui) -> bool {
    let Some(Pick { clip, flat, then, .. }) = ed.tracing.pick else { return false };
    let fits = ed.p.clip(clip).is_some_and(|c| ed.p.traceable(c)) && ed.sel.contains(&clip);
    let place = Place::new(ed, clip, v).filter(|_| fits);
    let Some(place) = place else {
        ed.tracing.pick = None;
        return false;
    };
    if ed.rate != 0.0 {
        ed.play(0.0);
    }
    if r.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    let pick = ed.tracing.pick.as_mut().unwrap();
    if r.drag_started_by(PointerButton::Primary) {
        pick.from = ui.input(|i| i.pointer.press_origin());
    }
    let aspect = place.natural.0 / place.natural.1.max(1.0);
    let mut made = None;
    if r.clicked_by(PointerButton::Primary)
        && let Some([x, y]) = r.interact_pointer_pos().and_then(|p| place.find(p)).filter(|p| p.iter().all(|v| v.abs() <= 0.5))
    {
        if flat {
            pick.corners.push([x, y]);
            made = pick.corners.first_chunk::<4>().map(sorted);
        } else {
            let (w, h) = (CLICK / 2.0 / aspect, CLICK / 2.0);
            made = Some([[x - w, y - h], [x + w, y - h], [x + w, y + h], [x - w, y + h]]);
        }
    }
    if r.drag_stopped_by(PointerButton::Primary)
        && let (Some(a), Some(b)) = (pick.from.take(), r.interact_pointer_pos())
        && (b - a).abs().min_elem() > 5.0
    {
        made = boxed(&place, a, b);
    }
    if let Some(q) = made {
        ed.tracing.pick = None;
        if !worth(&q, aspect) {
            ed.say("That is too small to be followed. Draw the box around all of it");
            return true;
        }
        ed.mark_thing(clip, q, flat, then);
    }
    true
}

/// a box drawn from one corner to the other
fn boxed(place: &Place, a: Pos2, b: Pos2) -> Option<Quad> {
    let all = Rect::from_two_pos(a, b);
    let on = [all.left_top(), all.right_top(), all.right_bottom(), all.left_bottom()];
    let q = on.map(|p| place.within(p));
    // the picture may be turned or mirrored on the canvas
    let q = [q[0]?, q[1]?, q[2]?, q[3]?];
    Some(sorted(&q))
}

/// about six pixels of a video with 1080 lines
fn worth(q: &Quad, aspect: f32) -> bool {
    let far = |a: [f32; 2], b: [f32; 2]| ((a[0] - b[0]) * aspect).hypot(a[1] - b[1]);
    (0..4).all(|i| far(q[i], q[(i + 1) % 4]) > 0.006)
}

pub fn paint(ed: &mut Editor, r: &Response, v: View, area: Rect, painter: &Painter) {
    let edged = |shape: &dyn Fn(Stroke) -> Shape, line: Stroke| painter.extend([shape(theme::edge(line.width)), shape(line)]);
    let accent = Stroke::new(1.5, theme::accent());
    if let Some(Pick { clip, flat, .. }) = ed.tracing.pick {
        let Some(place) = Place::new(ed, clip, v) else { return };
        let pick = ed.tracing.pick.as_ref().unwrap();
        if let (Some(a), Some(b)) = (pick.from, r.interact_pointer_pos()) {
            painter.rect_filled(Rect::from_two_pos(a, b), 0.0, theme::accent().gamma_multiply(0.12));
            edged(&|s| Shape::rect_stroke(Rect::from_two_pos(a, b), 0.0, s, StrokeKind::Middle), accent);
        }
        let mut line: Vec<Pos2> = pick.corners.iter().map(|c| place.show(*c)).collect();
        for p in &line {
            painter.circle(*p, 4.0, theme::TEXT, Stroke::new(1.0, theme::BACK));
        }
        if !line.is_empty() {
            line.extend(r.hover_pos());
            edged(&|s| Shape::line(line.clone(), s), accent);
        }
        let hint = match (flat, pick.corners.len()) {
            (false, _) => t!("Draw a box around what should be followed, or click it"),
            (true, 0) => t!("Click the four corners of a screen, a sign or a wall, or draw a box around it"),
            (true, 1) => t!("Three more corners"),
            (true, 2) => t!("Two more corners"),
            _ => t!("The last corner"),
        };
        say(hint, area, painter);
        return;
    }
    let Some((id, trace)) = ed.tracing.open.filter(|o| ed.sel.contains(&o.0)) else { return };
    let p = ed.p.clone();
    let (Some(c), Some((_, t))) = (p.clip(id), p.trace(trace)) else { return };
    let Some(place) = Place::new(ed, id, v) else { return };
    let Some((q, sure)) = now(ed, c, trace, v.head) else { return };
    if ed.rate == 0.0 {
        way(ed, c, t, &place, painter);
    }
    let (q, sure) = ed.tracing.drag.as_ref().map_or((q, sure), |d| (d.now, 1.0));
    let on = q.map(|p| place.show(p));
    let color = tone(sure);
    let line = |s: Stroke| {
        if sure > 0.0 {
            vec![Shape::closed_line(on.to_vec(), s)]
        } else {
            Shape::dashed_line(&[on[0], on[1], on[2], on[3], on[0]], s, 5.0, 4.0)
        }
    };
    painter.extend(line(theme::edge(1.5)));
    painter.extend(line(Stroke::new(1.5, color)));
    if ed.rate == 0.0 {
        for p in on {
            painter.rect(Rect::from_center_size(p, Vec2::splat(8.0)), 1.0, theme::TEXT, Stroke::new(1.0, theme::BACK), StrokeKind::Middle);
        }
    }
    let name = crate::lang::given(&t.name);
    let words = match ed.tracing.progress(trace) {
        Some(x) => format!("{name}, {:.0} %", x * 100.0),
        None if sure == 0.0 => tf!("{name}: not seen here"),
        None if sure < DOUBTFUL => tf!("{name}: not sure"),
        None => name.into(),
    };
    let top = on.iter().fold(Pos2::new(f32::MAX, f32::MAX), |a, p| a.min(*p));
    let text = painter.layout_no_wrap(words, theme::SMALL, theme::TEXT);
    let spot = Align2::LEFT_BOTTOM.anchor_size(top - vec2(0.0, 6.0), text.size() + vec2(8.0, 4.0));
    // when the thing is half outside its name stays readable
    let room = area.shrink(4.0);
    let into = |low: f32, high: f32, least: f32, most: f32| (least - low).max(0.0) - (high - most).max(0.0);
    let spot = spot.translate(vec2(
        into(spot.left(), spot.right(), room.left(), room.right()),
        into(spot.top(), spot.bottom(), room.top(), room.bottom()),
    ));
    painter.rect_filled(spot, theme::ROUND, theme::PANEL.gamma_multiply(0.85));
    painter.galley(spot.min + vec2(4.0, 2.0), text, theme::TEXT);
}

/// how sure, as a colour
pub fn tone(sure: f32) -> eframe::egui::Color32 {
    match sure {
        s if s <= 0.0 => theme::BAD,
        s if s < DOUBTFUL => theme::KEY,
        _ => theme::accent(),
    }
}

/// the way it goes through the picture while the clip plays, over the picture that is there now
fn way(ed: &Editor, c: &Clip, t: &Trace, place: &Place, painter: &Painter) {
    let (from, to) = c.part(ed.p.fps);
    let fps = t.trail.fps.f64();
    let (first, last) = ((from * fps) as i64, (to * fps).ceil() as i64);
    let mid = |q: &Quad| place.show(about_quad(&mirrored(q, c.flip_h, c.flip_v)).0);
    let spots: Vec<(Pos2, f32)> = match ed.tracing.watch(t.id) {
        Some(w) => w.spots().into_iter().filter(|s| s.1.sure > 0.0).map(|(_, s)| (mid(&s.at), s.sure)).collect(),
        None => {
            let (first, last) = (first.max(t.trail.first), last.min(t.trail.end()));
            // more would only be drawn on the same pixels
            let step = ((last - first) / 1500 + 1).max(1) as usize;
            let at = |n: i64| Some((mid(&t.trail.at(n as f64, t.smooth)?), t.trail.get(n)?.sure));
            (first..last).step_by(step).filter_map(at).collect()
        }
    };
    for (width, own) in [(3.0, false), (1.5, true)] {
        for part in spots.chunk_by(|a, b| tone(a.1) == tone(b.1)) {
            let mut line: Vec<Pos2> = part.iter().map(|p| p.0).collect();
            // to the first one of the next piece
            let end = part.as_ptr_range().end;
            line.extend(spots.iter().find(|s| std::ptr::eq(*s, end)).map(|s| s.0));
            let color = if own { tone(part[0].1) } else { theme::edge(1.0).color };
            painter.add(Shape::line(line, Stroke::new(width, color)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_in_any_order() {
        let q = [[-0.2, -0.1], [0.3, -0.2], [0.25, 0.2], [-0.25, 0.15]];
        for order in [[0, 1, 2, 3], [2, 0, 3, 1], [3, 2, 1, 0], [1, 3, 0, 2]] {
            assert_eq!(sorted(&order.map(|i| q[i])), q);
        }
    }

    #[test]
    fn a_box_keeps_its_directions() {
        // turned a little, in a picture of 16:9
        let aspect = 16.0 / 9.0;
        let (s, c) = 0.3f32.sin_cos();
        let was = [[-0.2, -0.1], [0.2, -0.1], [0.2, 0.1], [-0.2, 0.1]].map(|[x, y]: [f32; 2]| [(x * c - y * s) / aspect, x * s + y * c]);
        let d = Drag { hold: Hold::Corner(2), from: was[2], was, now: was };
        let to = [was[2][0] + 0.05, was[2][1] + 0.12];
        let q = pulled(&d, to, false, aspect);
        assert_eq!(q[0], was[0]);
        assert!((q[2][0] - to[0]).abs() + (q[2][1] - to[1]).abs() < 1e-5, "the corner is under the mouse");
        let way = |a: usize, b: usize| vec2((q[b][0] - q[a][0]) * aspect, q[b][1] - q[a][1]);
        assert!(way(0, 1).normalized().dot(way(0, 3).normalized()).abs() < 1e-4, "still a box");
        assert!((way(0, 1).angle() - 0.3).abs() < 1e-4);
        let q = pulled(&d, to, true, aspect);
        assert_eq!([q[0], q[1], q[3]], [was[0], was[1], was[3]]);
        let all = pulled(&Drag { hold: Hold::All, ..d }, to, true, aspect);
        assert!((all[0][1] - was[0][1] - 0.12).abs() < 1e-5);
    }
}
