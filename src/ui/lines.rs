//! Compound clips and other timelines in the window: going into one and back, the line that says where one is, and small
//! pictures of them. model/timeline.rs has what they are.
use crate::lock::{Mutex, caught};
use crate::media::{Frame, Thumbs};
use crate::model::*;
use crate::render::Renderer;
use crate::ui::thumbs::Strip;
use crate::ui::widgets::{self, big, icon_at, icons, modal};
use crate::ui::{Action, Editor, Msg, theme};
use eframe::egui::{self, Align2, Color32, CursorIcon, Sense, TextEdit, Ui, vec2};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// how somebody left a timeline
#[derive(Clone, Default)]
struct Left {
    head: i64,
    scale: f32,
    scroll: f64,
    sel: BTreeSet<Id>,
}

#[derive(Default)]
pub struct State {
    /// The timelines one went through, the open one is the last. Empty when there is only one.
    way: Vec<Id>,
    left: HashMap<Id, Left>,
    /// small pictures by timeline, and what they were made of
    strips: HashMap<Id, (Option<Vec<Line>>, Option<Strip>)>,
    /// they are drawn one after the other by a renderer of their own
    painter: Arc<Mutex<Option<Renderer>>>,
    painting: bool,
    /// the new name of one, and whether its field has the keyboard yet
    naming: Option<(Id, String, bool)>,
}

/// pictures in the strip of a timeline, each has to be drawn with everything that is in it
const PICTURES: f64 = 24.0;

impl Editor {
    /// From one timeline to another one is no step, undo knows which one each of them belongs to.
    pub fn open_line(&mut self, id: Id) {
        self.commit();
        self.see(id, None);
    }

    /// Open the timeline in a compound clip at the picture that is on screen.
    pub fn enter(&mut self, clip: Id) {
        self.commit();
        let p = self.p.clone();
        let Some(c) = p.clip(clip) else { return };
        let Some(m) = p.media_of(c).filter(|m| m.is_line()) else { return };
        let k = self.head() - c.start;
        let at = (0..c.len).contains(&k).then(|| p.frame_inside(c, m, k)).flatten();
        self.sel = [clip].into();
        self.see(m.id, at);
    }

    /// to the timeline one came from
    pub fn leave(&mut self) {
        match self.way()[..] {
            [.., to, _] => self.open_line(to),
            _ => self.say("This is the main timeline already"),
        }
    }

    fn see(&mut self, id: Id, at: Option<i64>) {
        self.end_recording();
        let from = self.p.open;
        let mut p = (*self.p).clone();
        let mut way = self.way();
        if !p.open_line(id) {
            return;
        }
        self.play(0.0);
        self.keep_view(from);
        self.p = Arc::new(p);
        self.base = self.p.clone();
        match way.iter().position(|w| *w == id) {
            Some(i) => way.truncate(i + 1),
            // from the library one can go anywhere
            None if at.is_none() => way = self.p.way_in(),
            None => way.push(id),
        }
        self.lines.way = way;
        self.arrive(at);
    }

    fn keep_view(&mut self, id: Id) {
        self.lines.left.insert(id, Left { head: self.head(), scale: self.scale, scroll: self.scroll, sel: self.sel.clone() });
    }

    /// another timeline is on screen now
    fn arrive(&mut self, at: Option<i64>) {
        let was = self.lines.left.get(&self.p.open).cloned();
        self.zoom_fit = was.is_none();
        let was = was.unwrap_or(Left { scale: self.scale, ..Default::default() });
        (self.scale, self.scroll) = (was.scale, was.scroll);
        self.sel = was.sel.into_iter().filter(|id| self.p.clip(*id).is_some()).collect();
        (self.trial, self.pipette, self.skim, self.cropping) = (None, None, None, false);
        self.mixer.forget();
        self.seek(at.unwrap_or(was.head));
    }

    /// A step belongs to another timeline: go there, so one sees what it does. `back` is the project it leads to.
    /// `told` says what it is about, with the name of the timeline.
    pub(super) fn go_where_it_was(&mut self, back: &Project, told: fn(&str) -> String) {
        let to = back.open;
        if to == self.p.open || !self.p.media(to).is_some_and(|m| m.is_line()) {
            return;
        }
        self.see(to, None);
        let name: String = self.p.media(to).map_or(String::new(), |m| m.shown().into());
        self.say(told(&name));
    }

    /// The project seen from another timeline, with the place where somebody left that.
    pub fn seen_from(&self, id: Id) -> (Project, i64) {
        let mut p = (*self.p).clone();
        p.open_line(id);
        (p, self.lines.left.get(&id).map_or(0, |l| l.head))
    }

    /// Timelines come and go with steps, so what is remembered is looked at anew.
    pub fn way(&self) -> Vec<Id> {
        let way = &self.lines.way;
        let good = way.last() == Some(&self.p.open) && way.iter().all(|id| self.p.media(*id).is_some_and(|m| m.is_line()));
        match self.p.open {
            0 => vec![],
            _ if good => way.clone(),
            _ => self.p.way_in(),
        }
    }

