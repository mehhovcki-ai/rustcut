use super::Sel;
use crate::model::*;
use crate::ui::widgets::{elide, math};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align2, Color32, FontId, Painter, Popup, Rect, Response, Sense, Shape, Stroke, Ui, UiBuilder, pos2, vec2};

const HEIGHT: f32 = 22.0;
const GAP: f32 = 5.0;

/// widths of name, number and keyframe buttons, the slider gets the rest
fn columns(wide: f32) -> (f32, f32, f32) {
    if wide < 260.0 { (62.0, 48.0, 44.0) } else { (72.0, 54.0, 56.0) }
}

/// One line of the inspector. The columns are the same everywhere, so all sections line up.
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

impl Row {
    pub fn new(ui: &mut Ui, name: &str) -> Row {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(name));
        ui.spacing_mut().interact_size = vec2(20.0, HEIGHT - 2.0);
        ui.spacing_mut().button_padding = vec2(4.0, 1.0);
        ui.spacing_mut().slider_rail_height = 3.0;
        ui.spacing_mut().icon_width = 10.0;
        ui.visuals_mut().widgets.inactive.fg_stroke = Stroke::new(1.0, theme::DIM);
        for font in [egui::TextStyle::Body, egui::TextStyle::Button] {
            ui.style_mut().text_styles.insert(font, FontId::proportional(12.0));
        }
        let (label, value, keys) = columns(rect.width());
        let part = |from: f32, to: f32| Rect::from_min_max(pos2(from, rect.top() + 1.0), pos2(to, rect.bottom() - 1.0));
        let keys = part(rect.right() - keys, rect.right());
        let value = part(keys.left() - GAP - value, keys.left() - GAP);
        let control = part(rect.left() + label + GAP, value.left() - GAP);
        let label = part(rect.left(), rect.left() + label);
        let id = ui.scope_id().with("name");
        // clickable, but Tab goes from field to field
        let name_area = ui.interact(label, id, Sense::CLICK);
        elide(ui.painter(), label.left_center(), label.width(), name, if rect.width() < 260.0 { 11.0 } else { 12.0 }, theme::DIM);
        Row { ui, name: name_area, control, value, keys }
    }

    /// slider and number together
    pub fn wide(&self) -> Rect {
        self.control.union(self.value)
    }
    /// everything right of the name
    pub fn all(&self) -> Rect {
        self.control.union(self.keys)
    }

    /// A number that can be dragged (Shift finer, Ctrl coarser) or typed, also as a sum.
    /// Returns what the user made of it.
    pub fn number(&mut self, rect: Rect, prefix: &str, (v, mixed): (f64, bool), n: &Num) -> Option<f64> {
        // The project may round what is typed, to whole frames for example. The field must not
        // jump to the rounded number while the user is still typing.
        let id = self.ui.scope_id().with(("typed", rect.left() as i32));
        let typed: Option<f64> = self.ui.data(|d| d.get_temp(id));
        let mut x = typed.unwrap_or(v);
        let step = n.step * if self.ui.input(|i| i.modifiers.command) { 10.0 } else { 1.0 };
        let mut d = egui::DragValue::new(&mut x).range(n.min..=n.max).clamp_existing_to_range(false).speed(step);
        d = d.max_decimals(n.decimals).clip_text(true).custom_parser(math);
        if mixed {
            d = d.custom_formatter(|_, _| "mixed".into());
        } else {
            d = d.prefix(prefix).suffix(n.unit);
            if n.unit == " dB" && v <= n.min {
                d = d.custom_formatter(|_, _| "-inf".into());
            }
        }
        // the number of a field is found by its place in the row, not by how many came before
        let r = self.ui.push_id(rect.left() as i32, |ui| ui.put(rect, d)).inner;
        if r.has_focus() {
            self.ui.data_mut(|d| d.insert_temp(id, x));
        } else if typed.is_some() {
            self.ui.data_mut(|d| d.remove_temp::<f64>(id));
        }
        r.changed().then_some(x)
    }

    pub fn slider(&mut self, v: (f64, bool), n: &Num) -> Option<f64> {
        let mut x = v.0;
        self.ui.spacing_mut().slider_width = self.control.width();
        let s = egui::Slider::new(&mut x, n.slide.0..=n.slide.1)
            .logarithmic(n.log)
            .clamping(egui::SliderClamping::Never)
            .show_value(false)
            .max_decimals(n.decimals);
        let moved = self.ui.put(self.control, s).changed();
        let typed = self.number(self.value, "", v, n);
        typed.or(moved.then_some(x)).map(|x| x.clamp(n.min, n.max))
    }

    /// buttons next to each other, those that are on stand out
    pub fn choice(&mut self, rect: Rect, items: &[(&str, bool)]) -> Option<usize> {
        let w = (rect.width() + 2.0) / items.len() as f32;
        let mut hit = None;
        for (i, (name, on)) in items.iter().enumerate() {
            let cell = Rect::from_min_size(rect.min + vec2(w * i as f32, 0.0), vec2(w - 2.0, rect.height()));
            let r = self.ui.interact(cell, self.ui.scope_id().with(name), Sense::click());
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, *on, *name));
            let fill = if *on { theme::LINE } else { theme::BACK };
            let color = if *on || r.hovered() { theme::TEXT } else { theme::DIM };
            self.ui.painter().rect_filled(cell, 3.0, fill);
            self.ui.painter().with_clip_rect(cell).text(cell.center(), Align2::CENTER_CENTER, name, FontId::proportional(11.5), color);
            if r.clicked() {
                hit = Some(i);
            }
        }
        hit
    }

    pub fn switch(&mut self, (on, mixed): (bool, bool)) -> Option<bool> {
        self.choice(self.wide(), &[("Off", !on && !mixed), ("On", on && !mixed)]).map(|i| i == 1)
    }

    pub fn color(&mut self, rect: Rect, c: [u8; 4]) -> Option<[u8; 4]> {
        let mut c = c;
        self.ui.spacing_mut().interact_size = rect.size();
        let r = self
            .ui
            .push_id("color", |ui| ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| ui.color_edit_button_srgba_unmultiplied(&mut c)));
        r.inner.inner.changed().then_some(c)
    }

    /// a field that opens a list
    pub fn opener(&mut self, rect: Rect, text: &str) -> Response {
        let r = self.ui.put(rect, egui::Button::new("").fill(theme::RAISED));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, text));
        elide(self.ui.painter(), rect.left_center() + vec2(5.0, 0.0), rect.width() - 24.0, text, 12.0, theme::TEXT);
        let c = rect.right_center() - vec2(9.0, 0.0);
        let tip = [vec2(-4.0, -2.0), vec2(4.0, -2.0), vec2(0.0, 2.5)].map(|d| c + d).to_vec();
        self.ui.painter().add(Shape::convex_polygon(tip, theme::DIM, Stroke::NONE));
        r
    }

    pub fn text(&mut self, rect: Rect, text: &str) {
        elide(self.ui.painter(), rect.left_center(), rect.width(), text, 12.0, theme::TEXT);
    }

    /// a small drawn button, `hint` says what it does
    pub fn icon(&mut self, rect: Rect, hint: &str, draw: impl FnOnce(&Painter, Rect, Color32)) -> Response {
        let r = self.ui.interact(rect, self.ui.scope_id().with(hint), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
        draw(self.ui.painter(), rect, if r.hovered() { theme::TEXT } else { theme::DIM });
        r.on_hover_text(hint)
    }
}

