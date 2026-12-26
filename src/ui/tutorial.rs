//! The tutorial: a new person cuts an example on the real buttons. A step looks at the project to know what is left to do,
//! and the bubble goes where the thing said it is with `spot`.
use crate::model::*;
use crate::ui::files::Then;
use crate::ui::settings::config_dir;
use crate::ui::widgets::{self, big, icon_button, icons, main, modal};
use crate::ui::workspace::Panel;
use crate::ui::{Action, Editor, library, mark, theme};
use eframe::egui::{self, Align, Context, Id as Name, Key, Layout, Mesh, Modifiers, Pos2, Rect, RichText, Shape, Ui, Vec2, pos2, vec2};
use std::fmt::Debug;
use std::hash::Hash;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[cfg(test)]
mod film_tests;

const FILM: &[u8] = include_bytes!("../../assets/example/film.mp4");
const TUNE: &[u8] = include_bytes!("../../assets/example/tune.ogg");
const GREY: (i64, i64) = (120, 240);
const LONG: i64 = 360;
const NEAR: i64 = 10;
pub const DISCORD: &str = "https://discord.gg/5M2BxscqTw";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Play,
    Playhead,
    Cut,
    Remove,
    Title,
    Frame,
    Music,
    Export,
}

impl Step {
    pub const ALL: [Step; 8] = [Step::Play, Step::Playhead, Step::Cut, Step::Remove, Step::Title, Step::Frame, Step::Music, Step::Export];
}

#[derive(Default)]
pub struct State {
    pub welcome: bool,
    pub tour: Option<Tour>,
}

