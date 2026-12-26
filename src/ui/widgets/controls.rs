use super::{fitting, icons};
use crate::ui::{Action, Editor, keys, theme};
use eframe::egui::text::LayoutJob;
use eframe::egui::{
    self, Align, Align2, Button, Color32, ComboBox, Context, FontId, Id, Layout, Painter, Pos2, Rect, Response, RichText, Role, Sense,
    Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

/// Paints what is under a control in the state it is in, and gives the colour for what goes on top.
/// `rest` is the ground while nobody touches it.
pub fn under(paint: &Painter, rect: Rect, r: &Response, on: bool, rest: Color32) -> Color32 {
    let fill = match () {
        _ if on || r.is_pointer_button_down_on() => theme::ON,
        _ if r.hovered() => theme::HOVER,
        _ => rest,
    };
    paint.rect_filled(rect, theme::ROUND, fill);
    if r.has_focus() {
        paint.rect_stroke(rect, theme::ROUND, Stroke::new(1.0, theme::DIM), StrokeKind::Inside);
    }
    if fill == rest && !on { theme::DIM } else { theme::TEXT }
}

/// A flat button with an icon at a place of its own. `on` is None for buttons that do something at once.
pub fn icon_at(ui: &Ui, rect: Rect, id: Id, icon: &str, on: Option<bool>, name: &str) -> Response {
    let (name, r) = (t!(name), ui.interact(rect, id, Sense::click()));
    r.widget_info(|| match on {
        Some(on) => WidgetInfo::selected(Role::Button, ui.is_enabled(), on, name),
        None => WidgetInfo::labeled(Role::Button, ui.is_enabled(), name),
    });
    let on = on == Some(true);
    let color = under(ui.painter(), rect, &r, on, Color32::TRANSPARENT);
    icons::paint(ui.painter(), rect.center(), icon, icons::SIZE, color, on);
    r
}

/// play or pause, the largest sign there is
pub fn play_at(ui: &Ui, rect: Rect, id: Id, icon: &str, name: &str) -> Response {
    let r = ui.interact(rect, id, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), t!(name)));
    under(ui.painter(), rect, &r, false, Color32::TRANSPARENT);
    icons::paint(ui.painter(), rect.center(), icon, 22.0, theme::TEXT, true);
    r
}

/// the same in the flow of a toolbar
pub fn icon_button(ui: &mut Ui, icon: &str, on: Option<bool>, name: &str) -> Response {
    let (id, rect) = ui.allocate_space(vec2(30.0, theme::BAR));
    icon_at(ui, rect, id, icon, on, name)
}

/// a button that stays pressed, with a sign and a word
pub fn toggle(ui: &Ui, rect: Rect, sign: &str, word: &str, on: bool) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(word), Sense::click());
    let word = t!(word);
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, word));
    under(ui.painter(), rect, &r, on, theme::RAISED);
    let text = ui.painter().layout_no_wrap(word.into(), fitting(ui.painter(), word, rect.width() - 28.0), theme::TEXT);
    let from = rect.center().x - (text.size().x + 22.0) / 2.0;
    icons::paint(ui.painter(), pos2(from + 8.0, rect.center().y), sign, icons::SIZE, theme::TEXT, on);
    ui.painter().galley(pos2(from + 22.0, rect.center().y - text.size().y / 2.0), text, theme::TEXT);
    r
}

/// How wide a `toggle` has to be for its word, `least` is enough for the English one.
pub fn toggle_room(ui: &Ui, word: &str, least: f32) -> f32 {
    (ui.painter().layout_no_wrap(t!(word).into(), theme::BODY, theme::TEXT).size().x + 36.0).max(least)
}

/// a button on top of a picture, with an icon or a word
pub fn chip(ui: &Ui, paint: &Painter, rect: Rect, id: Id, what: &str) -> Response {
    let r = ui.interact(rect, id, Sense::click());
    let icon = icons::is(what);
    let what = t!(what);
    r.widget_info(|| {
        WidgetInfo::labeled(
            Role::Button,
            true,
            match what {
                icons::X => t!("Remove"),
                icons::PENCIL_SIMPLE => t!("Draw"),
                _ if icon => t!("Add"),
                _ => what,
            },
        )
    });
    under(paint, rect, &r, false, theme::RAISED);
    if icon {
        icons::paint(paint, rect.center(), what, icons::SIZE, theme::TEXT, false);
    } else {
        paint.text(rect.center(), Align2::CENTER_CENTER, what, theme::SMALL, theme::TEXT);
    }
    r
}

