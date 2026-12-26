//! "Find sounds like this": one points at a hit in the wave of a clip, all others like it are shown there at once, and become
//! markers. It works on the timeline itself, with a bar above it, and nothing is in the project before "Put markers".
use crate::audio::{APART, Alike, Hit, border};
use crate::model::*;
use crate::ui::editor::Msg;
use crate::ui::widgets::{clock, icon_at, icon_button, icons, item, main, name_field, ring, slider, tip};
use crate::ui::{Action, Editor, theme};
use eframe::egui::{self, Align2, CursorIcon, Painter, Pos2, Rect, Response, Sense, Shape, Slider, Stroke, TextEdit, Ui, pos2, vec2};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

/// points around a line where the mouse has it
const REACH: f32 = 6.0;
/// so many examples are in the bar, the last ones
const SHOWN: usize = 6;
/// likeness at the ends of the slider, few and many
const ENDS: [f32; 2] = [0.98, 0.35];

/// what somebody said about the sounds, in seconds of the file
#[derive(Clone, PartialEq, Default)]
struct Picks {
    yes: Vec<f64>,
    no: Vec<f64>,
    /// here is one too, but nothing is to be learned from it
    only: Vec<f64>,
}

pub struct Search {
    media: Id,
    sound: u8,
    repairs: u64,
    /// the clips it is about, with all pieces they are cut into
    families: BTreeSet<Id>,
    open: bool,
    ready: Option<Arc<Alike>>,
    /// places that were pointed at before it was ready
    waiting: Vec<(f64, f64)>,
    picks: Picks,
    past: Vec<Picks>,
    hits: Vec<Hit>,
    /// what `hits` were found with
    asked: Option<(Picks, (f64, f64))>,
    busy: bool,
    /// at least so alike, None as long as nobody moved the slider
    least: Option<f32>,
    name: String,
    color: [u8; 3],
    /// what is on the clips as markers already
    done: Option<Vec<f64>>,
    /// where the sound under the mouse begins
    hover: Option<f64>,
}

impl Search {
    /// how alike the last one is that counts
    fn least(&self) -> f32 {
        self.least.unwrap_or_else(|| border(&self.hits))
    }

    /// everything that will be a marker, in order
    fn found(&self) -> Vec<f64> {
        if self.picks.yes.is_empty() {
            return self.picks.only.clone();
        }
        let least = self.least();
        let within = |all: &[f64], t: f64, by: f64| all.iter().any(|o| (o - t).abs() < by);
        let near = |all: &[f64], t: f64| within(all, t, APART);
        let p = &self.picks;
        // the slope of one that was taken away is no hit either
        let hits = self.hits.iter().filter(|h| h.like >= least).map(|h| h.at);
        let hits = hits.filter(|t| !within(&p.no, *t, 2.0 * APART) && !near(&p.only, *t) && !near(&p.yes, *t));
        let mut all: Vec<f64> = hits.chain(p.yes.iter().chain(&p.only).copied()).collect();
        all.sort_by(f64::total_cmp);
        all
    }

    fn change(&mut self, change: impl FnOnce(&mut Picks)) {
        let old = self.picks.clone();
        change(&mut self.picks);
        if self.picks != old {
            self.past.push(old);
        }
    }

    fn is(&self, c: &Clip) -> bool {
        c.media() == Some(self.media)
            && c.sound == self.sound
            && c.repairs_key() == self.repairs
            && self.families.contains(&c.family())
            && !c.freeze
    }
}

impl Editor {
    /// the search that is going on
    fn search(&mut self) -> Option<&mut Search> {
        self.music.alike.as_mut().filter(|s| s.open)
    }

    /// is this one of the clips in which sounds are looked for
    pub fn searched(&self, c: &Clip) -> bool {
        self.music.alike.as_ref().is_some_and(|s| s.open && s.is(c))
    }

