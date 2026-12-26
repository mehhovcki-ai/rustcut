mod list;
mod ops;
mod plot;
#[cfg(test)]
mod tests;
mod timing;
mod tools;

use crate::model::*;
use crate::ui::widgets::{empty, icons};
use crate::ui::{Action, Editor, theme};
use eframe::egui::{self, Align2, Color32, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use ops::Sel;
use std::collections::BTreeSet;

const ROW: f32 = 24.0;
const RULER: f32 = 22.0;

/// What the panel remembers between frames.
#[derive(Default)]
pub struct View {
    /// the last click was in this panel, so the keyboard means keys and not clips
    focus: bool,
    /// the pass this panel was last drawn in, a hidden panel gets no keys
    drawn: u64,
    pub clipboard: Vec<ops::Copied>,
    sel: Sel,
    curves: bool,
    speed: bool,
    /// also list values without keys
    all: bool,
    hidden: BTreeSet<Slot>,
    clips: Vec<Id>,
    /// Pixels per frame and the first frame on screen, counted from the first clip. Only used once `zoomed`.
    scale: f32,
    scroll: f64,
    zoomed: bool,
    /// where the playhead was the last time
    seen: i64,
    top: f32,
    /// share of the width the list takes
    list: Option<f32>,
    /// lowest and highest number on screen in the curves, stands still during a drag
    range: (f32, f32),
    drag: Option<plot::Drag>,
    /// frames between clips and who goes first, for keys of several clips
    after: (i64, Order),
    /// what the right click was on
    target: Option<(Id, Slot)>,
}

#[derive(Debug)]
enum What {
    Clip(String),
    /// the values of this effect come next
    Effect(String),
    Value(Slot),
    /// this many values are not shown
    More(usize),
    /// the clip has a ready-made animation, which moves it without keys
    Motion,
}

/// one line of the list
struct Line {
    clip: Id,
    start: i64,
    len: i64,
    locked: bool,
    what: What,
}

impl Line {
    fn slot(&self) -> Option<Slot> {
        if let What::Value(p) = self.what { Some(p) } else { None }
    }
}

impl View {
    /// another project is opened
    pub fn forget(&mut self) {
        let clipboard = std::mem::take(&mut self.clipboard);
        let View { curves, speed, all, list, after, .. } = *self;
        *self = View { clipboard, curves, speed, all, list, after, ..Default::default() };
    }
}

impl View {
    fn lines(&self, p: &Project) -> Vec<Line> {
        let mut out = vec![];
        let keyed = |c: &Clip, v: &Slot| c.anim_at(*v).is_some_and(|a| !a.keys.is_empty());
        let clips: Vec<(&Clip, Vec<Slot>)> = self.clips.iter().filter_map(|&id| Some((p.clip(id)?, ops::values(p, id)))).collect();
        // an empty list would leave nothing to click on
        let all = self.all || !clips.iter().any(|(c, v)| v.iter().any(|v| keyed(c, v)));
        let mut more = 0;
        for (c, values) in &clips {
            let locked = p.find(c.id).is_some_and(|(t, _)| p.tracks[t].lock);
            let mut add = |what| out.push(Line { clip: c.id, start: c.start, len: c.len, locked, what });
            if clips.len() > 1 {
                add(What::Clip(p.shown(c).into()));
            }
            // the values of the clip itself, then those of one effect after the other
            let of = |s: &Slot| match s {
                Slot::Clip(_) => (0, 0, 0),
                Slot::Effect(id, ..) => (1, *id, 0),
                Slot::Sound(id, _) => (2, *id, 0),
                Slot::Mask(at, ..) | Slot::Path(at, ..) => (3, at.0, at.1),
            };
            for values in values.chunk_by(|a, b| of(a) == of(b)) {
                let (with, without): (Vec<Slot>, Vec<Slot>) = values.iter().partition(|v| keyed(c, v));
                more += without.len();
                let name = match of(&values[0]) {
                    (1, id, _) => c.effect(id).and_then(|e| e.kind()).map(|k| t!(k.name).to_string()),
                    (3, of, id) => c.mask((of, id)).map(|m| tf!("Mask: {}", t!(m.shape.name()))),
                    (_, id, _) => c.sound_effect(id).map(|e| t!(e.fx.name()).to_string()),
                };
                name.filter(|_| all || !with.is_empty()).into_iter().for_each(|name| add(What::Effect(name)));
                with.iter().chain(without.iter().filter(|_| all)).for_each(|v| add(What::Value(*v)));
            }
            if !locked && When::ALL.iter().any(|w| !c.moves(*w).is_empty()) {
                add(What::Motion);
            }
        }
        if let Some((c, _)) = clips.first()
            && (more > 0 && !all || self.all)
        {
            out.push(Line { clip: c.id, start: c.start, len: c.len, locked: false, what: What::More(if all { 0 } else { more }) });
        }
        out
    }

    /// what a command does here, false when it is not for keyframes
    fn act(&mut self, ed: &mut Editor, a: Action) -> bool {
        match a {
            Action::Copy | Action::Cut => {
                if self.sel.is_empty() {
                    // cutting the clip away because no key was selected would be a nasty surprise
                    return a == Action::Cut;
                }
                self.clipboard = ops::copy(&ed.p, &self.clips, &self.sel);
                ed.clipboard = None;
                ed.ctx.copy_text("rustcut keyframes".into());
                if a == Action::Cut {
                    self.act(ed, Action::Delete);
                }
            }
            Action::Paste => {
                let head = ed.head();
                self.sel = ops::paste(ed.edit(), &self.clips, &self.clipboard, head);
                // the new keys are selected now, so Delete has to mean them and not the clip
                self.focus = true;
            }
            Action::Delete => {
                if !self.sel.is_empty() {
                    ops::delete(ed.edit(), &std::mem::take(&mut self.sel));
                }
            }
            Action::SelectAll => {
                let lines = self.lines(&ed.p);
                let values = lines.iter().filter_map(|l| Some((l.clip, l.slot()?)));
                self.sel = values.filter(|v| !self.curves || !self.hidden.contains(&v.1)).flat_map(|v| keys_of(&ed.p, v)).collect();
            }
            // Escape closes the menu, that is enough
            Action::Deselect if egui::Popup::is_any_open(&ed.ctx) => {}
            Action::Deselect if !self.sel.is_empty() => self.sel.clear(),
            _ => return false,
        }
        true
    }

    fn show(&mut self, ed: &mut Editor, ui: &mut Ui) {
        self.drawn = ui.ctx().cumulative_pass_nr();
        let area = ui.max_rect();
        ui.set_clip_rect(area.intersect(ui.clip_rect()));
        // a click in a menu above this panel does not count
        if let Some(pos) = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten())
            && ui.ctx().layer_id_at(pos).is_none_or(|l| l == ui.layer_id())
        {
            self.focus = area.contains(pos);
            // the space bar plays the project then, as after a click in the timeline
            ed.source_focus &= !self.focus;
        }

        let clips = selected(ed);
        if clips != self.clips {
            (self.clips, self.zoomed, self.top) = (clips, false, 0.0);
        }
        if self.clips.is_empty() {
            self.sel.clear();
            empty(ui, area, icons::DIAMOND, "Select a clip to see and change its keyframes.", "");
            return;
        }

        let (bar, body) = area.split_top_bottom_at_y(area.top() + 34.0);
        let mut inside = ui.new_child(
            UiBuilder::new().id_salt("bar").max_rect(bar.shrink2(vec2(6.0, 3.0))).layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        self.bar(ed, &mut inside);

        let split = body.left() + body.width() * self.list.unwrap_or(((95.0 + 135.0 * crate::lang::now().room) / body.width()).min(0.58));
        let (list, plot) = body.split_left_right_at_x(split.round());
        let edge = Rect::from_x_y_ranges(split - 3.0..=split + 3.0, body.y_range());

        let lines = self.lines(&ed.p);
        self.top = self.top.clamp(0.0, (lines.len() as f32 * ROW - (body.height() - RULER)).max(0.0));
        self.plot(ed, ui, plot, &lines);
        self.list(ed, ui, list, &lines);

        ui.painter().vline(split.round(), body.y_range(), egui::Stroke::new(1.0, theme::LINE));
        ui.painter().hline(area.x_range(), body.top(), egui::Stroke::new(1.0, theme::LINE));
        let edge = ui.interact(edge, ui.scope_id().with("split"), Sense::drag()).on_hover_and_drag_cursor(egui::CursorIcon::ResizeColumn);
        if let (true, Some(pos)) = (edge.dragged(), edge.interact_pointer_pos()) {
            self.list = Some(((pos.x - body.left()) / body.width()).clamp((100.0 / body.width()).min(0.5), 0.75));
        }
    }
}

/// the selected clips in the order they are played
fn selected(ed: &Editor) -> Vec<Id> {
    let mut clips: Vec<(i64, Id)> = ed.sel.iter().filter_map(|&id| Some((ed.p.clip(id)?.start, id))).collect();
    clips.sort();
    clips.into_iter().map(|c| c.1).collect()
}

fn keys_of(p: &Project, (id, slot): (Id, Slot)) -> impl Iterator<Item = (Id, Slot, i64)> + '_ {
    let a = p.clip(id).and_then(|c| c.anim_at(slot));
    a.into_iter().flat_map(move |a| a.keys.iter().map(move |k| (id, slot, k.t)))
}

