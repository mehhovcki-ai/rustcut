//! Sounds of freesound.org in the library: type a word, Enter, listen, add. Nothing is asked before somebody presses Enter.
use crate::audio::Bank;
use crate::freesound::{APPLY, Ask, BARS, Found, Freesound, KINDS, LENGTHS, Trouble, has_key};
use crate::media::cache_dir;
use crate::model::*;
use crate::ui::files::videos;
use crate::ui::source::whole;
use crate::ui::widgets::{self, adds, chip, dropdown, elide, elided, empty, ghost, grid, icon_at, icons, main};
use crate::ui::workspace::Panel;
use crate::ui::{Drop, Editor, Msg, export, theme};
use eframe::egui::{self, Align2, Id, Key, Painter, Rect, RichText, Sense, TextEdit, Ui, pos2, vec2};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Default)]
pub struct State {
    typed: String,
    /// a key that is being typed in
    key: String,
    /// length, kind and licences as they are chosen, the rest is not used
    how: Ask,
    /// what is shown, and the name of the sound when it is about ones like it
    asked: Option<(Ask, Option<String>)>,
    /// counts the questions, an answer to an older one is late
    n: usize,
    waiting: bool,
    found: Vec<Found>,
    count: u64,
    more: bool,
    trouble: Option<Trouble>,
    /// the key of the last question
    tried: String,
    waves: HashMap<u64, Vec<u8>>,
    /// sounds on their way, and how many wait for each
    coming: BTreeMap<u64, usize>,
    /// this one plays as soon as it is here
    wanted: Option<u64>,
    playing: Option<(u64, Arc<Project>)>,
    shown: bool,
    /// the filters are unfolded in a narrow panel
    filters: bool,
    /// the server of a test
    #[cfg(test)]
    shop: Option<Freesound>,
}

impl State {
    /// The player is about to play something else.
    pub fn halt(&mut self) {
        (self.wanted, self.playing) = (None, None);
    }
    pub fn plays(&self) -> bool {
        self.playing.is_some()
    }
    fn arrived(&mut self, id: u64) {
        if let Some(n) = self.coming.get_mut(&id) {
            *n -= 1;
            self.coming.retain(|_, n| *n > 0);
        }
    }
}

const HIGH: f32 = 46.0;
const NARROW: f32 = 344.0;

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    ed.freesound.shown = true;
    // a new one may have come from the settings window
    let wrong = matches!(ed.freesound.trouble, Some(Trouble::Key(_)));
    if wrong && ed.freesound.tried != ed.settings.freesound_key {
        ed.freesound.trouble = None;
        again(ed);
    }
    if !has_key(&ed.settings.freesound_key) || matches!(ed.freesound.trouble, Some(Trouble::Key(_))) {
        return key(ed, ui);
    }
    // in a narrow panel the filters would leave no room for the list
    let narrow = ui.available_width() < NARROW;
    let line = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, theme::ROW), Sense::hover()).0;
    let field = if narrow { line.with_max_x(line.right() - 32.0) } else { line };
    let r = ui.put(field, TextEdit::singleline(&mut ed.freesound.typed).hint_text(t!("Search freesound.org")));
    if narrow {
        let button = line.with_min_x(line.right() - 28.0);
        let s = &mut ed.freesound;
        let (on, name) = (s.filters || s.how != Ask::default(), t!("Length, kind and licence"));
        if icon_at(ui, button, ui.scope_id().with("filters"), icons::FUNNEL, Some(on), name).on_hover_text(name).clicked() {
            s.filters = !s.filters;
        }
    }
    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        let words = ed.freesound.typed.trim().to_string();
        ask(ed, words);
    }
    let open = !narrow || ed.freesound.filters;
    filters(ed, ui, open);
    // at the lower edge, so the list does not jump when the first sound is added
    let credits = ed.credits().len();
    let mut area = ui.available_rect_before_wrap();
    if credits > 0 {
        let strip = area.with_min_y(area.bottom() - theme::BAR);
        area.max.y = strip.top() - 4.0;
        named(ed, &mut ui.new_child(egui::UiBuilder::new().max_rect(strip)), credits);
    }
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt("found"));
    let ui = &mut ui;
    let s = &ed.freesound;
    if let Some(Trouble::Said(e)) = &s.trouble {
        empty(ui, area.with_max_y(area.bottom() - 60.0), icons::PROHIBIT, e, "");
        let button = Rect::from_center_size(pos2(area.center().x, area.bottom() - 40.0), vec2(110.0, theme::BAR));
        if ui.put(button, main("Try again")).clicked() {
            again(ed);
        }
        return;
    }
    if s.waiting && s.found.is_empty() {
        ui.put(Rect::from_center_size(area.center(), vec2(24.0, 24.0)), egui::Spinner::new());
        return;
    }
    let Some((asked, like)) = &s.asked else { return before(ed, ui) };
    let what = like.as_ref().map_or(asked.words.clone(), |name| tf!("sounds like {name}"));
    if s.found.is_empty() {
        let hint = if *asked == (Ask { words: asked.words.clone(), like: asked.like, ..Default::default() }) {
            t!("Try another word, in English most is found")
        } else {
            t!("Try another word, or any length and kind")
        };
        return empty(ui, area, icons::MUSIC_NOTES, "Nothing found", hint);
    }
    let text = tf!("{} for {}", thousands(s.count), widgets::seen(&what));
    let line = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, 16.0), Sense::hover()).0;
    elide(ui.painter(), line.left_center(), line.width(), &text, theme::SMALL, theme::DIM);
    list(ed, ui, true);
}

