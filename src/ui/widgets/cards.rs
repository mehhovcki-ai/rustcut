use super::{chip, elide, fitting, icons};
use crate::ui::theme;
use eframe::egui::{self, Id, Painter, PointerButton, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// `count` things next to each other, as many per line as fit. Only those on screen are asked for.
pub fn grid(ui: &mut Ui, count: usize, narrowest: f32, height: impl Fn(f32) -> f32, item: &mut dyn FnMut(&mut Ui, usize, Rect)) {
    const GAP: f32 = 8.0;
    let wide = ui.available_width() - 4.0;
    let columns = ((wide + GAP) / (narrowest + GAP)).floor().max(1.0) as usize;
    let w = ((wide + GAP) / columns as f32 - GAP).floor();
    let h = height(w);
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, h, count.div_ceil(columns), |ui, rows| {
        for row in rows {
            let (line, _) = ui.allocate_exact_size(vec2(wide, h), Sense::hover());
            for i in row * columns..((row + 1) * columns).min(count) {
                let left = line.min + vec2((w + GAP) * (i - row * columns) as f32, 0.0);
                let rect = Rect::from_min_size(left, vec2(w, h));
                // In a place of its own: whatever a card takes up in there does not make the line higher. The list would have
                // another length then whenever one looks, and jump at its end.
                item(&mut ui.new_child(egui::UiBuilder::new().max_rect(rect)), i, rect);
            }
        }
    });
}

/// A thing of the library with its picture and name.
pub struct Card {
    pub r: Response,
    pub pic: Rect,
    pub over: bool,
}

pub const CARD_NAME: f32 = 22.0;

impl Card {
    pub fn new(ui: &Ui, rect: Rect, name: &str) -> Card {
        let r = ui.interact(rect, ui.scope_id().with(name), Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let pic = rect.with_max_y(rect.bottom() - CARD_NAME);
        elide(
            ui.painter(),
            pos2(pic.left(), pic.bottom() + 10.0),
            rect.width(),
            name,
            fitting(ui.painter(), name, rect.width()),
            theme::TEXT,
        );
        ui.painter().rect_filled(pic, theme::ROUND, theme::BACK);
        Card { over: r.contains_pointer(), r, pic }
    }
    /// Goes on top of the picture, true when the thing should be added. `one`: with one click, see `Settings::one_click`.
    pub fn plus(&self, ui: &Ui, one: bool, hint: &str) -> bool {
        if self.over {
            ring(ui.painter(), self.pic, false);
        }
        let add = adds(ui, &self.r, one, self.pic);
        if !self.over {
            return add;
        }
        let corner = Rect::from_min_size(self.pic.max - vec2(26.0, 26.0), vec2(22.0, 22.0));
        add | first(&chip(ui, ui.painter(), corner, self.r.id.with("add"), icons::PLUS).on_hover_text(t!(hint)))
    }
    /// carry the thing along with the mouse
    pub fn drag<T: Send + Sync + 'static>(&self, ui: &Ui, what: T, name: &str, draw: impl FnOnce(&Painter, Rect)) {
        self.r.dnd_set_drag_payload(what);
        if self.r.dragged()
            && let Some(at) = ui.ctx().pointer_latest_pos()
        {
            ghost(ui.ctx(), at, name, draw);
        }
    }
}

/// The same rule for everything in the library: does this click add it? If not it is the one that is selected, with a line
/// around `pic`.
pub fn adds(ui: &Ui, r: &Response, one: bool, pic: Rect) -> bool {
    let id = Id::unique("selected card");
    if one {
        return first(r);
    }
    if r.clicked() {
        ui.data_mut(|d| d.insert_temp(id, r.id));
    }
    if ui.data(|d| d.get_temp(id)) == Some(r.id) {
        for line in [theme::edge(2.0), Stroke::new(2.0, theme::accent())] {
            ui.painter().rect_stroke(pic, theme::ROUND, line, StrokeKind::Inside);
        }
    }
    // a key can not click twice
    r.double_clicked() || r.clicked() && !r.clicked_by(PointerButton::Primary)
}

/// Of a double click only the first one counts, or everybody who is used to those gets two of everything.
fn first(r: &Response) -> bool {
    r.clicked() && !r.double_clicked() && !r.triple_clicked()
}

/// around a picture or tile: a thin line under the mouse, a strong one for the chosen one
pub fn ring(paint: &Painter, rect: Rect, chosen: bool) {
    let line = if chosen { Stroke::new(2.0, theme::TEXT) } else { Stroke::new(1.0, theme::DIM) };
    paint.rect_stroke(rect, theme::ROUND, line, StrokeKind::Inside);
}

/// a small copy of what is being dragged, next to the mouse
pub fn ghost(ctx: &egui::Context, at: Pos2, name: &str, draw: impl FnOnce(&Painter, Rect)) {
    let paint = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("dragged thing")));
    let rect = Rect::from_min_size(at + vec2(12.0, 10.0), vec2(96.0, 72.0));
    paint.rect_filled(rect.expand(3.0), theme::ROUND, theme::RAISED);
    let pic = Rect::from_min_size(rect.min, vec2(96.0, 54.0));
    draw(&paint.with_clip_rect(pic), pic);
    elide(&paint, pos2(rect.left() + 2.0, rect.bottom() - 8.0), 92.0, name, theme::SMALL, theme::TEXT);
}