    /// The command: starts it, and while it is there takes the hit at the playhead, as one that is tapped.
    pub fn find_alike(&mut self) {
        let playing = self.rate != 0.0;
        if self.search().is_some() {
            return self.take_here();
        }
        let songs = self.songs();
        let Some(c) = songs.first().cloned() else {
            return self.say("Select the music first, or move the playhead over it");
        };
        let same = |o: &&Clip| o.kind == c.kind && o.sound == c.sound && o.repairs_key() == c.repairs_key();
        let families: BTreeSet<Id> = songs.iter().filter(same).map(|o| o.family()).collect();
        let Some(m) = self.p.media_of(&c).cloned() else { return };
        // what was picked before goes on
        match self.music.alike.as_mut().filter(|s| s.media == m.id && s.sound == c.sound && s.repairs == c.repairs_key()) {
            Some(s) => (s.open, s.families) = (true, families),
            None => {
                let (name, color) = unused(&self.p);
                self.music.alike = Some(Search {
                    media: m.id,
                    sound: c.sound,
                    repairs: c.repairs_key(),
                    families,
                    open: true,
                    ready: None,
                    waiting: vec![],
                    picks: Picks::default(),
                    past: vec![],
                    hits: vec![],
                    asked: None,
                    busy: false,
                    least: None,
                    name,
                    color,
                    done: None,
                    hover: None,
                });
            }
        }
        self.listen_for(m, c.clone());
        let ids = songs.iter().map(|c| c.id).collect();
        self.go_see(&ids);
        self.sel = ids;
        // single hits have to be seen to point at them
        let second = self.scale * self.p.fps.f64() as f32;
        if second < 50.0 {
            let wide = self.ctx.content_rect().width() as f64;
            self.scale = 110.0 / self.p.fps.f64() as f32;
            self.scroll = (self.head() as f64 - wide * 0.35 / self.scale as f64).max(0.0);
        }
        if playing {
            self.take_here();
        }
    }

    fn listen_for(&mut self, m: Media, c: Clip) {
        if self.search().is_none_or(|s| s.ready.is_some()) {
            return;
        }
        let (bank, p) = (self.bank.clone(), self.p.clone());
        self.spawn_here(move || {
            let ready = bank.sound(&p, &m, &c, true).map(|pcm| Arc::new(Alike::new(pcm)));
            Msg::Do(Box::new(move |ed| {
                let Some(s) = ed.music.alike.as_mut().filter(|s| (s.media, s.sound, s.repairs) == (m.id, c.sound, c.repairs_key())) else {
                    return;
                };
                if ready.is_none() {
                    ed.music.alike = None;
                    return ed.complain(tf!("The sound of {} can not be read", m.name));
                }
                s.ready = ready;
                for (at, reach) in std::mem::take(&mut s.waiting) {
                    ed.take(at, reach, true);
                }
            }))
        });
    }

    /// the hit at the playhead, or the one that is heard right now
    fn take_here(&mut self) {
        let fps = self.p.fps;
        let heard = self.player.sample().filter(|_| self.rate == 1.0).map(|at| (at / SR as f64 - self.player.late()) * fps.f64());
        let at = heard.unwrap_or(self.head() as f64);
        let Some(s) = &self.music.alike else { return };
        let here = |c: &&Clip| s.is(c) && (c.start as f64..c.end() as f64).contains(&at);
        let Some(c) = self.p.tracks.iter().flat_map(|t| &t.clips).find(here) else {
            return self.say("Move the playhead over the music first");
        };
        // people are off by some 50 ms when they tap
        let (secs, rate) = (c.moment(at - c.start as f64, fps), c.rate(at - c.start as f64, fps).abs().max(0.1));
        self.take(secs, if self.rate == 0.0 { 0.25 } else { 0.15 } * rate, true);
    }