/// 12,345, or with a gap where the comma is for decimals
fn thousands(n: u64) -> String {
    let s = n.to_string();
    let comma = |i: usize| i > 0 && (s.len() - i).is_multiple_of(3);
    s.chars()
        .enumerate()
        .flat_map(|(i, c)| comma(i).then_some(if crate::lang::now().point == "," { '\u{a0}' } else { ',' }).into_iter().chain([c]))
        .collect()
}

/// before the first search: those used last, or what this is
fn before(ed: &mut Editor, ui: &mut Ui) {
    if ed.settings.sounds.is_empty() {
        let hint = t!(
            "Whoosh, click, rain, applause: more than half a million sounds that people share. Your words go to freesound.org when you press Enter, nothing before"
        );
        return empty(ui, ui.available_rect_before_wrap(), icons::MUSIC_NOTES, "Type a word and press Enter", hint);
    }
    ui.label(RichText::new(t!("Used last")).font(theme::SMALL).color(theme::DIM));
    list(ed, ui, false);
}

/// where a key comes from, and a place for it
fn key(ed: &mut Editor, ui: &mut Ui) {
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_max_width((ui.available_width() - 6.0).min(380.0));
        ui.add_space(4.0);
        ui.label(RichText::new(t!("Sounds from freesound.org")).font(theme::strong(theme::TITLE)));
        let wrap = |ui: &mut Ui, t: RichText| _ = ui.add(egui::Label::new(t).wrap());
        wrap(ui, RichText::new(t!("People share more than half a million sounds there. It needs a key of your own, which is free: make an account, ask for a key, and paste it here.")));
        ui.add_space(4.0);
        if ui.add(main("Get a free key")).on_hover_text(APPLY).clicked() {
            export::open_page(APPLY);
        }
        wrap(ui, RichText::new(t!("On that page it stands in the column \"Client secret/Api key\".")).weak());
        ui.add_space(8.0);
        let (mut enter, mut use_it) = (false, false);
        ui.horizontal(|ui| {
            let field = TextEdit::singleline(&mut ed.freesound.key).password(true).hint_text(t!("Paste the key")).desired_width(ui.available_width() - 78.0);
            enter = ui.add(field).lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            use_it = ui.add_enabled(!ed.freesound.key.trim().is_empty(), egui::Button::new(t!("Use it")).min_size(vec2(64.0, theme::ROW))).clicked();
        });
        if let Some(Trouble::Key(why)) = &ed.freesound.trouble {
            wrap(ui, RichText::new(t!(*why)).color(theme::KEY));
        }
        if (enter || use_it) && !ed.freesound.key.trim().is_empty() {
            ed.settings.freesound_key = std::mem::take(&mut ed.freesound.key).trim().into();
            if let Err(e) = ed.settings.save() {
                ed.complain(e);
            }
            // `show` sees that it is another one, but the same one can be tried again too
            ed.freesound.trouble = None;
            again(ed);
        }
        ui.add_space(4.0);
        wrap(ui, RichText::new(t!("It stays in the settings on this computer and goes to freesound.org only. Freesound gives keys for use that is not commercial.")).weak());
    });
}

