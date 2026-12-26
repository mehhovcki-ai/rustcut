//! The screen: choose it, see what will be in the video, and record it with the microphone and the sound of the computer.
//! What records is in src/capture and goes on by itself, this only shows it and puts the files on the timeline.
use super::*;
use crate::capture::{Combo, Plan, SMALL, Screen, Session, Shoot, State as Now, Taken, free_space, screens};
use crate::ui::export::size_name;
use crate::ui::keys;
use eframe::egui::{ColorImage, Context, TextureHandle, ViewportBuilder, ViewportCommand, ViewportId};

#[derive(Default)]
pub struct State {
    /// None until somebody asked for them
    screens: Option<Result<Vec<Screen>, String>>,
    looking: bool,
    /// what the chosen screen looked like when it was chosen, that picture is never written anywhere
    look: Option<(Screen, Arc<Vec<u8>>)>,
    session: Option<Running>,
    shown: Option<(Arc<Vec<u8>>, TextureHandle)>,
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
        let Some(screen) = chosen(self) else { return self.find_screens() };
        if c.voice && self.record.open.is_none() {
            let why = self.record.trouble.clone().unwrap_or(t!("The microphone is not ready yet.").into());
            return self.complain(tf!("{why} Switch it off to record without it."));
        }
        self.play(0.0);
        let plan = Plan {
            dir: self.recordings(),
            screen: Some(screen),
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
        let p = self.edit();
        let (made, at) = p.add_recording(&parts.iter().map(|p| (p.0, p.1, p.2)).collect::<Vec<_>>(), at, t.secs);
        for id in &made {
            let Some(c) = p.clip_mut(*id) else { continue };
            c.side = parts.iter().find(|p| c.kind == Kind::Media(p.1)).map_or(Channel::Both, |p| p.3);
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
        self.record.screen.look = None;
        self.spawn(|| {
            let all = screens();
            Msg::Do(Box::new(|ed| (ed.record.screen.screens, ed.record.screen.looking) = (Some(all), false)))
        });
    }

    /// what the chosen screen shows, once
    fn look_at_screen(&mut self, screen: &Screen) {
        if self.record.screen.look.as_ref().is_some_and(|l| l.0 == *screen) {
            return;
        }
        self.record.screen.look = Some((screen.clone(), Arc::default()));
        let (s, cursor) = (screen.clone(), self.settings.record.cursor);
        self.spawn(move || {
            let picture = Shoot::peek(&s, cursor);
            // so that it is known when the button is pressed
            crate::capture::encoder();
            Msg::Do(Box::new(move |ed| {
                if let Some(l) = ed.record.screen.look.as_mut().filter(|l| l.0 == s) {
                    l.1 = Arc::new(picture);
                }
            }))
        });
    }
}

/// the one that was chosen the last time, or the main one
fn chosen(ed: &Editor) -> Option<Screen> {
    let all = ed.record.screen.screens.as_ref()?.as_ref().ok()?;
    all.iter().find(|s| s.name == ed.settings.record.screen).or(all.first()).cloned()
}

fn called(n: usize, s: &Screen) -> String {
    let [w, h] = s.size;
    if s.main { tf!("Screen {n}, {w} x {h}, the main one") } else { tf!("Screen {n}, {w} x {h}") }
}

/// About how many bytes a second of all files has with a game on the screen. A page that somebody reads takes a tenth of it,
/// measured with x264 at 1080p60: a film at double speed 13 Mbit, a test picture with noise 19, rustcut itself 3.
fn rate(screen: &Screen, c: &Choice) -> f64 {
    let pixels = screen.size[0] as f64 * screen.size[1] as f64 * c.fps as f64;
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
    match ed.record.screen.screens.clone() {
        None => _ = ui.weak(t!("Looking for screens")),
        Some(Err(e)) => _ = ui.add(egui::Label::new(RichText::new(e).color(theme::KEY)).wrap()),
        Some(Ok(all)) => {
            let now = chosen(ed).unwrap_or_default();
            ui.add_enabled_ui(!on, |ui| choose(ed, ui, &all, &now));
            if !on {
                ed.look_at_screen(&now);
            }
            let picture = match &running {
                Some(s) => s.picture.clone(),
                None => ed.record.screen.look.as_ref().map(|l| l.1.clone()).unwrap_or_default(),
            };
            film(ed, ui, picture, on);
            ui.add_space(4.0);
            ui.add_enabled_ui(!on, |ui| sounds(ed, ui));
            if ed.settings.record.voice {
                ui.add_enabled_ui(!on, |ui| microphone(ed, ui));
                meter(ed, ui);
            }
            button(ed, ui, &running);
            space(ed, ui, &now, dir, &running);
            ui.add_enabled_ui(!on, |ui| options(ed, ui, dir));
        }
    }
}

fn choose(ed: &mut Editor, ui: &mut Ui, all: &[Screen], now: &Screen) {
    ui.horizontal(|ui| {
        let name = all.iter().position(|s| s == now).map_or(String::new(), |i| called(i + 1, now));
        dropdown("screen", (ui.available_width() - 40.0).max(120.0), name).show_ui(ui, |ui| {
            for (i, s) in all.iter().enumerate() {
                if ui.selectable_label(s == now, called(i + 1, s)).clicked() {
                    ed.settings.record.screen = s.name.clone();
                }
            }
        });
        if icon_button(ui, icons::ARROW_CLOCKWISE, None, "Look again").on_hover_text(t!("Look at the screens again")).clicked() {
            ed.find_screens();
        }
    });
}

/// what is recorded, or would be
fn film(ed: &mut Editor, ui: &mut Ui, picture: Arc<Vec<u8>>, on: bool) {
    let wide = ui.available_width().min(SMALL[0] as f32);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), wide * 9.0 / 16.0), Sense::hover());
    let rect = Rect::from_center_size(row.center(), vec2(wide, row.height()));
    ui.painter().rect_filled(rect, theme::ROUND, theme::BACK);
    if picture.len() != SMALL[0] * SMALL[1] * 3 {
        ed.record.screen.shown = None;
        return;
    }
    if !ed.record.screen.shown.as_ref().is_some_and(|s| Arc::ptr_eq(&s.0, &picture)) {
        let image = ColorImage::from_rgb(SMALL, &picture);
        let tex = ui.ctx().load_texture("screen", image, Default::default());
        ed.record.screen.shown = Some((picture, tex));
    }
    if let Some((_, tex)) = &ed.record.screen.shown {
        let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(tex.id(), rect, all, egui::Color32::WHITE);
    }
    if on {
        ui.painter().rect_stroke(rect, theme::ROUND, Stroke::new(2.0, theme::BAD), StrokeKind::Inside);
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
}

