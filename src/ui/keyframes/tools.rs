use super::{View, keys_of, ops};
use crate::model::*;
use crate::ui::inspector::{Sel as Selected, drive};
use crate::ui::inspector_animation::ease_button;
use crate::ui::widgets::{choice, icon_button, icons, tip, under};
use crate::ui::{Action, Editor, theme};
use eframe::egui::containers::menu::{MenuConfig, SubMenuButton};
use eframe::egui::{self, Align2, Button, Color32, DragValue, PopupCloseBehavior, Response, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use std::collections::BTreeSet;

const COMMON: [(Ease, &str); 5] = [
    (Ease::Linear, "Linear: same speed all the way"),
    (Ease::Hold, "Hold: stay, then jump at the next key"),
    (Ease::In, "Ease in: start slowly"),
    (Ease::Out, "Ease out: end slowly"),
    (Ease::InOut, "Ease in and out: start and end slowly"),
];

/// menus with numbers in them must survive a click
fn stays() -> MenuConfig {
    MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside)
}

/// a button that shows the curve itself
fn common(ui: &mut Ui, ease: Ease, tip: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(30.0, 28.0), Sense::click());
    let c = under(ui.painter(), rect, &r, on, Color32::TRANSPARENT);
    let area = rect.shrink2(vec2(7.0, 8.0));
    let point = |i: usize| {
        let x = i as f32 / 32.0;
        pos2(area.left() + x * area.width(), area.bottom() - ease.at(x).clamp(-0.3, 1.3) * area.height())
    };
    ui.painter().line((0..=32).map(point).collect(), Stroke::new(1.5, c));
    r.on_hover_text(tip).on_disabled_hover_text(format!("{tip}\nSelect keys first"))
}

impl View {
    fn sel_eases<'a>(&'a self, p: &'a Project) -> impl Iterator<Item = Ease> + 'a {
        self.sel.iter().filter_map(|&(id, slot, t)| {
            let keys = &p.clip(id)?.anim_at(slot)?.keys;
            keys.binary_search_by_key(&t, |k| k.t).ok().map(|i| keys[i].ease)
        })
    }
    /// the ease of the selected keys, when they all have the same one
    fn ease(&self, p: &Project) -> Option<Ease> {
        let first = self.sel_eases(p).next()?;
        self.sel_eases(p).all(|e| e == first).then_some(first)
    }