/// Buttons in one row where some are on, like the shape of a video or left, middle and right.
/// Each is a word or an icon, what the mouse says about it, and whether it is on.
pub fn choice(ui: &Ui, rect: Rect, items: &[(&str, &str, bool)]) -> Option<usize> {
    let even = rect.width() / items.len() as f32;
    let long = |s: &str, font: FontId| {
        if icons::is(s) { even } else { ui.painter().layout_no_wrap(t!(s).into(), font, theme::TEXT).size().x + 10.0 }
    };
    let mut font = theme::BODY;
    let mut wide: Vec<f32> = items.iter().map(|i| long(i.0, font.clone())).collect();
    if wide.iter().sum::<f32>() > rect.width() {
        font = theme::SMALL;
        wide = items.iter().map(|i| long(i.0, font.clone())).collect();
    }
    // all alike as long as the words fit, else the long ones get more
    let sum: f32 = wide.iter().sum();
    let fits = wide.iter().all(|w| *w <= even);
    wide.iter_mut().for_each(|w| *w = if fits { even } else { *w / sum * rect.width() });
    let mut left = rect.left();
    let mut hit = None;
    ui.painter().rect_filled(rect, theme::ROUND, theme::BACK);
    for (i, &(sign, hint, on)) in items.iter().enumerate() {
        let icon = icons::is(sign);
        let name = if icon { hint } else { sign };
        let cell = Rect::from_min_size(pos2(left, rect.top()), vec2(wide[i], rect.height()));
        left = cell.right();
        let r = ui.interact(cell, ui.scope_id().with(name), Sense::click());
        let (name, hint) = (t!(name), t!(hint));
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
        // only what is on has a ground, or the one under the mouse would look chosen too
        if on || r.is_pointer_button_down_on() {
            ui.painter().rect_filled(cell.shrink2(vec2(0.5, 0.0)), theme::ROUND, theme::ON);
        }
        let color = if on || r.hovered() || r.has_focus() { theme::TEXT } else { theme::DIM };
        if icon {
            icons::paint(ui.painter(), cell.center(), sign, icons::SIZE, color, on);
        } else {
            ui.painter().with_clip_rect(cell).text(cell.center(), Align2::CENTER_CENTER, name, font.clone(), color);
        }
        let r = if hint.is_empty() { r } else { r.on_hover_text(hint) };
        if r.clicked() {
            hit = Some(i);
        }
    }
    hit
}

/// One tab. The open one has a line under it and a filled icon, no colour.
pub fn tab(paint: &Painter, rect: Rect, r: &Response, name: &str, icon: Option<&str>, on: bool) {
    let color = if on || r.hovered() || r.has_focus() { theme::TEXT } else { theme::DIM };
    let mut middle = rect.center();
    if let Some(icon) = icon {
        icons::paint(paint, middle - vec2(0.0, 9.0), icon, 18.0, color, on);
        middle.y += 11.0;
    }
    let font = if icon.is_some() { theme::SMALL } else { theme::BODY };
    let text = paint.text(middle, Align2::CENTER_CENTER, name, font, color);
    if on {
        paint.hline(text.x_range(), rect.bottom() - 1.0, Stroke::new(2.0, theme::TEXT));
    }
}

/// How many go into the first of two rows, None when they do not fit into two.
fn two_rows(words: &[f32], wide: f32) -> Option<usize> {
    let fits = |w: &[f32]| w.iter().map(|w| w + ROOM).sum::<f32>() <= wide;
    // as even as it goes
    let half = words.len().div_ceil(2);
    [half, half + 1, half - 1].into_iter().find(|n| fits(&words[..*n]) && fits(&words[*n..]))
}
/// the least room between two words
const ROOM: f32 = 10.0;

/// Only words, in two rows as high as one with signs: nobody knows a sign without its name.
fn tabs_in_rows(ui: &mut Ui, tabs: &[(&str, Option<&str>)], words: &[f32], first: usize, open: usize) -> Option<usize> {
    let mut hit = None;
    for part in [0..first, first..tabs.len()] {
        let row = ui.allocate_exact_size(vec2(ui.available_width(), 23.0), Sense::hover()).0;
        ui.advance_cursor_after_rect(row.with_max_y(row.bottom() - ui.spacing().item_spacing.y));
        let free = row.width() - words[part.clone()].iter().sum::<f32>();
        let pad = (free / part.len() as f32).clamp(ROOM, 20.0);
        let mut x = row.left() - pad / 2.0;
        for i in part {
            let rect = Rect::from_min_size(pos2(x, row.top()), vec2(words[i] + pad, row.height()));
            let r = ui.interact(rect, ui.scope_id().with(("tab", tabs[i].0)), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::Tab, true, i == open, crate::lang::text_in("tab", tabs[i].0)));
            tab(ui.painter(), rect, &r, crate::lang::text_in("tab", tabs[i].0), None, i == open);
            hit = hit.or(r.clicked().then_some(i));
            x = rect.right();
        }
    }
    ui.painter().hline(ui.max_rect().x_range(), ui.min_rect().bottom(), Stroke::new(1.0, theme::LINE));
    hit
}