/// length, kind and licence. Another one asks again, once something was searched for
fn filters(ed: &mut Editor, ui: &mut Ui, open: bool) {
    let old = ed.freesound.how.clone();
    let how = &mut ed.freesound.how;
    let gap = ui.spacing().item_spacing.x;
    let all = ui.available_width() - 4.0;
    let columns = if ui.available_width() < NARROW { 2.0 } else { 3.0 };
    let wide = ((all - gap * (columns - 1.0)) / columns).floor() - 8.0;
    let row = |ui: &mut Ui| {
        for (id, now, names) in [("length", &mut how.length, &LENGTHS[..]), ("kind", &mut how.kind, &KINDS[..])] {
            dropdown(("freesound", id), wide, t!(names[*now])).show_ui(ui, |ui| {
                names.iter().enumerate().for_each(|(i, name)| _ = ui.selectable_value(now, i, t!(*name)));
            });
        }
        let names = [(t!("For any video"), false), (t!("All licences"), true)];
        dropdown(("freesound", 2), wide, t!(names[how.all_licences as usize].0)).show_ui(ui, |ui| {
            for (name, all) in names {
                ui.selectable_value(&mut how.all_licences, all, t!(name));
            }
        });
    };
    if open {
        ui.horizontal_wrapped(row);
    }
    if how.all_licences {
        let text = t!("Those in yellow may not be in videos that earn money, also not with ads.");
        ui.add(egui::Label::new(RichText::new(text).font(theme::SMALL).color(theme::KEY)).wrap());
    }
    ui.add_space(2.0);
    if *how != old
        && let Some((a, like)) = ed.freesound.asked.clone()
    {
        let new = ed.freesound.how.clone();
        send(ed, Ask { words: a.words, like: a.like, ..new }, like);
    }
}

fn named(ed: &mut Editor, ui: &mut Ui, n: usize) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if ui
            .button(t!("Copy credits"))
            .on_hover_text(t!("For the description of your video: who made the sounds on the timeline, and where they are"))
            .clicked()
        {
            ed.copy_credits();
        }
        let text = if n == 1 { t!("1 sound needs credit").to_string() } else { tf!("{n} sounds need credit") };
        let rect = ui.available_rect_before_wrap();
        elide(ui.painter(), rect.left_center(), rect.width() - 6.0, &text, theme::BODY, theme::DIM);
    });
}

/// what was found, or those that were used last
fn list(ed: &mut Editor, ui: &mut Ui, found: bool) {
    let all = if found { ed.freesound.found.clone() } else { ed.settings.sounds.clone() };
    let more = found && ed.freesound.more;
    let mut run = None;
    ui.spacing_mut().item_spacing.y = 2.0;
    grid(ui, all.len() + more as usize, f32::INFINITY, |_| HIGH, &mut |ui, i, rect| match all.get(i) {
        Some(f) => run = row(ed, ui, f, rect).map(|r| (i, r)).or(run),
        None if ed.freesound.waiting => _ = ui.put(rect.shrink(12.0), egui::Spinner::new()),
        None => {
            let button = Rect::from_center_size(rect.center(), vec2(120.0, theme::BAR));
            if ui.put(button, widgets::big("Show more")).clicked() {
                run = Some((0, Do::More));
            }
        }
    });
    let Some((i, run)) = run else { return };
    let f = all.get(i).cloned();
    match (run, f) {
        (Do::More, _) => {
            if let Some((a, like)) = ed.freesound.asked.clone() {
                send(ed, Ask { page: a.page + 1, ..a }, like);
            }
        }
        (Do::Add, Some(f)) => ed.add_found(f, None),
        (Do::Listen, Some(f)) => listen(ed, f),
        (Do::Like, Some(f)) => {
            let a = Ask { like: Some(f.credit.id), ..ed.freesound.how.clone() };
            send(ed, a, Some(f.credit.name));
        }
        (Do::Page, Some(f)) => export::open_page(&f.credit.link()),
        (Do::Credit, Some(f)) => {
            ed.ctx.copy_text(f.credit.line());
            ed.say("Its credit is copied");
        }
        _ => {}
    }
}

#[derive(Clone, Copy)]
enum Do {
    Add,
    Listen,
    Like,
    Page,
    Credit,
    More,
}