pub struct Tour {
    step: usize,
    found: Vec<Arc<Project>>,
    seen: bool,
    title: Option<(Id, String)>,
    pub say: Option<Say>,
    wanted: Vec<Panel>,
    looked: f64,
    helped: bool,
    leaving: bool,
    film: Id,
    tune: Id,
    balloon: Id,
    back: Option<PathBuf>,
    opened: usize,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Say {
    pub text: String,
    pub at: At,
    panels: &'static [Panel],
    does: Option<Action>,
    list: Vec<(&'static str, bool)>,
    enough: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum At {
    Named(&'static str),
    Tab(&'static str),
    Frame(i64),
    Clip(Id),
    Seen(Id),
    File(Id),
}

/// Whatever the tutorial points at says here where it is, each time it is drawn.
pub fn spot(ui: &Ui, name: impl Hash + Debug, rect: Rect) {
    let now = ui.ctx().cumulative_pass_nr();
    let rect = rect.intersect(ui.clip_rect());
    if rect.is_positive() {
        ui.data_mut(|d| d.insert_temp(Name::unique(("spot", name)), (now, rect)));
    }
}
pub fn find(ctx: &Context, name: impl Hash + Debug) -> Option<Rect> {
    let at: Option<(u64, Rect)> = ctx.data(|d| d.get_temp(Name::unique(("spot", name))));
    at.filter(|a| a.0 + 1 >= ctx.cumulative_pass_nr()).map(|a| a.1)
}

const CUTTING: &[Panel] = &[Panel::Timeline, Panel::Player];

fn say(text: impl Into<String>, at: At, panels: &'static [Panel]) -> Option<Say> {
    Some(Say { text: text.into(), at, panels, does: None, list: vec![], enough: false })
}
fn act(text: impl Into<String>, at: At, panels: &'static [Panel], does: Action) -> Option<Say> {
    say(text, at, panels).map(|s| Say { does: Some(does), ..s })
}

impl Tour {
    /// where picture `n` of the film is on the timeline, and whether somebody has cut there
    fn cut(&self, p: &Project, n: i64) -> Option<(i64, bool)> {
        let (at, id) = p.uses_of(self.film, n).first().copied()?;
        let c = p.clip(id)?;
        Some((at, (at - c.start).min(c.end() - at) <= NEAR))
    }
    fn piece(&self, p: &Project, n: i64) -> Option<Id> {
        p.uses_of(self.film, n).first().map(|u| u.1)
    }

    /// One of the two good parts of the film is gone, or all of it.
    fn lost(&self, p: &Project) -> bool {
        [GREY.0 / 2, (GREY.1 + LONG) / 2].iter().any(|n| self.piece(p, *n).is_none())
    }

    /// What is left to do in this step. None: it is done.
    fn now(&mut self, ed: &Editor) -> Option<Say> {
        use At::*;
        let (p, head) = (&*ed.p, ed.head());
        let near = |at: i64| (head - at).abs() <= NEAR;
        let undo = || {
            let text = t!("Something is gone that we still need. Undo brings it back, as it does with everything you change.");
            act(text, Named(Action::Undo.info().0), CUTTING, Action::Undo)
        };
        match *Step::ALL.get(self.step)? {
            Step::Play => {
                self.seen |= ed.rate != 0.0;
                if self.seen && ed.rate == 0.0 {
                    return None;
                }
                let text = t!("This is a short film, and in the middle nothing happens for a while. Press play and watch it once.");
                act(text, Named(Action::Play.info().0), &[Panel::Player], Action::Play)
            }
            Step::Playhead | Step::Cut | Step::Remove if self.lost(p) => undo(),
            Step::Playhead => {
                let (at, _) = self.cut(p, GREY.0).filter(|c| !c.1 && !near(c.0))?;
                let text = t!(
                    "The orange line is called the playhead. It stands on the moment you see in the player. Take it by its top and drag it to where the film turns grey."
                );
                say(text, Frame(at), CUTTING)
            }
            Step::Cut => {
                self.piece(p, (GREY.0 + GREY.1) / 2)?;
                let (first, last) = (self.cut(p, GREY.0).filter(|c| !c.1), self.cut(p, GREY.1).filter(|c| !c.1));
                let here = Named(Action::Split.info().0);
                match (first, last) {
                    (Some((at, _)), _) if near(at) => {
                        act(t!("Now press Split. It cuts the film in two at the playhead."), here, CUTTING, Action::Split)
                    }
                    (Some((at, _)), _) => say(t!("Drag the playhead to where the grey part begins."), Frame(at), CUTTING),
                    (_, Some((at, _))) if near(at) => act(t!("And press Split once more."), here, CUTTING, Action::Split),
                    (_, Some((at, _))) => say(t!("Good. Now drag the playhead to where the grey part ends."), Frame(at), CUTTING),
                    _ => None,
                }
            }
            Step::Remove => {
                let grey = self.piece(p, (GREY.0 + GREY.1) / 2)?;
                if [GREY.0, GREY.1].iter().any(|n| self.cut(p, *n).is_some_and(|c| !c.1)) {
                    self.step -= 1;
                    let again = self.now(ed);
                    self.step += 1;
                    return again;
                }
                if !ed.sel.contains(&grey) {
                    return say(t!("The grey part is a piece of its own now. Click it."), Clip(grey), CUTTING);
                }
                let text = t!("Delete it. The rest moves up by itself, so there is no gap.");
                act(text, Named(Action::Delete.info().0), CUTTING, Action::Delete)
            }
            Step::Title => {
                let before = &self.found[self.step];
                let words = |c: &crate::model::Clip| {
                    let own = matches!(&c.kind, Kind::Text(s) if s.font != EMOJI) && before.clip(c.id).is_none();
                    own.then(|| (c.id, c.words().unwrap_or("").to_string()))
                };
                let Some((id, text)) = p.tracks.iter().flat_map(|t| &t.clips).find_map(words) else {
                    self.title = None;
                    let panels = &[Panel::Library, Panel::Player];
                    return if library::at(&ed.ctx) != "Text" {
                        say(t!("Now a title. Open Text: everything you can add is behind these tabs."), Tab("Text"), panels)
                    } else if ed.settings.one_click {
                        say(t!("Click a style you like."), Named(Panel::Library.name()), panels)
                    } else {
                        say(t!("Double click a style you like."), Named(Panel::Library.name()), panels)
                    };
                };
                if self.title.as_ref().is_none_or(|t| t.0 != id) {
                    self.title = Some((id, text.clone()));
                }
                if self.title.as_ref().is_some_and(|t| t.1 != text) && !text.trim().is_empty() {
                    return None;
                }
                let here = if ed.sel.contains(&id) { Named("words") } else { Clip(id) };
                say(
                    t!("Type what it should say. To change it later, double click it in the player."),
                    here,
                    &[Panel::Details, Panel::Player],
                )
            }
            Step::Frame => {
                let before = &self.found[self.step];
                let mut done = [false; 3];
                for c in p.tracks.iter().flat_map(|t| &t.clips) {
                    let Some(old) = before.clip(c.id) else { continue };
                    let other = |a: Param| c.get(a, 0.0) != old.get(a, 0.0);
                    let wide = |c: &crate::model::Clip| if let Kind::Text(s) = &c.kind { s.wide } else { None };
                    done[0] |= other(Param::X) || other(Param::Y);
                    done[1] |= other(Param::Scale);
                    done[2] |= other(Param::Width) || other(Param::Height) || wide(c) != wide(old);
                }
                if done == [true; 3] {
                    return None;
                }
                let enough = done != [false; 3];
                if !enough && p.clip(self.balloon).is_none() {
                    return undo();
                }
                let player = &[Panel::Player];
                // a long title can lie over the balloon, its frame does as well
                let seen = |id: &Id| p.clip(*id).is_some_and(|c| (c.start..c.end()).contains(&head));
                // and only one clip at a time has a frame
                if !enough && ed.selected().iter().filter(|id| seen(id)).count() != 1 {
                    let text = t!("The balloon lies on top of the film as a picture of its own. Click it in the player.");
                    return say(text, Seen(self.balloon), player);
                }
                let text = t!("Now pull at its frame. Photos, videos and texts work the same way.");
                let list =
                    [t!("Drag it to another place"), t!("Pull a corner to change its size"), t!("Pull the dot at a side to stretch it")];
                say(text, Named("picture"), player).map(|s| Say { list: list.into_iter().zip(done).collect(), enough, ..s })
            }
            Step::Music => {
                let sound = |c: &crate::model::Clip| p.media_of(c).is_some_and(|m| m.audio && !m.video);
                if p.tracks.iter().flat_map(|t| &t.clips).any(sound) {
                    return None;
                }
                if p.media(self.tune).is_none() {
                    return undo();
                }
                let panels = &[Panel::Library, Panel::Timeline];
                if find(&ed.ctx, ("file", self.tune)).is_some() {
                    return say(
                        t!(
                            "Here is a short tune. Drag it down to the beginning of the film. Or double click it, then it goes where the playhead stands."
                        ),
                        File(self.tune),
                        panels,
                    );
                }
                say(t!("Next is music. Open Sound, your songs are there under Files."), Tab("Sound"), panels)
            }
            Step::Export => {
                if p.duration() == 0 {
                    return undo();
                }
                if ed.show_export {
                    self.seen = true;
                    let text = t!("The orange button starts it. You do not have to do that now, just close this window with the cross.");
                    return say(text, Named("export_now"), &[]);
                }
                let text = t!("Your video is ready. Export makes a file of it, to send or upload. Press it and have a look.");
                (!self.seen).then(|| act(text, Named("export"), &[], Action::Export)).flatten()
            }
        }
    }

    #[cfg(test)]
    pub fn step(&self) -> usize {
        self.step
    }
    pub fn back(&self) -> Option<PathBuf> {
        self.back.clone()
    }

    /// is there nothing in it but the example?
    fn only_example(&self, p: &Project) -> bool {
        p.media.iter().all(|m| m.is_line() || m.id == self.film || m.id == self.tune)
    }
}

/// The example is written once and stays, a few hundred kB: somebody may keep the project that uses it.
fn file(name: &str, ending: &str, bytes: &[u8]) -> Result<Media, String> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _lock = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let folder = config_dir().join("example");
    let path = folder.join(format!("{name}.{ending}"));
    if std::fs::metadata(&path).map_or(0, |m| m.len()) != bytes.len() as u64 {
        std::fs::create_dir_all(&folder)
            .and_then(|_| replace_file(&path, bytes))
            .map_err(|e| tf!("could not write {}: {e}", path.display()))?;
    }
    Ok(Media { name: format!("{name}.{ending}"), path, ..Default::default() })
}

/// the film in one piece, a balloon over its end, and a tune that waits in the library
fn example() -> Result<(Project, [Id; 3]), String> {
    let mut p = Project { w: 1280, h: 720, fps: Fps { num: 30, den: 1 }, ..Default::default() };
    let [film, tune, clip, balloon] = [(); 4].map(|_| p.id());
    // as `probe` finds them, a test compares it. Asking ffprobe would stop the window for a moment
    p.media = vec![
        Media {
            id: film,
            dur: 12.0,
            w: 1280,
            h: 720,
            fps: 30.0,
            video: true,
            matrix: "bt709".into(),
            vcodec: "h264".into(),
            ..file(t!("Example"), "mp4", FILM)?
        },
        Media {
            id: tune,
            dur: 7.9,
            audio: true,
            sounds: vec![Sound { name: format!("Track {}", 1), channels: 2 }],
            ..file(t!("Music"), "ogg", TUNE)?
        },
    ];
    p.tracks[0].clips.push(Clip::new(clip, Kind::Media(film), 0, LONG));
    let mut c = Clip::new(balloon, Kind::Text(Emoji::style("🎈")), GREY.1 + 20, LONG - GREY.1 - 20);
    for (what, v) in [(Param::X, 0.36), (Param::Y, 0.24), (Param::Scale, 0.8)] {
        c.anim(what).v = v;
    }
    p.place_above(c);
    Ok((p, [film, tune, balloon]))
}

impl Editor {
    /// Puts the example into the place of the project, which was saved or empty. `back`: that one is opened again afterwards.
    pub(super) fn begin_tutorial(&mut self, back: Option<PathBuf>) {
        self.tutorial.welcome = false;
        let (p, [film, tune, balloon]) = match example() {
            Ok(e) => e,
            Err(e) => return self.complain(e),
        };
        self.replace_project(p, None);
        (self.fullscreen, self.show_export, self.show_settings) = (false, false, false);
        library::open_first(&self.ctx, "Media");
        self.tutorial.tour = Some(Tour {
            step: 0,
            found: vec![],
            seen: false,
            title: None,
            say: None,
            wanted: vec![],
            looked: 0.0,
            helped: false,
            leaving: false,
            film,
            tune,
            balloon,
            back,
            opened: self.opened(),
        });
        self.go_to_part(0);
    }

    /// What is open is the example and nothing of anybody: it may go without a question, and is no draft to be offered again.
    pub fn only_example(&self) -> bool {
        self.path.is_none() && self.tutorial.tour.as_ref().is_some_and(|t| t.opened == self.opened() && t.only_example(&self.p))
    }

    fn go_to_part(&mut self, step: usize) {
        self.play(0.0);
        self.commit();
        let Some(tour) = &mut self.tutorial.tour else { return };
        if step < tour.step
            && let Some(p) = tour.found.get(step).cloned()
        {
            // that is a change like any other, so it can be undone too
            let next_id = self.p.next_id;
            *Arc::make_mut(&mut self.p) = Project { next_id, ..(*p).clone() };
        }
        let balloon = tour.balloon;
        tour.found.truncate(step);
        tour.found.push(self.p.clone());
        (tour.step, tour.seen, tour.title, tour.say, tour.leaving) = (step, false, None, None, false);
        self.commit();
        self.sel.clear();
        (self.blade, self.cropping, self.draw.tool) = (false, false, None);
        match Step::ALL.get(step) {
            Some(Step::Title) => self.seek(self.head().min(self.p.duration() - 95)),
            Some(Step::Frame) => self.go_see(&[balloon].into()),
            Some(Step::Music) => self.seek(0),
            _ => {}
        }
    }

    /// Goes on without it. What the next steps need is done for them.
    fn skip_part(&mut self) {
        let Some(tour) = &self.tutorial.tour else { return };
        let step = tour.step;
        if matches!(Step::ALL.get(step), Some(Step::Cut | Step::Remove)) {
            let mut p = (*self.p).clone();
            for n in [GREY.0, GREY.1] {
                if let Some(((at, false), id)) = tour.cut(&p, n).zip(tour.piece(&p, n)) {
                    p.split(id, at);
                }
            }
            if let Some(grey) = tour.piece(&p, (GREY.0 + GREY.1) / 2).filter(|_| Step::ALL[step] == Step::Remove) {
                p.delete(&[grey].into(), true);
            }
            *self.edit() = p;
        }
        self.go_to_part(step + 1);
    }

    /// Can what is asked for not be done here and now?
    fn astray(&self, say: &Say) -> bool {
        self.p.open != self.p.main_line()
            || match say.at {
                At::Clip(_) if self.blade => true,
                At::Seen(_) if self.sel.len() > 1 => true,
                // it is open, but not at the part that has it
                At::Tab(name) if library::at(&self.ctx) == name => true,
                _ => place(self, say).is_none(),
            }
    }

    /// Something else was done than asked, and now the thing is not there: this brings it back on screen. Nobody's work is changed.
    fn put_right(&mut self, tour: &mut Tour, say: &Say) {
        let main = self.p.main_line();
        if self.p.open != main {
            return self.open_line(main);
        }
        // it would cut what has to be clicked
        self.blade = false;
        let missing = say.panels.iter().copied().find(|p| find(&self.ctx, p.name()).is_none());
        // two that share one place would take turns for ever
        self.show_panel = missing.filter(|p| !tour.helped || say.panels.first() == Some(p));
        tour.helped |= self.show_panel.is_some() && self.show_panel != say.panels.first().copied();
        if self.show_panel.is_some() {
            return;
        }
        match say.at {
            At::Frame(_) | At::Clip(_) => self.zoom_fit = true,
            At::Named("words") => self.open_tab = Some("Text"),
            At::Tab("Sound") if library::at(&self.ctx) == "Sound" => library::open_first(&self.ctx, "Sound"),
            At::Seen(id) if self.rate == 0.0 && id == tour.balloon => {
                self.sel.clear();
                self.go_see(&[id].into())
            }
            _ => {}
        }
    }

    /// away from the example, to the project from before or to an empty one
    fn end_tutorial(&mut self) {
        let back = self.tutorial.tour.as_ref().and_then(|t| t.back.clone());
        self.show_export = false;
        self.leave_for(back.map_or(Then::New, Then::Open));
    }

    /// it is a project like all others from now on
    fn keep_example(&mut self) {
        self.tutorial.tour = None;
        // or it would count as saved as long as nothing in it is changed
        self.saved = Arc::default();
        self.save();
    }

    /// Escape asks whether to leave, unless something else is open that it closes.
    pub fn tutorial_keys(&mut self) {
        let ctx = self.ctx.clone();
        let busy = self.fullscreen
            || self.typing.is_some()
            || self.blade
            || self.cropping
            || egui::Popup::is_any_open(&ctx)
            || ctx.text_edit_focused();
        let Some(t) = &mut self.tutorial.tour else { return };
        if !busy && ctx.memory(|m| m.top_modal_layer().is_none()) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            t.leaving = true;
        }
    }
}

/// Dims what a step is not about. It lies on the panels and below all windows and menus, and stops no click.
pub fn dim(ed: &Editor, ui: &Ui) {
    let Some(say) = ed.tutorial.tour.as_ref().and_then(|t| t.say.as_ref()) else { return };
    let ctx = ui.ctx();
    let mut bright: Vec<Rect> = say.panels.iter().filter_map(|p| find(ctx, p.name())).collect();
    bright.extend(place(ed, say).map(|r| r.expand(4.0)));
    let window = ctx.content_rect();
    let edges = |from: f32, to: f32, all: Vec<f32>| {
        let mut all: Vec<f32> = all.into_iter().filter(|v| (from..to).contains(v)).chain([from, to]).collect();
        all.sort_by(f32::total_cmp);
        all
    };
    let xs = edges(window.left(), window.right(), bright.iter().flat_map(|r| [r.left(), r.right()]).collect());
    let ys = edges(window.top(), window.bottom(), bright.iter().flat_map(|r| [r.top(), r.bottom()]).collect());
    let mut dark = Mesh::default();
    for (x, y) in xs.windows(2).flat_map(|x| ys.windows(2).map(move |y| (x, y))) {
        let part = Rect::from_min_max(pos2(x[0], y[0]), pos2(x[1], y[1]));
        if part.is_positive() && !bright.iter().any(|r| r.contains(part.center())) {
            dark.add_colored_rect(part, theme::SHADE);
        }
    }
    ui.painter().add(Shape::mesh(dark));
}

/// where the thing is that a step is about
pub fn place(ed: &Editor, say: &Say) -> Option<Rect> {
    let ctx = &ed.ctx;
    match say.at {
        At::Named(name) => find(ctx, name),
        At::Tab(name) => find(ctx, ("tab", name)),
        At::Clip(id) => find(ctx, ("clip", id)),
        At::File(id) => find(ctx, ("file", id)),
        At::Frame(f) => {
            let ruler = find(ctx, "ruler")?;
            let x = ruler.left() + ((f as f64 - ed.scroll) * ed.scale as f64) as f32;
            Some(Rect::from_x_y_ranges(x - 9.0..=x + 9.0, ruler.y_range())).filter(|r| ruler.contains(r.center()))
        }
        At::Seen(id) => {
            let (canvas, c) = (find(ctx, "picture")?, ed.p.clip(id)?);
            if !(c.start..c.end()).contains(&ed.head()) {
                return None;
            }
            let get = |p| c.get(p, (ed.head() - c.start) as f64);
            let at = canvas.min + canvas.size() * vec2(0.5 + get(Param::X), 0.5 + get(Param::Y));
            Some(Rect::from_center_size(at, Vec2::splat(canvas.height() * 0.3 * get(Param::Scale))))
        }
    }
}

/// A place in the window for a bubble of this size: beside `spot`, and on as little as can be of `see`, each with its weight.
fn beside(window: Rect, spot: Rect, size: Vec2, see: &[(Rect, f32)]) -> Rect {
    const GAP: f32 = 16.0;
    let far = (spot.size() + size) / 2.0 + Vec2::splat(GAP);
    let along = |room: f32| [0.0, -room, room];
    let slide = ((size - spot.size()) / 2.0).abs();
    let mut all = vec![];
    for way in [1.0, -1.0] {
        all.extend(along(slide.x).map(|x| vec2(x, far.y * way)));
        all.extend(along(slide.y).map(|y| vec2(far.x * way, y)));
    }
    let inside = window.shrink(8.0);
    let over = |a: Rect, b: Rect| a.intersect(b).size().max(Vec2::ZERO).x * a.intersect(b).size().max(Vec2::ZERO).y;
    let fit = |by: Vec2| {
        let r = Rect::from_center_size(spot.center() + by, size);
        let min = r.min.min(inside.max - size).max(inside.min);
        Rect::from_min_size(min, size)
    };
    let cost = |r: &Rect| {
        over(*r, spot) * 100.0 + see.iter().map(|(s, weight)| over(*r, *s) * weight).sum::<f32>() + r.center().distance(spot.center())
    };
    all.into_iter().map(fit).min_by(|a, b| cost(a).total_cmp(&cost(b))).unwrap()
}

/// Once per frame, over everything else.
pub fn show(ed: &mut Editor, ctx: &Context) {
    if ed.tutorial.welcome {
        return welcome(ed, ctx);
    }
    if ed.tutorial.tour.as_ref().is_some_and(|t| t.opened != ed.opened()) {
        ed.tutorial.tour = None;
    }
    let Some(mut tour) = ed.tutorial.tour.take() else { return };
    let new = tour.now(ed);
    let time = ctx.input(|i| i.time);
    let done = new.is_none();
    if let Some(new) = new {
        if tour.say.as_ref().is_none_or(|s| s.at != new.at) {
            (tour.wanted, tour.looked, tour.helped) = (new.panels.iter().rev().copied().collect(), time, false);
        }
        tour.say = Some(new);
    }
    let (step, leaving) = (tour.step, tour.leaving);
    let say = tour.say.clone();
    if let Some(say) = &say {
        // it would run away from the place it was just dragged to
        if ed.held && matches!(say.at, At::Frame(_)) {
            ed.play(0.0);
        }
        if let Some(p) = tour.wanted.pop() {
            ed.show_panel = ed.show_panel.or(Some(p).filter(|p| find(ctx, p.name()).is_none()));
        } else if !done && (ed.astray(say) || !tour.helped && say.panels.iter().any(|p| find(ctx, p.name()).is_none())) {
            const PATIENCE: f64 = 1.0;
            if time - ed.busy.max(tour.looked) > PATIENCE && !ctx.input(|i| i.pointer.any_down()) {
                tour.looked = time;
                ed.put_right(&mut tour, say);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
    }
    ed.tutorial.tour = Some(tour);

    if step == Step::ALL.len() {
        return the_end(ed, ctx);
    }
    if leaving {
        return leave(ed, ctx);
    }
    let enough = say.as_ref().is_some_and(|s| s.enough);
    let rest = match Step::ALL[step] {
        Step::Title => 1.6,
        Step::Frame if !done => 7.0,
        _ => 0.7,
    };
    if (done || enough) && !ctx.input(|i| i.pointer.any_down()) {
        let left = rest - (time - ed.busy);
        if left <= 0.0 || say.is_none() {
            return ed.go_to_part(step + 1);
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
    let other = ctx.memory(|m| m.top_modal_layer().is_some());
    if let Some(say) = say.filter(|_| !ed.fullscreen && !other) {
        bubble(ed, ctx, step, &say, done || enough);
    }
}

fn bubble(ed: &mut Editor, ctx: &Context, step: usize, say: &Say, done: bool) {
    let wide = 270.0 * (1.0 + (crate::lang::now().room - 1.0) / 2.0);
    let id = Name::unique("tutorial");
    let spot = place(ed, say).or_else(|| find(ctx, say.panels.first()?.name()));
    let window = ctx.content_rect();
    let size = ctx.memory(|m| m.area_rect(id)).map_or(vec2(wide + 24.0, 130.0), |r| r.size());
    let mut panels: Vec<_> = say.panels.iter().filter_map(|p| Some((find(ctx, p.name())?, 1.0))).collect();
    panels.extend(find(ctx, "picture").map(|r| (r, 2.0)));
    if say.panels.first() == Some(&Panel::Timeline) {
        panels.extend(ed.p.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| Some((find(ctx, ("clip", c.id))?, 10.0))));
    }
    let ruler = find(ctx, "ruler").filter(|_| matches!(say.at, At::Frame(_)));
    panels.extend(ruler.map(|r| (r, 50.0)));
    let tabs = spot.filter(|_| matches!(say.at, At::Tab(_)));
    panels.extend(tabs.zip(find(ctx, Panel::Library.name())).map(|(tab, all)| (all.with_max_y(tab.bottom()), 50.0)));
    panels.extend(ctx.memory(|m| m.area_rect(Name::unique("export"))).filter(|_| ed.show_export).map(|r| (r, 5.0)));
    let around = match spot {
        Some(spot) => beside(window, spot, size, &panels),
        None => beside(window, Rect::from_center_size(window.center_bottom(), Vec2::ZERO), size, &panels),
    };
    let (mut back, mut skip, mut leave) = (false, false, false);
    let frame = egui::Frame::popup(&ctx.global_style()).stroke(egui::Stroke::new(1.0, theme::DIM)).inner_margin(12.0);
    let order = if ed.show_export { egui::Order::Foreground } else { egui::Order::Middle };
    let area = egui::Area::new(id).order(order).fixed_pos(around.min).constrain(true);
    let r = area.show(ctx, |ui| {
        frame.show(ui, |ui| {
            ui.set_width(wide);
            ui.horizontal(|ui| {
                ui.weak(tf!("{} of {}", step + 1, Step::ALL.len()));
                if done {
                    ui.label(RichText::new(crate::lang::text_in("step", "Done")).color(theme::GOOD));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    leave = icon_button(ui, icons::X, None, "Leave the tutorial").on_hover_text(t!("Leave the tutorial")).clicked();
                });
            });
            ui.label(RichText::new(&say.text).size(theme::TITLE).color(theme::TEXT));
            for (what, done) in &say.list {
                let color = if *done { theme::GOOD } else { theme::TEXT };
                ui.label(RichText::new(format!("{}  {}", if *done { icons::CHECK } else { "•" }, t!(what))).color(color));
            }
            if let Some(a) = say.does {
                ui.weak(widgets::tip(ed, a));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if step > 0 {
                    back = ui.button(t!("Back")).clicked();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    skip = ui.button(if done { t!("Go on") } else { t!("Skip this step") }).clicked();
                });
            });
        });
    });
    if let Some(spot) = spot {
        let paint = ctx.layer_painter(r.response.layer_id);
        widgets::ring(&paint, spot.expand(3.0), true);
        point(&paint, r.response.rect, spot.expand(3.0));
        if let Some(ruler) = ruler {
            let head = ruler.left() + ((ed.head() as f64 - ed.scroll) * ed.scale as f64) as f32;
            let way = spot.center().x - head;
            if way.abs() > 100.0 && ruler.x_range().contains(head) {
                let from = pos2(head.min(ruler.right() - 36.0) + 42.0 * way.signum(), ruler.top() + 8.0);
                for line in [egui::Stroke::new(6.0, theme::PANEL), egui::Stroke::new(2.0, theme::TEXT)] {
                    paint.arrow(from, vec2(28.0 * way.signum(), 0.0), line);
                }
            }
        }
    }
    match (leave, back, skip) {
        (true, ..) => ed.tutorial.tour.iter_mut().for_each(|t| t.leaving = true),
        (_, true, _) => ed.go_to_part(step - 1),
        (.., true) => ed.skip_part(),
        _ => {}
    }
}

/// a small corner of the bubble that shows at the thing
fn point(paint: &egui::Painter, bubble: Rect, spot: Rect) {
    let to = spot.clamp(bubble.clamp(spot.center()));
    let from = bubble.shrink(10.0).clamp(to);
    let way = to - from;
    let way = if way.x.abs() > way.y.abs() { vec2(way.x, 0.0) } else { vec2(0.0, way.y) };
    let tip = from + way * ((way.length() - 2.0).min(20.0) / way.length().max(1.0));
    if !bubble.contains(tip) {
        let side = way.normalized().rot90() * 8.0;
        let foot: Pos2 = bubble.shrink(1.0).clamp(tip);
        paint.add(Shape::convex_polygon(vec![foot - side, tip, foot + side], theme::DIM, egui::Stroke::NONE));
    }
}

/// the crab beside the words of a window
fn card(ctx: &Context, id: &str, title: &str, words: impl FnOnce(&mut Ui), buttons: impl FnOnce(&mut Ui)) -> egui::ModalResponse<()> {
    modal(ctx, id, 440.0, |ui| {
        ui.horizontal(|ui| {
            mark::large(ui, 96.0);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.heading(t!(title));
                ui.add_space(4.0);
                words(ui);
            });
        });
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Center), buttons);
    })
}