fn text(ui: &Ui, clip: Rect, pos: egui::Pos2, align: Align2, s: impl ToString, c: Color32) -> Rect {
    ui.painter_at(clip.intersect(ui.clip_rect())).text(pos, align, s, theme::BODY, c)
}

impl Editor {
    /// Called before every command: the keyframes panel takes the ones meant for keys.
    pub fn keys_act(&mut self, a: Action) -> bool {
        let mut v = std::mem::take(&mut self.keys);
        let used = if a == Action::Paste {
            // whatever was copied last is pasted, so keys can go to a clip that was just clicked in the timeline
            v.clips = selected(self);
            let keys = !v.clipboard.is_empty();
            if keys && v.clips.is_empty() {
                self.say("Select a clip to paste the keyframes into");
            }
            keys && (v.clips.is_empty() || v.act(self, a))
        } else {
            v.focus && v.drawn + 1 >= self.ctx.cumulative_pass_nr() && v.act(self, a)
        };
        self.keys = v;
        used
    }
}

/// All keyframes of the selected clips, as rows and as curves.
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let mut v = std::mem::take(&mut ed.keys);
    v.show(ed, ui);
    ed.keys = v;
}

/// a triangle or diamond around a point
fn shape(at: egui::Pos2, r: f32, corners: &[(f32, f32)], fill: Color32, line: egui::Stroke) -> egui::Shape {
    egui::Shape::convex_polygon(corners.iter().map(|c| pos2(at.x + c.0 * r, at.y + c.1 * r)).collect(), fill, line)
}
const DIAMOND: [(f32, f32); 4] = [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)];