fn row(ed: &Editor, ui: &mut Ui, f: &Found, rect: Rect) -> Option<Do> {
    let (c, s) = (&f.credit, &ed.freesound);
    let id = Id::unique(("freesound", c.id));
    let r = ui.interact(rect, id, Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &c.name));
    let over = r.contains_pointer();
    let paint = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if over || r.has_focus() {
        paint.rect_filled(rect, theme::ROUND, theme::RAISED);
    }
    let mut run = adds(ui, &r, ed.settings.one_click, rect).then_some(Do::Add);

    // the wave plays it, the rest of the row adds it
    let pic = Rect::from_min_size(rect.min + vec2(3.0, 3.0), vec2(92.0, HIGH - 6.0));
    let l = ui.interact(pic, id.with("listen"), Sense::click());
    let at = s.playing.as_ref().filter(|p| p.0 == c.id).map(|p| ed.player.frame() as f32 / p.1.duration().max(1) as f32);
    let on = at.is_some() || s.wanted == Some(c.id);
    l.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, if on { t!("Stop") } else { t!("Listen") }));
    paint.rect_filled(pic, theme::ROUND, theme::BACK);
    if l.hovered() || l.has_focus() {
        widgets::ring(&paint, pic, false);
    }
    let sign = Rect::from_min_size(pic.min, vec2(28.0, pic.height()));
    if s.coming.contains_key(&c.id) {
        ui.put(sign.shrink2(vec2(6.0, 12.0)), egui::Spinner::new());
    } else {
        let color = if l.hovered() || on { theme::TEXT } else { theme::DIM };
        icons::paint(&paint, sign.center(), if on { icons::STOP } else { icons::PLAY }, icons::SIZE, color, true);
    }
    wave(&paint, pic.with_min_x(sign.right()).shrink2(vec2(2.0, 5.0)), s.waves.get(&c.id), at);
    if l.on_hover_text(if on { t!("Stop") } else { t!("Listen") }).clicked() {
        run = Some(Do::Listen);
    }

    let (left, mut right) = (pic.right() + 8.0, rect.right() - 6.0);
    let (first, second) = (rect.top() + 14.0, rect.top() + 32.0);
    if over {
        let plus = Rect::from_min_size(pos2(rect.right() - 25.0, rect.top() + 3.0), vec2(22.0, 22.0));
        if chip(ui, &paint, plus, id.with("add"), icons::PLUS).on_hover_text(t!("Add at the playhead")).clicked() {
            run = Some(Do::Add);
        }
        right = plus.left() - 6.0;
    } else {
        right = paint.text(pos2(right, first), Align2::RIGHT_CENTER, widgets::length(f.secs), theme::SMALL, theme::DIM).left() - 8.0;
    }
    elide(&paint, pos2(left, first), right - left, &c.name, theme::BODY, theme::TEXT);
    let right = rect.right() - 6.0;
    let color = if c.licence.sells() { theme::DIM } else { theme::KEY };
    let short = elided(&paint, (right - left) * 0.7, t!(c.licence.short()), theme::SMALL, color);
    let end = right - short.size().x;
    paint.galley(pos2(end, second - short.size().y / 2.0), short, color);
    elide(&paint, pos2(left, second), end - 8.0 - left, &c.by, theme::SMALL, theme::DIM);

    r.dnd_set_drag_payload(f.clone());
    if r.dragged()
        && let Some(at) = ui.ctx().pointer_latest_pos()
    {
        ghost(ui.ctx(), at, &c.name, |paint, r| {
            paint.rect_filled(r, theme::ROUND, theme::body(theme::AUDIO_CLIP));
            wave(paint, r.shrink(6.0), s.waves.get(&c.id), None);
        });
    }
    let r = r.on_hover_ui(|ui| {
        ui.set_max_width(280.0);
        ui.label(widgets::seen(&c.name));
        ui.weak(tf!("by {}, {}", widgets::seen(&c.by), widgets::length(f.secs)));
        ui.label(format!("{}: {}.", c.licence_name(), t!(c.licence.about())));
    });
    r.context_menu(|ui| {
        for (name, what) in [
            (t!("Add at the playhead"), Do::Add),
            (if on { t!("Stop") } else { t!("Listen") }, Do::Listen),
            (t!("Find similar sounds"), Do::Like),
            (t!("Show it on freesound.org"), Do::Page),
            (t!("Copy its credit"), Do::Credit),
        ] {
            if ui.button(t!(name)).clicked() {
                run = Some(what);
                ui.close();
            }
        }
    });
    run
}

