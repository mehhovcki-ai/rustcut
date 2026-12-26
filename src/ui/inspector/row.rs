use super::{Sel, drive};
use crate::model::*;
use crate::ui::widgets::{self, elide, icons, math, side, side_name};
use crate::ui::{Editor, inspector_animation, theme};
use eframe::egui::{self, Color32, Painter, Rect, Response, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

pub const GAP: f32 = 4.0;
/// a longer slider only makes the way longer
const SLIDER: f32 = 160.0;
/// room for the key, and for the way to the ones next to it
const KEY: f32 = 18.0;
const KEYS: f32 = 60.0;

/// One value on one line: name, slider, number, key. The columns are the same everywhere, so all groups line up.
pub struct Row {
    pub ui: Ui,
    pub name: Response,
    pub control: Rect,
    pub value: Rect,
    /// keyframe buttons, or the colour that belongs to the row
    pub keys: Rect,
}

/// how a number is shown and how far it goes
pub struct Num {
    pub min: f64,
    pub max: f64,
    /// ends of the slider, typed numbers go up to `min` and `max`
    pub slide: (f64, f64),
    pub log: bool,
    /// change per pixel when dragging the number itself
    pub step: f64,
    pub decimals: usize,
    pub unit: &'static str,
}

/// the unit of a balance, which is a side and not a sum
const SIDES: &str = "side";

/// a line is never less wide than this
pub const NARROW: f32 = 188.0;

/// the place of one line of a group
pub fn line(ui: &mut Ui, high: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width().max(NARROW), high), Sense::hover()).0
}

/// takes `w` and a gap off the left of `rect`
pub fn take(rect: &mut Rect, w: f32) -> Rect {
    let part = rect.with_max_x(rect.left() + w);
    rect.min.x += w + GAP;
    part
}

/// A heading over what belongs together. "Reset" shows once something there was changed, and a double click on
/// the heading does it too. True when it should go back.
pub fn group(ui: &mut Ui, name: &str, changed: bool) -> bool {
    ui.add_space(12.0);
    let rect = line(ui, 22.0);
    let r = ui.interact(rect, ui.scope_id().with(("group", name)), Sense::CLICK);
    elide(ui.painter(), rect.left_center(), rect.width() - 50.0, t!(name), theme::strong(theme::BODY.size), theme::TEXT);
    if !changed {
        return false;
    }
    back(ui, rect.with_min_x(rect.right() - 44.0), name).clicked() || r.double_clicked()
}

/// "Reset" at the right end of `rect`, for what is called `name`
pub fn back(ui: &Ui, rect: Rect, name: &str) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(("reset", name)), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tf!("Reset {}", t!(name))));
    let color = if r.hovered() || r.has_focus() { theme::TEXT } else { theme::DIM };
    ui.painter().text(rect.right_center(), egui::Align2::RIGHT_CENTER, t!("Reset"), theme::SMALL, color);
    r
}

