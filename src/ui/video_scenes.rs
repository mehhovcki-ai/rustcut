//! Review hard cuts in one clip before splitting it or marking the changes.
#[cfg(test)]
mod tests;

use crate::media::{SceneChange, scene_changes};
use crate::model::*;
use crate::render;
use crate::ui::transport::timecode;
use crate::ui::widgets::{big, main, window};
use crate::ui::{Editor, Msg, theme};
use eframe::egui::{self, Ui, vec2};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

pub struct Review {
    before: Arc<Project>,
    id: Id,
    progress: Arc<AtomicI64>,
    found: Option<Vec<SceneChange>>,
    threshold: f32,
    skipped: BTreeSet<i64>,
}

enum Choice {
    Split,
    Mark,
    Cancel,
}

const SELECT: &str = "Select one video clip on the timeline first";

fn target(p: &Project, id: Id) -> Result<(&Clip, &Media), &'static str> {
    let (t, i) = p.find(id).ok_or(SELECT)?;
    let track = &p.tracks[t];
    let c = &track.clips[i];
    let m = p.media_of(c).filter(|m| m.video && !m.still && !m.is_line() && track.kind == TrackKind::Video).ok_or(SELECT)?;
    if track.lock {
        return Err("Unlock the video track first");
    }
    if c.group.is_some() {
        return Err("Ungroup this clip before looking for scene changes");
    }
    if c.freeze || c.len < 4 {
        return Err("Choose a moving clip at least four frames long");
    }
    if c.bent() || c.between != Between::Repeat {
        return Err("Use a constant speed and Repeat frames to find scene changes");
    }
    Ok((c, m))
}

impl Editor {
    pub fn find_scenes(&mut self) {
        if self.scenes.is_some() {
            return self.say("Close the current scene search first");
        }
        let Some(&id) = self.sel.first().filter(|_| self.sel.len() == 1) else { return self.say(SELECT) };
        let (c, m) = match target(&self.p, id) {
            Ok(pair) => pair,
            Err(e) => return self.say(e),
        };
        let (spec, len, fps) = (render::spec(&self.p, c, m, (64, 36)), c.len, m.fps);
        let review =
            Review { before: self.p.clone(), id, progress: Arc::default(), found: None, threshold: 16.0, skipped: BTreeSet::new() };
        // Only the open window owns this counter. Closing or replacing it stops the
        // decoder and tells a late answer that it no longer has a window to fill.
        let job = Arc::downgrade(&review.progress);
        self.scenes = Some(review);
        self.spawn(move || {
            let result = scene_changes(spec, len, fps, |k| {
                let Some(progress) = job.upgrade() else { return false };
                progress.store(k, Ordering::Relaxed);
                true
            });
            Msg::Do(Box::new(move |ed| {
                let Some(review) = ed.scenes.as_mut().filter(|r| job.ptr_eq(&Arc::downgrade(&r.progress))) else { return };
                match result {
                    Ok(found) => review.found = Some(found),
                    Err(e) => {
                        ed.scenes = None;
                        ed.complain(e);
                    }
                }
            }))
        });
    }
}

impl Review {
    /// Other work may continue while looking, but never put cuts on a moved, replaced or retimed clip.
    fn current(&self, p: &Arc<Project>) -> bool {
        if Arc::ptr_eq(&self.before, p) {
            return true;
        }
        let Ok((c, m)) = target(p, self.id) else { return false };
        self.before.open == p.open
            && self.before.fps == p.fps
            && self.before.clip(self.id) == Some(c)
            && self.before.media_of(c).is_some_and(|old| old.path == m.path)
    }

