use crate::model::*;
use crate::render::Renderer;
use crate::ui::settings::UseProxies;
use crate::ui::workspace::Panel;
use crate::ui::{Action, Editor};
use eframe::{egui, egui_wgpu, wgpu};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

/// the marked part of a file, in seconds of the source
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SourcePart {
    pub media: Id,
    pub from: f64,
    pub to: f64,
}

/// what is remembered for each file while the program runs
#[derive(Clone, Copy, Default)]
struct Seen {
    from: Option<f64>,
    to: Option<f64>,
    at: i64,
}

/// The file in the source panel: a project of its own with one clip, played like the real one.
pub struct Viewer {
    pub p: Option<Arc<Project>>,
    pub take: Take,
    /// frame under the mouse on the scrub bar, shown instead of the playhead
    pub skim: Option<i64>,
    pub rate: f64,
    /// as in `Editor::seek`
    held: bool,
    at: i64,
    seen: HashMap<PathBuf, Seen>,
    /// the panel was on screen in this frame
    pub shown: bool,
    /// the next file imported after this many opens here
    pub expect: Option<usize>,
    /// it was opened by a command, so the keys act on it as if it was clicked
    pub call: bool,
    renderer: Option<Renderer>,
    making: Option<JoinHandle<Renderer>>,
    tex: Option<(egui::TextureId, (u32, u32))>,
}

impl Default for Viewer {
    fn default() -> Self {
        Viewer {
            p: None,
            take: Take::Both,
            skim: None,
            rate: 0.0,
            held: false,
            at: 0,
            seen: HashMap::new(),
            shown: false,
            expect: None,
            call: false,
            renderer: None,
            making: None,
            tex: None,
        }
    }
}

impl Viewer {
    pub fn media(&self) -> Option<&Media> {
        self.p.as_ref()?.media.first()
    }

    /// in and out point in seconds, None where nothing was marked
    pub fn marks(&self) -> (Option<f64>, Option<f64>) {
        let s = self.media().and_then(|m| self.seen.get(&m.path)).copied().unwrap_or_default();
        (s.from, s.to)
    }

    /// a mark that would leave nothing between the two takes the other one away
    pub fn mark(&mut self, from: Option<f64>, to: Option<f64>, keep_from: bool) {
        let Some(path) = self.media().map(|m| m.path.clone()) else { return };
        let s = self.seen.entry(path).or_default();
        (s.from, s.to) = (from, to);
        if let (Some(a), Some(b)) = (from, to)
            && a >= b
        {
            if keep_from { s.to = None } else { s.from = None }
        }
    }

    /// Our own copy of `preview::Screen::draw`, for another renderer and project.
    pub fn draw(
        &mut self,
        ed: (&egui::Context, &crate::render::Gpu, u32),
        state: &egui_wgpu::RenderState,
        frame: i64,
    ) -> Option<egui::TextureId> {
        let (ctx, gpu, lines) = ed;
        let p = self.p.clone()?;
        if self.renderer.is_none() {
            // reading the fonts of the system takes a moment, so not on this thread
            let gpu = gpu.clone();
            let job = self.making.get_or_insert_with(|| std::thread::spawn(move || Renderer::new(gpu)));
            if !job.is_finished() {
                ctx.request_repaint_after(Duration::from_millis(15));
                return None;
            }
            let mut r = self.making.take()?.join().ok()?;
            r.pool.keep = crate::media::room_for_pictures(crate::media::memory()) / 2;
            self.renderer = Some(r);
        }
        let r = self.renderer.as_mut()?;
        let h = lines.clamp(144, 4320).min(p.h);
        let size = ((p.w * h / p.h).max(2) / 2 * 2, h / 2 * 2);
        if !r.draw(&p, frame, size, false) {
            ctx.request_repaint_after(Duration::from_millis(8)); // a decoder is still busy
        }
        if self.tex.is_none_or(|t| t.1 != size) {
            let view = r.target.create_view(&Default::default());
            let mut out = state.renderer.write();
            if let Some((old, _)) = self.tex.take() {
                out.free_texture(&old);
            }
            self.tex = Some((out.register_native_texture(&state.device, &view, wgpu::FilterMode::Linear), size));
        }
        self.tex.map(|t| t.0)
    }
}

/// a project that shows all of one file
pub fn whole(m: &Media, fps: Fps, all: &[Media]) -> Project {
    let mut p = Project { fps, next_id: m.id, ..Default::default() }; // every file gets its own decoder
    if m.video {
        (p.w, p.h) = (m.w.clamp(16, 7680) / 2 * 2, m.h.clamp(16, 7680) / 2 * 2);
    }
    p.media.push(m.clone());
    // the clips in a timeline want theirs
    p.media.extend(all.iter().filter(|o| m.is_line() && o.id != m.id).cloned());
    if let Some((kind, c)) = p.clip_from(m.id, 0) {
        p.place(kind, c);
    }
    p
}