pub fn cross(paint: &Painter, rect: Rect, color: Color32) {
    let r = Rect::from_center_size(rect.center(), vec2(7.0, 7.0));
    paint.line_segment([r.left_top(), r.right_bottom()], Stroke::new(1.3, color));
    paint.line_segment([r.right_top(), r.left_bottom()], Stroke::new(1.3, color));
}

/// A row for a number without keyframes. A double click on the name gives back `default`.
pub fn plain(ui: &mut Ui, name: &str, v: (f64, bool), n: &Num, default: f64) -> Option<f64> {
    let mut row = Row::new(ui, name);
    let new = row.slider(v, n);
    let reset = row.name.on_hover_text("Double click to reset").double_clicked();
    if reset { Some(default) } else { new }.filter(|x| *x != v.0 || v.1)
}

/// length of the fades at both ends, in seconds
pub fn fades(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let fps = sel.p.fps;
    let longest = fps.secs(sel.clips().map(|c| c.len).max().unwrap_or(1));
    let n = Num { min: 0.0, max: longest, slide: (0.0, longest.min(5.0)), log: false, step: 0.02, decimals: 2, unit: " s" };
    let frames = |s: f64| (s * fps.f64()).round() as i64;
    if let Some(s) = plain(ui, "Fade in", seconds(sel.same(|c| c.fade_in), fps), &n, 0.0) {
        sel.change(ed, |c| c.fade_in = frames(s).min(c.len));
    }
    if let Some(s) = plain(ui, "Fade out", seconds(sel.same(|c| c.fade_out), fps), &n, 0.0) {
        sel.change(ed, |c| c.fade_out = frames(s).min(c.len));
    }
}

