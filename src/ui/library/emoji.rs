//! All emoji, found by their names. On the video one is a text with a single letter, so it is sharp at any size and
//! everything a text can do works, an outline like that of a sticker too.
use super::shapes::put;
use crate::model::*;
use crate::ui::widgets::{adds, dropdown, empty, ghost};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Color32, ColorImage, Painter, Rect, Sense, TextEdit, TextureHandle, Ui, pos2, vec2};

fn clip(fps: Fps, sign: &str, name: &str) -> Clip {
    let mut c = Clip::new(0, Kind::Text(Emoji::style(sign)), 0, (fps.f64() * 3.0).round() as i64);
    c.name = called(name);
    c
}

/// its name with a large letter in front
pub fn called(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map_or(String::new(), |f| f.to_uppercase().chain(letters).collect())
}

/// onto the video, in yellow
pub fn add(ed: &mut Editor, e: &Emoji) {
    put(ed, clip(ed.p.fps, e.sign, e.name));
}

/// Its picture, made once. None when there was time for `left` others only.
pub fn picture(ed: &mut Editor, ui: &Ui, sign: &str, left: &mut u32) -> Option<TextureHandle> {
    let id = egui::Id::unique("emoji").with(sign);
    if let Some(tex) = ui.data(|d| d.get_temp::<TextureHandle>(id)) {
        return Some(tex);
    }
    if *left == 0 {
        ui.ctx().request_repaint();
        return None;
    }
    *left -= 1;
    let f = ed.renderer.text_picture(&TextStyle { size: 56.0, ..Emoji::style(sign) }, 1080, 1080);
    let image = ColorImage::from_rgba_unmultiplied([f.w as usize, f.h as usize], &f.data);
    let tex = ui.ctx().load_texture("emoji", image, Default::default());
    ui.data_mut(|d| d.insert_temp(id, tex.clone()));
    Some(tex)
}

#[derive(Clone, Default)]
struct View {
    word: String,
    group: &'static str,
    tone: usize,
}

const TONES: [([u8; 3], &str); 6] = [
    ([255, 204, 77], "Yellow"),
    ([247, 222, 206], "Light"),
    ([243, 210, 162], "Medium light"),
    ([213, 171, 136], "Medium"),
    ([175, 126, 87], "Medium dark"),
    ([124, 83, 62], "Dark"),
];

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let id = ui.scope_id().with("view");
    let mut view: View = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let row = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, theme::ROW), Sense::hover()).0;
    let list = row.with_min_x(row.right() - 124.0);
    ui.put(row.with_max_x(list.left() - 6.0), TextEdit::singleline(&mut view.word).hint_text("Search fire, heart, laugh"));
    let mut side = ui.new_child(egui::UiBuilder::new().max_rect(list).id_salt("group"));
    let mut groups = vec![""];
    emoji().iter().for_each(|e| {
        if groups.last() != Some(&e.group) {
            groups.push(e.group)
        }
    });
    let name = |g: &'static str| if g.is_empty() { "All" } else { g };
    dropdown("groups", list.width() - 8.0, name(view.group)).height(400.0).show_ui(&mut side, |ui| {
        for g in groups {
            ui.selectable_value(&mut view.group, g, name(g));
        }
    });
    let found = find_emoji(&view.word, view.group);
    if found.iter().any(|e| e.tone) {
        let row = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover()).0;
        for (i, (colour, name)) in TONES.into_iter().enumerate() {
            let at = Rect::from_min_size(row.min + vec2(i as f32 * 24.0, 0.0), vec2(22.0, 20.0));
            let r = ui.interact(at, id.with(("tone", i)), Sense::click()).on_hover_text(format!("Skin: {name}"));
            let line = if view.tone == i { egui::Stroke::new(2.0, theme::TEXT) } else { egui::Stroke::NONE };
            ui.painter().circle(at.center(), 6.0, theme::rgb(colour), line);
            if r.clicked() {
                view.tone = i;
            }
        }
    }
    ui.add_space(4.0);
    let tone = view.tone;
    ui.data_mut(|d| d.insert_temp(id, view));
    if found.is_empty() {
        let area = ui.available_rect_before_wrap();
        return empty(ui, area, "", "No emoji with that name", "Try another word, such as happy, cat or star");
    }
    signs(ed, ui, &found, tone);
}

fn signs(ed: &mut Editor, ui: &mut Ui, found: &[&'static Emoji], tone: usize) {
    let wide = ui.available_width() - 4.0;
    let columns = (wide / 42.0).floor().max(1.0) as usize;
    let size = (wide / columns as f32).floor();
    // some each time, so scrolling stays quick
    let mut left = 24;
    let mut add = None;
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, size, found.len().div_ceil(columns), |ui, rows| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for row in rows {
            let line = ui.allocate_exact_size(vec2(wide, size), Sense::hover()).0;
            for (i, e) in found.iter().skip(row * columns).take(columns).enumerate() {
                let rect = Rect::from_min_size(line.min + vec2(i as f32 * size, 0.0), vec2(size, size)).shrink(1.0);
                let r = ui.interact(rect, ui.scope_id().with(e.sign), Sense::click_and_drag());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, e.name));
                if r.hovered() || r.has_focus() {
                    ui.painter().rect_filled(rect, theme::ROUND, theme::HOVER);
                }
                let sign = e.toned(tone);
                let Some(tex) = picture(ed, ui, &sign, &mut left) else { continue };
                let draw = |paint: &Painter, r: Rect| {
                    let own = tex.resolution_vec2();
                    let at = Rect::from_center_size(r.center(), own * (r.size() / own).min_elem());
                    paint.image(tex.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                };
                draw(ui.painter(), rect.shrink(2.0));
                r.dnd_set_drag_payload((TrackKind::Video, clip(ed.p.fps, &sign, e.name)));
                if r.dragged()
                    && let Some(at) = ui.ctx().pointer_latest_pos()
                {
                    ghost(ui.ctx(), at, e.name, draw);
                }
                let one = ed.settings.one_click;
                if adds(ui, &r, one, rect) {
                    add = Some(clip(ed.p.fps, &sign, e.name));
                }
                let how = if one { "Click" } else { "Double click" };
                r.on_hover_text(format!("{}\n{how} to add it, or drag it onto the video", e.name));
            }
        }
    });
    if let Some(c) = add {
        put(ed, c);
    }
}
