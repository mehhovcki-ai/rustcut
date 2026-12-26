use super::row::{self, GAP, Row, changed, color, group, line, reset, take};
use super::{Sel, space};
use crate::model::*;
use crate::ui::library::{self, pictures, styles, text_texture};
use crate::ui::speech::{HOWS, say};
use crate::ui::widgets::{choice, icon_at, icons, ring, toggle};
use crate::ui::{Editor, theme};
use eframe::egui::text::CCursorRange;
use eframe::egui::{self, Color32, Popup, PopupCloseBehavior, Rect, Sense, TextEdit, Ui, pos2, vec2};
use std::collections::BTreeSet;
use std::sync::Arc;

/// what others open it by
pub const TAB: &str = "Text";

pub fn fits(_: &Track, c: &Clip, _: Option<&Media>) -> bool {
    matches!(c.kind, Kind::Text(_))
}

/// colours that are always there, white and black first
const COLORS: [[u8; 4]; 5] = [[255; 4], [0, 0, 0, 255], [255, 222, 60, 255], [208, 48, 44, 255], [70, 150, 230, 255]];
/// how many of the last ones are remembered
const RECENT: usize = 4;

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(fits) else { return };
    let was = ed.p.clone();
    if sel.clips().all(is_emoji) {
        sticker(ed, ui, &sel);
        around(ed, ui, &sel);
        return crate::ui::library::space::keep_standing(ed, &was, &sel.ids);
    }
    ui.add_space(8.0);
    words(ed, ui, &sel);
    let sel = whole_list(ed, ui, sel);
    letters(ed, ui, &sel);
    spoken(ed, ui, &sel);
    around(ed, ui, &sel);
    crate::ui::library::space::keep_standing(ed, &was, &sel.ids);
}

/// What happens to a word while it is said. For captions, a title is not spoken.
fn spoken(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (now, mixed) = look(sel, |s| s.say);
    let captions = ed.p.tracks.iter().any(|t| t.captions && t.clips.iter().any(|c| sel.ids.contains(&c.id)));
    if !captions && now.is_none() {
        return;
    }
    if group(ui, "Spoken word", now.is_some()) {
        style(ed, sel, |s| s.say = None);
    }
    let parts = HOWS.map(|h| (crate::lang::text_in("speech", h.1), h.2, !mixed && now.map(|n| n.how) == h.0));
    let rect = line(ui, theme::ROW);
    if let Some(i) = choice(ui, rect, &parts) {
        style(ed, sel, |s| s.say = HOWS[i].0.map(say));
    }
    let Some(now) = now else { return };
    let mut row = Row::new(ui, if now.how == How::Box { t!("Box") } else { t!("Colour") });
    let dot = Rect::from_min_size(row.wide().min, vec2(24.0, theme::ROW));
    if let Some(c) = row.color(dot, now.color) {
        style(ed, sel, |s| s.say = Some(Say { color: c, ..now }));
    }
}

/// Captions look alike, so what is changed about one is changed about its whole list, until somebody says otherwise.
pub fn whole_list(ed: &Editor, ui: &mut Ui, sel: Sel) -> Sel {
    let mine = |t: &&Track| t.captions && t.clips.iter().any(|c| sel.ids.contains(&c.id));
    let names: Vec<&str> = ed.p.tracks.iter().filter(mine).map(|t| &t.name[..]).collect();
    let lists = ed.p.tracks.iter().filter(|t| t.captions && names.contains(&&t.name[..]));
    let ids: BTreeSet<Id> = lists.flat_map(|t| &t.clips).map(|c| c.id).chain(sel.ids.iter().copied()).collect();
    let more = Sel::new(&ed.p, &ids, fits);
    if more.ids.len() == sel.ids.len() {
        return sel;
    }
    let id = egui::Id::unique("captions look alike");
    let mut on = ui.data(|d| d.get_temp(id)).unwrap_or(true);
    let text = tf!("Same look for all {} captions", more.ids.len());
    if ui.checkbox(&mut on, text).on_hover_text(t!("What you change below changes the whole list, but not the words")).changed() {
        ui.data_mut(|d| d.insert_temp(id, on));
    }
    if on { more } else { sel }
}