pub fn seconds((frames, mixed): (i64, bool), fps: Fps) -> (f64, bool) {
    (fps.secs(frames), mixed)
}

fn num(p: Param) -> Num {
    let i = p.info();
    let show = i.show as f64;
    let (min, max) = (i.min as f64 * show, i.max as f64 * show);
    let slide = match p {
        Param::Scale => (10.0, 1000.0),
        Param::Rotation => (-180.0, 180.0),
        Param::Volume => (0.0, 200.0),
        _ => (min, max),
    };
    Num { min, max, slide, log: p == Param::Scale, step: 0.5, decimals: 1, unit: i.unit }
}

/// playhead counted from the start of the clip, its closest frame when the playhead is somewhere else
pub fn inside(c: &Clip, head: i64) -> i64 {
    (head - c.start).clamp(0, c.len - 1)
}

/// Everything one keyframed number needs: slider, number field and keyframe buttons.
/// Two of them that belong together share a line, without a slider.
pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel, name: &str, params: &[Param]) {
    let head = ed.head();
    let mut row = Row::new(ui, name);
    let value = |p: Param| {
        let (v, mixed) = sel.same(|c| c.get(p, inside(c, head) as f64));
        // f32 noise like 56.000004 has no place in a number field
        ((v as f64 * p.info().show as f64 * 1e3).round() / 1e3, mixed)
    };
    let mut new = None;
    if let [p] = *params {
        new = row.slider(value(p), &num(p)).map(|v| (p, v));
    } else {
        let area = row.wide();
        let w = (area.width() + GAP) / params.len() as f32;
        for (i, &p) in params.iter().enumerate() {
            let rect = Rect::from_min_size(area.min + vec2(w * i as f32, 0.0), vec2(w - GAP, area.height()));
            let axis = p.info().name.rsplit(' ').next().unwrap_or("");
            new = row.number(rect, &format!("{axis} "), value(p), &num(p)).map(|v| (p, v)).or(new);
        }
    }
    if let Some((p, v)) = new {
        let v = (v / p.info().show as f64) as f32;
        sel.change(ed, |c| {
            let t = inside(c, head);
            c.anim(p).set(t, v);
        });
    }
    if row.name.clone().on_hover_text("Double click to reset").double_clicked()
        && sel.clips().any(|c| params.iter().any(|p| c.params.contains_key(p)))
    {
        sel.change(ed, |c| c.params.retain(|p, _| !params.contains(p)));
    }
    keys(ed, &mut row, sel, params, head);
}