/// A number that can be dragged (Shift finer, Ctrl coarser) or typed, also as a sum.
/// Returns what the user made of it.
pub fn number(ui: &mut Ui, rect: Rect, prefix: &str, (v, mixed): (f64, bool), n: &Num) -> Option<f64> {
    // The project may round what is typed, to whole frames for example. The field must not
    // jump to the rounded number while the user is still typing.
    let id = ui.scope_id().with(("typed", prefix, rect.left() as i32));
    let typed: Option<f64> = ui.data(|d| d.get_temp(id));
    let mut x = typed.unwrap_or(v);
    let step = n.step * if ui.input(|i| i.modifiers.command) { 10.0 } else { 1.0 };
    let mut d = egui::DragValue::new(&mut x).range(n.min..=n.max).clamp_existing_to_range(false).speed(step);
    let sound = n.unit == " dB";
    // a volume can also be typed in percent
    d = d.max_decimals(n.decimals).clip_text(true).custom_parser(move |s| match s.trim().strip_suffix('%') {
        Some(s) if sound => math(s).map(|v| (v / 100.0).max(1e-9).log10() * 20.0),
        _ => math(s),
    });
    let mut padding = 4.0;
    if mixed {
        d = d.custom_formatter(|_, _| t!("mixed").into());
    } else if n.unit == SIDES {
        d = d.custom_formatter(|v, _| side_name(v)).custom_parser(side);
    } else {
        // a button grows to both sides when its text is too long
        let text = format!("{}{v:.*}{}", t!(prefix), n.decimals, t!(n.unit));
        let wide = ui.painter().layout_no_wrap(text, theme::BODY, theme::TEXT).size().x;
        let left = (rect.width() - wide) / 2.0;
        padding = left.clamp(1.0, padding);
        let prefix = if left < 1.0 { "" } else { t!(prefix) };
        d = d.prefix(prefix).suffix(t!(n.unit));
        if sound && v <= n.min {
            d = d.custom_formatter(|_, _| "-inf".into());
        }
    }
    // the number of a field is found by its place, not by how many came before
    let mut area = ui.new_child(UiBuilder::new().max_rect(rect).id_salt((prefix, rect.left() as i32)));
    area.spacing_mut().interact_size.x = 20.0;
    area.spacing_mut().button_padding.x = padding;
    let r = area.put(rect, d);
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, x));
    } else if typed.is_some() {
        ui.data_mut(|d| d.remove_temp::<f64>(id));
    }
    r.changed().then_some(x)
}

/// Room for the name of a value in English, `label` has it for the language of the window. No name is longer, a test looks at that.
pub const LABEL: f32 = 76.0;
/// the same in a panel of this width, very narrow ones have to cut some names off
pub fn label(width: f32) -> f32 {
    let longer = 75.0 * (crate::lang::now().room - 1.0);
    longer + if width < 270.0 { 62.0 } else { LABEL }
}

impl Row {
    pub fn new(ui: &mut Ui, name: &str) -> Row {
        let rect = line(ui, theme::ROW);
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(name));
        ui.spacing_mut().interact_size.x = 20.0;
        ui.spacing_mut().button_padding.x = 5.0;
        // widths of name, number and keyframe buttons, the slider gets the rest
        let (value, keys) = if rect.width() < 300.0 { (54.0, KEY) } else { (60.0, KEYS) };
        let mut rest = rect;
        let label = take(&mut rest, label(rect.width()));
        let slider = (rest.width() - value - keys - 2.0 * GAP).min(SLIDER);
        let control = take(&mut rest, slider);
        let value = take(&mut rest, value);
        let keys = take(&mut rest, keys);
        // clickable, but Tab goes from field to field
        let area = ui.interact(label, ui.scope_id().with("name"), Sense::CLICK);
        let name = t!(name);
        let font = widgets::fitting(ui.painter(), name, label.width());
        let short = ui.painter().layout_no_wrap(name.into(), font.clone(), theme::DIM).size().x > label.width();
        elide(ui.painter(), label.left_center(), label.width(), name, font, theme::DIM);
        let area = if short { area.on_hover_text(name) } else { area };
        Row { ui, name: area, control, value, keys }
    }

    /// slider and number together
    pub fn wide(&self) -> Rect {
        self.control.union(self.value)
    }
    /// everything right of the name
    pub fn all(&self) -> Rect {
        self.control.union(self.keys)
    }

    pub fn slider(&mut self, v: (f64, bool), n: &Num) -> Option<f64> {
        let moved = slider(&mut self.ui, self.control, v.0, n);
        number(&mut self.ui, self.value, "", v, n).or(moved)
    }

    pub fn color(&mut self, rect: Rect, c: [u8; 4]) -> Option<[u8; 4]> {
        color(&mut self.ui, rect, c)
    }

    /// a field that opens a list
    pub fn opener(&mut self, rect: Rect, text: &str) -> Response {
        let r = self.ui.put(rect, egui::Button::new(""));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t!(text)));
        icons::paint(self.ui.painter(), rect.right_center() - vec2(12.0, 0.0), icons::CARET_DOWN, 12.0, theme::DIM, false);
        r
    }

    pub fn text(&mut self, rect: Rect, text: &str) {
        elide(self.ui.painter(), rect.left_center(), rect.width(), text, theme::BODY, theme::TEXT);
    }

    /// a small drawn button, `hint` says what it does
    pub fn icon(&mut self, rect: Rect, hint: &str, draw: impl FnOnce(&Painter, Rect, Color32)) -> Response {
        icon(&self.ui, rect, hint, draw)
    }
}

