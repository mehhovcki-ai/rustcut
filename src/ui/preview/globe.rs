//! Looking around with the mouse: in the selected 360° clip, or in a whole timeline that is one.
use super::handles::View;
use super::mask::say;
use crate::model::*;
use crate::ui::{Editor, theme};
use eframe::egui::{CursorIcon, Painter, PointerButton, Rect, Response, Ui, Vec2, vec2};

/// How somebody looks around in the player while all of the timeline is 360°. Nothing of it is exported.
#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    turn: f32,
    tilt: f32,
    angle: f32,
}

impl Default for Look {
    fn default() -> Look {
        Look { turn: 0.0, tilt: 0.0, angle: 90.0 }
    }
}

impl Look {
    pub fn now(self) -> EffectNow {
        let mut c = Clip::new(1, Kind::Media(1), 0, 1);
        c.look_around(true);
        for (key, v) in [("turn", self.turn), ("tilt", self.tilt), ("angle", self.angle)] {
            let s = VIEW.values.iter().find(|x| x.key == key).expect("it is in the table");
            c.anim_mut(Slot::Effect(GLOBE, s, 0)).into_iter().for_each(|a| a.v = v);
        }
        c.globe_at(0.0).expect("it was just switched on")
    }
    /// true while it has the mouse
    pub fn moved(&mut self, r: &Response, v: View, ui: &Ui) -> bool {
        let on = r.dragged_by(PointerButton::Primary);
        if on {
            let by = degrees(0.0, self.angle, v.canvas, r.drag_delta());
            self.turn = (self.turn + by.x + 180.0).rem_euclid(360.0) - 180.0;
            self.tilt = (self.tilt + by.y).clamp(-90.0, 90.0);
        }
        if r.hovered() {
            ui.ctx().set_cursor_icon(if on { CursorIcon::Grabbing } else { CursorIcon::Grab });
            self.angle = (self.angle * (-wheel(ui) * 0.0025).exp()).clamp(15.0, 150.0);
        }
        on
    }
}

fn wheel(ui: &Ui) -> f32 {
    ui.input(|i| if i.modifiers.is_none() { i.smooth_scroll_delta().y } else { 0.0 })
}

/// How far to turn and to look up when the mouse goes `by` on a canvas: what one took hold of stays under it.
fn degrees(view: f32, angle: f32, canvas: Rect, by: Vec2) -> Vec2 {
    let long = canvas.width().max(canvas.height()).max(1.0);
    let each = match view {
        0.0 => (2.0 * (angle.to_radians() / 2.0).tan() / long).to_degrees(),
        WHOLE => 360.0 / canvas.width().max(1.0),
        // a planet turns like a plate
        _ => 180.0 / long,
    };
    vec2(-by.x, by.y) * each
}

/// the selected 360° clip under the playhead, when it is the only one
pub fn looking(ed: &Editor) -> Option<Id> {
    let sel = ed.selected();
    let id = sel.first().copied().filter(|_| sel.len() == 1)?;
    let (t, i) = ed.p.find(id)?;
    let c = &ed.p.tracks[t].clips[i];
    (c.is_globe() && !ed.p.tracks[t].lock && (c.start..c.end()).contains(&ed.head())).then_some(id)
}

/// A 360° clip is turned by dragging what it shows, and the wheel changes the lens. True while it has the mouse.
pub fn look(ed: &mut Editor, from: &mut Option<[f32; 2]>, r: &Response, v: View, ui: &Ui) -> bool {
    let Some(id) = looking(ed) else {
        *from = None;
        return false;
    };
    let base = ed.base.clone();
    let Some(c) = base.clip(id) else { return false };
    let at = ed.head() - c.start;
    let slot = |key: &str| VIEW.values.iter().find(|x| x.key == key).map(|x| Slot::Effect(GLOBE, x, 0)).expect("it is in the table");
    let get = |c: &Clip, key: &str| c.get(slot(key), at as f64);
    let view = get(c, "view");
    if r.hovered() {
        ui.ctx().set_cursor_icon(if from.is_some() { CursorIcon::Grabbing } else { CursorIcon::Grab });
        let by = wheel(ui);
        let (key, way) = if view == 0.0 { ("angle", -1.0) } else { ("size", 1.0) };
        if by != 0.0
            && view != WHOLE
            && let Some(c) = ed.edit().clip_mut(id)
        {
            let s = slot(key);
            let (now, i) = (c.get(s, at as f64), s.info());
            c.anim_mut(s).into_iter().for_each(|a| a.set(at, (now * (by * way * 0.0025).exp()).clamp(i.min, i.max)));
        }
    }
    if !r.dragged_by(PointerButton::Primary) {
        *from = None;
        return false;
    }
    if ed.rate != 0.0 {
        ed.play(0.0);
    }
    let now = [get(c, "turn"), get(c, "tilt")];
    // the exact way of this drag, counted from where it began
    let mut to = from.unwrap_or(now);
    let by = degrees(view, ed.p.clip(id).map_or(90.0, |c| get(c, "angle")), v.canvas, r.drag_delta());
    (to[0], to[1]) = (to[0] + by.x, (to[1] + by.y).clamp(-90.0, 90.0));
    *from = Some(to);
    let slots = [slot("turn"), slot("tilt")];
    ed.redo_drag(|p| {
        let Some(c) = p.clip_mut(id) else { return };
        for ((s, v), was) in slots.into_iter().zip(to).zip(now) {
            if (v - was).abs() > 1e-4 {
                c.anim_mut(s).into_iter().for_each(|a| a.set(at, v));
            }
        }
    });
    true
}

/// what to do, at the lower edge
pub fn hint(ed: &Editor, area: Rect, painter: &Painter) {
    if ed.rate != 0.0 {
        return;
    }
    if ed.p.globe && ed.overlay.around {
        say("Drag to look around, wheel for the lens. The export has all of it", area, painter);
    } else if looking(ed).is_some() {
        say("Drag to look around, wheel to go closer", area, painter);
    }
}

/// a sign that the whole timeline is one, and how to look around in it
pub fn switch(ed: &mut Editor, ui: &mut Ui, area: Rect) {
    if !ed.p.globe {
        return;
    }
    let spot = Rect::from_min_size(area.right_top() + vec2(-112.0, 8.0), vec2(104.0, theme::ROW));
    let mut child = ui.new_child(eframe::egui::UiBuilder::new().max_rect(spot).id_salt("around"));
    let hint = t!("See this 360° video as somebody does who watches it");
    if crate::ui::widgets::toggle(&child, spot, crate::ui::widgets::icons::ARROWS_OUT_CARDINAL, "Look around", ed.overlay.around)
        .on_hover_text(hint)
        .clicked()
    {
        ed.overlay.around = !ed.overlay.around;
    }
    child.advance_cursor_after_rect(spot);
}
