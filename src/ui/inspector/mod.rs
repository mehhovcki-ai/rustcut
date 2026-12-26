use crate::model::*;
use crate::ui::timeline::colors;
use crate::ui::widgets::{self, elide, icon_at, icons, length, tip};
use crate::ui::{Action, Editor, inspector_animation, theme};
use eframe::egui::{self, Rect, vec2};
use std::collections::BTreeSet;
use std::sync::Arc;

pub mod attributes;
pub mod drive;
pub mod effects;
mod follow;
mod globe;
mod grading;
mod mask;
mod material;
mod picture;
pub mod place;
mod project;
pub mod ramp;
pub mod row;
mod shape;
pub mod sound;
pub mod space;
mod speed;
mod strip;
pub mod text;
pub mod trace;
mod transition;
mod visual;

pub use row::{NARROW, Num, number};

/// The selected clips as they were at the start of this frame.
pub struct Sel {
    pub p: Arc<Project>,
    pub ids: BTreeSet<Id>,
}

impl Sel {
    /// the clips of `ids` a section has something to say about, never those on locked tracks
    pub fn new(p: &Arc<Project>, ids: &BTreeSet<Id>, fits: impl Fn(&Track, &Clip, Option<&Media>) -> bool) -> Sel {
        let ids = p
            .tracks
            .iter()
            .filter(|t| !t.lock)
            .flat_map(|t| t.clips.iter().map(move |c| (t, c)))
            .filter(|(t, c)| ids.contains(&c.id) && fits(t, c, p.media_of(c)))
            .map(|(_, c)| c.id)
            .collect();
        Sel { p: p.clone(), ids }
    }
    pub fn only(&self, fits: impl Fn(&Track, &Clip, Option<&Media>) -> bool) -> Option<Sel> {
        Some(Sel::new(&self.p, &self.ids, fits)).filter(|s| !s.ids.is_empty())
    }
    pub fn clips(&self) -> impl Iterator<Item = &Clip> {
        self.p.tracks.iter().flat_map(|t| &t.clips).filter(|c| self.ids.contains(&c.id))
    }
    /// what `get` says for the first clip, and whether another clip says something else
    pub fn same<T: PartialEq>(&self, get: impl Fn(&Clip) -> T) -> (T, bool) {
        let mut all = self.clips().map(get);
        let first = all.next().expect("a section without clips is not shown");
        let mixed = all.any(|v| v != first);
        (first, mixed)
    }
    pub fn change(&self, ed: &mut Editor, f: impl FnMut(&mut Clip)) {
        ed.edit().tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| self.ids.contains(&c.id)).for_each(f);
    }
}

/// its name is how others open it, `widgets::tabs` translates it
type Tab<S = &'static str> = (S, fn(&mut Editor, &mut egui::Ui, &Sel));

/// one line per tab, always in this order
fn tabs(sel: &Sel) -> Vec<Tab<&'static str>> {
    let mut tabs: Vec<Tab> = vec![];
    if let Some(texts) = sel.only(text::fits) {
        tabs.push((if texts.clips().all(text::is_emoji) { "Emoji" } else { "Text" }, text::show));
    }
    if sel.only(visual::fits).is_some() {
        tabs.push(("Visualiser", visual::show));
    }
    if sel.only(material::fits).is_some() {
        tabs.push(("Material", material::show));
    }
    if sel.only(shape::fits).is_some() {
        tabs.push(("Shape", shape::show));
    }
    if sel.only(space::is_camera).is_some() {
        tabs.push(("Camera", space::camera));
    }
    if sel.only(space::is_light).is_some() {
        tabs.push(("Light", space::light));
    }
    if sel.only(picture::fits).is_some() {
        let footage = sel.clips().any(|c| matches!(c.kind, Kind::Media(_)));
        tabs.push((if footage { "Video" } else { "Position" }, picture::show));
    }
    if sel.only(picture::fits).is_some() {
        // nobody sees a controller
        if sel.clips().any(|c| !c.unseen()) {
            tabs.push((effects::TAB, effects::show));
        }
    }
    // a thing is in one picture
    if sel.ids.len() == 1 && sel.clips().any(|c| sel.p.traceable(c)) {
        tabs.push((trace::TAB, trace::show));
    }
    if sel.only(sound::fits).is_some() {
        tabs.push(("Sound", sound::show));
    }
    if sel.only(speed::fits).is_some() {
        tabs.push(("Speed", speed::show));
    }
    if sel.only(picture::fits).is_some() || sel.only(space::is_camera).is_some() {
        tabs.push(("Animation", |ed, ui, sel| {
            let fits = |t: &Track, c: &Clip, m: Option<&Media>| picture::fits(t, c, m) || space::is_camera(t, c, m);
            if let Some(id) = sel.only(fits).and_then(|s| s.ids.first().copied()) {
                inspector_animation::show(ed, ui, id)
            }
        }));
    }
    tabs
}