/// the slider alone, with a mark in the middle when it goes both ways
pub fn slider(ui: &mut Ui, rect: Rect, v: f64, n: &Num) -> Option<f64> {
    let mut x = v;
    let both = n.slide.0 < 0.0 && n.slide.0 == -n.slide.1;
    if both {
        ui.painter().vline(rect.center().x, rect.center().y - 6.0..=rect.center().y + 6.0, Stroke::new(1.0, theme::DIM));
    }
    let s = egui::Slider::new(&mut x, n.slide.0..=n.slide.1)
        .logarithmic(n.log)
        .smallest_positive(n.slide.1 / 1000.0)
        .clamping(egui::SliderClamping::Never)
        .show_value(false)
        .max_decimals(n.decimals)
        .trailing_fill(!both);
    let mut area = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("slider"));
    area.spacing_mut().slider_width = rect.width();
    let moved = widgets::slider(&mut area, s).changed();
    // the middle holds on a little
    let x = if both && x.abs() < n.slide.1 * 0.04 && !ui.input(|i| i.modifiers.shift) { 0.0 } else { x };
    moved.then_some(x.clamp(n.min, n.max))
}

pub fn color(ui: &mut Ui, rect: Rect, c: [u8; 4]) -> Option<[u8; 4]> {
    let mut c = c;
    let area = UiBuilder::new().max_rect(rect).id_salt(("color", rect.left() as i32));
    let mut ui = ui.new_child(area);
    ui.spacing_mut().interact_size = rect.size();
    ui.color_edit_button_srgba_unmultiplied(&mut c).changed().then_some(c)
}

pub fn icon(ui: &Ui, rect: Rect, hint: &str, draw: impl FnOnce(&Painter, Rect, Color32)) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(hint), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!(hint)));
    draw(ui.painter(), rect, if r.hovered() || r.has_focus() { theme::TEXT } else { theme::DIM });
    r.on_hover_text(t!(hint))
}

/// for `icon`
pub fn sign(icon: &str) -> impl FnOnce(&Painter, Rect, Color32) {
    move |paint, rect, color| icons::paint(paint, rect.center(), icon, 14.0, color, false)
}

/// A row for a number without keyframes. A double click on the name gives back `default`.
pub fn plain(ui: &mut Ui, name: &str, v: (f64, bool), n: &Num, default: f64) -> Option<f64> {
    let mut row = Row::new(ui, name);
    let new = row.slider(v, n);
    let reset = row.name.on_hover_text(t!("Double click to reset")).double_clicked();
    if reset { Some(default) } else { new }.filter(|x| *x != v.0 || v.1)
}

pub fn seconds((frames, mixed): (i64, bool), fps: Fps) -> (f64, bool) {
    (fps.secs(frames), mixed)
}

