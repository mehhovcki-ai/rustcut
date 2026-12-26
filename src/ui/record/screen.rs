//! The screen and the webcam: choose them, see what will be in the video, and record them with the microphone and the sound
//! of the computer.
//! What records is in src/capture and goes on by itself, this only shows it and puts the files on the timeline.
use super::*;
use crate::capture::{
    Combo, Lens, Plan, Role, SMALL, Screen, Session, Shoot, State as Now, Taken, Webcam, free_space, screens, webcams, windows,
};
use crate::ui::export::size_name;
use crate::ui::keys;
use eframe::egui::{ColorImage, Context, TextureHandle, ViewportBuilder, ViewportCommand, ViewportId};

#[derive(Default)]
pub struct State {
    /// None until somebody asked for them
    screens: Option<Result<Vec<Screen>, String>>,
    windows: Vec<Screen>,
    webcams: Option<Vec<Webcam>>,
    /// a window, only until rustcut is closed: the next one with this name is another one
    window: Option<Screen>,
    /// where a drag over the picture began
    from: Option<egui::Pos2>,
    looking: bool,
    /// what the screen and the webcam showed when they were chosen, those pictures are never written anywhere
    look: [Option<(Lens, Arc<Vec<u8>>)>; 2],
    /// why one of them showed nothing
    blind: [Option<String>; 2],
    session: Option<Running>,
    shown: [Option<(Arc<Vec<u8>>, TextureHandle)>; 2],
    /// of the disk with this folder, and when it was asked
    free: Option<(PathBuf, Option<u64>, Instant)>,
}

struct Running {
    session: Session,
    /// where it goes on the timeline
    at: i64,
    was: Arc<Project>,
    /// this window was put away for it
    away: bool,
}

const BADGE: [f32; 2] = [216.0, 44.0];

impl Editor {
    /// the screen is being recorded, or the seconds before that are counted
    pub fn filming(&self) -> bool {
        self.record.screen.session.is_some()
    }

    /// The key and the button. The first press only shows what would be recorded.
    pub fn film_act(&mut self, open: bool) {
        if let Some(r) = &self.record.screen.session {
            return r.session.stop();
        }
        if self.recording() {
            return self.say("Your voice is being recorded, stop that first");
        }
        if !std::mem::replace(&mut self.settings.record.film, true) || !open {
            return;
        }
        self.film_start();
    }