#[test]
fn the_end_of_a_list_stands_still() {
    // whether it jumps depends on how high the panel is
    let mut wrong = vec![];
    for high in (200..460).step_by(13) {
        let (still, gap, end) = scrolled_to_the_end(high as f32);
        if !still || gap > 10.0 || end > high as f32 {
            wrong.push((high, still, gap, end));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
#[cfg(test)]
fn scrolled_to_the_end(high: f32) -> (bool, f32, f32) {
    let ctx = egui::Context::default();
    let mut ends = vec![];
    for n in 0..300 {
        // a wheel that is turned on and on, also long after the end
        let wheel = egui::Event::MouseWheel {
            source: egui::MouseWheelSource::Wheel,
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -(5.0 + (n % 7) as f32 * 3.0)),
            phase: egui::TouchPhase::Move,
            modifiers: Default::default(),
        };
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, high))),
            time: Some(n as f64 / 60.0),
            events: vec![egui::Event::PointerMoved(pos2(100.0, 100.0)), wheel],
            ..Default::default()
        };
        let mut seen = vec![];
        let mut out = ctx.run_ui(input, |ui| {
            seen.clear();
            grid(ui, 30, 104.0, |w| w, &mut |ui, i, rect| {
                // cards put scopes into their ui
                ui.push_id(i, |ui| ui.interact(rect, ui.scope_id().with("card"), Sense::click()));
                seen.push((i, rect));
            });
        });
        out.textures_delta.clear();
        let line = seen.iter().find(|s| s.0 == seen[0].0 + 3).map_or(0.0, |s| s.1.top() - seen[0].1.top());
        ends.push((seen.last().unwrap().0, seen.last().unwrap().1.bottom(), line - seen[0].1.height()));
    }
    let (last, gaps) = (ends[299], ends.iter().map(|e| e.2).fold(0.0, f32::max));
    let still = ends[200..].iter().all(|e| (e.1 - last.1).abs() < 0.01);
    (still && last.0 == 29, gaps, last.1)
}

#[test]
fn one_click_or_two_add_a_card_once() {
    use egui::{Event, Key, Modifiers, pos2};
    // on the picture, on its plus, dragged away, and with the keyboard: how often it was added, in all and after each press
    let run = |one: bool, at: Pos2, clicks: usize, wait: f64, to: Option<Pos2>, key: bool| {
        let ctx = egui::Context::default();
        let (mut time, mut added) = (0.0, 0);
        let mut frame = |events: Vec<Event>, after: f64| {
            time += after;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 400.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let card = Card::new(ui, Rect::from_min_size(pos2(10.0, 10.0), vec2(120.0, 90.0)), "A card");
                if key {
                    card.r.request_focus();
                }
                added += card.plus(ui, one, "Add") as usize;
                card.drag(ui, 1_u8, "A card", |_, _| {});
            });
            out.textures_delta.clear();
        };
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(vec![Event::PointerMoved(at)], 1.0);
        frame(vec![], 0.05);
        for i in 0..clicks {
            frame(vec![button(at, true)], if i == 0 { 0.05 } else { wait });
            if let Some(to) = to {
                (1..=5).for_each(|n| frame(vec![Event::PointerMoved(at + (to - at) * (n as f32 / 5.0))], 0.02));
            }
            frame(vec![button(to.unwrap_or(at), false)], 0.03);
        }
        if key {
            let key = |pressed| Event::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
            frame(vec![key(true)], 0.05);
            frame(vec![key(false)], 0.05);
        }
        frame(vec![], 1.0);
        added
    };
    let (pic, plus) = (pos2(40.0, 30.0), pos2(116.0, 62.0));
    for (one, single) in [(true, 1), (false, 0)] {
        assert_eq!(run(one, pic, 1, 0.0, None, false), single, "a click, {one}");
        assert_eq!(run(one, pic, 2, 0.08, None, false), 1, "a double click, {one}");
        assert_eq!(run(one, pic, 3, 0.08, None, false), 1, "three quick ones, {one}");
        assert_eq!(run(one, pic, 3, 0.6, None, false), 3 * single, "three slow ones, {one}");
        assert_eq!(run(one, plus, 1, 0.0, None, false), 1, "the plus, {one}");
        assert_eq!(run(one, plus, 2, 0.08, None, false), 1, "the plus twice, {one}");
        assert_eq!(run(one, pic, 1, 0.0, Some(pos2(300.0, 300.0)), false), 0, "dragged away, {one}");
        assert_eq!(run(one, pic, 1, 0.0, Some(pos2(90.0, 70.0)), false), 0, "dragged and let go over itself, {one}");
        assert_eq!(run(one, pic, 0, 0.0, None, true), 1, "Enter, {one}");
    }
}
