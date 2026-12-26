//! Masks of a clip or of one of its effects: a shape is chosen here and pulled into place in the player.
use super::Sel;
use super::row::{self, GAP, group, keys, line, take};
use crate::model::*;
use crate::ui::preview::mask::{finish, size};
use crate::ui::widgets::{chip, choice, elide, icon_at, icons, under};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align2, Color32, Painter, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};

/// The masks of the clip, `of` is 0, or of one effect of the first selected clip.
pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel, of: Id) {
    let Some(first) = sel.clips().next().cloned() else { return };
    let masks = first.masks_of(of).to_vec();
    if of == 0 && group(ui, "Mask", !masks.is_empty() || first.matte.is_some()) {
        sel.change(ed, |c| (c.masks.clear(), c.matte = None).0);
        return;
    }
    tiles(ed, ui, sel, &first, of);
    for (i, m) in masks.iter().enumerate() {
        head(ed, ui, sel, &first, of, m, i);
    }
    if of == 0 {
        matte(ed, ui, sel, &first);
    }
}

/// Another track that cuts this clip, such as a text that is filled with a video.
fn matte(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip) {
    let p = ed.p.clone();
    let mine: Vec<usize> = sel.ids.iter().filter_map(|id| p.find(*id)).map(|(t, _)| t).collect();
    let others: Vec<usize> = p.of_kind(TrackKind::Video).into_iter().rev().filter(|t| !mine.contains(t)).collect();
    if others.is_empty() && first.matte.is_none() {
        return;
    }
    let middle = first.start + row::inside(first, ed.head());
    // what lies there now says more than the name of a track
    let name = |t: usize| {
        let track = &p.tracks[t];
        let clip = track.at(middle).map(|i| p.shown(&track.clips[i]).lines().next().unwrap_or("").to_string());
        let track = crate::lang::given(&track.name);
        clip.map_or(track.to_string(), |c| format!("{track}: {c}"))
    };
    let now = first.matte.and_then(|m| p.tracks.iter().position(|t| t.id == m.track && t.id != 0));
    let mut row = row::Row::new(ui, "Cut by");
    let area = row.wide();
    let mut new = None;
    let mut inside = row.ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt("matte"));
    let shown = now.map_or(t!("Nothing").into(), name);
    crate::ui::widgets::dropdown("track", area.width() - 8.0, shown).show_ui(&mut inside, |ui| {
        if ui.selectable_label(now.is_none(), t!("Nothing")).clicked() {
            new = Some(None);
        }
        for &t in &others {
            if ui.selectable_label(now == Some(t), name(t)).clicked() {
                new = Some(Some(t));
            }
        }
    });
    row.name.on_hover_text(t!("This clip is only seen where another track shows something, like a video inside of letters"));
    match new {
        Some(None) => sel.change(ed, |c| c.matte = None),
        Some(Some(t)) => {
            // a picture without transparent parts has no shape, only bright and dark
            let track = &p.tracks[t];
            let luma = track.at(middle).is_some_and(|i| {
                let c = &track.clips[i];
                c.masks.is_empty() && c.effects.is_empty() && p.media_of(c).is_some_and(|m| !m.alpha)
            });
            let id = ed.edit().track_id(t);
            sel.change(ed, |c| c.matte = Some(Matte { track: id, luma, invert: false }));
        }
        None => {}
    }
    let Some(m) = first.matte.filter(|_| now.is_some()) else { return };
    let mut rest = line(ui, theme::ROW);
    let label = row::label(rest.width());
    take(&mut rest, label);
    let button = rest.with_min_x((rest.left() + 206.0).min(rest.right() - 26.0));
    let items = [
        (t!("Shape"), t!("Seen where the other one is not transparent"), !m.luma),
        (t!("Brightness"), t!("Seen where the other one is bright"), m.luma),
    ];
    if let Some(i) = choice(ui, rest.with_max_x(button.left() - GAP), &items) {
        sel.change(ed, |c| c.matte.iter_mut().for_each(|m| m.luma = i == 1));
    }
    let button = button.with_max_x(button.left() + 26.0);
    let hint = t!("Turn inside out");
    if icon_at(ui, button, ui.scope_id().with("matte inverted"), icons::CIRCLE_HALF, Some(m.invert), hint).on_hover_text(hint).clicked() {
        sel.change(ed, |c| c.matte.iter_mut().for_each(|x| x.invert = !m.invert));
    }
}