    fn film_start(&mut self) {
        let c = self.settings.record.clone();
        let (screen, webcam) = (chosen(self).filter(|_| c.desktop), camera(self).filter(|_| c.webcam));
        if c.desktop && screen.is_none() {
            let why = self.record.screen.screens.as_ref().and_then(|s| s.as_ref().err().cloned());
            return self.complain(why.unwrap_or(t!("The screens are not found yet, try again in a moment.").into()));
        }
        if c.webcam && webcam.is_none() {
            return self.complain("No webcam was found. Plug one in and look again.");
        }
        if !(c.desktop || c.webcam || c.voice || c.computer) {
            return self.say("Switch on what you want to record");
        }
        if c.voice && self.record.open.is_none() {
            let why = self.record.trouble.clone().unwrap_or(t!("The microphone is not ready yet.").into());
            return self.complain(tf!("{why} Switch it off to record without it."));
        }
        self.play(0.0);
        let plan = Plan {
            dir: self.recordings(),
            screen: screen.map(|s| if s.window { s } else { s.part(c.part) }),
            webcam,
            mic: c.voice.then(|| self.record.tape.clone()),
            computer: c.computer,
            fps: c.fps,
            cursor: c.cursor,
            countdown: Duration::from_secs(c.countdown as u64),
            key: Combo::read(keys::bound(&self.settings.keys, Action::RecordScreen)),
        };
        let (at, was) = (self.head(), self.p.clone());
        let (ctx, now, player, session) = (self.ctx.clone(), self.opened(), self.player.clone(), Session::default());
        let own = session.clone();
        self.spawn(move || {
            let r = own.run(plan, &player, &|| ctx.request_repaint());
            Msg::Do(Box::new(move |ed| ed.filmed(r, now)))
        });
        if c.away {
            self.ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        self.record.screen.session = Some(Running { session, at, was, away: c.away });
    }

    /// The files are closed, now they get their place.
    fn filmed(&mut self, r: Result<Option<Taken>, String>, opened: usize) {
        let Some(run) = self.record.screen.session.take() else { return };
        if run.away {
            self.ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            self.ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        self.record.screen.free = None;
        let t = match r {
            Ok(Some(t)) => t,
            Ok(None) => return,
            Err(e) => return self.complain(e),
        };
        for e in &t.trouble {
            self.complain(e.clone());
        }
        if self.opened() != opened {
            return self.say(tf!("The recording is in {}", self.recordings().display()));
        }
        self.commit();
        self.go_where_it_was(&run.was, |name| tf!("The recording is in {name}, which is open now"));
        self.put_recording(t, run.at);
    }

    pub(super) fn put_recording(&mut self, t: Taken, at: i64) {
        let p = self.edit();
        if let Some(f) = t.parts.iter().find(|p| p.media.video) {
            p.take_after(&f.media);
        }
        let parts: Vec<_> = t.parts.into_iter().map(|p| (p.role, self.adopt(p.media), p.src, p.side)).collect();
        let looks = self.layouts.looks.clone();
        let p = self.edit();
        let (made, at) = p.add_recording(&parts.iter().map(|p| (p.0, p.1, p.2)).collect::<Vec<_>>(), at, t.secs);
        let both = [Role::Screen, Role::Webcam].iter().all(|r| parts.iter().any(|p| p.0 == *r));
        for id in &made {
            let Some(c) = p.clip_mut(*id) else { continue };
            let Some(part) = parts.iter().find(|p| c.kind == Kind::Media(p.1)) else { continue };
            c.side = part.3;
            if part.0 == Role::Webcam && both {
                crate::ui::layouts::in_the_corner(p, &looks, *id);
            }
        }
        if made.is_empty() {
            return self.say(tf!("That was too short. The files are in {}", self.recordings().display()));
        }
        self.sel = made.into_iter().collect();
        self.seek(at);
    }

    fn find_screens(&mut self) {
        if std::mem::replace(&mut self.record.screen.looking, true) {
            return;
        }
        self.record.screen.look = [None, None];
        self.spawn(|| {
            let (all, open, cams) = (screens(), windows(), webcams());
            Msg::Do(Box::new(|ed| {
                let s = &mut ed.record.screen;
                // it may have been closed, or have another size now
                s.window = s.window.take().and_then(|w| open.iter().find(|o| o.handle == w.handle).cloned());
                (s.screens, s.windows, s.webcams, s.looking) = (Some(all), open, Some(cams), false);
            }))
        });
    }

    /// what the chosen one shows, once
    fn look_at(&mut self, n: usize, lens: Option<Lens>) {
        let look = &mut self.record.screen.look[n];
        if look.as_ref().map(|l| &l.0) == lens.as_ref() {
            return;
        }
        *look = lens.clone().map(|l| (l, Arc::default()));
        self.record.screen.blind[n] = None;
        let (Some(lens), cursor) = (lens, self.settings.record.cursor) else { return };
        self.spawn(move || {
            let picture = Shoot::peek(lens.clone(), cursor);
            // so that it is known when the button is pressed
            crate::capture::encoder();
            Msg::Do(Box::new(move |ed| {
                let s = &mut ed.record.screen;
                if let Some(l) = s.look[n].as_mut().filter(|l| l.0 == lens) {
                    match picture {
                        Ok(p) => l.1 = Arc::new(p),
                        Err(e) => s.blind[n] = Some(e),
                    }
                }
            }))
        });
    }
}

/// all of a screen
pub const ALL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// the window or the screen that was chosen the last time, or the main one
fn chosen(ed: &Editor) -> Option<Screen> {
    if let Some(w) = &ed.record.screen.window {
        return Some(w.clone());
    }
    let all = ed.record.screen.screens.as_ref()?.as_ref().ok()?;
    all.iter().find(|s| s.name == ed.settings.record.screen).or(all.first()).cloned()
}

fn camera(ed: &Editor) -> Option<Webcam> {
    let all = ed.record.screen.webcams.as_ref()?;
    all.iter().find(|w| w.id == ed.settings.record.camera).or(all.first()).cloned()
}

fn called(n: usize, s: &Screen) -> String {
    let [w, h] = s.size;
    if s.main { tf!("Screen {n}, {w} x {h}, the main one") } else { tf!("Screen {n}, {w} x {h}") }
}

/// About how many bytes a second of all files has with a game on the screen. A page that somebody reads takes a tenth of it,
/// measured with x264 at 1080p60: a film at double speed 13 Mbit, a test picture with noise 19, rustcut itself 3.
fn rate(screen: Option<Screen>, c: &Choice) -> f64 {
    let area = |[w, h]: [u32; 2]| w as f64 * h as f64;
    // a face in 1080p, and most cameras give 30 pictures a second
    let pixels = screen.map_or(0.0, |s| area(if s.window { s } else { s.part(c.part) }.seen()) * c.fps as f64)
        + if c.webcam { area([1920, 1080]) * 15.0 } else { 0.0 };
    let sound = |on: bool, wide: f64| if on { 48000.0 * wide } else { 0.0 };
    pixels * BITS / 8.0 + sound(c.voice, 3.0) + sound(c.computer, 6.0)
}
const BITS: f64 = 0.2;

pub fn show(ed: &mut Editor, ui: &mut Ui, dir: &std::path::Path) {
    if ed.record.screen.screens.is_none() {
        ed.find_screens();
    }
    let running = ed.record.screen.session.as_ref().map(|r| r.session.state());
    let on = running.is_some();
    let c = ed.settings.record.clone();
    let (screen, webcam) = (chosen(ed).filter(|_| c.desktop), camera(ed).filter(|_| c.webcam));
    if !on {
        ed.look_at(0, screen.clone().map(Lens::Screen));
        ed.look_at(1, webcam.clone().map(Lens::Webcam));
    }
    let pictures = [Role::Screen, Role::Webcam].map(|role| match &running {
        Some(s) => s.pictures.iter().find(|p| p.0 == role).map(|p| p.1.clone()),
        None => ed.record.screen.look[(role == Role::Webcam) as usize].as_ref().map(|l| l.1.clone()),
    });
    film(ed, ui, pictures, on);
    ui.add_space(4.0);
    ui.add_enabled_ui(!on, |ui| {
        switches(ed, ui);
        if c.desktop {
            choose_screen(ed, ui, screen.as_ref());
        }
        if c.webcam {
            choose_webcam(ed, ui, webcam.as_ref());
        }
        if c.voice {
            microphone(ed, ui);
        }
    });
    if c.voice {
        meter(ed, ui);
    }
    button(ed, ui, &running);
    space(ed, ui, screen, dir, &running);
    ui.add_enabled_ui(!on, |ui| options(ed, ui, dir));
}

fn choose_screen(ed: &mut Editor, ui: &mut Ui, now: Option<&Screen>) {
    let all = match &ed.record.screen.screens {
        None => {
            ui.weak(t!("Looking for screens"));
            return;
        }
        Some(Err(e)) => {
            said(ui, e);
            return;
        }
        Some(Ok(all)) => all.clone(),
    };
    let mut names = all.iter().enumerate().map(|(i, s)| (called(i + 1, s), Some(s) == now)).collect::<Vec<_>>();
    let open = ed.record.screen.windows.clone();
    names.extend(open.iter().map(|w| (w.name.clone(), Some(w) == now)));
    if let Some(i) = list(ed, ui, "screen", (&names, all.len()), t!("Look at the screens and windows again")) {
        ed.record.screen.window = i.checked_sub(all.len()).map(|i| open[i].clone());
        if let Some(s) = all.get(i) {
            ed.settings.record.screen = s.name.clone();
            ed.settings.record.part = ALL;
        }
    }
    if let Some(e) = &ed.record.screen.blind[0] {
        said(ui, e);
    }
    let part = ed.settings.record.part;
    if let Some(s) = now.filter(|s| !s.window && part != ALL) {
        let [w, h] = s.clone().part(part).seen();
        ui.horizontal(|ui| {
            ui.label(tf!("Only {w} x {h} of it"));
            if ui.button(t!("All of it")).clicked() {
                ed.settings.record.part = ALL;
            }
        });
    }
}

fn choose_webcam(ed: &mut Editor, ui: &mut Ui, now: Option<&Webcam>) {
    let Some(all) = ed.record.screen.webcams.clone() else {
        ui.weak(t!("Looking for webcams"));
        return;
    };
    if cfg!(target_os = "macos") {
        ui.weak(t!("rustcut can not record the webcam of a Mac yet."));
        return;
    }
    if all.is_empty() {
        said(ui, t!("No webcam was found. Plug one in and look again."));
    }
    let names = all.iter().map(|w| (w.name.clone(), Some(w) == now)).collect::<Vec<_>>();
    if let Some(i) = list(ed, ui, "webcam", (&names, 0), t!("Look for webcams again, and through this one")) {
        ed.settings.record.camera = all[i].id.clone();
    }
    if let Some(e) = &ed.record.screen.blind[1] {
        said(ui, e);
    }
}

/// what keeps something from being recorded
fn said(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(theme::KEY)).wrap());
}