pub fn num(s: impl Into<Slot>) -> Num {
    let s = s.into();
    let i = s.info();
    let show = i.show as f64;
    let (min, max) = (i.min as f64 * show, i.max as f64 * show);
    let slide = match s {
        Slot::Clip(Param::Scale | Param::Width | Param::Height) => (10.0, 1000.0),
        Slot::Clip(Param::Rotation | Param::TurnX | Param::TurnY) => (-180.0, 180.0),
        Slot::Clip(Param::Z) => (-300.0, 300.0),
        Slot::Effect(STAGE, v, _) if v.key == "focus" => (-300.0, 300.0),
        Slot::Clip(Param::TextSize) => (10.0, 500.0),
        Slot::Clip(Param::Outline) => (0.0, 20.0),
        Slot::Clip(Param::Shadow) => (0.0, 40.0),
        Slot::Effect(_, v, _) | Slot::Mask(_, v, _) if v.kind == ValueKind::Angle => (-180.0, 180.0),
        Slot::Effect(_, v, _) | Slot::Mask(_, v, _) if v.kind == ValueKind::Point => (-50.0, 50.0),
        _ => (min, max),
    };
    // what is usually small needs most of the slider for small numbers
    let own = matches!(s, Slot::Effect(..) | Slot::Mask(..));
    let small = own && i.min >= 0.0 && i.default > 0.0 && i.default * 8.0 < i.max;
    let log = small
        || matches!(s, Slot::Clip(Param::Scale | Param::Width | Param::Height | Param::TextSize))
        || matches!(s, Slot::Sound(_, v) if v.scale == Scale::Log);
    let fine = own && max - min <= 100.0;
    let (step, decimals) = if fine { (((max - min) / 400.0).max(0.01), 2) } else { (0.5, 1) };
    Num { min, max, slide, log, step, decimals, unit: if s == Slot::Clip(Param::Pan) { SIDES } else { i.unit } }
}

/// playhead counted from the start of the clip, its closest frame when the playhead is somewhere else
pub fn inside(c: &Clip, head: i64) -> i64 {
    (head - c.start).clamp(0, c.len - 1)
}

/// Change this value on every selected clip that has it. `s` belongs to the first of them. `f` gets the clip, its own
/// slot and the frame of the clip the playhead is on.
pub fn each(ed: &mut Editor, sel: &Sel, s: Slot, f: impl Fn(&mut Clip, Slot, i64)) {
    let head = ed.head();
    let Some(first) = sel.clips().next().cloned() else { return };
    sel.change(ed, |c| {
        let t = inside(c, head);
        if let Some(s) = c.like(&first, s) {
            f(c, s, t);
        }
    });
}

/// what a value is at the playhead, as it is stored
fn raw(ed: &Editor, sel: &Sel, s: Slot) -> (f32, bool) {
    let head = ed.head();
    let first = sel.clips().next().expect("a section without clips is not shown");
    let mut all = sel.clips().filter_map(|c| Some(c.get(c.like(first, s)?, inside(c, head) as f64)));
    let v = all.next().unwrap_or_default();
    (v, all.any(|x| x != v))
}

/// what a value is at the playhead, in the numbers shown on screen
pub fn now(ed: &Editor, sel: &Sel, s: impl Into<Slot>) -> (f64, bool) {
    let s = s.into();
    let (v, mixed) = raw(ed, sel, s);
    // f32 noise like 56.000004 has no place in a number field
    ((v as f64 * s.info().show as f64 * 1e3).round() / 1e3, mixed)
}

/// give every selected clip this value at the playhead
pub fn set(ed: &mut Editor, sel: &Sel, s: impl Into<Slot>, v: f32) {
    each(ed, sel, s.into(), |c, s, t| {
        if let Some(a) = c.anim_mut(s) {
            a.set(t, v);
        }
    });
}

/// a colour at the playhead, `s` is its first part
pub fn colour(ed: &Editor, sel: &Sel, s: impl Into<Slot>) -> ([u8; 4], bool) {
    let parts = s.into().parts();
    let all: [(f32, bool); 4] = std::array::from_fn(|i| raw(ed, sel, parts[i]));
    (all.map(|v| (v.0 * 255.0).round() as u8), all.iter().any(|v| v.1))
}
pub fn set_colour(ed: &mut Editor, sel: &Sel, s: impl Into<Slot>, to: [u8; 4]) {
    for (s, v) in s.into().parts().into_iter().zip(to) {
        set(ed, sel, s, v as f32 / 255.0);
    }
}

