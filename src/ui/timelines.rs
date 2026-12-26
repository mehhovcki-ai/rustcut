//! Open the timeline inside a compound clip and switch between edits in this project.
use crate::model::*;
use crate::ui::Editor;
use eframe::egui::{self, Ui};

fn switch(ed: &mut Editor, line: Id) {
    if ed.p.open == line || !ed.p.media(line).is_some_and(Media::is_line) {
        return;
    }
    ed.play(0.);
    ed.edit().open_line(line);
    ed.changed_timeline();
}

impl Editor {
    /// A timeline's frame, selection and tools have no meaning in another timeline.
    pub(super) fn changed_timeline(&mut self) {
        self.sel.clear();
        self.review = None;
        self.scenes = None;
        self.search = None;
        self.report = Default::default();
        self.pasting = None;
        self.pipette = None;
        self.trial = None;
        self.cropping = false;
        self.capture = false;
        self.source_focus = false;
        self.skim = None;
        self.play(0.);
        self.seek(0);
        self.zoom_fit = true;
    }
}

pub(super) fn menu(ed: &mut Editor, ui: &mut Ui) {
    ui.menu_button("Timelines", |ui| {
        ui.set_min_width(210.);
        if ed.recording() || ed.importing > 0 {
            ui.weak("Finish recording or importing first");
            return;
        }
        let p = ed.p.clone();
        let selection = ed.selected();
        let selected = selection.iter().filter_map(|&id| p.clip(id));
        let inside = selected.clone().filter_map(|c| p.media_of(c).filter(|m| m.is_line())).collect::<Vec<_>>();
        let unlocked = !selection.is_empty() && selection.iter().all(|&id| p.find(id).is_some_and(|(t, _)| !p.tracks[t].lock));
        if ui
            .add_enabled(unlocked, egui::Button::new("Make compound clip"))
            .on_disabled_hover_text("Select clips on unlocked tracks")
            .clicked()
        {
            ed.play(0.);
            match ed.edit().make_compound(&selection) {
                Ok((id, left_out)) => {
                    ed.sel = [id].into();
                    if left_out {
                        ed.say("Longer layers were left outside the compound clip");
                    }
                }
                Err(reason) => ed.say(reason),
            }
            ui.close();
        }
        if ui.add_enabled(inside.len() == 1, egui::Button::new("Edit inside")).clicked() {
            switch(ed, inside[0].id);
            ui.close();
        }
        let shared = inside.iter().any(|m| p.uses(m.id) > 1);
        if ui
            .add_enabled(unlocked && shared, egui::Button::new("Make independent"))
            .on_hover_text("Give selected copies separate timelines so editing one leaves the others alone")
            .clicked()
        {
            ed.edit().make_independent(&selection);
            ui.close();
        }
        if ui
            .add_enabled(unlocked && !inside.is_empty(), egui::Button::new("Take apart"))
            .on_hover_text("Put the inner clips back here. Effects and transforms on the compound itself will be discarded.")
            .clicked()
        {
            ed.play(0.);
            ed.sel = ed.edit().take_apart(&selection);
            ui.close();
        }
        ui.separator();
        if ui.button("New timeline").clicked() {
            let id = ed.edit().new_line();
            switch(ed, id);
            ui.close();
        }
        if p.open == 0 {
            return;
        }
        if ui.button("Duplicate timeline").clicked() {
            if let Some(id) = ed.edit().copy_line(p.open) {
                switch(ed, id);
            }
            ui.close();
        }
        ui.separator();
        let way = p.way_in();
        let crumb = way.iter().filter_map(|&id| p.media(id).map(|m| m.name.as_str())).collect::<Vec<_>>().join("  ›  ");
        ui.add(egui::Label::new(egui::RichText::new(crumb).weak()).truncate());
        egui::ScrollArea::vertical().max_height(240.).show(ui, |ui| {
            for m in p.media.iter().filter(|m| m.is_line()) {
                ui.push_id(m.id, |ui| {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(m.id == p.open, &m.name).clicked() {
                            switch(ed, m.id);
                            ui.close();
                        }
                        if m.id != p.open
                            && ui.button("Add clip").on_hover_text("Insert this timeline as a compound clip at the playhead").clicked()
                        {
                            if let Some(reason) = p.refuses(m.id) {
                                ed.say(reason);
                            } else {
                                ed.play(0.);
                                crate::ui::library::media::add(ed, m.id);
                            }
                            ui.close();
                        }
                    })
                });
            }
        });
    });
}