/// one of several with a line before the `line`-th, and a button that looks for them anew
fn list(ed: &mut Editor, ui: &mut Ui, id: &str, (all, line): (&[(String, bool)], usize), again: &str) -> Option<usize> {
    let mut hit = None;
    ui.horizontal(|ui| {
        let name = all.iter().find(|a| a.1).map_or(t!("None was found"), |a| &a.0);
        dropdown(id, (ui.available_width() - 40.0).max(120.0), name).show_ui(ui, |ui| {
            for (i, (name, on)) in all.iter().enumerate() {
                if i == line && i > 0 {
                    ui.separator();
                }
                if ui.selectable_label(*on, crate::ui::widgets::seen(name)).clicked() {
                    hit = Some(i);
                }
            }
        });
        if icon_button(ui, icons::ARROW_CLOCKWISE, None, "Look again").on_hover_text(again).clicked() {
            ed.find_screens();
        }
    });
    hit
}

/// What is recorded, or would be. The webcam lies in the corner, as it does in the video afterwards.
fn film(ed: &mut Editor, ui: &mut Ui, pictures: [Option<Arc<Vec<u8>>>; 2], on: bool) {
    let wide = ui.available_width().min(SMALL[0] as f32);
    let (row, r) = ui.allocate_exact_size(vec2(ui.available_width(), wide * 9.0 / 16.0), Sense::click_and_drag());
    let rect = Rect::from_center_size(row.center(), vec2(wide, row.height()));
    ui.painter().rect_filled(rect, theme::ROUND, theme::BACK);
    if !(ed.settings.record.desktop || ed.settings.record.webcam) {
        let word = t!("Only sound");
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, word, theme::BODY, theme::DIM);
    }
    let small = Rect::from_min_max(rect.min + rect.size() * 0.66, rect.max - vec2(6.0, 6.0));
    let both = pictures.iter().all(|p| p.is_some());
    for (n, picture) in pictures.into_iter().enumerate() {
        let shown = &mut ed.record.screen.shown[n];
        let Some(picture) = picture.filter(|p| p.len() == SMALL[0] * SMALL[1] * 3) else {
            *shown = None;
            continue;
        };
        if !shown.as_ref().is_some_and(|s| Arc::ptr_eq(&s.0, &picture)) {
            let image = ColorImage::from_rgb(SMALL, &picture);
            *shown = Some((picture, ui.ctx().load_texture("screen", image, Default::default())));
        }
        if let Some((_, tex)) = shown {
            let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(tex.id(), if both && n == 1 { small } else { rect }, all, egui::Color32::WHITE);
        }
    }
    if !on && ed.settings.record.desktop {
        part(ed, ui, rect, r);
    }
    if on {
        ui.painter().rect_stroke(rect, theme::ROUND, Stroke::new(2.0, theme::BAD), StrokeKind::Inside);
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
}