    pub(super) fn line_act(&mut self, a: Action) {
        let sel = self.selected();
        let lines = |ed: &Editor| -> BTreeSet<Id> {
            let line = |id: &&Id| ed.p.clip(**id).and_then(|c| ed.p.media_of(c)).is_some_and(|m| m.is_line());
            sel.iter().filter(line).copied().collect()
        };
        const NONE: &str = "Select a compound clip first";
        match a {
            Action::MakeCompound => {
                let mut p = (*self.p).clone();
                // who loses the clip it follows stays where it is seen now
                let head = self.head();
                for id in p.led_from_outside(&sel).1 {
                    self.renderer.follow(&mut p, id, None, head);
                }
                match p.make_compound(&sel) {
                    Ok((id, outside)) => {
                        let notes = self.p.changed_by_compound(&p, id);
                        self.p = Arc::new(p);
                        notes.into_iter().for_each(|n| self.say(n));
                        self.sel = [id].into();
                        if outside {
                            self.say("What reaches past the clips of the main track stayed outside");
                        }
                    }
                    Err(e) => self.say(e),
                }
            }
            Action::TakeApart => {
                let ids = lines(self);
                if ids.is_empty() {
                    return self.say(NONE);
                }
                // looks and speed of the clip as a whole have nowhere to go
                let changed = ids.iter().filter_map(|id| self.p.clip(*id)).any(|c| {
                    let bare = Clip {
                        src_in: c.src_in,
                        trans: c.trans.clone(),
                        follow: c.follow,
                        ..Clip::new(c.id, c.kind.clone(), c.start, c.len)
                    };
                    let same =
                        Clip { kin: c.kin, seed: c.seed, done: c.done, group: c.group, name: c.name.clone(), color: c.color, ..bare };
                    same != *c
                });
                self.sel = self.edit().take_apart(&ids);
                if changed {
                    self.say("Effects, speed and other settings of the compound clip itself are gone. Undo brings them back");
                }
            }
            Action::OpenCompound => match lines(self).first() {
                Some(id) => self.enter(*id),
                None => self.say(NONE),
            },
            Action::LeaveTimeline => self.leave(),
            Action::MakeIndependent => {
                let ids = lines(self);
                if ids.is_empty() {
                    return self.say(NONE);
                }
                if !self.edit().make_independent(&ids) {
                    self.say("No other clip shows this timeline, so it is independent already");
                }
            }
            _ => {
                let id = self.edit().new_line();
                self.open_line(id);
            }
        }
    }

    pub(super) fn line_strip(&self, id: Id) -> Option<&Strip> {
        self.lines.strips.get(&id)?.1.as_ref()
    }

    /// have small pictures of all timelines, those that changed first of all get new ones
    pub(super) fn lines_tick(&mut self) {
        if self.lines.painting || self.p.open == 0 || self.rate != 0.0 || self.ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let p = self.p.clone();
        self.lines.strips.retain(|id, _| p.media(*id).is_some());
        // Of the open one and those around it some picture is enough, they get the right ones when somebody leaves it.
        let old = |m: &&Media| self.lines.strips.get(&m.id).is_none_or(|s| p.lines_of(m).is_some_and(|l| s.0 != Some(l)));
        let all = p.media.iter().filter(|m| m.is_line() && m.video && m.dur > 0.0).filter(old);
        // the clips one sees come first
        let Some(m) = all.min_by_key(|m| p.users(m.id).is_empty()) else { return };
        let (id, made_of, dur) = (m.id, p.lines_of(m), m.dur);
        let (q, _) = self.seen_from(id);
        self.lines.painting = true;
        self.exact.get_mut().forget(id);
        let (painter, gpu, bank) = (self.lines.painter.clone(), self.renderer.gpu.clone(), self.bank.clone());
        self.spawn(move || {
            // one that panicked is not put back, who knows what it holds
            let own = painter.lock().unwrap().take();
            let t = caught(|| {
                let mut r = own.unwrap_or_else(|| Renderer::new(gpu));
                r.sound = bank;
                let t = pictures(&mut r, &q, dur);
                r.pool.close_unused(std::time::Duration::ZERO);
                *painter.lock().unwrap() = Some(r);
                t
            });
            let t = t.flatten();
            Msg::Do(Box::new(move |ed| {
                let mut strip = t.map(|t| Strip::new(&ed.ctx, &t));
                strip.iter_mut().for_each(|s| s.exact = true);
                ed.lines.strips.insert(id, (made_of, strip));
                ed.lines.painting = false;
            }))
        });
    }