    /// Take the sound that begins around `at` as one more example, or only as one more place.
    fn take(&mut self, at: f64, reach: f64, learn: bool) {
        let quiet = self.rate != 0.0;
        let Some(s) = self.search() else { return };
        let Some(ready) = s.ready.clone() else { return s.waiting.push((at, reach)) };
        let Some(t) = ready.near(at, reach).map(|t| ready.exact(t)) else {
            return self.say("Nothing begins there");
        };
        let near = move |o: &f64| (o - t).abs() < APART;
        s.change(|p| {
            p.no.retain(|o| !near(o));
            if !p.yes.iter().any(near) {
                p.only.retain(|o| !near(o));
                if learn { p.yes.push(t) } else { p.only.push(t) }
            }
        });
        if !quiet {
            self.play_hit(t);
        }
    }

    /// Only this sound, over whatever there is. The playhead stays.
    fn play_hit(&self, at: f64) {
        const LONG: usize = SR as usize * 2 / 5;
        const FADE: f32 = 960.0;
        let Some(ready) = self.music.alike.as_ref().and_then(|s| s.ready.clone()) else { return };
        let pcm = ready.pcm();
        let from = ((at - 0.01) * SR as f64).max(0.0) as usize;
        let part = pcm.samples().iter().skip(from).take(LONG).enumerate();
        let sound: Vec<[f32; 2]> = part
            .map(|(i, v)| {
                let gain = (i as f32 / 200.0).min((LONG - i) as f32 / FADE).min(1.0) * pcm.gain / 32768.0;
                v.map(|v| v as f32 * gain)
            })
            .collect();
        self.player.also(&sound, true);
    }