/// Dragged over the picture of a screen: only this part of it is recorded. A double click takes all of it again.
fn part(ed: &mut Editor, ui: &Ui, rect: Rect, r: egui::Response) {
    let Some(screen) = chosen(ed).filter(|s| !s.window) else { return };
    // the picture has black beside it when it has another shape
    let size = vec2(screen.size[0] as f32, screen.size[1] as f32);
    let picture = Rect::from_center_size(rect.center(), size * (rect.width() / size.x).min(rect.height() / size.y));
    let place = |p: egui::Pos2| (picture.clamp(p) - picture.min) / picture.size();
    let c = &mut ed.settings.record;
    if r.drag_started() {
        ed.record.screen.from = ui.input(|i| i.pointer.press_origin());
    }
    if let (Some(a), Some(b)) = (ed.record.screen.from.filter(|_| r.dragged()), r.interact_pointer_pos()) {
        let drawn = Rect::from_two_pos(place(a).to_pos2(), place(b).to_pos2());
        c.part = [drawn.left(), drawn.top(), drawn.right(), drawn.bottom()];
    }
    if r.double_clicked() || r.drag_stopped() && (c.part[2] - c.part[0]).min(c.part[3] - c.part[1]) < 0.03 {
        c.part = ALL;
    }
    if c.part != ALL {
        let at = |x: f32, y: f32| picture.min + vec2(x, y) * picture.size();
        let kept = Rect::from_min_max(at(c.part[0], c.part[1]), at(c.part[2], c.part[3]));
        let dark = theme::BACK.gamma_multiply(0.7);
        for side in [
            picture.with_max_y(kept.top()),
            picture.with_min_y(kept.bottom()),
            Rect::from_x_y_ranges(picture.left()..=kept.left(), kept.y_range()),
            Rect::from_x_y_ranges(kept.right()..=picture.right(), kept.y_range()),
        ] {
            ui.painter().rect_filled(side, 0.0, dark);
        }
        ui.painter().rect_stroke(kept, 0.0, Stroke::new(1.5, theme::accent()), StrokeKind::Inside);
    }
    r.on_hover_cursor(egui::CursorIcon::Crosshair)
        .on_hover_text(t!("Drag over the picture to record only a part of the screen, a double click takes all of it"));
}

