use super::{Sel, param_row, section, section_id};
use crate::model::*;
use crate::ui::{Editor, theme};
use eframe::egui::text::CCursorRange;
use eframe::egui::{self, Popup, PopupCloseBehavior, TextEdit, Ui};
use param_row::{Num, Row};
use std::sync::Arc;

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(|_, c, _| matches!(c.kind, Kind::Text(_))) else { return };
    if ed.focus_text {
        ui.data_mut(|d| d.insert_temp(section_id("Text"), false));
    }
    section(ui, "Text", |ui| {
        words(ed, ui, &sel);
        font(ed, ui, &sel);

        let size = Num { min: 4.0, max: 2000.0, slide: (10.0, 500.0), log: true, step: 0.5, decimals: 1, unit: "" };
        if let Some(v) = param_row::plain(ui, "Size", number(&sel, |s| s.size), &size, 96.0) {
            style(ed, &sel, |s| s.size = v as f32);
        }
        let mut row = Row::new(ui, "Colour");
        if let Some(c) = row.color(row.wide(), look(&sel, |s| s.color).0) {
            style(ed, &sel, |s| s.color = c);
        }
        let ((bold, b_mixed), (italic, i_mixed)) = (look(&sel, |s| s.bold), look(&sel, |s| s.italic));
        let mut row = Row::new(ui, "Style");
        match row.choice(row.wide(), &[("Bold", bold && !b_mixed), ("Italic", italic && !i_mixed)]) {
            Some(0) => style(ed, &sel, |s| s.bold = !bold),
            Some(_) => style(ed, &sel, |s| s.italic = !italic),
            None => {}
        }
        let (align, mixed) = look(&sel, |s| s.align.clamp(-1, 1));
        let mut row = Row::new(ui, "Align");
        let on = |a: i8| a == align && !mixed;
        if let Some(i) = row.choice(row.wide(), &[("Left", on(-1)), ("Middle", on(0)), ("Right", on(1))]) {
            style(ed, &sel, |s| s.align = i as i8 - 1);
        }

        let thick = |max: f64, slide: f64| Num { min: 0.0, max, slide: (0.0, slide), log: false, step: 0.1, decimals: 1, unit: "" };
        let mut row = Row::new(ui, "Outline");
        let new = row.slider(number(&sel, |s| s.outline), &thick(40.0, 20.0));
        let reset = row.name.clone().on_hover_text("Double click to reset").double_clicked();
        if let Some(v) = if reset { Some(0.0) } else { new } {
            style(ed, &sel, |s| s.outline = v as f32);
        }
        if let Some(c) = row.color(row.keys, look(&sel, |s| s.outline_color).0) {
            style(ed, &sel, |s| s.outline_color = c);
        }
        if let Some(v) = param_row::plain(ui, "Shadow", number(&sel, |s| s.shadow), &thick(100.0, 40.0), 0.0) {
            style(ed, &sel, |s| s.shadow = v as f32);
        }
        let (back, _) = look(&sel, |s| s.back);
        let mut row = Row::new(ui, "Background");
        if let Some(on) = row.switch(look(&sel, |s| s.back.is_some())) {
            style(ed, &sel, |s| s.back = on.then(|| s.back.unwrap_or([0, 0, 0, 160])));
        }
        if let Some(back) = back
            && let Some(c) = row.color(row.keys, back)
        {
            style(ed, &sel, |s| s.back = Some(c));
        }
    });
}

fn look<T: PartialEq>(sel: &Sel, get: impl Fn(&TextStyle) -> T) -> (T, bool) {
    sel.same(|c| match &c.kind {
        Kind::Text(s) => get(s),
        _ => unreachable!("only text clips are in here"),
    })
}
fn number(sel: &Sel, get: impl Fn(&TextStyle) -> f32) -> (f64, bool) {
    let (v, mixed) = look(sel, get);
    ((v as f64 * 100.0).round() / 100.0, mixed)
}
fn style(ed: &mut Editor, sel: &Sel, mut f: impl FnMut(&mut TextStyle)) {
    sel.change(ed, |c| {
        if let Kind::Text(s) = &mut c.kind {
            f(s)
        }
    });
}

fn words(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (text, mixed) = look(sel, |s| s.text.clone());
    let mut new = if mixed { String::new() } else { text };
    let id = ui.scope_id().with("words");
    let out = TextEdit::multiline(&mut new)
        .id(id)
        .desired_width(f32::INFINITY)
        .desired_rows(3)
        .margin(egui::vec2(6.0, 4.0))
        .font(egui::FontId::proportional(13.0))
        .hint_text(if mixed { "Different texts, typing replaces all" } else { "Text" })
        .show(ui);
    if out.response.changed() {
        style(ed, sel, |s| s.text = new.clone());
    }
    if ed.focus_text {
        ui.memory_mut(|m| m.request_focus(id));
        let mut state = out.state;
        state.cursor.set_char_range(Some(CCursorRange::select_all(&out.galley)));
        state.store(ui.ctx(), id);
    }
    ui.add_space(2.0);
}

const DEFAULT: &str = "Default";

fn font(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (font, mixed) = look(sel, |s| s.font.clone());
    let shown = if mixed { "mixed" } else if font.is_empty() { DEFAULT } else { &font };
    let mut row = Row::new(ui, "Font");
    let area = row.all();
    let button = row.opener(area, shown);
    let find = egui::Id::unique("font search");
    if button.clicked() {
        ui.data_mut(|d| d.insert_temp(find, String::new()));
    }
    Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(area.width().max(200.0));
        let mut word: String = ui.data(|d| d.get_temp(find)).unwrap_or_default();
        let r = ui.add(TextEdit::singleline(&mut word).hint_text("Search fonts").desired_width(f32::INFINITY));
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
            ui.label(egui::RichText::new("No font with that name").color(theme::DIM));
        }
        egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show_rows(ui, 20.0, hits.len(), |ui, rows| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            for f in &hits[rows] {
                let name = if f.is_empty() { DEFAULT } else { f.as_str() };
                let line = egui::Button::selectable(**f == font && !mixed, name).min_size(egui::vec2(ui.available_width(), 20.0));
                if ui.add(line).clicked() && (**f != font || mixed) {
                    style(ed, sel, |s| s.font = f.to_string());
                    ui.close();
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(find, word));
    });
}