/// the outline of a shape in a small box
fn sign(paint: &Painter, area: Rect, shape: Form, color: Color32) {
    let k = (area.width() / shape.ratio()).min(area.height());
    let at = |x: f32, y: f32| area.center() + vec2(x, y) * k;
    match shape {
        Form::Half => {
            let all = Rect::from_center_size(area.center(), vec2(k * 1.3, k));
            paint.rect_filled(all.with_max_x(all.center().x), 0.0, color);
            paint.rect_stroke(all, 0.0, Stroke::new(1.0, color), egui::StrokeKind::Inside);
        }
        Form::Path => {
            // a curve with its points
            let p = [[-0.5, 0.3], [-0.3, -0.6], [0.3, 0.8], [0.5, -0.3]];
            let line = (0..=16).map(|i| along(p, i as f32 / 16.0)).map(|[x, y]| at(x, y)).collect();
            paint.add(Shape::line(line, Stroke::new(1.3, color)));
            for [x, y] in [p[0], p[3]] {
                paint.rect_filled(Rect::from_center_size(at(x, y), vec2(4.0, 4.0)), 0.0, color);
            }
        }
        _ => {
            let m = Mask::new(1, shape, [shape.ratio(), 1.0]).now(0.0);
            // new masks are smaller than the picture they are on
            let line = m.outline([1.0, 1.0], 1.0 / 0.6).into_iter().map(|[x, y]| at(x, y)).collect();
            paint.add(Shape::closed_line(line, Stroke::new(1.3, color)));
        }
    }
}

/// One click makes a mask that can be pulled in the player at once.
fn tiles(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, of: Id) {
    let mut all = line(ui, if of == 0 { 46.0 } else { theme::ROW });
    if of != 0 {
        // one more row among those of the effect
        let wide = row::label(all.width());
        let label = take(&mut all, wide);
        elide(ui.painter(), label.left_center(), label.width(), t!("Mask"), theme::BODY, theme::DIM);
    }
    let w = (all.width() / Form::ALL.len() as f32).min(58.0);
    for (i, (shape, name)) in Form::ALL.into_iter().enumerate() {
        let name = t!(name);
        let rect = Rect::from_min_size(all.min + vec2(i as f32 * w, 0.0), vec2(w - GAP, all.height()));
        let r = ui.interact(rect, ui.scope_id().with(("shape", name)), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tf!("Mask: {name}")));
        let color = under(ui.painter(), rect, &r, false, theme::RAISED);
        let words = of == 0;
        let area = if words { rect.with_max_y(rect.bottom() - 18.0).shrink2(vec2(6.0, 6.0)) } else { rect.shrink(6.0) };
        sign(ui.painter(), area.with_max_y(area.bottom() + if words { 2.0 } else { 0.0 }), shape, color);
        if words {
            ui.painter().text(rect.center_bottom() - vec2(0.0, 3.0), Align2::CENTER_BOTTOM, name, theme::SMALL, color);
        }
        let hint = match shape {
            Form::Half => t!("Show only one side of a line"),
            Form::Path => t!("Draw any shape in the player"),
            _ => t!("Show only what is inside"),
        };
        // as with the animations: a click takes another shape, the plus puts one more on top
        let plus = (of == 0 && !first.masks_of(of).is_empty() && r.contains_pointer()).then(|| {
            let corner = Rect::from_min_size(rect.right_top() + vec2(-19.0, 1.0), vec2(18.0, 18.0));
            chip(ui, ui.painter(), corner, r.id.with("add"), icons::PLUS)
                .on_hover_text(t!("One more mask, together with the one that is there"))
        });
        let more = plus.as_ref().is_some_and(|c| c.clicked());
        // the hint of the tile would cover that of the plus
        let r = if plus.is_some_and(|c| c.contains_pointer()) { r } else { r.on_hover_text(hint) };
        if more || r.clicked() {
            add(ed, sel, first, of, shape, more);
        }
    }
}