/// what of it all
fn switches(ed: &mut Editor, ui: &mut Ui) {
    let s = &mut ed.settings.record;
    let all = [
        (icons::MONITOR, t!("Screen"), t!("Record a screen, a window or a part of the screen"), &mut s.desktop),
        (icons::WEBCAM, t!("Webcam"), t!("Record yourself, in a corner over the screen"), &mut s.webcam),
        (icons::MICROPHONE, t!("Microphone"), t!("Record what you say, on a track of its own"), &mut s.voice),
        (icons::SPEAKER_HIGH, t!("Computer"), t!("Record what comes out of the speakers, on a track of its own"), &mut s.computer),
    ];
    let row = ui.allocate_exact_size(vec2(ui.available_width(), theme::BAR * 2.0 + 4.0), Sense::hover()).0;
    let cell = vec2(row.width() / 2.0 - 2.0, theme::BAR);
    for (i, (icon, name, hint, on)) in all.into_iter().enumerate() {
        let at = row.min + vec2((i % 2) as f32 * (cell.x + 4.0), (i / 2) as f32 * (cell.y + 4.0));
        if toggle(ui, Rect::from_min_size(at, cell), icon, name, *on).on_hover_text(hint).clicked() {
            *on = !*on;
        }
    }
}

/// seconds until it begins, or how long it goes on already
fn time(s: &Now) -> String {
    match (s.until, s.since) {
        _ if s.ending => t!("Closing the files").into(),
        (_, Some(t)) => clock(t.elapsed().as_secs_f64()),
        (Some(t), _) if t > Instant::now() => format!("{}", t.duration_since(Instant::now()).as_secs() + 1),
        // the encoder takes longer than the countdown
        _ => t!("Starting").into(),
    }
}