    /// once per frame: look again when somebody said something new, or the clip shows another part
    pub fn alike_tick(&mut self) {
        // the mouse says it again as long as it is there
        self.music.alike.iter_mut().for_each(|s| s.hover = None);
        let Some(s) = self.music.alike.as_ref().filter(|s| s.open) else { return };
        let mine = self.p.tracks.iter().flat_map(|t| &t.clips).filter(|c| s.is(c));
        let part = mine.map(|c| c.part(self.p.fps)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        let Some(part) = part else {
            // the clip is gone, undo brings it back and this too
            return self.music.alike.as_mut().unwrap().open = false;
        };
        let want = (s.picks.clone(), part);
        let Some(ready) = s.ready.clone().filter(|_| !s.busy && s.asked.as_ref() != Some(&want)) else { return };
        let s = self.music.alike.as_mut().unwrap();
        (s.busy, s.asked) = (true, Some(want.clone()));
        let of = Arc::as_ptr(&ready) as usize;
        self.spawn_here(move || {
            let hits = ready.find(&want.0.yes, &want.0.no, part);
            // shown at once, also while the mouse is down
            Msg::Do(Box::new(move |ed| {
                let mine = |s: &&mut Search| s.ready.as_ref().is_some_and(|r| Arc::as_ptr(r) as usize == of);
                if let Some(s) = ed.music.alike.as_mut().filter(mine) {
                    (s.hits, s.busy) = (hits, false);
                }
            }))
        });
    }

    /// Undo takes back what was said about the sounds first. False when there is nothing of that.
    pub fn alike_back(&mut self) -> bool {
        let Some(s) = self.search() else { return false };
        let Some(old) = s.past.pop() else { return false };
        s.picks = old;
        true
    }

    pub fn alike_can_undo(&self) -> bool {
        self.music.alike.as_ref().is_some_and(|s| s.open && !s.past.is_empty())
    }

    /// false when it was not open
    pub fn alike_close(&mut self) -> bool {
        self.search().map(|s| (s.open, s.hover) = (false, None)).is_some()
    }

    fn put_markers(&mut self) {
        let Some(s) = self.search() else { return };
        s.name = s.name.trim().to_string();
        if s.name.is_empty() {
            // stays English, it is saved
            s.name = "Sound".into();
        }
        let found = s.found();
        // from here on undo takes the markers back
        s.past.clear();
        let (name, color) = (s.name.clone(), s.color);
        let p = &self.p;
        let mine: Vec<Id> = p.tracks.iter().filter(|t| !t.lock).flat_map(|t| &t.clips).filter(|c| self.searched(c)).map(|c| c.id).collect();
        if mine.is_empty() {
            return self.say("The track is locked");
        }
        let p = self.edit();
        let count: usize = mine.into_iter().map(|id| p.put_found(id, &name, color, &found)).sum();
        self.say(if count == 1 { tf!("1 marker {name}") } else { tf!("{count} markers {name}") });
        self.search().unwrap().done = Some(found);
    }

    /// Cut at all markers or those with a name, or put one clip on each.
    pub fn use_marks(&mut self, cut: bool, name: Option<&str>) {
        if self.p.mark_frames(name).is_empty() {
            return self.say(tf!("There are no markers yet. {} puts them on music", Action::FindAlike.name()));
        }
        let ids = self.selected();
        let p = self.edit();
        let count = if cut { p.cut_at_marks(&ids, name) } else { p.place_on_marks(&ids, name) };
        self.say(match (cut, count) {
            (_, 0) => t!("No marker falls on these clips. Put the music under them first").into(),
            (true, 1) => t!("Cut at 1 marker").into(),
            (true, n) => tf!("Cut at {n} markers"),
            (false, 1) => t!("1 clip now ends on a marker").into(),
            (false, n) => tf!("{n} clips now end on a marker"),
        });
    }
}

/// a name and a colour that no other search has used
fn unused(p: &Project) -> (String, [u8; 3]) {
    let there = p.found_marks();
    let name = (1..).map(|i| format!("Sound {i}")).find(|n| !there.iter().any(|t| t.0 == *n)).unwrap();
    // yellow and blue are what markers get by hand
    let all = [1, 2, 4, 5, 0, 3].map(|i| theme::MARKERS[i]);
    let color = all.into_iter().find(|c| !there.iter().any(|t| t.1 == *c)).unwrap_or(all[there.len() % all.len()]);
    (name, color)
}

/// The mouse is on the wave of a clip in which sounds are looked for, `k` frames after its start, where a frame is `scale`
/// points wide. Returns what a click would do.
pub fn point(ed: &mut Editor, ui: &Ui, area: &Response, c: &Clip, k: f64, scale: f32) -> Option<String> {
    let fps = ed.p.fps;
    let alt = ui.input(|i| i.modifiers.alt);
    let playing = ed.rate != 0.0;
    let s = ed.music.alike.as_mut()?;
    s.hover = None;
    let ready = s.ready.clone()?;
    let at = c.moment(k, fps);
    // seconds of the file under one point of the screen
    let one = (c.rate(k, fps).abs() / fps.f64() / scale as f64).max(1e-6);
    let near = |all: &[f64]| {
        let best = all.iter().copied().min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))?;
        ((best - at).abs() < REACH as f64 * one).then_some(best)
    };
    let (yes, no) = (near(&s.picks.yes), near(&s.picks.no));
    if let Some(t) = yes {
        ui.set_cursor_icon(CursorIcon::PointingHand);
        if area.clicked() {
            ed.play_hit(t);
        }
        return Some(t!("Example, click to hear it").into());
    }
    if let Some(t) = no {
        ui.set_cursor_icon(CursorIcon::PointingHand);
        if area.clicked() {
            s.change(|p| p.no.retain(|o| *o != t));
        }
        return Some(t!("Put it back").into());
    }
    if let Some(t) = near(&s.found()) {
        ui.set_cursor_icon(CursorIcon::PointingHand);
        if area.clicked() {
            s.change(|p| if p.only.contains(&t) { p.only.retain(|o| *o != t) } else { p.no.push(t) });
            if !playing {
                ed.play_hit(t);
            }
        }
        return Some(t!("Not this one").into());
    }
    ui.set_cursor_icon(CursorIcon::Crosshair);
    let reach = (3.0 * REACH as f64 * one).max(0.03);
    let to = ready.near(at, reach)?;
    s.hover = Some(to);
    let first = s.picks.yes.is_empty();
    if area.clicked() {
        ed.take(to, 0.02, !alt || first);
    }
    Some(if first { t!("Find all like this") } else { t!("This one too") }.into())
}