/// Whoever opened a project or a file by double click gets that, and a question about work that was lost comes first.
fn welcome(ed: &mut Editor, ctx: &Context) {
    if ed.path.is_some() || ed.importing > 0 || *ed.p != Project::default() || ed.files.asks() || ed.lacks.is_some() {
        return;
    }
    let text = t!("Cut a short example film yourself, right here on the real buttons. It takes a few minutes.");
    let (mut yes, mut no) = (false, false);
    card(
        ctx,
        "welcome",
        t!("Welcome to rustcut"),
        |ui| _ = ui.label(text),
        |ui| {
            yes = ui.add(main("Show me")).clicked();
            no = ui.add(big("I know my way")).clicked();
        },
    );
    no |= ctx.input(|i| i.key_pressed(Key::Escape));
    if yes {
        ed.act(Action::Tutorial);
    }
    if yes || no {
        ed.tutorial.welcome = false;
    }
}

/// Escape is pressed for many things, so this asks. The second one leaves.
fn leave(ed: &mut Editor, ctx: &Context) {
    let text = t!("The example goes away unless you keep it. The tutorial is in the menu Help whenever you want it.");
    let (mut on, mut end, mut keep) = (false, false, false);
    let r = card(
        ctx,
        "leave_tutorial",
        t!("Leave the tutorial?"),
        |ui| _ = ui.label(text),
        |ui| {
            end = ui.add(main("Leave")).clicked();
            keep = ui.add(big("Keep the example")).clicked();
            on = ui.add(big("Go on")).clicked();
        },
    );
    if on || r.backdrop_response.clicked() {
        ed.tutorial.tour.iter_mut().for_each(|t| t.leaving = false);
    } else if keep {
        ed.keep_example();
    } else if end || r.should_close() {
        ed.end_tutorial();
    }
}