/// Tabs over a panel, returns the one that was clicked. A low panel does without the icons. Where the words do not fit in one
/// row they stand in two, and only a very narrow panel has signs without words.
pub fn tabs(ui: &mut Ui, tabs: &[(&str, Option<&str>)], open: usize) -> Option<usize> {
    let have = tabs.iter().all(|t| t.1.is_some());
    let wide =
        |ui: &Ui, word: &str, font| ui.painter().layout_no_wrap(crate::lang::text_in("tab", word).into(), font, theme::TEXT).size().x;
    let words: Vec<f32> = tabs.iter().map(|t| wide(ui, t.0, theme::BODY)).collect();
    // in one row they stand below their signs, in small letters
    let font = if have { theme::SMALL } else { theme::BODY };
    let least: f32 = tabs.iter().map(|t| wide(ui, t.0, font.clone()) + 4.0).sum();
    if least > ui.available_width()
        && let Some(rows) = two_rows(&words, ui.available_width())
    {
        return tabs_in_rows(ui, tabs, &words, rows, open);
    }
    let icons = have && ui.available_height() > 260.0;
    let font = if icons { theme::SMALL } else { theme::BODY };
    let area = ui.allocate_exact_size(vec2(ui.available_width(), if icons { 46.0 } else { theme::BAR }), Sense::hover()).0;
    ui.painter().hline(area.x_range(), area.bottom(), Stroke::new(1.0, theme::LINE));
    let mut widths: Vec<f32> = tabs.iter().map(|t| wide(ui, t.0, font.clone())).collect();
    let narrow = have && widths.iter().sum::<f32>() + 4.0 * tabs.len() as f32 > area.width();
    if narrow {
        widths.iter_mut().enumerate().filter(|(i, _)| *i != open).for_each(|(_, w)| *w = 20.0);
    }
    // the last one must not be cut off, then the open one has only its sign too
    let tight = narrow && widths.iter().sum::<f32>() + 4.0 * tabs.len() as f32 > area.width();
    if tight {
        widths.fill((area.width() / tabs.len() as f32 - 4.0).min(20.0));
    }
    let pad = ((area.width() - widths.iter().sum::<f32>()) / tabs.len().max(1) as f32).clamp(4.0, 20.0);
    let mut hit = None;
    // the first word stands over the left edge of what is below
    let mut x = area.left() - pad / 2.0;
    for (i, (name, icon)) in tabs.iter().enumerate() {
        let rect = Rect::from_min_size(pos2(x, area.top()), vec2(widths[i] + pad, area.height()));
        let r = ui.interact(rect, ui.scope_id().with(("tab", name)), Sense::click());
        r.widget_info(|| WidgetInfo::selected(Role::Tab, true, i == open, crate::lang::text_in("tab", name)));
        match icon {
            Some(icon) if narrow && (tight || i != open) => {
                let on = i == open;
                let color = if on || r.hovered() || r.has_focus() { theme::TEXT } else { theme::DIM };
                icons::paint(ui.painter(), rect.center(), icon, 18.0, color, on);
                if on {
                    ui.painter().hline(rect.shrink2(vec2(2.0, 0.0)).x_range(), rect.bottom() - 1.0, Stroke::new(2.0, theme::TEXT));
                }
                r.clone().on_hover_text(crate::lang::text_in("tab", name));
            }
            _ => tab(ui.painter(), rect, &r, crate::lang::text_in("tab", name), icon.filter(|_| icons), i == open),
        }
        if r.clicked() {
            hit = Some(i);
        }
        x = rect.right();
    }
    hit
}

/// Rows that are not needed every day, folded away until someone wants them.
pub fn fold(ui: &mut Ui, name: &str, id: &str, rows: impl FnOnce(&mut Ui)) {
    let (name, id) = (t!(name), Id::unique(("fold", id)));
    let mut open = ui.data(|d| d.get_temp(id).unwrap_or(false));
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), theme::BAR), Sense::hover());
    // an id of its own: signs that come and go above would shift a counted one between press and release
    let r = ui.interact(rect, id.with("head"), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, open, name));
    if r.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    let color = if r.hovered() || r.has_focus() { theme::TEXT } else { theme::DIM };
    let paint = ui.painter();
    paint.hline(rect.x_range(), rect.top(), Stroke::new(1.0, theme::LINE));
    icons::paint(paint, rect.left_center() + vec2(6.0, 0.0), if open { icons::CARET_DOWN } else { icons::CARET_RIGHT }, 12.0, color, false);
    paint.text(rect.left_center() + vec2(18.0, 0.0), Align2::LEFT_CENTER, name, theme::BODY, color);
    if open {
        ui.push_id("more", rows);
    }
}