    fn panel(&mut self, ed: &mut Editor, ui: &mut Ui) -> Option<Choice> {
        let c = self.before.clip(self.id)?;
        ui.add(egui::Label::new(self.before.called(c)).truncate());
        let Some(found) = &self.found else {
            let progress = self.progress.load(Ordering::Relaxed) as f32 / c.len as f32;
            ui.weak("Looking for hard cuts in the original footage");
            ui.add(egui::ProgressBar::new(progress).show_percentage());
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            return ui.add(big("Cancel")).clicked().then_some(Choice::Cancel);
        };

        ui.horizontal(|ui| {
            ui.label("Sensitivity");
            for (name, threshold) in [("Low", 28.0), ("Normal", 16.0), ("High", 8.0)] {
                ui.selectable_value(&mut self.threshold, threshold, name);
            }
        });
        let cuts: Vec<i64> = found.iter().filter(|x| x.strength >= self.threshold).map(|x| x.at).collect();
        if cuts.is_empty() {
            ui.weak(if found.is_empty() { "No hard cuts found." } else { "No cuts at this sensitivity. Try a higher one." });
            return ui.add(big("Close")).clicked().then_some(Choice::Cancel);
        }
        ui.weak("Check both sides of each cut in the player.");
        egui::ScrollArea::vertical().max_height(190.0).show_rows(ui, theme::ROW, cuts.len(), |ui, rows| {
            for i in rows {
                let at = cuts[i];
                let t = c.start + at;
                ui.horizontal(|ui| {
                    let mut include = !self.skipped.contains(&at);
                    if ui.checkbox(&mut include, timecode(self.before.fps, t)).changed() {
                        if include {
                            self.skipped.remove(&at);
                        } else {
                            self.skipped.insert(at);
                        }
                    }
                    for (name, frame) in [("Before", t - 1), ("After", t)] {
                        if ui.button(name).clicked() {
                            ed.play(0.0);
                            ed.seek(frame);
                        }
                    }
                });
            }
        });
        let n = cuts.iter().filter(|t| !self.skipped.contains(t)).count();
        ui.weak(format!("{n} of {} selected", cuts.len()));
        let mut choice = None;
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(n > 0, main("Split clip")).clicked() {
                choice = Some(Choice::Split);
            }
            if ui.add_enabled(n > 0, big("Add clip markers")).clicked() {
                choice = Some(Choice::Mark);
            }
            if ui.add(big("Cancel")).clicked() {
                choice = Some(Choice::Cancel);
            }
        });
        choice
    }

    fn finish(self, ed: &mut Editor, choice: Choice) {
        let Some(found) = self.found else { return };
        let Some(c) = self.before.clip(self.id) else { return };
        let cuts = found.into_iter().filter(|x| x.strength >= self.threshold && !self.skipped.contains(&x.at)).map(|x| x.at);
        match choice {
            Choice::Split => {
                let p = ed.edit();
                // Splitting normally copies all markers, even the ones outside each piece.
                // After marking a long film, storing every marker on every shot would be quadratic.
                let mut marks = std::mem::take(&mut p.clip_mut(self.id).unwrap().marks);
                marks.sort_by_key(|m| m.t);
                let mut n = 0;
                // The original id stays on the left, so it always contains the next cut.
                for t in cuts.rev() {
                    let Some(right) = p.split(self.id, c.start + t) else { continue };
                    let rest = marks.split_off(marks.partition_point(|m| m.t < t));
                    let clip = p.clip_mut(right).unwrap();
                    clip.marks = rest;
                    clip.marks.iter_mut().for_each(|m| m.t -= t);
                    n += 1;
                }
                p.clip_mut(self.id).unwrap().marks = marks;
                ed.say(format!("Split the clip into {} scenes", n + 1));
            }
            Choice::Mark => {
                let Some(clip) = ed.edit().clip_mut(self.id) else { return };
                let existing: BTreeSet<_> = clip.marks.iter().map(|m| m.t).collect();
                let before = clip.marks.len();
                // Keep user markers and chapter names. An automatic name would hide unnamed chapters.
                for t in cuts.filter(|t| !existing.contains(t)) {
                    clip.marks.push(Marker { t, color: theme::MARKERS[2], note: "Scene change".into(), ..Default::default() });
                }
                let n = clip.marks.len() - before;
                match n {
                    0 => ed.say("These cuts already have clip markers"),
                    1 => ed.say("Added one scene marker"),
                    _ => ed.say(format!("Added {n} scene markers")),
                }
            }
            Choice::Cancel => {}
        }
    }
}

pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let Some(mut review) = ed.scenes.take() else { return };
    if !review.current(&ed.p) {
        return ed.say("The clip changed. Find scene changes again to use the new clip.");
    }
    let (mut open, mut choice) = (true, None);
    let at = ctx.content_rect().left_top() + vec2(16.0, 52.0);
    window(ctx, "Find scene changes", "scene changes", &mut open, 326.0, Some(at), |ui| {
        choice = review.panel(ed, ui);
    });
    if open {
        match choice {
            Some(choice) => review.finish(ed, choice),
            None => ed.scenes = Some(review),
        }
    }
}