/// What can be around the letters. Thick ones have an edge instead, and what they do not show is not offered (`Clip::style`).
fn around(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let solid = sel.clips().all(|c| c.is_solid());
    if solid {
        let slots = sel.clips().next().and_then(|c| c.body.as_ref()).map_or(vec![], |b| b.slots());
        if group(ui, "Thickness", changed(sel, &slots)) {
            reset(ed, sel, &slots);
        }
        space::body(ed, ui, sel, &["thick", "edge", "cut", "stuff", "polish", "side", "side_colour", "glow"]);
        if front(ed, sel).is_some() {
            return;
        }
    }
    const AROUND: [Param; 4] = [Param::Outline, Param::OutlineR, Param::Shadow, Param::BackR];
    let (back, _) = look(sel, |s| s.back);
    if group(ui, "Around it", back.is_some() || changed(sel, &AROUND[..3])) {
        reset(ed, sel, &AROUND);
        style(ed, sel, |s| s.back = None);
    }
    row::show(ed, ui, sel, "Outline", Param::Outline);
    if row::now(ed, sel, Param::Outline).0 > 0.0 || changed(sel, &[Param::Outline]) {
        row::show(ed, ui, sel, "", Param::OutlineR);
    }
    if !solid {
        row::show(ed, ui, sel, "Shadow", Param::Shadow);
    }
    let mut row = Row::new(ui, "Box");
    let on = back.is_some();
    let switch = row.wide().with_max_x(row.control.left() + 72.0);
    if toggle(&row.ui, switch, icons::TEXT_T, if on { t!("On") } else { t!("Off") }, on)
        .on_hover_text(t!("A box behind the words"))
        .clicked()
    {
        style(ed, sel, |s| s.back = if on { None } else { Some([0, 0, 0, 160]) });
    }
    if on {
        let dot = Rect::from_min_size(switch.right_top() + vec2(GAP, 0.0), vec2(24.0, theme::ROW));
        if let Some(c) = row.color(dot, row::colour(ed, sel, Param::BackR).0) {
            row::set_colour(ed, sel, Param::BackR, c);
        }
        let (rect, all) = (row.keys, row.name.rect.union(row.keys));
        row::keys(ed, ui, rect, all, sel, &[Param::BackR]);
    }
}

/// with which letters it is written
fn letters(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    ready(ed, ui, sel);

    let new = TextStyle::default();
    let letters = |s: &TextStyle| (s.font.clone(), s.bold, s.italic, s.align, s.wide);
    if group(ui, "Letters", look(sel, letters) != (letters(&new), false) || changed(sel, &[Param::TextSize])) {
        style(ed, sel, |s| (s.font, s.bold, s.italic, s.align, s.wide) = letters(&new));
        reset(ed, sel, &[Param::TextSize]);
    }
    font(ed, ui, sel);
    row::show(ed, ui, sel, "Size", Param::TextSize);
    let (wide, mixed) = look(sel, |s| s.wide);
    let all = row::Num {
        min: LINES_FROM as f64 * 100.0,
        max: LINES_TO as f64 * 100.0,
        slide: (5.0, 100.0),
        log: false,
        step: 0.5,
        decimals: 1,
        unit: "%",
    };
    if let Some(v) = row::plain(ui, "Line length", (wide.map_or(90.0, |w| w as f64 * 100.0), mixed), &all, 90.0) {
        style(ed, sel, |s| s.wide = Some(v as f32 / 100.0));
    }
    shape(ed, ui, sel);

    let colour = front(ed, sel).unwrap_or(Slot::Clip(Param::TextR));
    if group(ui, "Colour", changed(sel, &[colour])) {
        reset(ed, sel, &[colour]);
    }
    swatches(ed, ui, sel, colour);
}

/// The colour one sees on thick letters when it is not that of the text: gold is a colour of its own.
fn front(ed: &Editor, sel: &Sel) -> Option<Slot> {
    let slot = |key: &str| SOLID.values.iter().find(|v| v.key == key).map(|v| Slot::Effect(BODY, v, 0));
    slot("front_colour").filter(|_| sel.clips().all(|c| c.is_solid()) && slot("front").is_some_and(|s| row::now(ed, sel, s).0 >= 1.0))
}

pub fn is_emoji(c: &Clip) -> bool {
    matches!(&c.kind, Kind::Text(s) if s.font == EMOJI)
}

/// an emoji has no font and no colour to choose
fn sticker(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    group(ui, "Emoji", false);
    row::show(ed, ui, sel, "Size", Param::TextSize);
    let edge = |s: &TextStyle| s.outline > 0.0 && s.outline_color == [255; 4];
    let on = look(sel, edge) == (true, false);
    let rect = take(&mut line(ui, theme::ROW), 118.0);
    if toggle(ui, rect, icons::SMILEY, "White edge", on).on_hover_text(t!("As if it was cut out of paper")).clicked() {
        reset(ed, sel, &[Param::Outline, Param::OutlineR, Param::Shadow]);
        if !on {
            style(ed, sel, |s| (s.outline, s.outline_color, s.shadow) = (14.0, [255; 4], 10.0));
        }
    }
}