/// `more`: next to those that are there, whatever was done to them.
fn add(ed: &mut Editor, sel: &Sel, first: &Clip, of: Id, shape: Form, more: bool) {
    finish(ed); // one that was still being drawn
    // looking through the shapes: one that nobody touched makes room for the next
    let own = size(ed, first);
    let last = first.masks_of(of).last().filter(|m| !more && **m == Mask::new(m.id, m.shape, own)).map(|m| (of, m.id));
    let sizes: Vec<(Id, [f32; 2])> = sel.clips().cloned().collect::<Vec<_>>().iter().map(|c| (c.id, size(ed, c))).collect();
    let mut made = None;
    sel.change(ed, |c| {
        // a path is drawn on one clip
        if shape == Form::Path && c.id != first.id {
            return;
        }
        let Some(of) = (if of == 0 { Some(0) } else { c.twin(first, of) }) else { return };
        if let Some(gone) = last.and_then(|at| c.twin_mask(first, at)) {
            c.masks_mut(gone.0).into_iter().for_each(|all| all.retain(|m| m.id != gone.1));
        }
        let size = sizes.iter().find(|s| s.0 == c.id).map_or([1.0; 2], |s| s.1);
        let at = c.add_mask(of, shape, size);
        if c.id == first.id {
            made = at;
        }
    });
    if let Some(at) = made {
        start(ed, first, at);
    }
}

/// show the outline of a mask in the player
fn start(ed: &mut Editor, c: &Clip, at: MaskAt) {
    ed.masking.open(c.id, at);
    ed.cropping = false;
    if !(c.start..c.end()).contains(&ed.head()) {
        ed.seek(c.start);
    }
}

/// change a mask of `first` and the same one of the other clips
fn each(ed: &mut Editor, sel: &Sel, first: &Clip, at: MaskAt, f: impl Fn(&mut Vec<Mask>, usize)) {
    sel.change(ed, |c| {
        let Some(at) = c.twin_mask(first, at) else { return };
        let Some(all) = c.masks_mut(at.0) else { return };
        if let Some(i) = all.iter().position(|m| m.id == at.1) {
            f(all, i);
        }
    });
}

/// a mask of the list, with its values when it is the one that is worked on
fn head(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, of: Id, m: &Mask, i: usize) {
    let at = (of, m.id);
    let open = ed.masking.on == Some((first.id, at));
    let id = egui::Id::unique(("mask", first.id, at));
    ui.add_space(2.0);
    let all = line(ui, theme::BAR);
    let r = ui.interact(all, id, Sense::click());
    let name = t!(m.shape.name());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, name));
    let hot = r.hovered() || r.has_focus();
    ui.painter().rect_filled(all, theme::ROUND, if hot { theme::HOVER } else { theme::RAISED });
    let mut rest = all;
    let mut button = |sign: &str, on: Option<bool>, name: &str| {
        let rect = rest.with_min_x(rest.right() - 26.0).shrink2(vec2(0.0, 2.0));
        rest.max.x = rect.left();
        icon_at(ui, rect, id.with(sign), sign, on, name).on_hover_text(name).clicked()
    };
    if button(icons::X, None, t!("Remove")) {
        each(ed, sel, first, at, |all, i| _ = all.remove(i));
    }
    if button(if m.off { icons::EYE_SLASH } else { icons::EYE }, None, if m.off { t!("Switch on") } else { t!("Switch off") }) {
        each(ed, sel, first, at, |all, i| all[i].off = !m.off);
    }
    if button(icons::CIRCLE_HALF, Some(m.invert), t!("Turn inside out")) {
        each(ed, sel, first, at, |all, i| all[i].invert = !m.invert);
    }
    let color = if m.off { theme::DIM } else { theme::TEXT };
    let caret = if open { icons::CARET_DOWN } else { icons::CARET_RIGHT };
    icons::paint(ui.painter(), all.left_center() + vec2(11.0, 0.0), caret, 12.0, theme::DIM, false);
    sign(ui.painter(), Rect::from_center_size(all.left_center() + vec2(32.0, 0.0), vec2(16.0, 13.0)), m.shape, color);
    let words = match m.join {
        _ if i == 0 && m.join == Join::Add => name.to_string(),
        Join::Add => tf!("{name}, added"),
        Join::TakeAway => tf!("{name}, taken away"),
        Join::Overlap => tf!("{name}, overlap"),
    };
    elide(ui.painter(), pos2(all.left() + 48.0, all.center().y), rest.right() - all.left() - 50.0, &words, theme::BODY, color);
    if r.clicked() {
        finish(ed);
        if open { ed.masking.close() } else { start(ed, first, at) }
    }
    r.context_menu(|ui| {
        ui.menu_button(t!("Change to"), |ui| {
            for (shape, name) in Form::ALL.into_iter().filter(|f| f.0 != m.shape && f.0 != Form::Path && m.shape != Form::Path) {
                if ui.button(t!(name)).clicked() {
                    each(ed, sel, first, at, |all, i| all[i].shape = shape);
                }
            }
        });
        if ui.button(t!("Double")).clicked() {
            each(ed, sel, first, at, |all, i| {
                let id = all.iter().map(|m| m.id).max().unwrap_or(0) + 1;
                all.insert(i + 1, Mask { id, ..all[i].clone() });
            });
        }
        if ui.add_enabled(i > 0, egui::Button::new(t!("Move up"))).clicked() {
            each(ed, sel, first, at, |all, i| all.swap(i, i.saturating_sub(1)));
        }
    });
    if !open {
        return;
    }
    ui.push_id(id, |ui| values(ed, ui, sel, first, of, m));
    ui.add_space(4.0);
}