/// is one of these not as a new clip has it
pub fn changed<S: Into<Slot> + Copy>(sel: &Sel, slots: &[S]) -> bool {
    let Some(first) = sel.clips().next() else { return false };
    let other = |c: &Clip, s: Slot| c.anim_at(s).is_some_and(|a| !a.keys.is_empty()) || c.get(s, 0.0) != s.info().default;
    let parts: Vec<Slot> = slots.iter().flat_map(|s| (*s).into().parts()).collect();
    sel.clips().any(|c| parts.iter().any(|s| c.like(first, *s).is_some_and(|s| other(c, s))))
}

pub fn reset<S: Into<Slot> + Copy>(ed: &mut Editor, sel: &Sel, slots: &[S]) {
    for s in slots {
        each(ed, sel, (*s).into(), |c, s, _| c.reset(s));
    }
}

/// a number of a parameter that shares its line with others
pub fn cell(ed: &mut Editor, ui: &mut Ui, rect: Rect, sel: &Sel, prefix: &str, s: impl Into<Slot>) {
    let s = s.into();
    if let Some(v) = number(ui, rect, prefix, now(ed, sel, s), &num(s)) {
        set(ed, sel, s, (v / s.info().show as f64) as f32);
    }
    drive::right_click(ed, ui, sel, rect, s);
}

/// One value with everything it needs: slider, switch, list or colour, and its keys.
pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel, name: &str, s: impl Into<Slot>) {
    let s = s.into();
    let mut row = Row::new(ui, name);
    let show = s.info().show as f64;
    match s.kind() {
        ValueKind::Colour => {
            let c = colour(ed, sel, s).0;
            let rect = row.control.with_max_x(row.control.left() + 48.0);
            if let Some(c) = row.color(rect, c) {
                set_colour(ed, sel, s, c);
            }
            let first = sel.clips().next().filter(|c| matches!((s, &c.kind), (Slot::Effect(..), Kind::Media(_))));
            if let Some(id) = first.map(|c| c.id) {
                let at = Rect::from_min_size(rect.right_top() + vec2(GAP, 0.0), vec2(26.0, rect.height()));
                let on = ed.pipette == Some((id, s));
                let hint = t!("Take the colour from the picture");
                if widgets::icon_at(&row.ui, at, row.ui.scope_id().with("pipette"), icons::EYEDROPPER, Some(on), hint)
                    .on_hover_text(hint)
                    .clicked()
                {
                    ed.pipette = (!on).then_some((id, s));
                }
            }
        }
        ValueKind::Switch => {
            let on = now(ed, sel, s).0 >= 0.5;
            let rect = row.wide().with_max_x(row.control.left() + 72.0);
            let hit = widgets::choice(&row.ui, rect, &[("Off", "", !on), ("On", "", on)]);
            if let Some(i) = hit {
                set(ed, sel, s, i as f32);
            }
        }
        ValueKind::Choice(of) => {
            let (v, mixed) = now(ed, sel, s);
            let now = (v.round() as usize).min(of.len() - 1);
            let mut new = None;
            let mut area = row.ui.new_child(UiBuilder::new().max_rect(row.wide()).id_salt("choice"));
            widgets::dropdown("list", row.wide().width() - 8.0, if mixed { t!("mixed") } else { crate::lang::text_in(name, of[now]) })
                .show_ui(&mut area, |ui| {
                    for (i, one) in of.iter().enumerate() {
                        if ui.selectable_label(i == now && !mixed, crate::lang::text_in(name, one)).clicked() {
                            new = Some(i);
                        }
                    }
                });
            if let Some(i) = new {
                set(ed, sel, s, i as f32);
            }
        }
        _ => {
            if let Some(v) = row.slider(now(ed, sel, s), &num(s)) {
                set(ed, sel, s, (v / show) as f32);
            }
        }
    }
    let rect = row.keys;
    let all = row.name.rect.union(rect);
    let place = row.name.rect.union(row.wide());
    if row.name.on_hover_text(t!("Double click to reset")).double_clicked() {
        reset(ed, sel, &[s]);
    }
    // the diamond has a menu of its own
    drive::right_click(ed, ui, sel, place, s);
    keys(ed, ui, rect, all, sel, &[s]);
}