/// a field that opens a list
pub fn dropdown<'a>(id: impl egui::AsIdSalt, width: f32, shown: impl egui::IntoAtoms<'a>) -> ComboBox<'a> {
    let caret = |ui: &Ui, r: Rect, _: &egui::style::WidgetVisuals, _: bool| {
        icons::paint(ui.painter(), r.center(), icons::CARET_DOWN, 12.0, theme::DIM, false);
    };
    ComboBox::from_id_salt(id).width(width).truncate().icon(caret).selected_text(shown)
}

/// the slider of egui with a slim handle in the colour of text
pub fn slider(ui: &mut Ui, s: egui::Slider) -> Response {
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.3 };
        v.selection.bg_fill = theme::DIM;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
            // the outline fills the handle, the ground under it is also the one of the rail
            (w.bg_fill, w.fg_stroke.width) = (theme::HOVER, 4.0);
        }
        ui.add(s)
    })
    .inner
}

/// "Split (Ctrl+B)"
pub fn tip(ed: &Editor, a: Action) -> String {
    let key = keys::pretty(keys::bound(&ed.settings.keys, a));
    if key.is_empty() { a.name().into() } else { format!("{} ({key})", a.name()) }
}

/// The lines of a long menu. On a low screen it scrolls, or nobody could reach the last ones.
pub fn long_menu(ui: &mut Ui, lines: impl FnOnce(&mut Ui)) {
    let room = ui.ctx().content_rect().height() - 60.0;
    if room > 760.0 {
        return lines(ui);
    }
    // the bar has a place of its own, or it would lie on the keys
    ui.spacing_mut().scroll.floating_allocated_width = 8.0;
    egui::ScrollArea::vertical().max_height(room).min_scrolled_height(room).show(ui, lines);
}

/// a line in a menu that does `a`, with its key
pub fn item(ed: &mut Editor, ui: &mut Ui, a: Action, on: bool) {
    let key = keys::pretty(keys::bound(&ed.settings.keys, a));
    if ui.add_enabled(on, Button::new(a.name()).shortcut_text(RichText::new(key).weak())).clicked() {
        ed.act(a);
        ui.close();
    }
}

/// the word stays in the middle of a button that is wider than it
fn wide<'a>(text: RichText) -> Button<'a> {
    Button::new((egui::Atom::grow(), text, egui::Atom::grow())).min_size(vec2(90.0, theme::BAR))
}

/// a button in a window
pub fn big(text: &str) -> Button<'_> {
    wide(RichText::new(t!(text)))
}
/// what most people want to press in a window
pub fn main(text: &str) -> Button<'_> {
    big(text).fill(theme::ON)
}
/// the only filled one
pub fn export(text: &str) -> Button<'_> {
    let text = RichText::new(t!(text)).color(theme::BACK).font(theme::strong(theme::BODY.size));
    wide(text).fill(theme::accent())
}

/// Gives Escape to the window on top, which closes when it is drawn next, or to the text field in use. True when one took it.
pub fn escape(ctx: &Context) -> bool {
    let pressed = ctx.input(|i| i.key_pressed(egui::Key::Escape) && !i.modifiers.any() && !i.pointer.any_down());
    let shown = |m: &egui::Memory| m.layer_ids().filter(|l| l.order == egui::Order::Middle && m.areas().visible_last_frame(l)).last();
    let Some(top) = ctx.memory(shown).filter(|_| pressed) else { return false };
    if egui::Popup::is_any_open(ctx) {
        return false;
    }
    if !ctx.data(|d| d.get_temp(typing())).unwrap_or(false) {
        let now = (top.id, ctx.cumulative_pass_nr());
        ctx.data_mut(|d| d.insert_temp(leaving(), now));
    }
    true
}

/// whether somebody was typing in the last picture: egui takes Escape away from a field before we are asked
fn typing() -> Id {
    Id::unique("typing beside a window")
}
/// the window that Escape closes, and in which picture
fn leaving() -> Id {
    Id::unique("window that closes")
}