/// lines over the wave of a clip, `left` is where it begins
pub fn paint(ed: &Editor, paint: &Painter, c: &Clip, rect: Rect, left: f32, scale: f32) {
    let Some(s) = ed.music.alike.as_ref().filter(|s| s.open && s.is(c)) else { return };
    let seen = paint.clip_rect().x_range();
    let on = |all: &[f64]| -> Vec<f32> {
        let mut x: Vec<f32> = c.when(all, ed.p.fps).into_iter().map(|w| left + w.1 as f32 * scale).filter(|x| seen.contains(*x)).collect();
        x.sort_by(f32::total_cmp);
        x
    };
    let sorted = |all: &[f64]| {
        let mut all = all.to_vec();
        all.sort_by(f64::total_cmp);
        on(&all)
    };
    let color = theme::rgb(s.color);
    let found = s.found();
    // once they are markers those are drawn
    let done = s.done.as_ref() == Some(&found);
    if !done {
        let all = on(&found);
        // far out they would only be a block of colour
        let close = all.windows(2).filter(|w| w[1] - w[0] < 5.0).count() * 2 > all.len();
        let line = Stroke::new(1.5, color.gamma_multiply(if close { 0.45 } else { 0.9 }));
        for x in all {
            paint.vline(x, if close { rect.bottom() - rect.height() * 0.3 } else { rect.top() }..=rect.bottom(), line);
        }
    }
    for x in sorted(&s.picks.no).into_iter().filter(|_| !done) {
        let at = pos2(x, rect.bottom() - 7.0);
        paint.vline(x, rect.top()..=rect.bottom(), Stroke::new(1.0, theme::DIM.gamma_multiply(0.5)));
        icons::paint(paint, at, icons::X, 10.0, theme::TEXT, false);
    }
    for x in sorted(&s.picks.yes).into_iter().filter(|_| !done) {
        paint.vline(x, rect.y_range(), Stroke::new(2.0, color));
        let at = |dx: f32, dy: f32| pos2(x + dx, rect.top() + dy);
        let flag = vec![at(-6.0, 0.0), at(6.0, 0.0), at(0.0, 8.0)];
        paint.add(Shape::convex_polygon(flag, color, Stroke::new(1.0, theme::BACK)));
    }
    if let Some(t) = s.hover {
        for x in on(&[t]) {
            paint.vline(x, rect.y_range(), Stroke::new(1.0, theme::TEXT));
        }
    }
}