fn the_end(ed: &mut Editor, ctx: &Context) {
    if ed.search.is_some() || ctx.memory(|m| m.top_modal_layer()).is_some_and(|l| l.id != Name::unique("tutorial_done")) {
        return;
    }
    let (mut end, mut keep, mut look, mut talk) = (false, false, false, false);
    let back = ed.tutorial.tour.as_ref().is_some_and(|t| t.back.is_some());
    let search = widgets::tip(ed, Action::Search);
    card(
        ctx,
        "tutorial_done",
        t!("You can cut videos now"),
        |ui| {
            ui.label(t!("Whatever else you need, search for it. Type what you want to do, like blur or subtitles."));
            look = ui.add(big(&search)).clicked();
            ui.add_space(8.0);
            ui.label(t!("Stuck, or something is odd? Ask us, we like questions."));
            talk = ui.add(big("Ask on Discord")).clicked();
        },
        |ui| {
            end = ui.add(main(if back { t!("Back to my project") } else { t!("Start my own video") })).clicked();
            keep = ui.add(big("Keep the example")).clicked();
        },
    );
    if end || ctx.input(|i| i.key_pressed(Key::Escape)) {
        ed.end_tutorial();
    } else if keep {
        ed.keep_example();
    } else if look {
        ed.act(Action::Search);
    } else if talk {
        ctx.open_url(egui::OpenUrl::new_tab(DISCORD));
    }
}