fn button(ed: &mut Editor, ui: &mut Ui, running: &Option<Now>) {
    let text = running.as_ref().map(time);
    let key = keys::pretty(keys::bound(&ed.settings.keys, Action::RecordScreen));
    let hint = match running {
        Some(_) => t!("Stop, the recording goes on the timeline").to_string(),
        None if key.is_empty() => t!("Record the screen").into(),
        None => tf!("Record the screen ({key})"),
    };
    if super::red_button(ui, text, hint) {
        if ed.filming() { ed.film_act(true) } else { ed.film_start() }
    }
    for (_, e) in running.iter().flat_map(|s| &s.trouble) {
        ui.add(egui::Label::new(RichText::new(tf!("{e} The rest goes on.")).color(theme::BAD)).wrap());
    }
    let line = match running {
        _ if key.is_empty() => t!("Set a key for \"Record the screen\" in the settings, it stops the recording from every program.").into(),
        Some(s) if s.deaf => tf!("Another program uses {key}. Come back here to stop, or set another key in the settings."),
        _ if Combo::read(&key_of(ed)).is_none() => tf!("{key} only works while rustcut is in front."),
        _ => tf!("{key} stops it, whatever program is in front."),
    };
    ui.add(egui::Label::new(RichText::new(line).color(theme::DIM)).wrap());
}

fn key_of(ed: &Editor) -> String {
    keys::bound(&ed.settings.keys, Action::RecordScreen).to_string()
}

/// how much it takes, and for how long there is room
fn space(ed: &mut Editor, ui: &mut Ui, screen: Option<Screen>, dir: &std::path::Path, running: &Option<Now>) {
    let old = |f: &(PathBuf, Option<u64>, Instant)| f.0 != dir || f.2.elapsed() > Duration::from_secs(10);
    if running.is_none() && ed.record.screen.free.as_ref().is_none_or(old) {
        let last = ed.record.screen.free.take().and_then(|f| f.1);
        ed.record.screen.free = Some((dir.into(), last, Instant::now()));
        let dir = dir.to_path_buf();
        ed.spawn(move || {
            let free = free_space(&dir);
            Msg::Do(Box::new(move |ed| ed.record.screen.free = Some((dir, free, Instant::now()))))
        });
    }
    let most = rate(screen, &ed.settings.record);
    if most == 0.0 {
        return;
    }
    let film = ed.settings.record.desktop || ed.settings.record.webcam;
    let (free, rate, text) = match running {
        Some(Now { since: Some(t), bytes, free, .. }) if t.elapsed().as_secs() >= 5 => {
            let now = *bytes as f64 / t.elapsed().as_secs_f64();
            (*free, now, tf!("{} so far, {} a minute", size_name(*bytes), size_name((now * 60.0) as u64)))
        }
        _ => {
            let free = ed.record.screen.free.as_ref().and_then(|f| f.1);
            let size = size_name((most * 60.0) as u64);
            (free, most, if film { tf!("A game takes about {size} a minute") } else { tf!("{size} a minute") })
        }
    };
    let r = ui.weak(text);
    if film {
        r.on_hover_text(t!("A calm screen takes a tenth of that"));
    }
    if let Some(free) = free {
        let secs = free.saturating_sub(300 << 20) as f64 / rate.max(1.0);
        let color = if secs < 600.0 { theme::KEY } else { theme::DIM };
        ui.label(RichText::new(tf!("{} free, enough for {}", size_name(free), long(secs))).color(color));
    }
}

fn long(secs: f64) -> String {
    match (secs / 60.0) as u64 {
        m if m >= 48 * 60 => t!("days").into(),
        m if m >= 120 => tf!("{} hours", m / 60),
        m => tf!("{m} minutes"),
    }
}

fn options(ed: &mut Editor, ui: &mut Ui, dir: &std::path::Path) {
    ui.add_space(4.0);
    super::countdown(ed, ui);
    let s = &mut ed.settings.record;
    let area = super::line(ui, t!("Frame rate"));
    if let Some(i) = choice(ui, area, &[("30", "Enough for programs and lessons", s.fps == 30), ("60", "For games", s.fps == 60)]) {
        s.fps = [30, 60][i];
    }
    ui.checkbox(&mut s.cursor, t!("Show the mouse"));
    ui.checkbox(&mut s.away, t!("Put rustcut away while it records")).on_hover_text(t!("It comes back when the recording has ended"));
    let hint = t!("A small window that is always in front, with the time and a button to stop");
    ui.checkbox(&mut s.badge, t!("Show the time on the screen")).on_hover_text(hint);
    if s.badge && cfg!(target_os = "linux") {
        ui.add(
            egui::Label::new(RichText::new(t!("On Linux it can be seen in the video, drag it to where it does not matter.")).weak()).wrap(),
        );
    }
    ui.add(egui::Label::new(RichText::new(tf!("Files go to {}", dir.display())).weak()).wrap());
}