/// above the timeline: what to do, the examples, how many were found, and what becomes of them
pub fn bar(ed: &mut Editor, ui: &mut Ui) {
    if ed.search().is_none() {
        return;
    }
    let p = ed.p.clone();
    let key = tip(ed, Action::FindAlike).rsplit_once('(').map_or(String::new(), |k| k.1.trim_end_matches(')').to_string());
    // how far the first look is, before there is anything to compare
    let s = ed.music.alike.as_ref().unwrap();
    let reading = s.ready.is_none().then(|| {
        let c = p.tracks.iter().flat_map(|t| &t.clips).find(|c| s.is(c));
        let pcm = c.and_then(|c| ed.bank.sound(&p, p.media_of(c)?, c, false));
        pcm.map_or(t!("Reading the sound").into(), |pcm| tf!("Listening to it {:.0}%", (pcm.looked() * 100.0).floor()))
    });
    let (mut close, mut put, mut here, mut again) = (false, false, false, false);
    let (mut hear, mut drop, mut then) = (None, None, None);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let s = ed.music.alike.as_mut().unwrap();
        close =
            icon_button(ui, icons::X, None, "Close").on_hover_text(t!("Close (Esc). What you picked stays until you come back")).clicked();
        if let Some(text) = reading {
            ui.spinner();
            ui.label(text);
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            return;
        }
        let found = s.found();
        if found.is_empty() && s.picks.yes.is_empty() {
            ui.label(t!("Click a sound in the wave, for example one kick, and all others like it are found"));
            here = ui.button(t!("Take the one at the playhead")).on_hover_text(tf!("Or press {key}, also while it plays")).clicked();
            return;
        }
        let done = s.done.as_ref() == Some(&found);
        let angle = |v: f32| (v.acos() - ENDS[0].acos()) / (ENDS[1].acos() - ENDS[0].acos());
        let mut more = angle(s.least().clamp(ENDS[1], ENDS[0]));
        if !s.picks.yes.is_empty() {
            ui.weak(t!("Fewer"));
            ui.spacing_mut().slider_width = 130.0;
            let r = slider(ui, Slider::new(&mut more, 0.0..=1.0).show_value(false));
            if r.double_clicked() {
                s.least = None;
            } else if r.changed() {
                s.least = Some((ENDS[0].acos() + more * (ENDS[1].acos() - ENDS[0].acos())).cos());
            }
            r.on_hover_text(t!("How alike they have to be. Double click: as it was found"));
            ui.weak(crate::lang::text_in("how alike", "More"));
        }
        // those that are seen, one that is trimmed off is no marker
        let count: usize = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| s.is(c)).map(|c| c.when(&found, p.fps).len()).sum();
        let strong = egui::RichText::new(tf!("{count} found")).font(theme::strong(theme::BODY.size));
        ui.add_sized([62.0, theme::ROW], egui::Label::new(strong));
        let there = p.found_marks().into_iter().find(|m| m.0 == s.name.trim());
        if done {
            let name = s.name.clone();
            ui.weak(tf!("are markers {} now", crate::lang::given(&name)));
            if ui.button(t!("Cut the video at them")).on_hover_text(t!("The selected clips, or the main track")).clicked() {
                then = Some((true, name.clone()));
            }
            if ui.button(t!("One clip on each")).on_hover_text(t!("Clips and pictures get as long as it is to the next marker")).clicked() {
                then = Some((false, name));
            }
            again = ui.button(t!("Another sound")).clicked();
            return;
        }
        let dot = ui.allocate_exact_size(vec2(theme::ROW, theme::ROW), Sense::click());
        ui.painter().rect_filled(dot.0.shrink(5.0), theme::ROUND, theme::rgb(s.color));
        dot.1.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Colour of the markers")));
        egui::Popup::menu(&dot.1).show(|ui| {
            ui.horizontal(|ui| {
                for c in theme::MARKERS {
                    let (r, one) = ui.allocate_exact_size(vec2(theme::ROW, theme::ROW), Sense::click());
                    ui.painter().rect_filled(r.shrink(4.0), theme::ROUND, theme::rgb(c));
                    if c == s.color || one.hovered() {
                        ring(ui.painter(), r, c == s.color);
                    }
                    if one.clicked() {
                        s.color = c;
                        ui.close();
                    }
                }
            });
        });
        dot.1.on_hover_text(t!("Colour of the markers"));
        let field = |n: &mut String| {
            ui.add(TextEdit::singleline(n).hint_text(t!("Kick")).desired_width(90.0).char_limit(60).margin(vec2(5.0, 3.0)))
        };
        name_field(&mut s.name, field);
        let word = match &there {
            Some(_) => t!("Replace markers"),
            None => t!("Put markers"),
        };
        let r = ui.add_enabled(count > 0, main(word));
        put = match there {
            Some((name, _, n)) => r.on_hover_text(tf!("There are {n} markers {name} from an earlier search")),
            None => r.on_hover_text(t!("On the clip, so they go where it goes")),
        }
        .clicked();
        ui.add_space(8.0);
        // behind everything else, so nothing moves away from the mouse when there is one more
        let hidden = s.picks.yes.len().saturating_sub(SHOWN);
        for (i, t) in s.picks.yes.iter().enumerate().skip(hidden) {
            let (id, rect) = ui.allocate_space(vec2(84.0, theme::ROW));
            let r = ui.interact(rect, id, Sense::click()).on_hover_text(t!("Hear this example"));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Hear this example")));
            let ink = crate::ui::widgets::under(ui.painter(), rect, &r, false, theme::RAISED);
            icons::paint(ui.painter(), rect.left_center() + vec2(11.0, 0.0), icons::PLAY, 11.0, theme::rgb(s.color), true);
            let text = format!("{}.{:.0}", clock(*t), (t.fract() * 10.0).floor());
            ui.painter().text(rect.left_center() + vec2(21.0, 0.0), Align2::LEFT_CENTER, text, theme::BODY, ink);
            let cross = rect.with_min_x(rect.right() - 22.0);
            if icon_at(ui, cross, id.with("gone"), icons::X, None, "Not an example").on_hover_text(t!("Not an example")).clicked() {
                drop = Some(i);
            } else if r.clicked() {
                hear = Some(*t);
            }
        }
        if hidden > 0 {
            ui.weak(tf!("and {hidden} more"));
        } else if ui.available_width() > 400.0 {
            ui.weak(t!("Click a line to take it away, or a sound that is missing"));
        }
    });
    if let Some(t) = hear {
        ed.play_hit(t);
    }
    let s = ed.music.alike.as_mut().unwrap();
    if let Some(i) = drop {
        s.change(|p| _ = p.yes.remove(i));
    }
    if again {
        let (name, color) = unused(&p);
        (s.name, s.color, s.picks, s.least, s.done) = (name, color, Picks::default(), None, None);
        s.past.clear();
    }
    if let Some((cut, name)) = then {
        ed.use_marks(cut, Some(&name));
    }
    if here {
        ed.take_here();
    }
    if put {
        ed.put_markers();
    }
    if close {
        ed.alike_close();
    }
}