/// Jump to the key before, add or remove one here, jump to the next, shape of the way out of this one. Only the key
/// itself where there is no room, the rest is in its menu then. Nothing of it shows before the mouse is on `line`,
/// unless the value has keys.
pub fn keys<S: Into<Slot> + Copy>(ed: &mut Editor, ui: &mut Ui, rect: Rect, line: Rect, sel: &Sel, slots: &[S]) {
    let head = ed.head();
    let Some(first) = sel.clips().next() else { return };
    let slots: Vec<Slot> = slots.iter().flat_map(|s| (*s).into().parts()).collect();
    // a transition moves by itself
    if slots.iter().any(|s| matches!(s, Slot::Effect(TRANS, ..))) {
        return;
    }
    drive::show(ed, ui, sel, &slots);
    let mine = |c: &Clip| -> Vec<Slot> { slots.iter().filter_map(|s| c.like(first, *s)).collect() };
    let anims = |c: &Clip| -> Vec<Anim> { mine(c).into_iter().filter_map(|s| c.anim_at(s)).cloned().collect() };
    let mut frames: Vec<i64> = vec![];
    let (mut here, mut all, mut ease) = (0, true, None);
    for c in sel.clips() {
        let a = anims(c);
        frames.extend(a.iter().flat_map(|a| &a.keys).filter(|k| (0..c.len).contains(&k.t)).map(|k| c.start + k.t));
        if (c.start..c.end()).contains(&head) {
            here += 1;
            let key = |a: &Anim| a.keys.iter().find(|k| k.t == head - c.start).map(|k| k.ease);
            // X can be animated while Y stands still
            let mut moving = a.iter().filter(|a| !a.keys.is_empty()).peekable();
            all &= moving.peek().is_some() && moving.all(|a| key(a).is_some());
            ease = ease.or(a.iter().find_map(key));
        }
    }
    let on = here > 0 && all;
    let animated = !frames.is_empty();
    if !animated && !ui.rect_contains_pointer(line) {
        return;
    }
    let (before, after) = (frames.iter().filter(|t| **t < head).max().copied(), frames.iter().filter(|t| **t > head).min().copied());
    let roomy = rect.width() >= KEYS;
    let w = if roomy { rect.width() / 4.0 } else { rect.width() };
    let cell = |i: f32| Rect::from_min_size(rect.min + vec2(i * w, 0.0), vec2(w, rect.height()));
    let area = ui.new_child(UiBuilder::new().max_rect(rect).id_salt((slots[0], slots.len())));
    let open = area.scope_id().with("easing");
    let mut easing = area.data(|d| d.get_temp(open).unwrap_or(false));

    let hint = match () {
        _ if here == 0 => t!("Move the playhead onto the clip to add a key"),
        _ if on => t!("Remove this key"),
        _ => t!("Add a key: the value changes over time from here"),
    };
    let diamond = icon(&area, cell(if roomy { 1.0 } else { 0.0 }), hint, |paint, r, color| {
        let color = match () {
            _ if animated => theme::KEY,
            _ if here == 0 => theme::ON,
            _ => color,
        };
        icons::paint(paint, r.center(), icons::DIAMOND, 14.0, color, on);
    });
    let under = |c: &Clip| (c.start..c.end()).contains(&head);
    if diamond.clicked() && here > 0 {
        sel.change(ed, |c| {
            if !under(c) {
                return;
            }
            let t = head - c.start;
            for s in mine(c) {
                let v = c.get(s, t as f64);
                let Some(a) = c.anim_mut(s) else { continue };
                let first = a.keys.is_empty();
                if on {
                    unkey(a, t)
                } else {
                    a.key(t, v)
                }
                if let (Slot::Path(..), true, [k]) = (s, first, &mut a.keys[..]) {
                    // an outline that follows something must not stop at every key
                    k.ease = Ease::Linear;
                }
            }
        });
    }
    let mut go = None;
    if roomy {
        if before.is_some() && icon(&area, cell(0.0), t!("Previous key"), sign(icons::CARET_LEFT)).clicked() {
            go = before;
        }
        if after.is_some() && icon(&area, cell(2.0), t!("Next key"), sign(icons::CARET_RIGHT)).clicked() {
            go = after;
        }
        if let Some(ease) = ease.filter(|_| on) {
            easing ^= icon(&area, cell(3.0), t!("How it moves to the next key"), |paint, r, color| curve(paint, r, ease, color)).clicked();
        }
    }
    diamond.context_menu(|ui| {
        for (name, to) in [(t!("Previous key"), before), (t!("Next key"), after)] {
            if ui.add_enabled(to.is_some(), egui::Button::new(name)).clicked() {
                go = to;
            }
        }
        if ui.add_enabled(on, egui::Button::new(t!("How it moves to the next key"))).clicked() {
            easing = !easing;
        }
        if ui.add_enabled(animated, egui::Button::new(t!("Remove all keys"))).clicked() {
            sel.change(ed, |c| {
                let t = inside(c, head);
                for s in mine(c) {
                    let v = c.get(s, t as f64);
                    if let Some(a) = c.anim_mut(s) {
                        (a.v, a.keys) = (v, vec![]);
                    }
                }
            });
        }
    });
    if let Some(t) = go {
        ed.seek(t);
    }
    ui.data_mut(|d| d.insert_temp(open, easing));
    let Some(old) = ease.filter(|_| on && easing) else { return };
    let mut now = old;
    ui.horizontal(|ui| {
        ui.add_space(label(line.width()) + GAP);
        inspector_animation::ease_button(ui, &mut now);
    });
    // not only when it says it is done, so dragging its numbers shows at once
    if now != old {
        sel.change(ed, |c| {
            let t = head - c.start;
            for s in mine(c) {
                if let Some(a) = c.anim_mut(s) {
                    a.keys.iter_mut().filter(|k| k.t == t).for_each(|k| k.ease = now);
                }
            }
        });
    }
}