/// For a shape that is drawn after something from picture to picture.
fn follow(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, at: MaskAt, m: &Mask) {
    let times = m.shape_keys();
    if times.is_empty() {
        return;
    }
    let t = row::inside(first, ed.head());
    let later = times.iter().any(|k| *k > t);
    let mut rest = line(ui, theme::ROW);
    let w = (rest.width().min(330.0) - 2.0 * GAP) / 3.0;
    let mut hit = None;
    for (name, hint, all) in [
        (t!("To next key"), t!("The next key gets the shape that is seen now"), false),
        (t!("To all later"), t!("All keys after this one get the shape that is seen now"), true),
    ] {
        let button = egui::Button::new(name).truncate();
        if ui.add_enabled_ui(later, |ui| ui.put(take(&mut rest, w), button)).inner.on_hover_text(hint).clicked() {
            hit = Some(all);
        }
    }
    if let Some(all) = hit {
        each(ed, sel, first, at, |masks, i| masks[i].carry_on(t, all));
    }
    let button = egui::Button::new(t!("All keys")).selected(ed.masking.every).truncate();
    if ui.put(take(&mut rest, w), button).on_hover_text(t!("Points that are pulled move by as much in every key")).clicked() {
        ed.masking.every = !ed.masking.every;
    }
}

fn values(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, of: Id, m: &Mask) {
    if first.masks_of(of).len() > 1 || m.join != Join::Add {
        let rect = line(ui, theme::ROW);
        let items = Join::ALL.map(|(j, name, hint)| (name, hint, j == m.join));
        if let Some(i) = choice(ui, rect.with_max_x(rect.left() + rect.width().min(320.0)), &items) {
            each(ed, sel, first, (of, m.id), |all, n| all[n].join = Join::ALL[i].0);
        }
    }
    if m.open {
        ui.add_space(4.0);
        ui.weak(t!("Draw the shape in the player. Click for corners, press and pull for curves."));
        return;
    }
    let slot = |key: &str, part: u8| m.slot(of, key, part);
    if let Some(shape) = m.shape_slot(of) {
        let all = line(ui, theme::ROW);
        let mut rest = all;
        let label = take(&mut rest, row::label(all.width()));
        elide(ui.painter(), label.left_center(), label.width(), t!("Shape"), theme::BODY, theme::DIM);
        let word = rest.with_max_x(rest.right() - 60.0 - GAP);
        elide(ui.painter(), word.left_center(), word.width(), &tf!("{} points", m.path.len()), theme::BODY, theme::TEXT);
        keys(ed, ui, rest.with_min_x(rest.right() - 60.0), all, sel, &[shape]);
        follow(ed, ui, sel, first, (of, m.id), m);
    }
    for key in ["feather", "expand", "opacity", "round"] {
        if let Some(s) = slot(key, 0) {
            let name = if key == "round" { t!("Corners") } else { s.info().name };
            row::show(ed, ui, sel, name, s);
        }
    }
    super::trace::goes_with(ed, ui, sel, first, super::trace::On::Mask((of, m.id)));
    for (name, one, two) in
        [(t!("Position"), (t!("X "), "centre", 0), (t!("Y "), "centre", 1)), (t!("Size"), (t!("W "), "width", 0), (t!("H "), "height", 0))]
    {
        if let (Some(a), Some(b)) = (slot(one.1, one.2), slot(two.1, two.2)) {
            super::picture::pair(ed, ui, sel, name, [(one.0, a), (two.0, b)], true);
        }
    }
    if let Some(s) = slot("angle", 0) {
        row::show(ed, ui, sel, "Turn", s);
    }
}