impl Editor {
    /// once per frame, also while the panel is hidden
    pub fn source_tick(&mut self) {
        let shown = std::mem::take(&mut self.viewer.shown);
        if !shown {
            self.source_focus = false;
            if self.viewer.rate != 0.0 {
                self.play(0.0);
            }
        }
        if self.source.is_some() {
            self.viewer.expect = None;
        }
        if let Some(m) = self.viewer.expect.and_then(|n| self.p.media.get(n)) {
            self.source = Some(m.id);
            self.viewer.expect = None;
        }
        let p = self.p.clone();
        let m = self.source.and_then(|id| p.media(id));
        let fps = m.map(|m| m.own_rate(p.fps));
        let inside = |q: &Project| m.is_some_and(|m| m.is_line()) && q.media[1..].iter().ne(p.media.iter().filter(|o| Some(*o) != m));
        if self.viewer.media() != m || self.viewer.p.as_ref().is_some_and(|q| inside(q)) || self.viewer.p.as_ref().map(|p| p.fps) != fps {
            let old = self.viewer.media().map(|m| m.path.clone());
            let other = old.as_ref() != m.map(|m| &m.path);
            if other {
                if self.viewer.rate != 0.0 {
                    self.play(0.0);
                }
                let v = &mut self.viewer;
                if let Some(old) = old {
                    v.seen.entry(old).or_default().at = v.at;
                }
                v.at = m.and_then(|m| v.seen.get(&m.path)).map_or(0, |s| s.at);
                v.skim = None;
                self.source_focus = shown && m.is_some();
            }
            self.viewer.p = m.zip(fps).map(|(m, fps)| Arc::new(whole(m, fps, &p.media)));
            self.ctx.request_repaint();
        }

        let v = &mut self.viewer;
        if let Some(r) = &mut v.renderer {
            r.pool.close_unused(Duration::from_secs(3));
            r.pool.step = if v.held { 0 } else { v.rate as i64 };
            r.pool.use_proxies(&self.proxies, self.settings.proxies == UseProxies::Always);
        }
        if let Some(p) = v.p.clone().filter(|_| v.rate != 0.0) {
            if v.held && !self.ctx.input(|i| i.pointer.any_down()) {
                self.source_seek(self.viewer.at);
            }
            self.player.update(&p, None);
            let head = self.source_raw();
            if (self.viewer.rate > 0.0 && head >= p.duration()) || (self.viewer.rate < 0.0 && head <= 0) {
                self.play(0.0);
            }
            self.ctx.request_repaint();
        }
    }

    /// Bring a file to the Source panel, wherever that is, at one of its pictures. Its marks stay.
    pub fn source_open(&mut self, media: Id, at: Option<i64>) {
        self.play(0.0);
        if let Some(at) = at {
            if self.viewer.media().is_some_and(|m| m.id == media) {
                self.source_seek(at);
            } else if let Some(m) = self.p.media(media) {
                self.viewer.seen.entry(m.path.clone()).or_default().at = at;
            }
        }
        self.source = Some(media);
        self.viewer.call = true;
        self.show_panel = Some(Panel::Source);
    }

    /// from what the player shows to the same picture of its file
    pub(in crate::ui) fn match_frame(&mut self) {
        let Some((id, n)) = self.p.match_frame(self.head(), &self.sel) else {
            return self.say("There is no clip with a file at the playhead");
        };
        let Some(m) = self.p.clip(id).and_then(|c| self.p.media_of(c)).map(|m| m.id) else { return };
        self.lit = Some(m);
        self.source_open(m, Some(n));
    }

    /// From the picture in the Source panel to where it is on the timeline. Again: to the next place.
    pub(in crate::ui) fn match_back(&mut self) {
        let Some(media) = self.viewer.media().map(|m| m.id) else { return self.say("Open a file in the Source panel first") };
        let (all, head) = (self.p.uses_of(media, self.source_now()), self.head());
        let Some(&(at, id)) = all.iter().find(|u| u.0 > head).or(all.first()) else {
            self.lit = Some(media).filter(|m| !self.p.users(*m).is_empty());
            return self.say("This frame is not used on the timeline");
        };
        if all.len() > 1 {
            let n = all.iter().position(|u| *u == (at, id)).unwrap_or(0) + 1;
            self.say(format!("Use {n} of {}", all.len()));
        }
        self.play(0.0);
        (self.sel, self.lit, self.source_focus) = ([id].into(), Some(media), false);
        self.seek(at);
    }