/// Bars around a middle line, those that were heard are light. A flat line as long as nobody knows them.
fn wave(paint: &Painter, rect: Rect, bars: Option<&Vec<u8>>, at: Option<f32>) {
    let step = rect.width() / BARS as f32;
    for i in 0..BARS {
        let high = bars.and_then(|b| b.get(i)).map_or(0.0, |v| *v as f32 / 255.0);
        let c = pos2(rect.left() + (i as f32 + 0.5) * step, rect.center().y);
        let heard = at.is_some_and(|at| (i as f32 + 0.5) / BARS as f32 <= at);
        let color = if heard { theme::TEXT } else { theme::DIM.gamma_multiply(0.7) };
        paint.rect_filled(Rect::from_center_size(c, vec2((step * 0.6).max(1.0), (high * rect.height()).max(1.0))), 0.0, color);
    }
}

/// Bring this part of the library to the front and look for these words, for the search of everything.
pub fn look_for(ed: &mut Editor, words: &str) {
    ed.show_panel = Some(Panel::Library);
    // stays English, it is looked up
    super::sound::open(&ed.ctx, "Freesound");
    ed.freesound.typed = words.trim().into();
    if has_key(&ed.settings.freesound_key) {
        ask(ed, words.trim().into());
    }
}

fn ask(ed: &mut Editor, words: String) {
    if words.is_empty() {
        // back to those used last, and an answer on its way is not wanted any more
        let s = &mut ed.freesound;
        (s.asked, s.trouble, s.waiting, s.n) = (None, None, false, s.n + 1);
        return s.found.clear();
    }
    let a = Ask { words, ..ed.freesound.how.clone() };
    send(ed, a, None);
}

/// the last question once more, when there was one
fn again(ed: &mut Editor) {
    if let Some((a, like)) = ed.freesound.asked.clone() {
        send(ed, a, like);
    }
}

fn send(ed: &mut Editor, a: Ask, like: Option<String>) {
    let s = &mut ed.freesound;
    s.tried = ed.settings.freesound_key.clone();
    s.n += 1;
    (s.waiting, s.trouble) = (true, None);
    if a.page == 0 {
        s.found.clear();
    }
    s.asked = Some((a.clone(), like));
    let (n, shop) = (s.n, ed.shop());
    ed.spawn(move || {
        let r = shop.search(&a);
        Msg::Do(Box::new(move |ed| {
            let s = &mut ed.freesound;
            if s.n != n {
                return;
            }
            s.waiting = false;
            match r {
                Ok(page) => {
                    (s.count, s.more) = (page.count, page.more);
                    let new: Vec<Found> = page.sounds.into_iter().filter(|f| !s.found.iter().any(|o| o.credit.id == f.credit.id)).collect();
                    s.found.extend(new.iter().cloned());
                    ed.spawn(move || {
                        let waves = shop.waves(&new);
                        Msg::Do(Box::new(move |ed| ed.freesound.waves.extend(waves)))
                    });
                }
                Err(e) => {
                    // what is there stays, and the button for more too
                    if let Some((old, _)) = s.asked.as_mut().filter(|a| a.0.page > 0) {
                        old.page -= 1;
                        if let Trouble::Said(e) = e {
                            ed.complain(e);
                            return;
                        }
                    }
                    s.trouble = Some(e);
                }
            }
        }))
    });
}

/// Play it, or stop it when it plays.
fn listen(ed: &mut Editor, f: Found) {
    let id = f.credit.id;
    let on = ed.freesound.wanted == Some(id) || ed.freesound.playing.as_ref().is_some_and(|p| p.0 == id);
    ed.play(0.0);
    if on {
        return;
    }
    ed.freesound.wanted = Some(id);
    *ed.freesound.coming.entry(id).or_default() += 1;
    let (shop, bank, fps) = (ed.shop(), ed.bank.clone(), ed.p.fps);
    ed.spawn(move || {
        let r = shop.listen(&f, &cache_dir()).and_then(|m| ready(&bank, Media { id: 1, ..m }, fps));
        Msg::Do(Box::new(move |ed| {
            ed.freesound.arrived(id);
            let (p, bars) = match r {
                Ok(r) => r,
                Err(e) => {
                    if ed.freesound.wanted == Some(id) {
                        ed.freesound.wanted = None;
                    }
                    return ed.complain(e);
                }
            };
            ed.freesound.waves.entry(id).or_insert(bars);
            // somebody has clicked on another one since, or plays the video
            if ed.freesound.wanted == Some(id) && ed.rate == 0.0 {
                ed.play(0.0);
                ed.player.play(p.clone(), 0, 1);
                ed.freesound.playing = Some((id, p));
            }
        }))
    });
}