fn look<T: PartialEq>(sel: &Sel, get: impl Fn(&TextStyle) -> T) -> (T, bool) {
    sel.same(|c| match &c.kind {
        Kind::Text(s) => get(s),
        _ => unreachable!("only text clips are in here"),
    })
}
fn style(ed: &mut Editor, sel: &Sel, mut f: impl FnMut(&mut TextStyle)) {
    sel.change(ed, |c| {
        if let Kind::Text(s) = &mut c.kind {
            f(s)
        }
    });
}

fn words(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    // one word too much here and a whole film would say the same
    if sel.ids.len() > 1 && ed.p.tracks.iter().any(|t| t.captions && t.clips.iter().any(|c| sel.ids.contains(&c.id))) {
        ui.weak(t!("Their words are in the list of captions."));
        return;
    }
    let (text, mixed) = look(sel, |s| s.text.clone());
    let mut new = if mixed { String::new() } else { text };
    let id = ui.scope_id().with("words");
    let out = TextEdit::multiline(&mut new)
        .id(id)
        .desired_width(f32::INFINITY)
        .desired_rows(3)
        .hint_text(if mixed { t!("Different texts, typing replaces all") } else { t!("Text") })
        .show(ui);
    crate::ui::tutorial::spot(ui, "words", out.response.rect);
    if out.response.changed() {
        style(ed, sel, |s| s.text = new.clone());
    }
    if ed.focus_text {
        ui.memory_mut(|m| m.request_focus(id));
        let mut state = out.state;
        state.cursor.set_char_range(Some(CCursorRange::select_all(&out.galley)));
        state.store(ui.ctx(), id);
    }
}

/// Flat on the canvas or in 3D, and the looks there are for that. A click gives one to the words that are there.
fn ready(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    group(ui, "Style", false);
    let (deep, mixed) = sel.same(|c| c.space.is_some());
    let row = line(ui, theme::ROW);
    let parts = [
        (t!("Flat"), t!("On the canvas, with outline, shadow and box"), !deep && !mixed),
        ("3D", t!("Thick letters of gold, glass or neon, turned to any side"), deep && !mixed),
    ];
    if let Some(i) = choice(ui, row.with_max_x(row.left() + row.width().min(160.0)), &parts) {
        space::stand(ed, sel, i == 1);
        return;
    }
    if deep { solids(ed, ui, sel) } else { flats(ed, ui, sel) }
}

/// Small pictures, all of them in sight. `is` says which one it is now, returned are the ones under the mouse and clicked.
fn tiles(ui: &mut Ui, names: &[&str], is: Option<usize>, draw: &mut dyn FnMut(&mut Ui, usize, Rect)) -> (Option<usize>, Option<usize>) {
    let (mut over, mut hit) = (None, None);
    let wide = ui.available_width();
    let columns = ((wide + GAP) / (60.0 + GAP)).floor().max(1.0);
    let w = ((wide + GAP) / columns - GAP).floor();
    let mut rest = Rect::NOTHING;
    for (i, name) in names.iter().enumerate() {
        if i % columns as usize == 0 {
            rest = line(ui, (w * 9.0 / 16.0).round());
        }
        let rect = take(&mut rest, w);
        let r = ui.interact(rect, ui.scope_id().with(("style", name)), Sense::click());
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, is == Some(i), t!(name)));
        ui.painter().rect_filled(rect, theme::ROUND, theme::LINE);
        draw(ui, i, rect);
        if is == Some(i) || r.hovered() || r.has_focus() {
            ring(ui.painter(), rect, is == Some(i));
        }
        over = over.or(r.hovered().then_some(i));
        hit = hit.or(r.on_hover_text(t!(name)).clicked().then_some(i));
    }
    (over, hit)
}

/// The ones of the library.
fn flats(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (all, pictures) = (styles(), pictures(ed, ui));
    let bare = |s: &TextStyle| TextStyle { text: String::new(), font: String::new(), say: None, ..s.clone() };
    let (mine, mixed) = look(sel, bare);
    let is = all.iter().position(|s| !mixed && bare(&s.1) == mine);
    let names: Vec<&str> = all.iter().map(|s| s.0).collect();
    let (_, hit) = tiles(ui, &names, is, &mut |ui, i, rect| {
        let Some(t) = pictures.get(&i) else { return };
        let size = t.resolution_vec2();
        let k = (rect.width() / 250.0).min((rect.width() - 8.0) / size.x).min((rect.height() - 8.0) / size.y);
        ui.painter().image(t.id(), Rect::from_center_size(rect.center(), size * k), WHOLE, Color32::WHITE);
    });
    if let Some(i) = hit {
        // its colours count, not the keys of the ones before
        reset(ed, sel, &Param::TEXT_ROWS);
        style(ed, sel, |s| {
            *s = TextStyle { text: std::mem::take(&mut s.text), font: std::mem::take(&mut s.font), say: s.say, ..all[i].1.clone() }
        });
    }
}

