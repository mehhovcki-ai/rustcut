//! Following things in a video: what is being looked for right now, and what happens with the answer. The player marks a thing
//! (preview/trace.rs), the details panel has the list and what goes with it (inspector/trace.rs).
use crate::media::{Chase, Marked, Watch, follow_thing};
use crate::model::*;
use crate::ui::inspector::trace::TAB;
use crate::ui::preview::mask;
use crate::ui::workspace::Panel;
use crate::ui::{Editor, Msg, transport};
use eframe::egui::Pos2;
use std::ops::Range;
use std::sync::Arc;

#[derive(Default)]
pub struct State {
    /// the player waits for somebody to mark a thing
    pub pick: Option<Pick>,
    /// the thing that is worked on and shown in the player, with its clip
    pub open: Option<(Id, Id)>,
    jobs: Vec<Job>,
    /// corners that are held by the mouse
    pub drag: Option<super::preview::trace::Drag>,
}

pub struct Pick {
    pub clip: Id,
    /// a surface is marked by its four corners
    pub flat: bool,
    pub corners: Vec<[f32; 2]>,
    /// where the mouse went down
    pub from: Option<Pos2>,
    pub then: Then,
}

/// what a new thing is wanted for
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Then {
    Nothing,
    Hide,
}

struct Job {
    trace: Id,
    watch: Arc<Watch>,
    /// pictures it has to look at when it is never lost
    all: usize,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.watch.stop();
    }
}

/// more of the file on both sides, so the clip can be pulled a little longer
const MORE: f64 = 1.0;

impl State {
    /// how far looking for a thing is, None when nobody does
    pub fn progress(&self, trace: Id) -> Option<f32> {
        let job = self.jobs.iter().find(|j| j.trace == trace)?;
        Some((job.watch.count() as f32 / job.all.max(1) as f32).min(1.0))
    }
    /// what is found so far
    pub fn watch(&self, trace: Id) -> Option<&Arc<Watch>> {
        self.jobs.iter().find(|j| j.trace == trace).map(|j| &j.watch)
    }
    /// what was found until now stays
    pub fn stop(&self, trace: Id) {
        self.jobs.iter().filter(|j| j.trace == trace).for_each(|j| j.watch.stop());
    }
}

/// the pictures of its file a clip uses, and a few more
pub fn range(p: &Project, c: &Clip) -> Option<Range<i64>> {
    let m = p.media_of(c)?;
    let fps = m.own_rate(p.fps).f64();
    let (from, to) = c.part(p.fps);
    let all = (m.dur * fps).round() as i64;
    let first = (((from - MORE) * fps).floor() as i64).clamp(0, (all - 1).max(0));
    Some(first..(((to + MORE) * fps).ceil() as i64).clamp(first + 1, all.max(first + 1)))
}

impl Editor {
    /// Wait for somebody to mark a thing in clip `id`, and go there when it is not on screen.
    pub fn pick_thing(&mut self, id: Id, flat: bool, then: Then) {
        let Some((start, end)) = self.p.clip(id).map(|c| (c.start, c.end())) else { return };
        if !(start..end).contains(&self.head()) {
            self.seek(start);
        }
        if self.rate != 0.0 {
            self.play(0.0);
        }
        mask::finish(self);
        self.masking.close();
        (self.cropping, self.draw.tool, self.pipette) = (false, None, None);
        self.sel = [id].into();
        self.tracing.pick = Some(Pick { clip: id, flat, corners: vec![], from: None, then });
    }

    /// The command: the selected video or the one at the playhead.
    pub fn track_something(&mut self, flat: bool, then: Then) {
        let head = self.head();
        let sel = self.selected();
        let fits = |id: &Id| self.p.clip(*id).is_some_and(|c| self.p.traceable(c));
        let Some(id) = sel.iter().copied().find(fits).or_else(|| self.under_head(head).into_iter().find(fits)) else {
            return self.say("Select a video first, or move the playhead over one. In a compound clip it goes on the videos inside");
        };
        self.pick_thing(id, flat, then);
        (self.open_tab, self.show_panel) = (Some(TAB), Some(Panel::Details));
    }

    /// Somebody marked a thing in the picture that clip `id` shows at the playhead. `at` is as one sees it.
    pub fn mark_thing(&mut self, id: Id, at: Quad, flat: bool, then: Then) -> Option<Id> {
        let p = self.p.clone();
        let c = p.clip(id).filter(|c| p.traceable(c))?;
        let m = p.media_of(c)?;
        let n = p.picture_at(c, self.head() - c.start)?;
        let mark = Marked { n, at: mirrored(&at, c.flip_h, c.flip_v) };
        let fps = Fps::nearest(m.fps);
        let new = self.edit();
        let trace = new.id();
        // stays English, it is saved
        let kind = if flat { "Surface" } else { "Thing" };
        let taken = |name: &String| m.traces.iter().any(|t| t.name == *name);
        let name = (1..).map(|i| format!("{kind} {i}")).find(|n| !taken(n)).unwrap();
        let trail = Arc::new(Trail { fps, first: n, spots: vec![Sight { at: mark.at, sure: 1.0 }] });
        let t = Trace { id: trace, name, flat, smooth: if flat { 0.0 } else { 0.2 }, hand: [n].into(), trail };
        new.media.iter_mut().filter(|x| x.id == m.id).for_each(|m| m.traces.push(t.clone()));
        self.tracing.open = Some((id, trace));
        match then {
            Then::Nothing => {}
            Then::Hide => self.hide_thing(id, trace),
        }
        self.chase(id, trace, mark, None);
        Some(trace)
    }