/// A window with its name on the left and a cross on the right, in the middle or at a place of its own.
pub fn window(ctx: &Context, title: &str, id: &str, open: &mut bool, width: f32, at: Option<Pos2>, add: impl FnOnce(&mut Ui)) {
    let me = (Id::unique(id), ctx.cumulative_pass_nr());
    *open &= ctx.data(|d| d.get_temp(leaving())) != Some(me);
    if !*open {
        return;
    }
    let w = egui::Window::new(title).id(me.0).title_bar(false).collapsible(false).resizable(false);
    let w = match at {
        Some(at) => w.default_pos(at),
        None => w.pivot(Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()),
    };
    w.show(ctx, |ui| {
        ui.set_width(width.min(ctx.content_rect().width() - 32.0));
        ui.horizontal(|ui| {
            ui.heading(t!(title));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(-8.0); // the cross stands over the right edge, not its button
                *open = !icon_button(ui, icons::X, None, "Close").clicked();
            });
        });
        ui.add_space(4.0);
        // what is higher than the screen scrolls, the title and the cross stay
        scrolls(ui, id, room(ctx), add);
    });
    let field = ctx.text_edit_focused();
    ctx.data_mut(|d| d.insert_temp(typing(), field));
}

/// how high the inside of a window can be
pub fn room(ctx: &Context) -> f32 {
    (ctx.content_rect().height() - 110.0).max(120.0)
}

/// As high as what is in it, and it scrolls when that is more than `most`.
pub fn scrolls(ui: &mut Ui, id: &str, most: f32, add: impl FnOnce(&mut Ui)) {
    // below each other, whatever stands beside it
    ui.vertical(|ui| {
        // the bar has a place of its own, or it would lie on what stands at the right
        ui.spacing_mut().scroll.floating_allocated_width = 8.0;
        // a window begins small and would keep the list small, so this asks for all of its height
        egui::ScrollArea::vertical().id_salt(id).max_height(most).min_scrolled_height(most).show(ui, add);
    });
}

/// a question that has to be answered first
pub fn modal(ctx: &Context, id: &str, width: f32, add: impl FnOnce(&mut Ui)) -> egui::ModalResponse<()> {
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(16.0);
    egui::Modal::new(Id::unique(id)).frame(frame).show(ctx, |ui| {
        ui.set_width(width);
        add(ui)
    })
}

/// Nothing here yet: what to do, in the middle of the place to do it.
pub fn empty(ui: &Ui, area: Rect, icon: &str, text: &str, hint: &str) {
    let lay = |text: &str, font, color| {
        let mut job = LayoutJob::simple(t!(text).into(), font, color, (area.width() - 32.0).clamp(60.0, 300.0));
        job.halign = Align::Center;
        ui.painter().layout_job(job)
    };
    let (text, hint) = (lay(text, theme::BODY, theme::TEXT), lay(hint, theme::SMALL, theme::DIM));
    let high = text.size().y + hint.size().y + 4.0;
    let sign = area.height() > high + 50.0 && !icon.is_empty();
    let mut at = area.center() - vec2(0.0, (high - if sign { 36.0 } else { 0.0 }) / 2.0);
    if sign {
        icons::paint(ui.painter(), at - vec2(0.0, 24.0), icon, 24.0, theme::DIM, false);
    }
    let paint = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    paint.galley(at, text.clone(), theme::TEXT);
    at.y += text.size().y + 4.0;
    paint.galley(at, hint, theme::DIM);
}

/// around a place that takes files
pub fn drop_frame(ui: &Ui, area: Rect, over: bool) {
    let corners = [area.left_top(), area.right_top(), area.right_bottom(), area.left_bottom(), area.left_top()];
    let line = Stroke::new(1.0, if over { theme::TEXT } else { theme::ON });
    ui.painter().extend(egui::Shape::dashed_line(&corners, line, 5.0, 4.0));
}

/// a value next to the mouse while it is dragged
pub fn readout(paint: &Painter, mouse: Pos2, inside: Rect, text: String) {
    let text = paint.layout_no_wrap(text, theme::BODY, theme::TEXT);
    let size = text.size() + vec2(12.0, 6.0);
    let at = (mouse + vec2(14.0, -30.0)).min(inside.max - size).max(inside.min);
    paint.rect(Rect::from_min_size(at, size), theme::ROUND, theme::RAISED, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
    paint.galley(at + vec2(6.0, 3.0), text, theme::TEXT);
}

#[test]
fn tabs_keep_their_words() {
    // about as wide as those of the library
    let words = [36.0, 25.0, 57.0, 42.0, 36.0, 67.0, 38.0];
    assert_eq!(two_rows(&words, 248.0), Some(4));
    assert_eq!(two_rows(&words, 205.0), Some(4));
    assert_eq!(two_rows(&words, 120.0), None, "then they are signs");
}
