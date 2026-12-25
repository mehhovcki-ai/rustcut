use super::{Line, ROW, RULER, View, What, keys_of, ops, text};
use crate::model::*;
use crate::render::bake;
use crate::ui::widgets::{elide, icons, math};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align2, Color32, DragValue, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

/// a small painted button
fn icon(ui: &Ui, rect: Rect, name: &str, on: bool, tip: &str, paint: impl FnOnce(&egui::Painter, Color32)) -> bool {
    let r = ui.interact(rect, ui.scope_id().with(name), if on { Sense::click() } else { Sense::hover() });
    let c = match () {
        _ if !on => theme::ON,
        _ if r.hovered() => theme::TEXT,
        _ => theme::DIM,
    };
    paint(ui.painter(), c);
    r.on_hover_text(tip).clicked()
}

impl View {
    pub(super) fn list(&mut self, ed: &mut Editor, ui: &mut Ui, area: Rect, lines: &[Line]) {
        let head = ed.head();
        let (top, rows) = area.split_top_bottom_at_y(area.top() + RULER);
        let fps = ed.p.fps.f64().round().max(1.0) as i64;
        if let Some(l) = lines.first() {
            let now = ops::time_name(head - l.start, fps);
            text(ui, top, top.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, now, theme::TEXT);
        }

        if ui.rect_contains_pointer(area) {
            self.top -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        let first = (self.top / ROW) as usize;
        let count = (rows.height() / ROW) as usize + 2;
        let clip = rows.intersect(ui.clip_rect());
        for (i, line) in lines.iter().enumerate().skip(first).take(count) {
            let row = Rect::from_min_size(pos2(rows.left(), rows.top() + i as f32 * ROW - self.top), vec2(rows.width(), ROW));
            // named after the value, so a text field survives scrolling
            let id = format!("{} {:?}", line.clip, line.what);
            let mut ui = ui.new_child(UiBuilder::new().id_salt(id).max_rect(row));
            ui.set_clip_rect(clip);
            match &line.what {
                What::Clip(name) => {
                    ui.painter().rect_filled(row, 0.0, theme::RAISED);
                    elide(ui.painter(), row.left_center() + vec2(8.0, 0.0), row.width() - 14.0, name, theme::BODY, theme::DIM);
                }
                What::More(n) => {
                    let r = ui.interact(row, ui.scope_id(), Sense::click());
                    let name = if *n > 0 { format!("Show {n} more") } else { "Show only values with keys".into() };
                    let c = if r.hovered() { theme::TEXT } else { theme::DIM };
                    text(&ui, row, row.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, name, c);
                    if r.clicked() {
                        self.all = *n > 0;
                    }
                }
                What::Motion => {
                    let tip = "This clip has a ready-made animation. Click to turn it into keyframes you can change here.";
                    let r = ui.interact(row, ui.scope_id(), Sense::click()).on_hover_text(tip);
                    let c = if r.hovered() { theme::TEXT } else { theme::DIM };
                    text(&ui, row, row.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, "Turn its animation into keyframes", c);
                    if r.clicked() {
                        to_keys(ed, line.clip);
                    }
                }
                What::Value(param) => self.value(ed, &mut ui, row, line, *param, head),
            }
        }
        let full = lines.len() as f32 * ROW;
        if full > rows.height() {
            let part = |y: f32| rows.top() + y / full * rows.height();
            let bar = Rect::from_x_y_ranges(rows.right() - 3.0..=rows.right() - 1.0, part(self.top)..=part(self.top + rows.height()));
            ui.painter().rect_filled(bar, 1.0, theme::ON);
        }
    }

    fn value(&mut self, ed: &mut Editor, ui: &mut Ui, row: Rect, line: &Line, param: Param, head: i64) {
        let p = ed.p.clone();
        let Some(c) = p.clip(line.clip) else { return };
        let none = Anim { v: param.info().default, ..Default::default() };
        let a = c.params.get(&param).unwrap_or(&none);
        let (info, keyed, t) = (param.info(), !a.keys.is_empty(), (head - c.start).clamp(0, c.len - 1));
        if line.locked {
            ui.disable();
        }
        ui.painter().hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, theme::RAISED));
        let mid = row.center().y;
        let cell = |x: f32, w: f32| Rect::from_min_size(pos2(x, row.top()), vec2(w, ROW));

        // the stopwatch
        let tip = if keyed { "Stop animating, removes all keys" } else { "Animate this value, starts with a key at the playhead" };
        let watch = icon(ui, cell(row.left() + 4.0, 20.0), "watch", !line.locked, tip, |paint, c| {
            let c = if keyed { theme::KEY } else { c };
            icons::paint(paint, pos2(row.left() + 14.0, mid), icons::TIMER, icons::SIZE, c, keyed);
        });
        if watch && let Some(c) = ops::open(ed.edit(), line.clip) {
            let a = c.anim(param);
            if keyed {
                (a.v, a.keys) = (a.at(t as f64), vec![]);
            } else {
                ops::add(a, t, a.v);
                // the rest of the list must not vanish under the mouse
                self.all = true;
            }
        }
        let mut left = row.left() + 28.0;
        let mut right = row.right() - 6.0;