    /// The corners are here at the playhead, and from there on it goes on anew.
    pub fn correct_thing(&mut self, id: Id, trace: Id, at: Quad) {
        let p = self.p.clone();
        let Some(c) = p.clip(id) else { return };
        let (Some(n), Some((_, t))) = (p.picture_at(c, self.head() - c.start), p.trace(trace)) else { return };
        let mark = Marked { n, at: mirrored(&at, c.flip_h, c.flip_v) };
        self.tracing.stop(trace);
        let old = (t.trail.clone(), t.hand.clone());
        if let Some(t) = self.edit().trace_mut(trace) {
            t.hand.insert(n);
            let mut new = (*t.trail).clone();
            let spot = Sight { at: mark.at, sure: 1.0 };
            let gap = Sight { sure: 0.0, ..spot };
            // it can be before or after everything that is known
            while new.first > n {
                new.first -= 1;
                new.spots.insert(0, gap);
            }
            while new.end() <= n {
                new.spots.push(gap);
            }
            let i = (n - new.first) as usize;
            new.spots[i] = spot;
            new.fill_gaps();
            t.trail = Arc::new(new);
        }
        self.chase(id, trace, mark, Some(old));
    }

    /// The clip shows more of its file than was looked at: go on from both ends.
    pub fn go_on_with(&mut self, id: Id, trace: Id) {
        let p = self.p.clone();
        let (Some(c), Some((_, t))) = (p.clip(id), p.trace(trace)) else { return };
        let Some(range) = range(&p, c) else { return };
        let end = t.trail.end() - 1;
        let n = if range.end > end + 1 { end } else { t.trail.first };
        let Some(at) = t.trail.get(n).map(|s| s.at) else { return };
        self.chase(id, trace, Marked { n, at }, Some((t.trail.clone(), t.hand.clone())));
    }

    /// Look for a thing in the background.
    fn chase(&mut self, id: Id, trace: Id, mark: Marked, old: Option<(Arc<Trail>, std::collections::BTreeSet<i64>)>) {
        let p = self.p.clone();
        let (Some(c), Some((m, t))) = (p.clip(id), p.trace(trace)) else { return };
        let Some(range) = range(&p, c) else { return };
        let watch = Arc::new(Watch::default());
        let all = (range.end.max(mark.n + 1) - range.start.min(mark.n)) as usize;
        self.tracing.jobs.push(Job { trace, watch: watch.clone(), all });
        let (m, from, clip) = (m.clone(), t.trail.clone(), c.id);
        let chase = Chase { mark, flat: t.flat, range, old };
        self.spawn_here(move || {
            let found = follow_thing(&m, &chase, &watch);
            Msg::Do(Box::new(move |ed| ed.found_thing(clip, trace, (&from, &watch), found)))
        });
    }

    fn found_thing(&mut self, clip: Id, trace: Id, (from, watch): (&Arc<Trail>, &Arc<Watch>), found: Result<Trail, String>) {
        self.tracing.jobs.retain(|j| !Arc::ptr_eq(&j.watch, watch));
        let new = match found {
            Ok(t) => Arc::new(t),
            Err(e) => return self.complain(e),
        };
        // It belongs to the step that asked for it, so one undo takes back both. When that is gone nobody wants it any more.
        let same = |t: &Trace| t.id == trace && Arc::ptr_eq(&t.trail, from);
        let here = self.p.trace(trace).is_some_and(|t| same(t.1));
        self.in_every_step(|p| {
            let there = p.trace(trace).is_some_and(|t| same(t.1));
            there.then(|| {
                let mut p = p.clone();
                p.trace_mut(trace).into_iter().for_each(|t| t.trail = new.clone());
                p
            })
        });
        let Some(c) = self.p.clip(clip).filter(|_| here) else { return };
        // where the clip shows it last
        let (part, fps) = (c.part(self.p.fps), new.fps.f64());
        let lost_after = (new.end() as f64) < part.1 * fps - 1.5;
        let lost_before = new.first as f64 > part.0 * fps + 1.5;
        if lost_after || lost_before {
            let name = self.p.trace(trace).map_or(String::new(), |t| crate::lang::given(&t.1.name).into());
            self.say(tf!("{name} was lost on the way. Go there, put it right in the player, and it goes on from there"));
        }
    }