    fn source_raw(&self) -> i64 {
        if self.viewer.rate == 0.0 || self.viewer.held { self.viewer.at } else { self.player.frame() }
    }

    pub fn source_head(&self) -> i64 {
        let last = self.viewer.p.as_ref().map_or(0, |p| p.duration() - 1);
        self.source_raw().clamp(0, last.max(0))
    }

    /// the frame on screen: under the mouse, or at the playhead
    pub fn source_now(&self) -> i64 {
        self.viewer.skim.unwrap_or_else(|| self.source_head())
    }

    pub fn source_seek(&mut self, frame: i64) {
        let Some(p) = self.viewer.p.clone() else { return };
        let v = &mut self.viewer;
        v.at = frame.clamp(0, p.duration() - 1);
        v.skim = None;
        v.held = v.rate != 0.0 && self.ctx.input(|i| i.pointer.any_down());
        if v.held {
            self.player.pause();
        } else if v.rate != 0.0 {
            self.player.play(p, v.at, v.rate as i64);
        }
        self.ctx.request_repaint();
    }

    /// see `Editor::scrub`
    pub fn source_scrub(&mut self, frame: i64) {
        let from = self.source_now();
        self.source_seek(frame);
        let v = &self.viewer;
        if let Some(p) = v.p.clone().filter(|_| v.at != from && (v.rate == 0.0 || v.held) && self.rate == 0.0) {
            self.hear(p, v.at, (v.at - from).signum());
        }
    }

    /// The timeline is about to use the player. Everything that stops the source goes through `play()`.
    pub(in crate::ui) fn source_halt(&mut self) {
        self.freesound.halt();
        self.viewer.at = self.source_head();
        self.viewer.rate = 0.0;
    }

    pub fn source_play(&mut self, rate: f64) {
        let now = self.source_now();
        self.play(0.0);
        let Some(p) = self.viewer.p.clone() else { return };
        self.viewer.rate = rate;
        self.source_seek(if rate > 0.0 && now >= p.duration() - 1 { 0 } else { now });
    }

    /// playback and range commands while the source has the keyboard, false for everything else
    pub(in crate::ui) fn source_act(&mut self, a: Action) -> bool {
        let Some(p) = self.viewer.p.clone() else { return false };
        let (now, rate, second) = (self.source_now(), self.viewer.rate, p.fps.f64().round() as i64);
        let (from, to) = self.viewer.marks();
        match a {
            Action::Play => self.source_play(if rate == 0.0 { 1.0 } else { 0.0 }),
            Action::Stop => self.source_play(0.0),
            Action::PlayForward => self.source_play(if rate >= 1.0 { (rate * 2.0).min(8.0) } else { 1.0 }),
            Action::PlayBack => self.source_play(if rate <= -1.0 { (rate * 2.0).max(-8.0) } else { -1.0 }),
            Action::StepBack => self.source_scrub(now - 1),
            Action::StepForward => self.source_scrub(now + 1),
            Action::JumpBack => self.source_scrub(now - second),
            Action::JumpForward => self.source_scrub(now + second),
            Action::Start => self.source_seek(0),
            Action::End => self.source_seek(p.duration()),
            Action::RangeIn => self.viewer.mark(Some(p.fps.secs(now)), to, true),
            Action::RangeOut => self.viewer.mark(from, Some(p.fps.secs(now + 1)), false),
            Action::RangeClear => self.viewer.mark(None, None, true),
            _ => return false,
        }
        true
    }

    /// the marked part, or the whole file when nothing is marked
    pub fn source_part(&self) -> Option<SourcePart> {
        let p = self.viewer.p.as_ref()?;
        let (from, to) = self.viewer.marks();
        Some(SourcePart { media: p.media[0].id, from: from.unwrap_or(0.0), to: to.unwrap_or(p.fps.secs(p.duration())) })
    }

    pub fn source_put(&mut self, how: Put) {
        let Some(media) = self.viewer.media().map(|m| m.id) else {
            self.say("Open a file in the Source panel first");
            return;
        };
        let (marks, take, head) = (self.viewer.marks(), self.viewer.take, self.head());
        let Some(id) = self.edit().put(media, marks, take, how, head) else { return };
        let end = self.p.clip(id).map_or(head, |c| c.end());
        self.sel = [id].into();
        self.play(0.0);
        self.seek(end);
    }

    pub fn source_keep(&mut self) {
        let Some(part) = self.source_part() else { return };
        if let Some(m) = self.edit().media.iter_mut().find(|m| m.id == part.media) {
            let name = (1..).map(|n| format!("Part {n}")).find(|n| m.parts.iter().all(|p| p.name != *n)).unwrap();
            m.parts.push(Part { name, from: part.from, to: part.to });
        }
    }
}