        // previous key, key here, next key
        if row.width() >= 190.0 {
            right -= 48.0;
            let on = a.keys.iter().any(|k| k.t == t) && head - c.start == t;
            let to = [a.keys.iter().rev().find(|k| k.t + c.start < head), a.keys.iter().find(|k| k.t + c.start > head)];
            if keyed {
                for (i, name, tip, sign) in [(0, "prev", "Previous key", icons::CARET_LEFT), (1, "next", "Next key", icons::CARET_RIGHT)] {
                    let x = right + i as f32 * 32.0;
                    let go = icon(ui, cell(x, 16.0), name, to[i].is_some(), tip, |paint, c| {
                        icons::paint(paint, pos2(x + 8.0, mid), sign, 14.0, c, false);
                    });
                    if let (true, Some(k)) = (go, to[i]) {
                        ed.seek(k.t + c.start);
                    }
                }
                let tip = if on { "Remove the key at the playhead" } else { "Add a key at the playhead" };
                let key = icon(ui, cell(right + 16.0, 16.0), "key", !line.locked, tip, |paint, c| {
                    icons::paint(paint, pos2(right + 24.0, mid), icons::DIAMOND, 14.0, if on { theme::KEY } else { c }, on);
                });
                if key && let Some(c) = ops::open(ed.edit(), line.clip) {
                    let a = c.anim(param);
                    if on { ops::replace(a, &[t].into(), &[]) } else { ops::add(a, t, a.at(t as f64)) }
                }
            }
            right -= 4.0;
        }

        // the number at the playhead
        let width = if row.width() >= 190.0 { 62.0 } else { 52.0 };
        let mut v = a.at(t as f64) * info.show;
        let old = v;
        let speed = if ui.input(|i| i.modifiers.command) { 5.0 } else { 0.5 };
        ui.spacing_mut().button_padding = vec2(4.0, 0.0);
        let number = DragValue::new(&mut v)
            .range(info.min * info.show..=info.max * info.show)
            .clamp_existing_to_range(false)
            .max_decimals(1)
            .speed(speed)
            .custom_parser(math)
            .suffix(info.unit);
        ui.put(Rect::from_x_y_ranges(right - width..=right, row.top() + 1.0..=row.bottom() - 2.0), number);
        if v != old
            && let Some(c) = ops::open(ed.edit(), line.clip)
        {
            let a = c.anim(param);
            if keyed { ops::add(a, t, v / info.show) } else { a.v = v / info.show }
        }
        right -= width + 4.0;

        if self.curves && keyed {
            let shown = !self.hidden.contains(&param);
            let tip = if shown { "Hide this curve" } else { "Show this curve" };
            let dot = icon(ui, cell(left - 3.0, 14.0), "curve", true, tip, |paint, _| {
                let r = Rect::from_center_size(pos2(left + 4.0, mid), vec2(8.0, 8.0));
                if shown {
                    paint.rect_filled(r, 1.0, theme::curve(param));
                } else {
                    paint.rect_stroke(r, 1.0, Stroke::new(1.0, theme::DIM), egui::StrokeKind::Inside);
                }
            });
            if dot && !self.hidden.remove(&param) {
                self.hidden.insert(param);
            }
            left += 14.0;
        }

        let name = Rect::from_x_y_ranges(left..=right.max(left), row.y_range());
        let r = ui.interact(name, ui.scope_id().with("name"), Sense::click());
        let c = if keyed || r.hovered() { theme::TEXT } else { theme::DIM };
        // "Pos X" says more than "Posi..."
        let short = info.name.split_once(' ').filter(|_| name.width() < 60.0).map(|(a, b)| format!("{} {b}", &a[..3]));
        elide(ui.painter(), name.left_center(), name.width(), short.as_deref().unwrap_or(info.name), theme::BODY, c);
        if r.clicked() && keyed {
            if !ui.input(|i| i.modifiers.command) {
                self.sel.clear();
            }
            self.sel.extend(keys_of(&ed.p, (line.clip, param)));
        }
        if r.secondary_clicked() {
            self.target = Some((line.clip, param));
        }
        let r = r.on_hover_text(if keyed { format!("{}: click to select all its keys", info.name) } else { info.name.into() });
        r.context_menu(|ui| self.menu(ed, ui));
    }
}

/// write the ready-made animations of a clip as keyframes
fn to_keys(ed: &mut Editor, id: Id) {
    let mut left = false;
    // loop, in, out
    for slot in 0..3 {
        let p = ed.p.clone();
        let Some(c) = p.clip(id) else { return };
        if [c.anim_loop, c.anim_in, c.anim_out][slot].is_none() {
            continue;
        }
        let natural = ed.renderer.natural(&p, c);
        match (bake(&p, c, slot, natural), ops::open(ed.edit(), id)) {
            (Some(new), Some(c)) => *c = new,
            _ => left = true,
        }
    }
    if left {
        ed.complain("this animation does more than keyframes can, such as a mask, blur or perspective");
    }
}