/// What letters in space are made of. Only that changes, their words, place and movement stay.
fn solids(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let names: Vec<&str> = [THIN].into_iter().chain(SOLID_PRESETS.iter().map(|s| s.name)).collect();
    let (now, mixed) = sel.same(|c| if c.is_solid() { c.solid_name() } else { Some(THIN) });
    let is = names.iter().position(|n| !mixed && now == Some(n));
    let mut left = 1;
    let (over, hit) = tiles(ui, &names, is, &mut |ui, i, rect| match i.checked_sub(1) {
        None => _ = ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, t!("Abc"), theme::strong(theme::TITLE), theme::TEXT),
        Some(i) => {
            if let Some(t) = library::space::solid_picture(ed, ui, &SOLID_PRESETS[i], &mut left) {
                ui.painter().image(t.id(), rect, WHOLE, Color32::WHITE);
            }
        }
    });
    let put = |i: usize, c: &mut Clip| match i.checked_sub(1) {
        None => c.thicken(false),
        Some(i) => SOLID_PRESETS[i].put(c),
    };
    if let Some(i) = hit {
        sel.change(ed, |c| put(i, c));
    } else if let Some(i) = over {
        ed.try_on(&sel.ids, |c| put(i, c));
    }
}

/// letters in space that are a sheet
const THIN: &str = "Thin";

const WHOLE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

/// bold and italic, then where the lines stand
fn shape(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let row = Row::new(ui, " ");
    let (ui, mut rest) = (&row.ui, row.all());
    let id = ui.scope_id();
    let ((bold, _), (italic, _)) = (look(sel, |s| s.bold), look(sel, |s| s.italic));
    if icon_at(ui, take(&mut rest, 26.0), id.with("bold"), icons::TEXT_B, Some(bold), "Bold").on_hover_text(t!("Bold")).clicked() {
        style(ed, sel, |s| s.bold = !bold);
    }
    if icon_at(ui, take(&mut rest, 26.0), id.with("italic"), icons::TEXT_ITALIC, Some(italic), "Italic")
        .on_hover_text(t!("Italic"))
        .clicked()
    {
        style(ed, sel, |s| s.italic = !italic);
    }
    rest.min.x += 10.0;
    let (align, mixed) = look(sel, |s| s.align.clamp(-1, 1));
    let all = [(icons::TEXT_ALIGN_LEFT, t!("Left")), (icons::TEXT_ALIGN_CENTER, t!("Middle")), (icons::TEXT_ALIGN_RIGHT, t!("Right"))];
    for (i, (sign, name)) in all.into_iter().enumerate() {
        let to = i as i8 - 1;
        let on = Some(to == align && !mixed);
        if icon_at(ui, take(&mut rest, 26.0), id.with(name), sign, on, name).on_hover_text(name).clicked() {
            style(ed, sel, |s| s.align = to);
        }
    }
}

/// Usual colours, the last ones that were made, and a field to make one.
fn swatches(ed: &mut Editor, ui: &mut Ui, sel: &Sel, slot: Slot) {
    let (now, mixed) = row::colour(ed, sel, slot);
    let id = egui::Id::unique("recent colours");
    let mut recent: Vec<[u8; 4]> = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let all = line(ui, theme::ROW);
    let mut rest = all;
    let size = 22.0;
    let mut hit = None;
    for (i, c) in COLORS.iter().chain(&recent).enumerate() {
        let rect = take(&mut rest, size).shrink2(vec2(0.0, 1.0));
        let r = ui.interact(rect, ui.scope_id().with(("swatch", i)), Sense::click());
        let name = tf!("Colour {}, {}, {}", c[0], c[1], c[2]);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, *c == now, &name));
        let [red, green, blue, a] = *c;
        ui.painter().rect_filled(rect, theme::ROUND, Color32::from_rgba_unmultiplied(red, green, blue, a));
        // black would be a hole in the panel
        ring(ui.painter(), if *c == now && !mixed { rect.expand(1.0) } else { rect }, *c == now && !mixed);
        if r.clicked() {
            hit = Some(*c);
        }
    }
    rest.min.x += GAP;
    let own = take(&mut rest, 34.0);
    if let Some(c) = color(ui, own, now) {
        hit = Some(c);
    }
    // on black and on white
    let dark = now[0] as u32 * 3 + now[1] as u32 * 6 + now[2] as u32 > 1300;
    icons::paint(ui.painter(), own.center(), icons::PLUS, 14.0, if dark { theme::BACK } else { theme::TEXT }, false);
    ui.interact(own, ui.scope_id().with("own"), Sense::HOVER).on_hover_text(t!("Any other colour"));
    // once the mouse is up, not every colour on the way
    if !mixed && !COLORS.contains(&now) && recent.first() != Some(&now) && !ui.input(|i| i.pointer.any_down()) && !recent.contains(&now) {
        recent.insert(0, now);
        recent.truncate(RECENT);
        ui.data_mut(|d| d.insert_temp(id, recent));
    }
    if let Some(c) = hit {
        row::set_colour(ed, sel, slot, c);
    }
    let room = if rest.width() >= 60.0 { 60.0 } else { 18.0 };
    row::keys(ed, ui, take(&mut rest, room), all, sel, &[slot]);
}

