//! Shapes, paths and strokes that the mouse draws in the player.
use super::handles::View;
use super::mask::say;
use crate::model::*;
use crate::render::placed;
use crate::ui::{Editor, theme};
use eframe::egui::{CursorIcon, Event, Painter, PointerButton, Pos2, Rect, Response, Stroke, StrokeKind, Ui, vec2};
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub enum Tool {
    Shape(&'static ShapePreset),
    /// point by point, then it goes on like the path of a mask
    Pen,
    Brush,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Brush {
    Pen,
    Marker,
    Highlighter,
    Eraser,
}

/// how a brush draws, every one remembers its own
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Style {
    pub colour: [u8; 4],
    /// part of the canvas height
    pub width: f32,
}

pub struct State {
    pub tool: Option<Tool>,
    pub brush: Brush,
    /// in the order of `Brush`
    pub styles: [Style; 4],
    drag: Option<Drag>,
    /// what was put here lately, and where the playhead was: all of it is seen until that moves
    fresh: (BTreeSet<Id>, i64),
}

impl Default for State {
    fn default() -> State {
        let style = |colour, width| Style { colour, width };
        let styles =
            [style([255, 59, 48, 255], 0.01), style([255, 214, 10, 255], 0.025), style([255, 214, 10, 110], 0.06), style([255; 4], 0.05)];
        State { tool: None, brush: Brush::Pen, styles, drag: None, fresh: Default::default() }
    }
}

impl State {
    pub fn style(&mut self) -> &mut Style {
        &mut self.styles[self.brush as usize]
    }
    /// a shape was put on the video
    pub fn put(&mut self, id: Id, head: i64) {
        if self.fresh.1 != head {
            self.fresh.0.clear();
        }
        self.fresh.0.insert(id);
        self.fresh.1 = head;
    }
    pub fn brushing(&self) -> bool {
        matches!(self.tool, Some(Tool::Brush))
    }
}

struct Drag {
    /// in canvas heights from the top left corner
    from: [f32; 2],
    /// the drawing that gets the stroke, None for a new one
    on: Option<Id>,
    /// around the middle of the picture of that drawing
    way: Vec<[f32; 3]>,
    head: i64,
}

/// five seconds or what is left of them
fn long(ed: &Editor) -> i64 {
    (ed.p.fps.f64() * 5.0).round() as i64
}

/// The drawing a stroke goes to: the selected one, else the one on top at the playhead.
pub fn target(ed: &Editor, head: i64) -> Option<Id> {
    let here = |t: &&Track| t.kind == TrackKind::Video && !t.lock && !t.hide;
    let at = |t: &Track| t.at(head).map(|i| &t.clips[i]).filter(|c| !c.off && c.shape().is_some_and(|s| s.is_drawing())).map(|c| c.id);
    let all: Vec<Id> = ed.p.tracks.iter().filter(here).filter_map(at).collect();
    all.iter().rev().find(|id| ed.sel.contains(id)).or(all.last()).copied()
}

/// True while there is a tool: the mouse is for nothing else then.
pub fn edit(ed: &mut Editor, r: &Response, v: View, ui: &Ui) -> bool {
    let Some(tool) = ed.draw.tool else { return false };
    let h = ed.p.h as f32;
    let wide = ed.p.w as f32 / h;
    let place = |p: Pos2| <[f32; 2]>::from(v.find(p) / h);
    let (keys, press) = ui.input(|i| (i.modifiers, i.pointer.press_origin()));
    if r.is_pointer_button_down_on() {
        ui.memory_mut(|m| m.focused().map(|id| m.surrender_focus(id)));
    }
    if r.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    // a click is a very short stroke
    let click = r.clicked_by(PointerButton::Primary);
    if (r.drag_started_by(PointerButton::Primary) || click)
        && let Some(from) = press.or(r.interact_pointer_pos())
    {
        if ed.rate != 0.0 {
            ed.play(0.0);
        }
        super::mask::finish(ed);
        let head = ed.head();
        if let Tool::Pen = tool {
            // from here on it is a path like that of a mask, beginning with this very click
            ed.draw.tool = None;
            pen(ed, head);
            return false;
        }
        let on = target(ed, head).filter(|_| ed.draw.brushing());
        if on.is_none() && ed.draw.brushing() && ed.draw.brush == Brush::Eraser {
            ed.say("There is no drawing here to rub out");
            return true;
        }
        ed.draw.drag = Some(Drag { from: place(from), on, way: vec![], head });
    }
    let Some(mut d) = ed.draw.drag.take() else { return true };
    let to = r.interact_pointer_pos().or(ui.input(|i| i.pointer.latest_pos()));
    let down = r.dragged_by(PointerButton::Primary);
    if let Some(to) = to {
        match tool {
            Tool::Shape(s) => shape(ed, s, &d, place(to), keys.shift, click, !down),
            Tool::Brush => stroke(ed, &mut d, to, v, wide, ui),
            Tool::Pen => {}
        }
    }
    if down {
        ed.draw.drag = Some(d);
    }
    true
}

fn shape(ed: &mut Editor, s: &'static ShapePreset, d: &Drag, to: [f32; 2], even: bool, click: bool, done: bool) {
    let (fps, wide) = (ed.p.fps, ed.p.w as f32 / ed.p.h as f32);
    let mut c = if click {
        let mut c = s.clip(fps);
        c.anim(Param::X).v = d.from[0] / wide - 0.5;
        c.anim(Param::Y).v = d.from[1] - 0.5;
        c
    } else {
        let way = [to[0] - d.from[0], to[1] - d.from[1]];
        // straight up, across, and what lies between them
        let turned = |[x, y]: [f32; 2]| {
            let angle = (y.atan2(x).to_degrees() / 15.0).round() * 15.0;
            let (sin, cos) = angle.to_radians().sin_cos();
            [d.from[0] + cos * x.hypot(y), d.from[1] + sin * x.hypot(y)]
        };
        s.drawn(fps, d.from, if even && s.line { turned(way) } else { to }, even, wide)
    };
    let mut id = 0;
    ed.redo_drag(|p| {
        id = p.id();
        (c.id, c.start) = (id, d.head);
        p.place_on_top(c);
    });
    ed.sel = [id].into();
    ed.draw.put(id, d.head);
    if done {
        ed.draw.tool = None;
        ed.open_tab = Some("Shape");
    }
}

fn pen(ed: &mut Editor, head: i64) {
    // stays English, it is looked up
    let mut c = ShapePreset::find("Line").expect("it is in the table").clip(ed.p.fps);
    c.draws_itself(None);
    if let Some(s) = c.shape_mut() {
        s.look.masks = vec![Mask { line: true, ..Mask::new(1, Form::Path, [1.0; 2]) }];
    }
    let p = ed.edit();
    (c.id, c.start) = (p.id(), head);
    let id = c.id;
    p.place_on_top(c);
    ed.sel = [id].into();
    ed.masking.open(id, (SHAPE, 1));
    ed.open_tab = Some("Shape");
}

fn stroke(ed: &mut Editor, d: &mut Drag, to: Pos2, v: View, wide: f32, ui: &Ui) {
    let base = ed.base.clone();
    let on = d.on.and_then(|id| base.clip(id));
    // into the picture of the drawing, however that is turned
    let (find, scale): (Box<dyn Fn([f32; 2]) -> Option<[f32; 2]>>, f32) = match on {
        Some(c) => {
            let natural = ed.renderer.natural(&base, c);
            let leads = ed.renderer.leads(&base, c);
            let (h, u) = (base.h as f32, placed(&base, c, d.head, natural, &leads));
            let size = [natural.0 / h, natural.1 / h];
            let flip = [c.flip_h, c.flip_v].map(|f| if f { -1.0 } else { 1.0 });
            let scale = c.get(Param::Scale, (d.head - c.start) as f64);
            (Box::new(move |p| u.find(p[0] * h, p[1] * h).map(|q| [0, 1].map(|i| (q[i] - 0.5) * size[i] * flip[i]))), scale)
        }
        None => (Box::new(move |[x, y]| Some([x - wide / 2.0, y - 0.5])), 1.0),
    };
    // a pen that feels how hard it is pressed says so with its touches
    let force = ui.input(|i| {
        let force = |e: &Event| if let Event::Touch { force, .. } = e { *force } else { None };
        i.events.iter().rev().find_map(force)
    });
    let press = match ed.draw.brush {
        Brush::Pen => force.map_or(1.0, |f| 0.25 + 1.25 * f.clamp(0.0, 1.0)),
        _ => 1.0,
    };
    let first = d.way.is_empty().then_some(d.from);
    for p in first.into_iter().chain([(v.find(to) / base.h as f32).into()]) {
        let Some([x, y]) = find(p) else { continue };
        if d.way.last().is_none_or(|l| (l[0] - x).hypot(l[1] - y) > 1e-4) {
            d.way.push([x, y, press]);
        }
    }
    let (brush, style) = (ed.draw.brush, *ed.draw.style());
    let ink = Ink {
        colour: style.colour,
        width: style.width / scale.max(0.01),
        erase: brush == Brush::Eraser,
        flat: brush == Brush::Highlighter,
        points: Ink::smooth(&d.way),
    };
    let (on, head, long) = (on.map(|c| c.id), d.head, long(ed));
    let mut id = 0;
    ed.redo_drag(|p| {
        id = on.unwrap_or_else(|| {
            let c = Clip::new(p.id(), Kind::Shape(Figure::drawing()), head, long);
            let id = c.id;
            p.place_on_top(c);
            id
        });
        if let Some(c) = p.clip_mut(id) {
            c.draw((head - c.start) as f64, ink, wide);
        }
    });
    ed.sel = [id].into();
}

/// Everything of a drawing is seen while somebody draws on it, also when it draws itself. The same for a shape that was just
/// put there: at its first moment there is nothing of it yet, and it would be gone when the mouse lets go.
pub fn whole(ed: &mut Editor) {
    let head = ed.head();
    if ed.draw.fresh.1 != head || ed.rate != 0.0 {
        ed.draw.fresh.0.clear();
    }
    let mut ids = ed.draw.fresh.0.clone();
    ids.extend(target(ed, head).filter(|_| ed.draw.brushing()));
    ids.retain(|id| ed.p.clip(*id).is_some_and(|c| c.drawn_in().is_some()));
    if !ids.is_empty() && ed.trial.is_none() && ed.rate == 0.0 && ed.skim.is_none() {
        ed.try_on(&ids, |c| c.draws_itself(None));
    }
}

pub fn paint(ed: &mut Editor, r: &Response, v: View, area: Rect, painter: &Painter) {
    let hint = match ed.draw.tool {
        Some(Tool::Shape(s)) if s.line => t!("Drag from where it begins to where it points, Shift for a straight one"),
        Some(Tool::Shape(_)) => t!("Drag to draw it, Shift keeps its shape. Escape to stop"),
        Some(Tool::Pen) => t!("Click for a corner, press and pull for a curve"),
        Some(Tool::Brush) if ed.draw.brush == Brush::Eraser => t!("Rub out what was drawn. Escape to stop"),
        Some(Tool::Brush) => t!("Draw on the picture. Escape to stop"),
        None => return,
    };
    if ed.draw.drag.is_none() {
        say(hint, area, painter);
    }
    if ed.draw.brushing()
        && let Some(p) = r.hover_pos()
    {
        let size = ed.draw.style().width * ed.p.h as f32 * v.k / 2.0;
        for line in [theme::edge(1.0), Stroke::new(1.0, theme::TEXT)] {
            painter.circle_stroke(p, size.max(1.5), line);
        }
    }
}

/// Something from the library is let go over the picture: it comes to where the mouse is.
pub fn dropped(ed: &mut Editor, r: &Response, v: View, painter: &Painter) {
    let fits = |c: &(TrackKind, Clip)| c.0 == TrackKind::Video && matches!(c.1.kind, Kind::Shape(_) | Kind::Text(_));
    let Some(c) = r.dnd_hover_payload::<(TrackKind, Clip)>().filter(|c| fits(c)) else { return };
    painter.rect_stroke(v.canvas, 0.0, Stroke::new(2.0, theme::TEXT), StrokeKind::Inside);
    if r.dnd_release_payload::<(TrackKind, Clip)>().is_none() {
        return;
    }
    let Some(at) = r.ctx.pointer_latest_pos() else { return };
    let mut c = c.1.clone();
    let p = v.find(at) / vec2(ed.p.w as f32, ed.p.h as f32);
    c.anim(Param::X).v = p.x.clamp(0.0, 1.0) - 0.5;
    c.anim(Param::Y).v = p.y.clamp(0.0, 1.0) - 0.5;
    crate::ui::library::shapes::put(ed, c);
}