/// What is selected and everything that can be changed about it.
pub fn show(ed: &mut Editor, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 4.0;
    ed.points.clear();
    let sel = Sel::new(&ed.p, &ed.sel, |_, _, _| true);
    // a click somewhere else ends the typing, and selects other clips at the same time
    if ui.data(|d| d.get_temp::<Typed>(typed())).is_some_and(|t| t.0 != sel.ids) {
        give_name(ed, ui);
    }
    let mut body: Option<Tab> = None;
    if !ed.sel.is_empty() {
        title(ed, ui, &sel);
    }
    if !sel.ids.is_empty() {
        let tabs = tabs(&sel);
        let id = egui::Id::unique("inspector tab");
        let mut name: &str = ui.data(|d| d.get_temp::<&'static str>(id)).unwrap_or("");
        if ed.focus_text {
            name = text::TAB;
        }
        if let Some(tab) = ed.open_tab.take() {
            name = tab;
            ui.data_mut(|d| d.insert_temp(id, tab));
        }
        let mut open = tabs.iter().position(|t| t.0 == name).unwrap_or(0);
        let names: Vec<_> = tabs.iter().map(|t| (t.0, None)).collect();
        if let Some(i) = widgets::tabs(ui, &names, open) {
            open = i;
            // another clip opens on the same tab when it has it
            ui.data_mut(|d| d.insert_temp(id, tabs[i].0));
        }
        body = tabs.get(open).copied();
    }
    // cropping is for the clip and the tab it was switched on for
    let on = egui::Id::unique("cropping");
    let what = (sel.ids.clone(), body.map_or("", |b| b.0));
    if ui.data(|d| d.get_temp::<(BTreeSet<Id>, &str)>(on)).is_some_and(|old| old != what) {
        ed.cropping = false;
    }
    ui.data_mut(|d| d.insert_temp(on, what));
    ed.cropping |= std::mem::take(&mut ed.start_crop);
    // the outline of a shape is there on every tab
    let mask = ed.masking.on.is_some_and(|on| on.1.0 != SHAPE);
    if mask && body.is_none_or(|b| b.0 != effects::TAB && !b.0.starts_with(['V', 'P'])) {
        ed.masking.close();
    }
    if body.is_none_or(|b| b.0 != trace::TAB) {
        (ed.tracing.pick, ed.tracing.open) = (None, None);
    }
    egui::ScrollArea::vertical().id_salt(body.map_or("", |b| b.0)).auto_shrink(false).show(ui, |ui| {
        // a very wide panel does not need sliders of a metre
        // the bar on the right has a place of its own
        ui.set_max_width((ui.available_width() - 6.0).min(480.0));
        if ed.sel.is_empty() {
            project::show(ed, ui);
        } else {
            match body {
                // a field that is being typed in must not carry over to the next selection
                Some((name, show)) => drop(ui.push_id((name, sel.ids.first()), |ui| show(ed, ui, &sel))),
                None => drop(ui.weak(t!("This track is locked. Unlock it to change the clip."))),
            }
        }
        ui.add_space(12.0);
    });
    ed.focus_text = false;
}

/// what is selected, with a small picture, and what can be done with all its values at once
fn title(ed: &mut Editor, ui: &mut egui::Ui, sel: &Sel) {
    let p = ed.p.clone();
    let clips: Vec<&Clip> = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| ed.sel.contains(&c.id)).collect();
    let Some(&first) = clips.first() else { return };
    let mut rect = row::line(ui, 36.0);
    // the name is worth more than the picture
    let pic = if rect.width() < 260.0 { Rect::NOTHING } else { row::take(&mut rect, 58.0).with_max_x(rect.left() - row::GAP) };
    let pic = Rect::from_center_size(pic.center(), vec2(58.0, 33.0));
    let paint = ui.painter().with_clip_rect(pic.intersect(ui.clip_rect()));
    let media = p.media_of(first);
    let strip = ed.tiles(first).filter(|_| media.is_none_or(|m| m.video));
    let (fill, sign, kind) = match (&first.kind, media) {
        (Kind::Text(_), _) if text::is_emoji(first) => (theme::TEXT_CLIP, icons::SMILEY, t!("Emoji")),
        (Kind::Text(_), _) => (theme::TEXT_CLIP, icons::TEXT_T, t!("Text")),
        (Kind::Adjust, _) => (theme::ADJUST_CLIP, icons::CIRCLE_HALF, t!("Works on everything below")),
        (Kind::Visual(_), _) => (theme::AUDIO_CLIP, icons::WAVEFORM, t!("Visualiser")),
        (Kind::Controller, _) => (theme::CONTROLLER, icons::ARROWS_OUT_CARDINAL, t!("Controller")),
        (Kind::Camera(_), _) => (theme::CONTROLLER, icons::VIDEO_CAMERA, t!("Camera")),
        (Kind::Light(_), _) => (theme::CONTROLLER, icons::LIGHTBULB, t!("Light")),
        (Kind::Material(_), _) => (theme::MATERIAL_CLIP, icons::SWATCHES, t!("Material")),
        (_, Some(m)) if m.is_line() => (theme::VIDEO_CLIP, icons::STACK, t!("Compound clip")),
        (Kind::Shape(s), _) if s.is_drawing() => (theme::MATERIAL_CLIP, icons::SCRIBBLE, t!("Drawing")),
        (Kind::Shape(_), _) => (theme::MATERIAL_CLIP, icons::SHAPES, t!("Shape")),
        (_, Some(m)) if !m.video => (theme::AUDIO_CLIP, icons::WAVEFORM, t!("Sound")),
        (_, Some(m)) if m.still => (theme::VIDEO_CLIP, icons::IMAGE, t!("Picture")),
        _ => (theme::VIDEO_CLIP, icons::FILM_STRIP, t!("Video")),
    };
    paint.rect_filled(pic, theme::ROUND, if strip.is_some() { theme::BACK } else { fill });
    match strip {
        Some(tiles) => {
            let aspect = tiles.strip.aspect;
            let k = (pic.width() / aspect).min(pic.height());
            let at = Rect::from_center_size(pic.center(), vec2(k * aspect, k));
            let (tex, uv) = tiles.at(0.0, 0.0, pic.width());
            paint.image(tex, at, uv, egui::Color32::WHITE);
        }
        None => icons::paint(&paint, pic.center(), sign, 18.0, theme::TEXT, false),
    }
    if !sel.ids.is_empty() {
        attributes::menu(ed, ui, &mut rect, sel);
        let (off, _) = sel.same(|c| c.off);
        let area = Rect::from_center_size(rect.right_center() - vec2(13.0, 0.0), vec2(26.0, theme::ROW));
        rect.max.x = area.left();
        let sign = if off { icons::EYE_SLASH } else { icons::EYE };
        let r = icon_at(ui, area, ui.scope_id().with("on or off"), sign, off.then_some(true), "On or off");
        if r.on_hover_text(tip(ed, Action::OnOff)).clicked() {
            ed.act(Action::OnOff);
        }
    }
    rect.min.x += 6.0;
    let (name, about) = match clips[..] {
        [c] => (
            p.shown(c).to_string(),
            format!("{}{}, {}", if c.off { t!("Off. ") } else { "" }, crate::lang::text_in("tab", kind), length(p.fps.secs(c.len))),
        ),
        _ => (tf!("{} clips", clips.len()), t!("Changes go to all of them").into()),
    };
    let upper = rect.with_max_y(rect.top() + 21.0);
    if sel.ids.is_empty() {
        elide(ui.painter(), upper.left_center(), rect.width(), &name, theme::strong(theme::BODY.size), theme::TEXT);
    } else {
        rename(ed, ui, upper, sel, &name);
        // the colour stands before the kind of clip
        let dot = Rect::from_min_size(rect.left_top() + vec2(-3.0, 19.0), vec2(16.0, 16.0));
        let r = ui.interact(dot, ui.scope_id().with("colour"), egui::Sense::click()).on_hover_text(t!("Colour on the timeline"));
        let (color, mixed) = sel.same(|c| c.color);
        let line = egui::Stroke::new(1.0, if r.hovered() { theme::TEXT } else { theme::DIM });
        let fill = color.filter(|_| !mixed).map_or(egui::Color32::TRANSPARENT, theme::rgb);
        ui.painter().rect(dot.shrink(3.0), theme::ROUND, fill, line, egui::StrokeKind::Inside);
        egui::Popup::menu(&r).show(|ui| {
            if let Some(new) = colors(ui, (!mixed).then_some(color)) {
                sel.change(ed, |c| c.color = new);
                ui.close();
            }
        });
        rect.min.x += 17.0;
    }
    elide(ui.painter(), rect.left_top() + vec2(0.0, 27.0), rect.width(), &about, theme::SMALL, theme::DIM);
}