    pub(super) fn bar(&mut self, ed: &mut Editor, ui: &mut Ui) {
        let wide = ui.available_width();
        ui.spacing_mut().item_spacing.x = 4.0;
        let (rect, _) = ui.allocate_exact_size(vec2(130.0, theme::BAR), Sense::hover());
        if let Some(i) = choice(ui, rect, &[("Rows", "", !self.curves), ("Curves", "", self.curves)]) {
            self.curves = i == 1;
        }
        let now = self.ease(&ed.p);
        ui.add_space(4.0);
        ui.add_enabled_ui(!self.sel.is_empty(), |ui| {
            if wide >= 440.0 {
                for (ease, tip) in COMMON {
                    if common(ui, ease, tip, now == Some(ease)).clicked() {
                        ops::set_ease(ed.edit(), &self.sel, ease);
                    }
                }
            }
            // the shared picker writes its numbers below itself, here they go next to it
            let (rect, _) = ui.allocate_exact_size(vec2(if wide >= 560.0 { 124.0 } else { 46.0 }, 28.0), Sense::hover());
            let mut picker = ui.new_child(UiBuilder::new().max_rect(rect));
            picker.set_clip_rect(rect.intersect(ui.clip_rect()));
            let mut e = self.sel_eases(&ed.p).next().unwrap_or(Ease::Linear);
            if ease_button(&mut picker, &mut e) {
                if let (Ease::Bezier(..), Some(now)) = (e, now.filter(|e| !matches!(e, Ease::Linear | Ease::Hold))) {
                    // goes on from the shape that is there
                    let [a, b, c, d] = ops::as_bezier(now);
                    e = Ease::Bezier(a, b, c, d);
                }
                ops::set_ease(ed.edit(), &self.sel, e);
            }
            if now.is_none() && self.sel.len() > 1 {
                picker.painter().rect_filled(rect, theme::ROUND, theme::BACK);
                picker.painter().text(rect.center(), Align2::CENTER_CENTER, "Mixed", theme::BODY, theme::TEXT);
            }
            if wide >= 760.0 {
                self.numbers(ed, ui);
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // no room for everything, the right click menu has it too
            if !(self.curves && wide < 290.0)
                && ui.add(Button::new("Fit").min_size(vec2(0.0, theme::BAR))).on_hover_text("Show the whole clip").clicked()
            {
                self.zoomed = false;
            }
            if wide >= 520.0 {
                self.timing(ed, ui);
            }
            if wide >= 400.0 {
                let tip = format!(
                    "{}\nThen drag, turn or scale the clip in the player: the video plays and it follows your hand",
                    tip(ed, Action::Capture)
                );
                if icon_button(ui, icons::RECORD, Some(ed.capture), "Record a movement").on_hover_text(tip).clicked() {
                    ed.act(Action::Capture);
                }
            }
            if self.curves {
                let b = Button::selectable(self.speed, "Speed").min_size(vec2(0.0, theme::BAR));
                if ui.add(b).on_hover_text("Show how fast the values change").clicked() {
                    self.speed = !self.speed;
                }
            }
        });
    }

    /// number fields for the eases that have some
    fn numbers(&mut self, ed: &mut Editor, ui: &mut Ui) {
        let Some(old) = self.ease(&ed.p) else { return };
        let mut e = old;
        let field = |ui: &mut Ui, v: &mut f32, name: &str, tip: &str, range: std::ops::RangeInclusive<f32>, speed: f32| {
            if !name.is_empty() {
                ui.weak(name);
            }
            ui.add(DragValue::new(v).range(range).speed(speed).max_decimals(2)).on_hover_text(tip);
        };
        match &mut e {
            Ease::Bezier(x1, y1, x2, y2) => {
                field(ui, x1, "", "First handle, time", 0.0..=1.0, 0.01);
                field(ui, y1, "", "First handle, value", -3.0..=4.0, 0.01);
                field(ui, x2, "", "Second handle, time", 0.0..=1.0, 0.01);
                field(ui, y2, "", "Second handle, value", -3.0..=4.0, 0.01);
            }
            Ease::Steps(n) => {
                ui.weak("Steps");
                ui.add(DragValue::new(n).range(1..=1000).speed(0.1));
            }
            Ease::Spring { stiffness, damping, mass } => {
                field(ui, stiffness, "Stiffness", "Higher swings faster", 1.0..=2000.0, 1.0);
                field(ui, damping, "Damping", "Higher calms down sooner", 0.0..=200.0, 0.2);
                field(ui, mass, "Mass", "Higher swings slower", 0.1..=20.0, 0.05);
            }
            _ => {}
        }
        if e != old {
            ops::set_ease(ed.edit(), &self.sel, e);
        }
    }

    /// the right click menu, `target` is the value it was opened on
    pub(super) fn menu(&mut self, ed: &mut Editor, ui: &mut Ui) {
        let some = !self.sel.is_empty();
        let target = self.target.filter(|t| ed.p.clip(t.0).is_some());
        let item = |ui: &mut Ui, on: bool, name: &str| ui.add_enabled(on, Button::new(name)).clicked();
        for (a, name, on) in [
            (Action::Cut, "Cut", some),
            (Action::Copy, "Copy", some),
            (Action::Paste, "Paste at the playhead", !self.clipboard.is_empty()),
            (Action::Delete, "Delete", some),
        ] {
            if item(ui, on, name) {
                self.act(ed, a);
            }
        }
        let head = ed.head();
        if self.clipboard.iter().any(ops::Copied::can_add)
            && ui
                .button("Paste and add to current values")
                .on_hover_text("Add each number or point to its value on that frame. Other keys paste as usual.")
                .clicked()
        {
            self.sel = ops::paste(ed.edit(), &self.clips, &self.clipboard, head, true);
            self.focus = true;
        }
        ui.separator();
        if item(ui, some, "Move to the playhead") {
            self.sel = ops::align(ed.edit(), &self.sel, head);
        }
        if item(ui, self.sel.len() > 1, "Reverse in time") {
            self.sel = ops::reverse(ed.edit(), &self.sel);
        }
        let clips: BTreeSet<Id> = self.sel.iter().map(|k| k.0).collect();
        if clips.len() > 1 {
            SubMenuButton::new("One clip after the other").config(stays()).ui(ui, |ui| {
                let (mut by, mut order) = self.after;
                ui.add(DragValue::new(&mut by).range(0..=1000).speed(0.1).suffix(" frames apart"));
                ui.weak("Who begins");
                Order::ALL.iter().for_each(|(o, name)| _ = ui.radio_value(&mut order, *o, *name));
                if (by, order) != self.after {
                    self.after = (by, order);
                    self.sel = ops::stagger(ed.edit(), &self.sel, by, order);
                }
            });
        }
        if let Some(Ease::Bezier(..) | Ease::Steps(_) | Ease::Spring { .. }) = self.ease(&ed.p) {
            SubMenuButton::new("Numbers of the ease").config(stays()).ui(ui, |ui| self.numbers(ed, ui));
        }
        ui.separator();
        if let Some(v) = target {
            let name = v.1.name();
            if item(ui, true, &format!("Select all keys of {name}")) {
                self.sel = keys_of(&ed.p, v).collect();
            }
        }
        if item(ui, true, "Select all keys") {
            self.act(ed, Action::SelectAll);
        }
        if item(ui, self.zoomed, "Show the whole clip") {
            self.zoomed = false;
        }
        let Some((id, slot)) = target else { return };
        if slot.address().is_some() {
            let sel = Selected::new(&ed.p, &[id].into(), |_, _, _| true);
            ui.menu_button("Let something move it", |ui| drive::choices(ed, ui, &sel, slot));
        }
        if self.curves {
            if item(ui, true, &format!("Show only the curve of {}", slot.name())) {
                self.hidden = self.lines(&ed.p).iter().filter_map(|l| l.slot()).filter(|s| *s != slot).collect();
            }
            if item(ui, !self.hidden.is_empty(), "Show all curves") {
                self.hidden.clear();
            }
        }
        let Some(now) = ed.p.clip(id).and_then(|c| c.anim_at(slot)).filter(|a| a.keys.len() > 1).map(|a| a.after) else { return };
        ui.separator();
        SubMenuButton::new("After the last key").config(stays()).ui(ui, |ui| {
            let mut after = now;
            for (a, name) in After::ALL {
                let on = std::mem::discriminant(&a) == std::mem::discriminant(&now);
                if ui.radio(on, name).clicked() && !on {
                    after = a;
                }
            }
            if let After::Times(n) = &mut after {
                ui.add(DragValue::new(n).range(1..=1000).speed(0.1).suffix(" times"));
            }
            if after != now
                && let Some(c) = ops::open(ed.edit(), id)
            {
                slot.parts().into_iter().for_each(|s| _ = c.anim_mut(s).map(|a| a.after = after));
            }
        });
    }
}
