//! Record only timeline commands. Files, dialogs, playback and actions in other panels stay out.
use crate::ui::{Action, Editor};
use eframe::egui;

#[derive(Default)]
pub struct Macros {
    saved: Vec<Action>,
    recording: Option<Vec<Action>>,
}

impl Macros {
    pub fn remember(&mut self, a: Action) {
        use Action::*;
        let Some(steps) = &mut self.recording else { return };
        match a {
            SelectAll | SelectBefore | SelectAfter | SelectBeforeHere | SelectAfterHere | SameFile | SameColour | SameEffect | Delete
            | RippleDelete | CloseGaps | CloseAllGaps | Duplicate | Split | Freeze | TrimStart | TrimEnd | AddText | AddAdjustment
            | Group | Ungroup | OnOff | SeparateSounds | SeparateSides | DetachAudio | Start | End | JumpBack | JumpForward | StepBack
            | StepForward | PrevCut | NextCut | Marker | ClipMarker | PrevMarker | NextMarker | RangeIn | RangeOut | RangeClear
            | Extract | Lift | NextTake => steps.push(a),
            _ => {}
        }
    }

    pub fn active(&self) -> bool {
        self.recording.is_some()
    }
}

impl Editor {
    pub fn toggle_macro(&mut self) {
        if let Some(steps) = self.macros.recording.take() {
            if steps.is_empty() {
                self.say("No timeline commands recorded. Your previous macro is unchanged");
            } else {
                self.say(format!("Saved {} commands for this session", steps.len()));
                self.macros.saved = steps;
            }
        } else {
            self.macros.recording = Some(Vec::new());
            self.say("Recording timeline commands. Use Tools > Macros to finish");
        }
    }

    pub fn replay_macro(&mut self) {
        if self.macros.active() || self.macros.saved.is_empty() {
            return self.say("Record and finish a macro first");
        }
        // Dispatch directly to the timeline, independent of which panel last held keyboard focus.
        self.play(0.0);
        for a in self.macros.saved.clone() {
            self.timeline_action(a);
        }
        // The normal end-of-frame settle creates one undo step for the entire replay.
    }
}

pub fn menu(ed: &mut Editor, ui: &mut egui::Ui) {
    ui.menu_button("Macros", |ui| {
        let active = ed.macros.active();
        let label = if active { "Finish recording" } else { "Record timeline commands" };
        if ui.button(label).clicked() {
            ed.act(Action::RecordMacro);
            ui.close();
        }
        if active {
            if ui.button("Discard recording").clicked() {
                ed.macros.recording = None;
                ui.close();
            }
        } else if ui.add_enabled(!ed.macros.saved.is_empty(), egui::Button::new("Replay macro")).clicked() {
            ed.act(Action::ReplayMacro);
            ui.close();
        }
        ui.separator();
        ui.set_max_width(285.0);
        ui.weak(
            "Only timeline commands, including navigation. Drags, typed values and dialogs are skipped. Kept until you close the editor.",
        );
        let steps = ed.macros.recording.as_ref().unwrap_or(&ed.macros.saved);
        egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
            for (i, a) in steps.iter().enumerate() {
                ui.label(format!("{}. {}", i + 1, a.info().0));
            }
        });
    });
}

#[test]
fn replay_uses_the_current_playhead_and_is_one_edit() {
    let mut ed = Editor::new(Default::default(), crate::render::Renderer::new(crate::render::Gpu::headless().unwrap()));
    use Action::*;
    ed.act(RecordMacro);
    ed.act(Marker);
    ed.act(JumpForward);
    ed.act(Marker);
    ed.act(RecordMacro);
    ed.settle();
    assert_eq!(ed.macros.saved, [Marker, JumpForward, Marker]);
    ed.seek(90);
    ed.act(ReplayMacro);
    ed.settle();
    let marks = |ed: &Editor| ed.p.markers.iter().map(|m| m.t).collect::<Vec<_>>();
    assert_eq!(marks(&ed), [0, 30, 90, 120]);
    ed.act(Undo);
    assert_eq!(marks(&ed), [0, 30]);
    ed.act(RecordMacro);
    for a in [Open, Import, SaveAs, Export, Record, ReplayMacro, RecordMacro, Undo] {
        ed.macros.remember(a);
    }
    ed.act(RecordMacro);
    assert_eq!(ed.macros.saved, [Marker, JumpForward, Marker]);
}