/// jump to the key before, add or remove one here, jump to the next, shape of the way out of this one
fn keys(ed: &mut Editor, row: &mut Row, sel: &Sel, params: &[Param], head: i64) {
    let anims = |c: &Clip| -> Vec<Anim> { params.iter().filter_map(|p| c.params.get(p)).cloned().collect() };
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

    let w = row.keys.width() / 4.0;
    let cell = |i: f32| Rect::from_min_size(row.keys.min + vec2(i * w, 0.0), vec2(w, row.keys.height()));
    let cells = [cell(0.0), cell(1.0), cell(2.0), cell(3.0)];
    let arrow = |dir: f32| {
        move |paint: &Painter, r: Rect, color| {
            let c = r.center();
            paint.line(vec![c + vec2(-2.0 * dir, -4.0), c + vec2(2.0 * dir, 0.0), c + vec2(-2.0 * dir, 4.0)], Stroke::new(1.3, color));
        }
    };
    if let Some(&t) = frames.iter().filter(|t| **t < head).max()
        && row.icon(cells[0], "Previous key", arrow(-1.0)).clicked()
    {
        ed.seek(t);
    }
    if let Some(&t) = frames.iter().filter(|t| **t > head).min()
        && row.icon(cells[2], "Next key", arrow(1.0)).clicked()
    {
        ed.seek(t);
    }

    let hint = if here == 0 {
        "Move the playhead onto the clip to add a key"
    } else if on {
        "Remove this key"
    } else {
        "Add a key at the playhead"
    };
    let animated = !frames.is_empty();
    let diamond = row.icon(cells[1], hint, |paint, r, color| {
        let c = r.center();
        let points = [vec2(0.0, -5.0), vec2(5.0, 0.0), vec2(0.0, 5.0), vec2(-5.0, 0.0)].map(|d| c + d).to_vec();
        let color = if on || animated { theme::KEY } else { color };
        let fill = if on { theme::KEY } else { Color32::TRANSPARENT };
        let color = if here == 0 && !animated { theme::LINE } else { color };
        paint.add(Shape::convex_polygon(points, fill, Stroke::new(1.2, color)));
    });
    let under = |c: &Clip| (c.start..c.end()).contains(&head);
    if diamond.clicked() && here > 0 {
        sel.change(ed, |c| {
            if !under(c) {
                return;
            }
            let t = head - c.start;
            for &p in params {
                let v = c.get(p, t as f64);
                if on { unkey(c.anim(p), t) } else { c.anim(p).key(t, v) }
            }
        });
    }

    let Some(ease) = ease.filter(|_| on) else { return };
    let r = row.icon(cells[3], "How it moves to the next key", |paint, r, color| curve(paint, r, ease, color));
    let mut pick = None;
    Popup::menu(&r).show(|ui| {
        for (e, name) in EASES {
            if ease_line(ui, e, name, e == ease) {
                pick = Some(e);
            }
        }
        ui.menu_button("More curves", |ui| {
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for e in Ease::all().into_iter().filter(|e| EASES.iter().all(|x| x.0 != *e)) {
                    if ease_line(ui, e, &e.name(), e == ease) {
                        pick = Some(e);
                    }
                }
            });
        });
    });
    if let Some(e) = pick {
        sel.change(ed, |c| {
            let t = head - c.start;
            let anims = c.params.iter_mut().filter(|(p, _)| params.contains(p));
            anims.flat_map(|(_, a)| &mut a.keys).filter(|k| k.t == t).for_each(|k| k.ease = e);
        });
    }
}

/// the ones needed every day, in plain words
const EASES: [(Ease, &str); 5] =
    [(Ease::Linear, "Straight"), (Ease::Hold, "Hold"), (Ease::In, "Slow start"), (Ease::Out, "Slow end"), (Ease::InOut, "Smooth")];

fn ease_line(ui: &mut Ui, e: Ease, name: &str, on: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(130.0, 22.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    if r.hovered() || on {
        ui.painter().rect_filled(rect, 3.0, if r.hovered() { theme::LINE } else { theme::RAISED });
    }
    curve(ui.painter(), Rect::from_min_size(rect.min + vec2(4.0, 0.0), vec2(14.0, 22.0)), e, theme::KEY);
    ui.painter().text(rect.left_center() + vec2(26.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(12.0), theme::TEXT);
    if r.clicked() {
        ui.close();
    }
    r.clicked()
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