/// The name of the clip. A click makes a field of it, an empty name goes back to that of the file.
fn rename(ed: &mut Editor, ui: &mut egui::Ui, rect: Rect, sel: &Sel, name: &str) {
    let id = typed();
    if std::mem::take(&mut ed.focus_name) {
        let own = sel.same(|c| c.name.clone());
        let text = if sel.ids.len() == 1 {
            name.into()
        } else if own.1 {
            String::new()
        } else {
            own.0
        };
        ui.data_mut(|d| d.insert_temp::<Typed>(id, (sel.ids.clone(), text)));
        ui.memory_mut(|m| m.request_focus(id.with("field")));
        let mut all = egui::text_edit::TextEditState::default();
        all.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(9999))));
        all.store(ui.ctx(), id.with("field"));
    }
    let Some((ids, mut text)) = ui.data(|d| d.get_temp::<Typed>(id)).filter(|t| t.0 == sel.ids) else {
        let r = ui.interact(rect, id.with("name"), egui::Sense::click());
        if r.hovered() {
            ui.painter().rect_filled(rect.expand2(vec2(3.0, 0.0)), theme::ROUND, theme::RAISED);
        }
        elide(ui.painter(), rect.left_center(), rect.width(), name, theme::strong(theme::BODY.size), theme::TEXT);
        let r = r.on_hover_cursor(egui::CursorIcon::Text).on_hover_text(format!("{name}\n{}", tip(ed, Action::Rename)));
        ed.focus_name = r.clicked();
        return;
    };
    let field = egui::TextEdit::singleline(&mut text).id(id.with("field")).hint_text(t!("Name")).char_limit(200);
    // a child, or the rows below would jump
    let area = rect.expand2(vec2(3.0, 0.0));
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(area));
    inside.spacing_mut().interact_size.y = area.height();
    let r = inside.put(area, field.margin(egui::Margin::symmetric(3, 1)));
    if !r.lost_focus() {
        ui.data_mut(|d| d.insert_temp::<Typed>(id, (ids, text)));
        return;
    }
    ui.data_mut(|d| d.insert_temp::<Typed>(id, (ids, text)));
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.data_mut(|d| d.remove_temp::<Typed>(id));
    }
    give_name(ed, ui);
}