    /// take a thing out of its file, what went with it stays where it is seen now
    pub fn forget_thing(&mut self, trace: Id) {
        self.tracing.stop(trace);
        self.tracing.open = self.tracing.open.filter(|o| o.1 != trace);
        self.edit().media.iter_mut().for_each(|m| m.traces.retain(|t| t.id != trace));
    }

    /// blur it, on every clip that is selected with it
    pub fn hide_thing(&mut self, id: Id, trace: Id) {
        let p = self.p.clone();
        let Some(c) = p.clip(id) else { return };
        let t = (self.head() - c.start) as f64;
        let Some(rest) = p.traced(c, trace, t) else { return };
        let size = p.picture_size(c);
        let ([x, y], ..) = about_quad(&rest);
        let far = |a: [f32; 2], b: [f32; 2]| ((a[0] - b[0]) * size[0]).hypot((a[1] - b[1]) * size[1]);
        let (w, h) = (far(rest[0], rest[1]), far(rest[0], rest[3]));
        let Some(c) = self.edit().clip_mut(id) else { return };
        let effect = c.add_effect(EffectKind::find("hide").expect("it is in the table"));
        // an oval that covers the box, not one that fits into it
        for (key, part, v) in
            [("centre", 0, x), ("centre", 1, y), ("width", 0, w * 1.25), ("height", 0, h * 1.25), ("strength", 0, h.min(w) * 0.25)]
        {
            let slot = c.effect(effect).and_then(|e| e.slot(key, part));
            slot.and_then(|s| c.anim_mut(s)).into_iter().for_each(|a| a.v = v);
        }
        if let Some(e) = c.effects.iter_mut().find(|e| e.id == effect) {
            e.stick = Some(Stick { to: trace, place: true, size: true, turn: false, rest });
        }
    }

    /// The clip moves so that the thing stays in view, or no longer. `upright` makes a tall video of the whole project first.
    pub fn film_thing(&mut self, id: Id, trace: Option<Id>, upright: bool) {
        if upright {
            let size = transport::shaped(&self.p, 1080, 1920);
            let p = self.edit();
            p.go_around(false, size);
            let more = p.of_kind(TrackKind::Video).first().is_some_and(|t| p.tracks[*t].clips.len() > 1);
            if more {
                self.say("All of the video is upright now. Choose Fill for the other clips, or follow something in them too");
            }
        }
        let p = self.edit();
        let canvas = [p.w as f32 / p.h as f32, 1.0];
        let Some(size) = p.clip(id).map(|c| p.picture_size(c)) else { return };
        let Some(c) = p.clip_mut(id) else { return };
        c.aim = trace.map(|to| Aim { to, calm: c.aim.map_or(0.5, |a| a.calm) });
        if trace.is_none() {
            return;
        }
        // it covers the canvas, and has some room to move in one direction at least
        let wide = c.ratio(0.0);
        let k = [0, 1].map(|i| canvas[i] / (size[i] * wide[i]));
        let (most, least) = (k[0].max(k[1]), k[0].min(k[1]));
        let need = if most / least > 1.1 { most } else { most * 1.3 };
        let scale = c.anim(Param::Scale);
        if scale.keys.is_empty() {
            scale.v = scale.v.max(need);
        }
        for p in [Param::X, Param::Y] {
            *c.anim(p) = Anim::default();
        }
    }

    /// A text that goes with it, right above it.
    pub fn name_thing(&mut self, id: Id, trace: Id) {
        let mut p = (*self.p).clone();
        let head = self.head();
        let Some(c) = p.clip(id).cloned() else { return };
        let Some(q) = p.traced(&c, trace, (head - c.start) as f64) else { return };
        let (natural, leads) = (self.renderer.natural(&p, &c), self.renderer.leads(&p, &c));
        let u = crate::render::placed(&p, &c, head, natural, &leads);
        let on = q.map(|[x, y]| u.at(0.5 + x, 0.5 + y));
        let top = on.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
        let mid = on.iter().map(|p| p[0]).sum::<f32>() / 4.0;
        let text = p.id();
        let style = TextStyle { text: crate::lang::sample("Name"), size: 60.0, ..Default::default() };
        let mut new = Clip::new(text, Kind::Text(style), c.start, c.len);
        new.anim(Param::X).v = mid / p.w as f32 - 0.5;
        new.anim(Param::Y).v = ((top - p.h as f32 * 0.05) / p.h as f32).max(0.05) - 0.5;
        p.place_above(new);
        self.renderer.follow_thing(&mut p, text, Some(c.family()), Some(trace), head);
        // it stays as large as it is, or nobody could read it when the thing is far away
        p.clip_mut(text).and_then(|c| c.follow.as_mut()).into_iter().for_each(|f| (f.size, f.turn) = (false, false));
        *self.edit() = p;
        self.sel = [text].into();
        // the panel that asked for it is drawn right now and would forget it
        self.spawn_here(|| Msg::Do(Box::new(|ed| ed.focus_text = true)));
    }
}