/// in the right click menu: cut at markers, those of each search by themselves
pub fn menu(ed: &mut Editor, ui: &mut Ui) {
    ui.set_min_width(230.0);
    for a in [Action::CutMarkers, Action::PlaceMarkers] {
        item(ed, ui, a, true);
    }
    for (name, color, count) in ed.p.found_marks().into_iter().take(12) {
        ui.separator();
        let shown = crate::lang::given(&name);
        let (cut, place) = (tf!("Cut at {shown}"), tf!("One clip per {shown}"));
        let dot = |ui: &Ui, r: &Response| {
            let at = Pos2::new(r.rect.right() - 12.0, r.rect.center().y);
            ui.painter().circle_filled(at, 4.0, theme::rgb(color));
        };
        let r = ui.button(cut).on_hover_text(tf!("{count} markers"));
        dot(ui, &r);
        if r.clicked() {
            ed.use_marks(true, Some(&name));
        }
        if ui.button(place).clicked() {
            ed.use_marks(false, Some(&name));
        }
    }
}

/// a line for each search in the list of markers, hundreds of rows would help nobody
pub fn list(ed: &mut Editor, ui: &mut Ui) {
    for (name, color, count) in ed.p.found_marks() {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16.0, theme::ROW), Sense::hover());
            ui.painter().rect_filled(r.shrink2(vec2(2.0, 6.0)), theme::ROUND, theme::rgb(color));
            ui.label(crate::ui::widgets::seen(&crate::lang::given(&name)));
            ui.weak(if count == 1 { t!("1 found").into() } else { tf!("{count} found") });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, icons::X, None, "Remove them").on_hover_text(t!("Remove all of them")).clicked() {
                    ed.edit().remove_found(&name);
                }
            });
        });
    }
}

