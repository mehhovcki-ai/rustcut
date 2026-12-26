//! Ready-made places for several pictures.
use crate::ui::layouts::{self, LAYOUTS, Layout};
use crate::ui::widgets::{CARD_NAME, Card, grid, icons, toggle, toggle_room, under};
use crate::ui::{Editor, inspector::row, theme};
use eframe::egui::{Rect, Sense, Ui, Vec2, vec2};

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let wide = ed.p.w as f32 / ed.p.h as f32;
    looks(ed, ui);
    ui.add_space(6.0);
    let mut all: Vec<&'static Layout> = LAYOUTS.iter().collect();
    // a game on a phone is why most people come here with an upright video. What is for the other kind works too, last
    all.sort_by_key(|l| match l.wide {
        Some(w) if w != (wide >= 1.0) => 2,
        Some(false) => 0,
        _ => 1,
    });
    let mut pick = None;
    let high = if wide >= 1.0 { 9.0 / 16.0 } else { 1.0 };
    grid(ui, all.len(), 104.0, |w| (w * high).round() + CARD_NAME, &mut |ui, i, rect| {
        let card = Card::new(ui, rect, t!(all[i].name));
        ui.painter().rect_filled(card.pic, theme::ROUND, theme::BACK);
        let room = card.pic.shrink(6.0);
        let size = vec2(wide, 1.0);
        let area = Rect::from_center_size(room.center(), size * (room.size() / size).min_elem());
        layouts::sketch(ui.painter(), area, all[i], &ed.layouts.looks, wide);
        if card.over {
            layouts::try_on(ed, all[i]);
        }
        if card.plus(ui, ed.settings.one_click, all[i].hint) {
            pick = Some(all[i]);
        }
    });
    if let Some(l) = pick {
        layouts::choose(ed, l);
    }
}

fn looks(ed: &mut Editor, ui: &mut Ui) {
    let was = ed.layouts.looks;
    let mut new = was;
    let num = |max: f64| row::Num { min: 0.0, max, slide: (0.0, max), log: false, step: 0.1, decimals: 1, unit: "%" };
    if let Some(v) = row::plain(ui, "Gap", ((was.gap as f64 * 1000.0).round() / 10.0, false), &num(10.0), 0.0) {
        new.gap = (v / 100.0) as f32;
    }
    if new.gap > 0.0
        && let Some(v) = row::plain(ui, "Corners", ((was.round as f64 * 1000.0).round() / 10.0, false), &num(100.0), 0.0)
    {
        new.round = (v / 100.0) as f32;
    }
    // where small pictures go
    let mut rest = row::line(ui, theme::BAR);
    let last = toggle_room(ui, "Border", 84.0);
    let label = row::label(rest.width()).min(rest.width() - last - 4.0 * (32.0 + row::GAP) - row::GAP);
    row::take(&mut rest, label);
    for (i, name) in [t!("Top left"), t!("Top right"), t!("Bottom left"), t!("Bottom right")].into_iter().enumerate() {
        let rect = row::take(&mut rest, 32.0);
        let r = ui.interact(rect, ui.scope_id().with(name), Sense::click()).on_hover_text(tf!("Small pictures: {}", name.to_lowercase()));
        let color = under(ui.painter(), rect, &r, new.corner == i, theme::RAISED);
        let area = Rect::from_center_size(rect.center(), vec2(18.0, 12.0));
        ui.painter().rect_stroke(area, 1.0, eframe::egui::Stroke::new(1.0, color), eframe::egui::StrokeKind::Middle);
        let at = area.lerp_inside(vec2((i % 2) as f32, (i / 2) as f32) * 0.5 + Vec2::splat(0.25));
        ui.painter().rect_filled(Rect::from_center_size(at, vec2(6.0, 4.0)), 0.0, color);
        if r.clicked() {
            new.corner = i;
        }
    }
    if toggle(ui, row::take(&mut rest, last), icons::SELECTION, "Border", new.border).clicked() {
        new.border = !new.border;
    }
    if new != was {
        ed.layouts.looks = new;
        layouts::again(ed);
    }
}