    /// A job that draws one small picture of a timeline at `secs`.
    pub(super) fn line_picture(&self, id: Id, secs: f64, size: (u32, u32)) -> impl FnOnce() -> Option<Frame> + Send + use<> {
        let (q, _) = self.seen_from(id);
        let (painter, gpu, bank) = (self.lines.painter.clone(), self.renderer.gpu.clone(), self.bank.clone());
        move || {
            let mut r = painter.lock().unwrap_or_else(|e| e.into_inner());
            let r = r.get_or_insert_with(|| Renderer::new(gpu));
            r.sound = bank;
            r.draw(&q, ((secs * q.fps.f64() + 0.01) as i64).min(q.length() - 1).max(0), size, true);
            let data = r.grab(false).read(&r.gpu.clone()).ok();
            r.pool.close_unused(std::time::Duration::ZERO);
            Some(Frame { w: size.0, h: size.1, rgba: true, data: data? })
        }
    }

    /// ask for a new name of a timeline
    pub fn name_line(&mut self, id: Id) {
        self.lines.naming = self.p.media(id).map(|m| (id, m.shown().into(), false));
    }
}

fn pictures(r: &mut Renderer, p: &Project, dur: f64) -> Option<Thumbs> {
    let every = (dur / PICTURES).max(1.0);
    let h = 54;
    let w = ((p.w as f64 / p.h as f64 * h as f64) as u32).clamp(8, 400);
    let last = (p.length() - 1).max(0);
    let mut frames = vec![];
    for i in 0..(dur / every).ceil().max(1.0) as i64 {
        let at = ((i as f64 * every * p.fps.f64()) as i64).min(last);
        r.draw(p, at, (w, h), true);
        frames.push(r.grab(false).read(&r.gpu.clone()).ok()?);
    }
    Some(Thumbs { every, w, h, frames })
}

/// "Main > Intro" over the tracks, as long as another timeline than the main one is open
pub fn line(ed: &mut Editor, ui: &mut Ui) {
    let way = ed.way();
    if way.len() < 2 {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::hover());
    let id = ui.scope_id().with("way");
    let back = rect.with_max_x(rect.left() + theme::ROW);
    let hint = widgets::tip(ed, Action::LeaveTimeline);
    if icon_at(ui, back, id.with("back"), icons::ARROW_LEFT, None, "Back").on_hover_text(hint).clicked() {
        return ed.leave();
    }
    let paint = ui.painter().with_clip_rect(rect);
    let mut x = back.right() + 6.0;
    let mut go = None;
    for (i, line) in way.iter().enumerate() {
        let here = i + 1 == way.len();
        if i > 0 {
            icons::paint(&paint, egui::pos2(x + 5.0, rect.center().y), icons::CARET_RIGHT, 10.0, theme::DIM, false);
            x += 16.0;
        }
        let name = ed.p.media(*line).map_or("".into(), |m| m.shown());
        let font = if here { theme::strong(theme::BODY.size) } else { theme::BODY };
        // all of them fit, however long and many they are
        let most = ((rect.right() - x) / (way.len() - i) as f32 - 22.0).max(20.0);
        let text = widgets::elided(&paint, most, &name, font, Color32::PLACEHOLDER);
        let area = egui::Rect::from_min_size(egui::pos2(x, rect.top()), vec2(text.size().x, rect.height()));
        let r = ui.interact(area.expand2(vec2(4.0, 0.0)), id.with(*line), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &*name));
        let color = if here || r.hovered() { theme::TEXT } else { theme::DIM };
        paint.galley(Align2::LEFT_CENTER.align_size_within_rect(text.size(), area).min, text, color);
        if here {
            if r.on_hover_text(t!("Double click to rename")).double_clicked() {
                go = Some((*line, true));
            }
        } else if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            go = Some((*line, false));
        }
        x = area.right() + 6.0;
    }
    match go {
        Some((id, true)) => ed.name_line(id),
        Some((id, false)) => ed.open_line(id),
        None => {}
    }
}

/// the window that asks for a name
pub fn naming(ed: &mut Editor) {
    let Some((id, mut name, focused)) = ed.lines.naming.take() else { return };
    let ctx = ed.ctx.clone();
    let mut done = false;
    let r = modal(&ctx, "name timeline", 300.0, |ui| {
        ui.heading(t!("Name of the timeline"));
        ui.add_space(6.0);
        let field = egui::Id::unique("timeline name");
        let r = ui.add(TextEdit::singleline(&mut name).id(field).char_limit(200).desired_width(f32::INFINITY));
        if !focused {
            r.request_focus();
        }
        done = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            done |= ui.add(widgets::main("Rename")).clicked();
            if ui.add(big("Cancel")).clicked() {
                ui.close();
            }
        });
    });
    if done {
        let name = name.trim();
        if !name.is_empty() {
            ed.edit().media.iter_mut().filter(|m| m.id == id).for_each(|m| m.name = name.into());
        }
    } else if !r.should_close() {
        ed.lines.naming = Some((id, name, true));
    }
}