/// The whole way without a window: point at one, correct it, make markers of it, undo.
#[test]
fn markers_from_one_example() {
    use crate::render::{Gpu, Renderer};
    use std::time::Instant;
    let d = crate::media::tests::dir("alikeway");
    let f = d.join("song.wav");
    // a low drum every second from 0.25 on, a high one between two of them
    let drums = "aevalsrc='0.6*sin(2*PI*70*t)*exp(-14*mod(t+0.75,1))+0.3*sin(2*PI*2500*t)*exp(-30*mod(t+0.25,1))':d=20:s=48000";
    crate::media::tests::make(&["-f", "lavfi", "-i", drums], &f);
    let mut p = Project::default();
    p.media.push(Media { id: 50, ..crate::media::probe(&f).unwrap() });
    // 5 to 15 s of it, backwards: the drums begin at 14.25, 13.25 .. of the file
    let c = Clip { src_in: 5.0, reverse: true, ..Clip::new(60, Kind::Media(50), 30, 300) };
    p.tracks[1].clips.push(c);
    p.next_id = 100;
    p.check().unwrap();
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.replace_project(p, None);
    let wait = |ed: &mut Editor| {
        let begin = Instant::now();
        while ed.search().is_some_and(|s| s.ready.is_none() || s.busy || s.asked.as_ref().map(|a| &a.0) != Some(&s.picks)) {
            assert!(begin.elapsed().as_secs() < 120, "it never ends");
            std::thread::sleep(Duration::from_millis(5));
            ed.tick();
            ed.settle();
        }
    };
    ed.act(Action::FindAlike);
    assert!(ed.searched(ed.p.clip(60).unwrap()));
    ed.take(9.3, 0.2, true); // before it is ready
    wait(&mut ed);
    let found = |ed: &mut Editor| ed.search().unwrap().found();
    let low = found(&mut ed);
    assert!(low.len() == 10 && low.iter().enumerate().all(|(i, t)| (t - 5.25 - i as f64).abs() < 0.01), "{low:?}");
    // one is taken away, undo brings it back and leaves the project alone
    let s = ed.search().unwrap();
    s.change(|p| p.no.push(low[6]));
    wait(&mut ed);
    assert!(!found(&mut ed).iter().any(|t| (t - low[6]).abs() < 0.1));
    ed.act(Action::Undo);
    wait(&mut ed);
    assert_eq!((found(&mut ed).len(), ed.p.found_marks().len()), (10, 0));
    // backwards the last one of the file is the first: 14.25 s are 0.75 s after the start, between two frames
    ed.search().unwrap().name = "Low".into();
    ed.put_markers();
    ed.settle();
    let marks = |ed: &Editor, name: &str| ed.p.mark_frames(Some(name)).into_iter().collect::<Vec<_>>();
    let low = marks(&ed, "Low");
    assert!(low.len() == 10 && low.iter().enumerate().all(|(i, t)| (t - 52 - i as i64 * 30).abs() <= 1), "{low:?}");
    // the other sound gets another colour, the first one again takes the place of its own
    let (name, color) = unused(&ed.p);
    assert!(name != "Low" && color != ed.p.found_marks()[0].1);
    let s = ed.search().unwrap();
    (s.name, s.color, s.picks) = ("High".into(), color, Picks::default());
    ed.take(9.75, 0.1, true);
    wait(&mut ed);
    ed.put_markers();
    ed.settle();
    assert_eq!((marks(&ed, "Low").len(), marks(&ed, "High").len()), (10, 10));
    ed.put_markers();
    ed.settle();
    assert_eq!((marks(&ed, "Low").len(), marks(&ed, "High").len()), (10, 10));
    ed.act(Action::Undo);
    assert_eq!((marks(&ed, "Low").len(), marks(&ed, "High").len()), (10, 0), "one step");
    ed.act(Action::Undo);
    assert_eq!(ed.p.found_marks(), []);
    // Escape closes it, and what was picked is still there when it is opened again
    ed.act(Action::Deselect);
    assert!(ed.search().is_none());
    ed.act(Action::FindAlike);
    assert_eq!(found(&mut ed).len(), 10);
    ed.act(Action::Delete);
    ed.tick();
    assert!(ed.search().is_none(), "its clip is gone");
    ed.replace_project(Project::default(), None);
    ed.act(Action::FindAlike);
    assert!(ed.search().is_none(), "there is no music");
    drop(ed);
    crate::media::tests::clear(&d);
}