const DEFAULT: &str = "Default";

fn font(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (font, mixed) = look(sel, |s| s.font.clone());
    let mut row = Row::new(ui, "Font");
    let area = row.wide();
    let shown = if mixed {
        t!("mixed")
    } else if font.is_empty() {
        t!(DEFAULT)
    } else {
        &font
    };
    let button = row.opener(area, shown);
    let inside = area.shrink2(vec2(8.0, 0.0));
    if mixed || font.is_empty() {
        row.text(inside, shown)
    } else {
        sample(ed, &row.ui, inside.with_max_x(area.right() - 22.0), &font)
    }
    let find = egui::Id::unique("font search");
    if button.clicked() {
        ui.data_mut(|d| d.insert_temp(find, String::new()));
    }
    Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(area.width().max(240.0));
        // menus take the air out of everything in them
        ui.spacing_mut().button_padding = vec2(8.0, 4.0);
        let mut word: String = ui.data(|d| d.get_temp(find)).unwrap_or_default();
        let r = ui.add(TextEdit::singleline(&mut word).hint_text(t!("Search fonts")).desired_width(f32::INFINITY));
        if button.clicked() {
            r.request_focus();
        }
        // reading the names walks every font file of the system, once is enough
        let list = egui::Id::unique("font list");
        let all: Arc<Vec<String>> = ui.data(|d| d.get_temp(list)).unwrap_or_else(|| {
            let all = Arc::new([String::new()].into_iter().chain(ed.renderer.fonts()).collect::<Vec<_>>());
            ui.data_mut(|d| d.insert_temp(list, all.clone()));
            all
        });
        let low = word.to_lowercase();
        let hits: Vec<&String> = all.iter().filter(|f| f.to_lowercase().contains(&low)).collect();
        if hits.is_empty() {
            ui.weak(t!("No font with that name"));
        }
        egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show_rows(ui, theme::BAR, hits.len(), |ui, rows| {
            for f in &hits[rows] {
                let line = egui::Button::selectable(**f == font && !mixed, "").min_size(vec2(ui.available_width(), theme::BAR));
                let r = ui.add(line);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, f.as_str()));
                let rect = r.rect.shrink2(vec2(8.0, 0.0));
                if f.is_empty() {
                    ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, t!(DEFAULT), theme::BODY, theme::TEXT);
                } else {
                    sample(ed, ui, rect, f);
                }
                if r.on_hover_text(if f.is_empty() { t!(DEFAULT) } else { f.as_str() }).clicked() && (**f != font || mixed) {
                    style(ed, sel, |s| s.font = f.to_string());
                    ui.close();
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(find, word));
    });
}

/// the name of a font in its own letters
fn sample(ed: &mut Editor, ui: &Ui, rect: Rect, font: &str) {
    let look = TextStyle { text: font.into(), font: font.into(), size: 80.0, bold: false, align: -1, ..Default::default() };
    let tex = text_texture(ed, ui, egui::Id::unique(("font sample", font)), &look);
    // a line of 80 on a canvas 1080 high is 40 pixels here
    let size = tex.resolution_vec2() * (15.0 / 40.0);
    let size = size * (rect.width() / size.x).min((rect.height() + 6.0) / size.y).min(1.0);
    let at = Rect::from_min_size(pos2(rect.left(), rect.center().y - size.y / 2.0), size);
    ui.painter().image(tex.id(), at, WHOLE, Color32::WHITE);
}