/// A project that only has this sound, decoded, so it is heard from its first moment. And how its wave looks.
fn ready(bank: &Bank, m: Media, fps: Fps) -> Result<(Arc<Project>, Vec<u8>), String> {
    let p = whole(&m, fps, &[]);
    let c = p.tracks.iter().flat_map(|t| &t.clips).next().ok_or(t!("This sound is empty"))?;
    let pcm = bank.sound(&p, &m, c, true).ok_or(t!("This sound can not be read"))?;
    let n = pcm.peaks.len();
    let bars = (0..BARS).map(|i| pcm.peaks[i * n / BARS..((i + 1) * n).div_ceil(BARS)].iter().max().copied().unwrap_or(0)).collect();
    Ok((Arc::new(p), bars))
}

impl Editor {
    fn shop(&self) -> Freesound {
        #[cfg(test)]
        if let Some(s) = &self.freesound.shop {
            return s.clone();
        }
        Freesound::new(&self.settings.freesound_key)
    }

    /// next to the project, or with the videos as long as it has no file, like recordings
    fn sounds_folder(&self) -> PathBuf {
        match self.path.as_ref().and_then(|p| p.parent()) {
            Some(dir) => dir.join("Sounds"),
            None => videos().join("rustcut sounds"),
        }
    }

    /// Fetch a sound into the project and put it on the timeline, at the playhead as it is now or where it was let go.
    pub fn add_found(&mut self, f: Found, at: Option<Drop>) {
        let at = at.unwrap_or(Drop { row: None, frame: self.head() });
        let (shop, dir, now, id) = (self.shop(), self.sounds_folder(), self.opened, f.credit.id);
        *self.freesound.coming.entry(id).or_default() += 1;
        self.spawn(move || {
            let r = shop.bring(&f, &cache_dir(), &dir);
            Msg::Do(Box::new(move |ed| {
                ed.freesound.arrived(id);
                if ed.opened != now {
                    return ed.say(tf!("{} belongs to the other project, so it is left out", f.credit.name));
                }
                if let Err(e) = r {
                    return ed.complain(e);
                }
                ed.receive(Msg::Imported(vec![r], Some(at)));
                let last = &mut ed.settings.sounds;
                last.retain(|l| l.credit.id != id);
                last.insert(0, f);
                last.truncate(20);
                if let Err(e) = ed.settings.save() {
                    ed.complain(e);
                }
            }))
        });
    }

    /// who has to be named for the video, also from inside of a compound clip
    pub fn credits(&self) -> Vec<&Credit> {
        self.p.credits(self.way().first().copied().unwrap_or(self.p.open))
    }
    pub fn copy_credits(&mut self) {
        let all = self.credits();
        let n = all.len();
        if n == 0 {
            return self.say("Nothing on the timeline needs credit");
        }
        let text = credit_text(&all);
        self.ctx.copy_text(text);
        self.say("Copied, paste it into the description of your video");
    }