/// a small graph of the ease, drawn from the real thing
fn curve(paint: &Painter, rect: Rect, ease: Ease, color: Color32) {
    let r = Rect::from_center_size(rect.center(), vec2(9.0, 9.0));
    let at = |i: i32| i as f32 / 24.0;
    let points = (0..=24).map(|i| pos2(r.left() + at(i) * r.width(), r.bottom() - ease.at(at(i)) * r.height())).collect();
    paint.line(points, Stroke::new(1.3, color));
}

/// the last key leaves its value behind
fn unkey(a: &mut Anim, t: i64) {
    if let Some(i) = a.keys.iter().position(|k| k.t == t) {
        let k = a.keys.remove(i);
        if a.keys.is_empty() {
            a.v = k.v;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_the_last_key_keeps_its_value() {
        let mut a = Anim { v: 1.0, ..Default::default() };
        a.key(0, 0.2);
        a.key(10, 0.7);
        unkey(&mut a, 0);
        unkey(&mut a, 5);
        assert_eq!((a.keys.len(), a.at(0.0)), (1, 0.7));
        unkey(&mut a, 10);
        assert_eq!((a.keys.len(), a.at(3.0)), (0, 0.7));
    }
}

#[test]
fn a_number_stays_in_its_field() {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let n = Num { min: 0.0, max: 1000.0, slide: (0.0, 1000.0), log: false, step: 1.0, decimals: 1, unit: "%" };
    let field = Rect::from_min_size(egui::pos2(100.0, 100.0), vec2(84.0, theme::ROW));
    for (prefix, shown) in [("X ", "X 100%"), ("A very long name ", "100%")] {
        let mut out = ctx.run_ui(Default::default(), |ui| _ = number(ui, field, prefix, (100.0, false), &n));
        out.textures_delta.clear();
        let texts = out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some(t) } else { None });
        assert_eq!(texts.map(|t| t.galley.text().to_string()).collect::<String>(), shown);
        for s in &out.shapes {
            let r = s.shape.visual_bounding_rect();
            assert!(!r.is_positive() || field.expand(1.0).contains_rect(r), "{shown}: {r:?}");
        }
    }
}
