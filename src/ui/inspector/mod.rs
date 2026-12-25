use crate::model::*;
use crate::ui::widgets::{self, clock, elide};
use crate::ui::{Editor, inspector_animation, theme};
use eframe::egui::{self, Sense, vec2};
use std::collections::BTreeSet;
use std::sync::Arc;

mod attributes;
mod param_row;
mod picture;
mod project;
mod sound;
mod speed;
mod text;
mod transition;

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

type Tab = (&'static str, fn(&mut Editor, &mut egui::Ui, &Sel));

/// one line per tab, always in this order
fn tabs(sel: &Sel) -> Vec<Tab> {
    let mut tabs: Vec<Tab> = vec![];
    if sel.only(text::fits).is_some() {
        tabs.push(("Text", text::show));
    }
    if sel.only(picture::fits).is_some() {
        let footage = sel.clips().any(|c| matches!(c.kind, Kind::Media(_)));
        tabs.push((if footage { "Video" } else { "Position" }, picture::show));
    }
    if sel.only(sound::fits).is_some() {
        tabs.push(("Audio", sound::show));
    }
    if sel.only(speed::fits).is_some() {
        tabs.push(("Speed", speed::show));
    }
    if sel.only(picture::fits).is_some() {
        tabs.push(("Animation", |ed, ui, sel| {
            if let Some(id) = sel.only(picture::fits).and_then(|s| s.ids.first().copied()) {
                inspector_animation::show(ed, ui, id)
            }
        }));
    }
    tabs
}

/// What is selected and everything that can be changed about it.
pub fn show(ed: &mut Editor, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 4.0;
    let sel = Sel::new(&ed.p, &ed.sel, |_, _, _| true);
    let mut body: Option<Tab> = None;
    if !sel.ids.is_empty() {
        let tabs = tabs(&sel);
        let id = egui::Id::unique("inspector tab");
        let mut name: &str = ui.data(|d| d.get_temp::<&'static str>(id)).unwrap_or("");
        if ed.focus_text {
            name = "Text";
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
    ui.add_space(4.0);
    egui::ScrollArea::vertical().id_salt(body.map_or("", |b| b.0)).auto_shrink(false).show(ui, |ui| {
        // a very wide panel does not need sliders of a metre
        ui.set_max_width(ui.available_width().min(480.0));
        if ed.sel.is_empty() {
            project::show(ed, ui);
        } else {
            title(ed, ui, &sel);
            match body {
                // a field that is being typed in must not carry over to the next selection
                Some((name, show)) => drop(ui.push_id((name, sel.ids.first()), |ui| show(ed, ui, &sel))),
                None => drop(ui.label(egui::RichText::new("This track is locked. Unlock it to change the clip.").color(theme::DIM))),
            }
        }
        ui.add_space(12.0);
    });
    ed.focus_text = false;
}

fn title(ed: &mut Editor, ui: &mut egui::Ui, sel: &Sel) {
    let clips: Vec<&Clip> = ed.p.tracks.iter().flat_map(|t| &t.clips).filter(|c| ed.sel.contains(&c.id)).collect();
    let (name, more) = match clips[..] {
        [c] => {
            let name = match &c.kind {
                Kind::Text(s) => s.text.lines().next().unwrap_or("").to_string(),
                Kind::Media(m) => ed.p.media(*m).map_or(String::new(), |m| m.name.clone()),
            };
            (name, clock(ed.p.fps.secs(c.len)))
        }
        _ => (format!("{} clips", clips.len()), String::new()),
    };
    let (mut rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    if !sel.ids.is_empty() {
        let button = rect.with_min_x(rect.right() - 24.0);
        rect.max.x = button.left() - 6.0;
        attributes::menu(ed, ui, button, sel);
    }
    let font = egui::FontId::proportional(12.0);
    let right = ui.painter().text(rect.right_center(), egui::Align2::RIGHT_CENTER, more, font, theme::DIM);
    elide(ui.painter(), rect.left_center(), right.left() - rect.left() - 8.0, &name, 14.0, theme::TEXT);
}

/// Rows that are not needed every day, folded away until someone wants them.
pub fn more(ui: &mut egui::Ui, tab: &str, rows: impl FnOnce(&mut egui::Ui)) {
    let id = egui::Id::unique(("inspector more", tab));
    let mut open = ui.data(|d| d.get_temp(id).unwrap_or(false));
    ui.add_space(4.0);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, "More"));
    if r.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    let color = if r.hovered() { theme::TEXT } else { theme::DIM };
    let paint = ui.painter();
    paint.hline(rect.x_range(), rect.top(), egui::Stroke::new(1.0, theme::LINE));
    paint.text(rect.left_center() + vec2(14.0, 0.0), egui::Align2::LEFT_CENTER, "More", egui::FontId::proportional(12.0), color);
    let c = rect.left_center() + vec2(5.0, 0.0);
    let tip = if open { [vec2(-4.0, -2.0), vec2(0.0, 2.0), vec2(4.0, -2.0)] } else { [vec2(-2.0, -4.0), vec2(2.0, 0.0), vec2(-2.0, 4.0)] };
    paint.line(tip.map(|d| c + d).to_vec(), egui::Stroke::new(1.3, color));
    if open {
        ui.push_id("more", rows);
    }
}