/// the clips that are being renamed and what was typed so far
type Typed = (BTreeSet<Id>, String);
fn typed() -> egui::Id {
    egui::Id::unique("clip name")
}

fn give_name(ed: &mut Editor, ui: &egui::Ui) {
    let Some((ids, text)) = ui.data_mut(|d| d.remove_temp::<Typed>(typed())) else { return };
    let text = text.trim();
    if ids.len() > 1 && text.is_empty() {
        return; // they had different names, nothing was typed
    }
    let p = ed.p.clone();
    // the only clip of a timeline: they are one thing to whoever made it, so both get the name
    let line = |c: &Clip| p.media_of(c).filter(|m| m.is_line() && p.uses(m.id) == 1).map(|m| m.id);
    if let Some(id) = ids.first().filter(|_| ids.len() == 1 && !text.is_empty()).and_then(|id| line(p.clip(*id)?)) {
        let p = ed.edit();
        p.media.iter_mut().filter(|m| m.id == id).for_each(|m| m.name = text.into());
        ids.iter().for_each(|id| p.clip_mut(*id).into_iter().for_each(|c| c.name.clear()));
        return;
    }
    Sel { p: p.clone(), ids }.change(ed, |c| {
        let plain = Clip { name: String::new(), ..c.clone() };
        c.name = if text == p.shown(&plain) { String::new() } else { text.into() };
    });
}
