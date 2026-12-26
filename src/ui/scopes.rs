//! Scopes: what the player shows, measured. Only what is on screen is worked out, and only when there is a new picture.
use crate::render::{Scope, Scopes};
use crate::ui::preview::Screen;
use crate::ui::widgets::{choice, dropdown, empty, icons};
use crate::ui::{Editor, theme};
use eframe::egui::{Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, TextureId, Ui, Vec2, pos2, vec2};
use eframe::wgpu;

#[derive(Default)]
pub struct State {
    made: Option<Result<Scopes, String>>,
    /// a chart for each, which picture is in it and for how many pixels it is
    charts: [Option<(wgpu::Texture, TextureId, u64, (u32, u32))>; 4],
    /// the last pass of the window in which somebody looked
    seen: Option<u64>,
}

impl State {
    /// The player has a new picture: are the charts of the old one still on screen?
    pub fn open(&self, pass: u64) -> bool {
        self.seen.is_some_and(|s| s + 1 >= pass)
    }
}

/// after the single ones
const EACH: usize = Scope::ALL.len();

pub fn show(ed: &mut Editor, screen: &Screen, ui: &mut Ui) {
    let mut open = ed.settings.scope.min(EACH);
    let names = || Scope::ALL.iter().map(|s| (t!(s.1), t!(s.2))).chain([(t!("All"), t!("All four at once"))]).enumerate();
    let bar = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::hover()).0;
    if bar.width() >= 330.0 {
        let items: Vec<_> = names().map(|(i, (name, hint))| (name, hint, i == open)).collect();
        open = choice(ui, bar.with_max_x(bar.right().min(bar.left() + 440.0)), &items).unwrap_or(open);
    } else {
        let mut place = ui.new_child(eframe::egui::UiBuilder::new().max_rect(bar));
        dropdown("scope", bar.width() - 8.0, names().nth(open).map_or("", |n| n.1.0)).show_ui(&mut place, |ui| {
            for (i, (name, hint)) in names() {
                ui.selectable_value(&mut open, i, name).on_hover_text(hint);
            }
        });
    }
    ed.settings.scope = open;
    ui.add_space(4.0);
    let area = ui.available_rect_before_wrap();
    if ed.p.end() == 0 {
        return empty(ui, area, icons::EQUALIZER, "Here you see how bright and colourful the picture is", "Put a video on the timeline");
    }
    ed.scopes.seen = Some(ui.ctx().cumulative_pass_nr());
    if open < EACH {
        return chart(ed, screen, ui, area, open);
    }
    let gap = 8.0;
    let cell = ((area.size() - Vec2::splat(gap)) / 2.0).max(Vec2::ZERO);
    for i in 0..EACH {
        let at = area.min + vec2((i % 2) as f32 * (cell.x + gap), (i / 2) as f32 * (cell.y + gap));
        chart(ed, screen, ui, Rect::from_min_size(at, cell), i);
    }
}

fn chart(ed: &mut Editor, screen: &Screen, ui: &mut Ui, area: Rect, which: usize) {
    let (scope, name, hint) = Scope::ALL[which];
    let (name, hint) = (t!(name), t!(hint));
    let (gpu, state) = (ed.renderer.gpu.clone(), &mut ed.scopes);
    let scopes = match state.made.get_or_insert_with(|| Scopes::new(&gpu)) {
        Ok(s) => s,
        Err(e) => return empty(ui, area, icons::EQUALIZER, "No scopes on this computer", e),
    };
    let words = area.width() > 170.0 && area.height() > 90.0;
    let sums = scope == Scope::Histogram;
    // the ends of the scale are not at the edge, there a line would be cut in half
    let mut place = area.shrink(6.0);
    if scope == Scope::Vector {
        place = Rect::from_center_size(area.center(), Vec2::splat(area.size().min_elem() - 8.0));
    } else if words && sums {
        place.max.y -= 14.0;
    } else if words {
        place.min.x += 22.0;
    }
    let size = (place.size() * ui.ctx().pixels_per_point()).round().max(Vec2::ZERO);
    let size = (size.x as u32, size.y as u32);
    if let Some((_, id, ..)) = state.charts[which].take_if(|c| c.3 != size) {
        screen.state.renderer.write().free_texture(&id);
    }
    let (texture, id, done, _) = state.charts[which].get_or_insert_with(|| {
        let t = Scopes::chart(&gpu, scope, size);
        let view = t.create_view(&Default::default());
        let id = screen.state.renderer.write().register_native_texture(&gpu.device, &view, wgpu::FilterMode::Linear);
        (t, id, 0, size)
    });
    if *done != screen.pictures {
        scopes.draw(&gpu, &ed.renderer.target, scope, texture);
        *done = screen.pictures;
    }
    let id = *id;

    ui.interact(area, ui.scope_id().with(name), Sense::hover()).on_hover_text(hint);
    let paint = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    paint.rect_filled(area, theme::ROUND, theme::BACK);
    let line = Stroke::new(1.0, theme::RAISED);
    let small = |at: Pos2, side: Align2, text: &str| _ = paint.text(at, side, text, theme::SMALL, theme::DIM);
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    if scope == Scope::Vector {
        let to = |p: Vec2| place.center() + p * place.width();
        paint.circle_stroke(place.center(), 0.45 * place.width(), line);
        paint.line_segment([to(vec2(-0.45, 0.0)), to(vec2(0.45, 0.0))], line);
        paint.line_segment([to(vec2(0.0, -0.45)), to(vec2(0.0, 0.45))], line);
        // where skin of every colour lies, more or less strong
        let skin = Vec2::angled(-123f32.to_radians()) * 0.45;
        paint.extend(Shape::dashed_line(&[place.center(), to(skin)], Stroke::new(1.0, theme::DIM), 4.0, 4.0));
        // the colours of a test picture, as strong as it has them
        let marks = [("R", [1, 0, 0]), ("Y", [1, 1, 0]), ("G", [0, 1, 0]), ("C", [0, 1, 1]), ("B", [0, 0, 1]), ("M", [1, 0, 1])];
        for (letter, c) in marks {
            let [r, g, b] = c.map(|v| 0.75 * v as f32);
            let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let p = vec2((b - y) / 1.8556, (y - r) / 1.5748) * 0.9;
            let size = place.width() * 0.045;
            paint.rect_stroke(Rect::from_center_size(to(p), Vec2::splat(size)), 0.0, Stroke::new(1.0, theme::DIM), StrokeKind::Middle);
            if words {
                small(to(p) + p.normalized() * (0.6 * size + 7.0), Align2::CENTER_CENTER, letter);
            }
        }
        paint.image(id, place, whole, Color32::WHITE);
        return;
    }
    for i in 0..=4 {
        let x = i as f32 / 4.0;
        let text = format!("{}", i * 25);
        if sums {
            let x = place.left() + x * place.width();
            paint.vline(x, place.y_range(), line);
            let side = [Align2::LEFT_TOP, Align2::CENTER_TOP, Align2::CENTER_TOP, Align2::CENTER_TOP, Align2::RIGHT_TOP][i];
            if words {
                small(pos2(x, place.bottom() + 2.0), side, &text);
            }
        } else {
            let y = place.bottom() - (0.5 + 255.0 * x) / 256.0 * place.height();
            paint.hline(place.x_range(), y, line);
            if words {
                small(pos2(place.left() - 5.0, y), Align2::RIGHT_CENTER, &text);
            }
        }
    }
    paint.image(id, place, whole, Color32::WHITE);
}