/// what the sign says when a part of the recording stopped
fn stopped(role: Role) -> &'static str {
    match role {
        Role::Screen => "Screen stopped",
        Role::Webcam => "Webcam stopped",
        Role::Voice => "Microphone stopped",
        Role::Computer => "Sound stopped",
    }
}

/// The sign that it records, over all other programs. A window that draws itself: this one is put away and does not.
pub fn badge(ed: &Editor, ctx: &Context) {
    let Some(run) = ed.record.screen.session.as_ref().filter(|_| ed.settings.record.badge || ed.settings.record.away) else { return };
    let size = egui::Vec2::from(BADGE);
    let mut look = ViewportBuilder::default()
        .with_title(TITLE)
        .with_inner_size(size)
        .with_resizable(false)
        .with_decorations(false)
        .with_taskbar(false)
        .with_active(false)
        .with_always_on_top();
    // on the main screen when a window is recorded, not on the window
    let main = || ed.record.screen.screens.as_ref()?.as_ref().ok()?.first().cloned();
    if let Some(s) = chosen(ed).filter(|s| !s.window).or_else(main) {
        let end = vec2(s.at[0] as f32 + s.size[0] as f32, s.at[1] as f32 + s.size[1] as f32) / ctx.pixels_per_point();
        look = look.with_position((end - size - vec2(24.0, 64.0)).to_pos2());
    }
    let (session, away) = (run.session.clone(), run.away);
    ctx.show_viewport_deferred(ViewportId::from_hash_of("recording"), look, move |ui, _| {
        let ctx = ui.ctx().clone();
        hide_from_recordings();
        let s = session.state();
        let all = ui.max_rect();
        let paint = ui.painter().clone();
        paint.rect_filled(all, 0.0, if s.trouble.is_empty() { theme::BACK } else { theme::MUTED });
        paint.rect_stroke(all, 0.0, Stroke::new(2.0, theme::BAD), StrokeKind::Inside);
        // by its empty part it can be moved
        if ui.interact(all, ui.scope_id().with("move"), Sense::drag()).drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let button = Rect::from_min_max(pos2(all.right() - 82.0, all.top() + 8.0), all.max - vec2(8.0, 8.0));
        let line = |x: f32, y: f32, text: &str, font| {
            crate::ui::widgets::elide(&paint, all.left_center() + vec2(x, y), button.left() - all.left() - x - 6.0, text, font, theme::TEXT)
        };
        match s.trouble.last() {
            None => {
                paint.circle_filled(pos2(all.left() + 20.0, all.center().y), 7.0, theme::BAD);
                line(34.0, 0.0, &time(&s), theme::strong(theme::TITLE));
            }
            Some((role, _)) => {
                line(10.0, -8.0, &time(&s), theme::strong(theme::BODY.size));
                line(10.0, 9.0, t!(stopped(*role)), theme::SMALL);
            }
        }
        if !s.ending && crate::ui::widgets::chip(ui, &paint, button, ui.scope_id().with("stop"), "Stop").clicked() {
            session.stop();
        }
        if s.ending && away {
            // the window of rustcut sleeps, somebody has to wake it so that it takes the recording
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(false));
            ctx.request_repaint_of(ViewportId::ROOT);
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    });
}

// stays English
const TITLE: &str = "rustcut is recording";

/// Windows can leave one window out of all recordings, from Windows 10 2004 on
fn hide_from_recordings() {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn FindWindowW(class: *const u16, name: *const u16) -> isize;
            fn SetWindowDisplayAffinity(window: isize, how: u32) -> i32;
        }
        let name: Vec<u16> = TITLE.encode_utf16().chain([0]).collect();
        const OUT: u32 = 0x11;
        unsafe { SetWindowDisplayAffinity(FindWindowW(std::ptr::null(), name.as_ptr()), OUT) };
    }
}