    /// once per frame: a sound one listens to ends, also when nobody sees it any more
    pub(in crate::ui) fn freesound_tick(&mut self) {
        let shown = std::mem::take(&mut self.freesound.shown);
        let Some((_, p)) = &self.freesound.playing else { return };
        if !shown || self.player.frame() >= p.duration() {
            self.player.pause();
            self.freesound.playing = None;
        }
        self.ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::freesound::tests::{HERE, Server, answer, sound};
    use crate::media::tests::{clear, dir, make};
    use crate::render::{Gpu, Renderer};
    use std::time::{Duration, Instant};

    fn until(ed: &mut Editor, done: impl Fn(&Editor) -> bool) {
        let begin = Instant::now();
        while !done(ed) {
            assert!(begin.elapsed().as_secs() < 30);
            std::thread::sleep(Duration::from_millis(5));
            ed.freesound.shown = true;
            ed.tick();
        }
    }

    #[test]
    fn a_word_becomes_a_clip_that_knows_who_made_it() {
        let d = dir("freesoundclip");
        make(&["-f", "lavfi", "-i", "sine=440:d=1"], &d.join("a.wav"));
        let wav = std::fs::read(d.join("a.wav")).unwrap();
        // numbers of this test only, all tests share one cache
        let (first, n) = (3_000_000_000, 40);
        let server = Server::new(move |path| match path {
            p if p.contains("query=nothing") => (429, vec![]),
            p if p.contains("/apiv2/") => {
                let from = if p.contains("page=2") { 25 } else { 0 };
                (
                    200,
                    answer(
                        (from..n.min(from + 25))
                            .map(|i| sound(HERE, first + i, "Whoosh", "https://creativecommons.org/licenses/by/4.0/", 1.0))
                            .collect(),
                    ),
                )
            }
            p if p.contains("-hq") => (200, wav.clone()),
            _ => (404, vec![]),
        });
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        ed.settings = Default::default();
        ed.replace_project(Project::default(), Some(d.join("p.rustcut")));
        ed.freesound.shop = Some(server.shop("k"));
        // an answer that comes too late does not take the place of the newer one
        ask(&mut ed, "nothing".into());
        ask(&mut ed, "whoosh".into());
        until(&mut ed, |ed| !ed.freesound.waiting);
        assert_eq!((ed.freesound.found.len(), ed.freesound.trouble.clone()), (25, None));
        let (a, _) = ed.freesound.asked.clone().unwrap();
        send(&mut ed, Ask { page: 1, ..a }, None);
        until(&mut ed, |ed| !ed.freesound.waiting);
        assert_eq!(ed.freesound.found.len(), n as usize);

        // listened to, it plays to its end and nothing is in the project
        let f = ed.freesound.found[3].clone();
        listen(&mut ed, f.clone());
        until(&mut ed, |ed| ed.freesound.plays());
        assert!(ed.p.media.is_empty() && !d.join("Sounds").exists());
        until(&mut ed, |ed| !ed.freesound.plays());
        // a click while it plays, and playing the video, both end it
        listen(&mut ed, f.clone());
        until(&mut ed, |ed| ed.freesound.plays());
        listen(&mut ed, f.clone());
        assert!(!ed.freesound.plays() && ed.freesound.wanted.is_none());
        listen(&mut ed, f.clone());
        ed.play(1.0);
        until(&mut ed, |ed| ed.freesound.coming.is_empty());
        assert!(!ed.freesound.plays());
        ed.play(0.0);

        // to where the playhead was when it was clicked
        ed.seek(60);
        ed.add_found(f.clone(), None);
        ed.seek(0);
        until(&mut ed, |ed| ed.freesound.coming.is_empty());
        ed.settle();
        let c = ed.p.tracks.iter().flat_map(|t| &t.clips).next().unwrap();
        assert_eq!((c.start, c.len, ed.p.called(c)), (60, 30, "Whoosh"));
        assert_eq!(ed.p.media[0].path, d.join(format!("Sounds/freesound-{}.ogg", first + 3)));
        assert_eq!(ed.credits(), [&f.credit]);
        assert_eq!(ed.settings.sounds, [f.clone()]);
        ed.undo();
        assert!(ed.p.media.is_empty() && ed.credits().is_empty());

        // the next project does not get what was asked for in this one
        ed.add_found(f.clone(), None);
        ed.replace_project(Project::default(), None);
        until(&mut ed, |ed| ed.freesound.coming.is_empty());
        assert!(ed.p.media.is_empty());

        // no answer: what went wrong is there, and the next word works again
        ask(&mut ed, "nothing".into());
        until(&mut ed, |ed| !ed.freesound.waiting);
        assert!(matches!(&ed.freesound.trouble, Some(Trouble::Said(e)) if e.contains("questions a minute")));
        ask(&mut ed, "whoosh".into());
        until(&mut ed, |ed| !ed.freesound.waiting);
        assert_eq!((ed.freesound.found.len(), ed.freesound.trouble.clone()), (25, None));
        let _ = std::fs::remove_file(cache_dir().join(format!("freesound-{}.heard", first + 3)));
        clear(&d);
    }

    #[test]
    fn large_numbers_are_easy_to_read() {
        assert_eq!([0, 999, 1000, 1234567].map(thousands), ["0", "999", "1,000", "1,234,567"]);
    }
}
