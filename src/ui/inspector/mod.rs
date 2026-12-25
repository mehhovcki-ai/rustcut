use crate::model::*;
use crate::ui::media_bin::{clock, elide};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Sense, vec2};
use std::collections::BTreeSet;
use std::sync::Arc;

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

/// What is selected and everything that can be changed about it.
pub fn show(ed: &mut Editor, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 3.0;
    ui.add_space(4.0);
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        if ed.sel.is_empty() {
            project::show(ed, ui);
        } else {
            let sel = Sel::new(&ed.p, &ed.sel, |_, _, _| true);
            title(ed, ui);
            if sel.ids.is_empty() {
                ui.label(egui::RichText::new("The track is locked.").color(theme::DIM));
            } else {
                // a field that is being typed in must not carry over to the next selection
                ui.push_id(sel.ids.first(), |ui| {
                    text::show(ed, ui, &sel);
                    picture::show(ed, ui, &sel);
                    sound::show(ed, ui, &sel);
                    speed::show(ed, ui, &sel);
                    transition::show(ed, ui, &sel);
                });
            }
        }
        ui.add_space(12.0);
    });
    ed.focus_text = false;
}

fn title(ed: &Editor, ui: &mut egui::Ui) {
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
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    let font = egui::FontId::proportional(12.0);
    let right = ui.painter().text(rect.right_center(), egui::Align2::RIGHT_CENTER, more, font, theme::DIM);
    elide(ui.painter(), rect.left_center(), right.left() - rect.left() - 8.0, &name, 14.0, theme::TEXT);
}

/// a block of rows under a heading that folds it away
pub fn section(ui: &mut egui::Ui, name: &str, rows: impl FnOnce(&mut egui::Ui)) {
    let id = section_id(name);
    let mut closed = ui.data(|d| d.get_temp(id).unwrap_or(false));
    ui.add_space(4.0);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, !closed, name));
    if r.clicked() {
        closed = !closed;
        ui.data_mut(|d| d.insert_temp(id, closed));
    }
    let color = if r.hovered() { theme::TEXT } else { theme::DIM };
    let paint = ui.painter();
    paint.hline(rect.x_range(), rect.top(), egui::Stroke::new(1.0, theme::LINE));
    paint.text(rect.left_center(), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(13.0), theme::TEXT);
    let c = rect.right_center() - vec2(7.0, 0.0);
    let tip = if closed { [vec2(-2.0, -4.0), vec2(2.0, 0.0), vec2(-2.0, 4.0)] } else { [vec2(-4.0, -2.0), vec2(0.0, 2.0), vec2(4.0, -2.0)] };
    paint.line(tip.map(|d| c + d).to_vec(), egui::Stroke::new(1.3, color));
    if !closed {
        ui.push_id(name, rows);
    }
}

fn section_id(name: &str) -> egui::Id {
    egui::Id::unique(("inspector section", name))
}