fn sounds(ed: &mut Editor, ui: &mut Ui) {
    let rect = ui.allocate_exact_size(vec2(ui.available_width(), theme::BAR), Sense::hover()).0;
    let half = rect.width() / 2.0 - 2.0;
    let s = &mut ed.settings.record;
    let hint = t!("Record what you say, on a track of its own");
    if toggle(ui, rect.with_max_x(rect.left() + half), icons::MICROPHONE, "Microphone", s.voice).on_hover_text(hint).clicked() {
        s.voice = !s.voice;
    }
    let hint = t!("Record what comes out of the speakers, on a track of its own");
    if toggle(ui, rect.with_min_x(rect.right() - half), icons::SPEAKER_HIGH, "Computer", s.computer).on_hover_text(hint).clicked() {
        s.computer = !s.computer;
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
fn space(ed: &mut Editor, ui: &mut Ui, screen: &Screen, dir: &std::path::Path, running: &Option<Now>) {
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
    let (free, rate, text) = match running {
        Some(Now { since: Some(t), bytes, free, .. }) if t.elapsed().as_secs() >= 5 => {
            let now = *bytes as f64 / t.elapsed().as_secs_f64();
            (*free, now, tf!("{} so far, {} a minute", size_name(*bytes), size_name((now * 60.0) as u64)))
        }
        _ => {
            let free = ed.record.screen.free.as_ref().and_then(|f| f.1);
            (free, most, tf!("A game takes about {} a minute, a calm screen much less", size_name((most * 60.0) as u64)))
        }
    };
    ui.weak(text);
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
    if let Some(s) = chosen(ed) {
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
        paint.rect_filled(all, 0.0, theme::BACK);
        paint.rect_stroke(all, 0.0, Stroke::new(2.0, theme::BAD), StrokeKind::Inside);
        // by its empty part it can be moved
        if ui.interact(all, ui.scope_id().with("move"), Sense::drag()).drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        paint.circle_filled(pos2(all.left() + 20.0, all.center().y), 7.0, theme::BAD);
        let button = Rect::from_min_max(pos2(all.right() - 82.0, all.top() + 8.0), all.max - vec2(8.0, 8.0));
        let text = time(&s);
        crate::ui::widgets::elide(
            &paint,
            pos2(all.left() + 34.0, all.center().y),
            button.left() - all.left() - 40.0,
            &text,
            theme::strong(theme::TITLE),
            theme::TEXT,
        );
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
