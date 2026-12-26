//! The list of captions. It has nothing of its own, every line is a text clip on a track for captions, so trims, undo and
//! saving know nothing about it. Everything in it works from the keyboard: Enter splits, Backspace at the start joins.
#[cfg(test)]
mod tests;

use crate::export::captions::{self as files, ENDINGS, Kind as Ending};
use crate::model::*;
use crate::ui::widgets::{self, dropdown, elide, icon_at, icons, under};
use crate::ui::workspace::Panel;
use crate::ui::{Editor, Msg, library, theme};
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{
    self, Align, Button, Color32, DragValue, Event, Key, Layout, Margin, Popup, PopupCloseBehavior, Rect, RichText, ScrollArea, Sense,
    TextEdit, Ui, UiBuilder, pos2, vec2,
};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// a line of the list: room for two lines of words
const HIGH: f32 = 44.0;
/// for the times
const TIMES: f32 = 58.0;
/// what a list is called that did not come from a file
pub const NAME: &str = "Captions";

pub struct State {
    /// which list is shown, by the name of its tracks
    name: String,
    find: String,
    with: String,
    /// how many seconds "Earlier" and "Later" are, and whether only what comes after the playhead goes there
    shift: f64,
    rest: bool,
    /// the caption that takes the keyboard next, and before which letter
    grab: Option<(Id, usize)>,
    /// comes into view, wherever it is
    reveal: Option<Id>,
    /// the one that is seen right now, to notice when it is another
    now: Option<Id>,
    /// the last one that was clicked, a click with Shift selects from there
    from: Option<Id>,
    /// what somebody should know about the file that came in last
    notice: Vec<String>,
}

impl Default for State {
    fn default() -> Self {
        State {
            name: String::new(),
            find: String::new(),
            with: String::new(),
            shift: 0.5,
            rest: false,
            grab: None,
            reveal: None,
            now: None,
            from: None,
            notice: vec![],
        }
    }
}

impl State {
    /// something somebody should know, above the list
    pub fn note(&mut self, text: &str) {
        self.notice.push(t!(text).into());
    }
}

// files

/// Read these files and put what is in them on the timeline, from this frame on. Runs in the background.
pub fn read(paths: Vec<PathBuf>, at: i64) -> Msg {
    let all: Vec<_> = paths
        .into_iter()
        .map(|p| (p.file_stem().unwrap_or_default().to_string_lossy().chars().take(60).collect::<String>(), files::read(&p)))
        .collect();
    Msg::Do(Box::new(move |ed| {
        for (name, found) in all {
            match found {
                Ok(found) => {
                    let like = look(&ed.p, false);
                    put(ed, if name.trim().is_empty() { NAME } else { &name }, found, at, &like)
                }
                Err(e) => ed.complain(e),
            }
        }
    }))
}

/// How new captions look: like those that are there, else like the subtitles of the library, or like its captions when they are
/// to be `loud`.
pub fn look(p: &Project, loud: bool) -> Clip {
    if let Some(c) = p.tracks.iter().filter(|t| t.captions).flat_map(|t| &t.clips).find(|c| c.words().is_some()) {
        return c.clone();
    }
    // stays English, it is looked up
    let (_, mut look, _, mut y) =
        library::styles().into_iter().find(|s| s.0 == if loud { "Caption" } else { "Subtitle" }).expect("it is in the list");
    if p.h > p.w {
        // sizes go with the height, and the lower quarter of a phone is full of buttons
        (look.size, y) = (look.size * 0.7, 0.24);
    }
    let mut c = Clip::new(0, Kind::Text(look), 0, 1);
    c.anim(Param::Y).v = y;
    c
}

pub fn put(ed: &mut Editor, name: &str, found: files::Found, at: i64, like: &Clip) {
    let p = ed.edit();
    let (first, lost) = p.add_captions(name, found.cues, at, like);
    let Some((t, _)) = first.and_then(|id| p.find(id)) else {
        return ed.complain("These captions would begin after the longest video there can be");
    };
    let name = p.tracks[t].name.clone();
    let rows = p.caption_rows(&name);
    // while there is no video yet nothing is too late
    let end = if p.only_captions() { i64::MAX } else { p.duration() };
    let late = rows.iter().filter(|&&(t, i)| p.tracks[t].clips[i].start >= end).count();
    let skipped = found.skipped.len() + lost;
    ed.say(match (rows.len(), skipped) {
        (1, 0) => t!("1 caption added").into(),
        (1, out) => tf!("1 caption added, {out} left out"),
        (n, 0) => tf!("{n} captions added"),
        (n, out) => tf!("{n} captions added, {out} left out"),
    });

    let mut notice = vec![];
    for (line, why) in found.skipped.iter().take(4) {
        notice.push(tf!("Left out line {line}: {why}"));
    }
    if found.skipped.len() > 4 {
        notice.push(tf!("And {} more like that", found.skipped.len() - 4));
    }
    if lost > 0 {
        notice.push(match lost {
            1 => t!("Left out 1 caption, too many at the same time").into(),
            n => tf!("Left out {n} captions, too many at the same time"),
        });
    }
    if late > 0 {
        notice.push(match late {
            1 => t!("1 caption after the end of the video. They are seen once it is longer").into(),
            n => tf!("{n} captions after the end of the video. They are seen once it is longer"),
        });
    }
    if let Some(guess) = found.guess {
        notice.push(tf!(
            "The file does not say which alphabet it has, {guess} was a guess. Wrong letters? Save it as UTF-8 and open it again"
        ));
    }
    ed.sel = first.into_iter().collect();
    if ed.rate == 0.0 {
        let start = first.and_then(|id| ed.p.clip(id)).map_or(0, |c| c.start);
        ed.seek(start); // so that one sees how they look
    }
    ed.captions = State { name, notice, reveal: first, ..Default::default() };
    ed.show_panel = Some(Panel::Captions);
}

fn many(n: usize) -> String {
    if n == 1 { t!("1 caption").into() } else { tf!("{n} captions") }
}

/// write the list as a file of its own
fn save(ed: &mut Editor, name: &str, kind: Ending) {
    let cues = ed.p.captions(name);
    let like = look(&ed.p, false);
    let style = like.style(0.0).map(|s| s.into_owned()).unwrap_or_default();
    let text = files::write(kind, &cues, (&style, like.get(Param::Y, 0.0), ed.p.w as f32 / ed.p.h as f32));
    let ending = ENDINGS[kind as usize];
    let safe: String = name.chars().map(|c| if "/\\:*?\"<>|".contains(c) || c.is_control() { '-' } else { c }).collect();
    let folder = ed.settings.export.folder.clone();
    ed.spawn(move || {
        let mut d = rfd::FileDialog::new().add_filter(ending, &[ending]).set_file_name(format!("{safe}.{ending}"));
        if folder.is_dir() {
            d = d.set_directory(folder);
        }
        let Some(mut path) = d.save_file() else { return Msg::Do(Box::new(|_| ())) };
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ending)) {
            let mut full = path.into_os_string();
            full.push(format!(".{ending}"));
            path = full.into();
            // the dialog asked about another name
            if path.exists() {
                path = crate::export::free_name(&path).unwrap_or(path);
            }
        }
        let done = replace_file(&path, text.as_bytes());
        Msg::Said(done.map(|()| tf!("Saved {}", path.display())).map_err(|e| tf!("Not saved: {}", plain(&e))))
    });
}

// the list

/// "1:02.4", with hours when there are some
fn stamp(secs: f64) -> String {
    let tenth = (secs * 10.0).round() as i64;
    format!("{}.{}", widgets::clock((tenth / 10) as f64), tenth % 10)
}
fn unstamp(s: &str) -> Option<f64> {
    s.trim().split(':').try_fold(0.0, |sum, x| Some(sum * 60.0 + x.trim().replace(',', ".").parse::<f64>().ok().filter(|v| *v >= 0.0)?))
}

/// a button with a sign, as high as those with words beside it
fn sign(ui: &mut Ui, icon: &str, name: &str) -> egui::Response {
    let (id, rect) = ui.allocate_space(vec2(30.0, theme::ROW));
    icon_at(ui, rect, id, icon, None, name)
}

fn field(id: Id) -> egui::Id {
    egui::Id::unique(("caption", id))
}

/// what somebody did in the list, it is done when all of it is drawn
enum Do {
    Go(Id, usize),
    Split(Id, SplitAt),
    Join(BTreeSet<Id>, Id, usize),
    Delete(BTreeSet<Id>, Option<Id>),
}

impl Editor {
    /// Open the list with the keyboard in the caption at the playhead, or in the next one.
    pub fn show_captions(&mut self) {
        self.show_panel = Some(Panel::Captions);
        let name = chosen(self);
        let (rows, head) = (self.p.caption_rows(&name), self.head());
        let clips = || rows.iter().map(|&(t, i)| &self.p.tracks[t].clips[i]);
        let id = clips().find(|c| c.end() > head).or(clips().last()).map(|c| c.id);
        self.captions.grab = id.map(|id| (id, usize::MAX));
    }
}

/// The list that is shown: that of the selected caption, else the last one, else the first there is.
fn chosen(ed: &Editor) -> String {
    let lists = || ed.p.tracks.iter().filter(|t| t.captions && !t.clips.is_empty());
    let mine = |t: &&Track| t.clips.iter().any(|c| ed.sel.contains(&c.id));
    let old = lists().find(|t| t.name == ed.captions.name);
    let of = if ed.sel.is_empty() { None } else { lists().find(mine) };
    of.or(old).or(lists().next()).map_or(NAME.into(), |t| t.name.clone())
}

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let mut st = std::mem::take(&mut ed.captions);
    ed.captions.name = st.name.clone();
    st.name = chosen(ed);
    let p = ed.p.clone();
    let rows = p.caption_rows(&st.name);
    let clip = |&(t, i): &(usize, usize)| &p.tracks[t].clips[i];
    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
    if ui.available_width() < 230.0 {
        ui.spacing_mut().button_padding.x = 5.0;
    }
    if rows.is_empty() {
        nothing(ed, ui, &mut st);
    } else {
        let focus = rows.iter().map(|r| clip(r).id).find(|id| ui.memory(|m| m.has_focus(field(*id))));
        head(ed, ui, &mut st, rows.len());
        let found = |r: &&(usize, usize)| {
            let c = clip(r);
            // the one that is being written in does not go away
            st.find.is_empty() || focus == Some(c.id) || replaced(c.words().unwrap(), &st.find, "").is_some()
        };
        let shown: Vec<&Clip> = rows.iter().filter(found).map(clip).collect();
        search(ed, ui, &mut st, &shown);
        notes(ui, &mut st);
        let all: Vec<&Clip> = rows.iter().map(clip).collect();
        let next = check(ed, ui, &all);
        let foot = ui.available_height() - theme::ROW - 8.0;
        let area = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), foot.max(0.0)));
        let done = ui
            .scope_builder(UiBuilder::new().max_rect(area), |ui| {
                ui.shrink_clip_rect(area);
                list(ed, ui, &mut st, &shown, focus)
            })
            .inner;
        ui.advance_cursor_after_rect(area);
        let done = foot_line(ed, ui, &shown).or(done).or(next);
        if let Some(done) = done {
            act(ed, &mut st, done);
        }
    }
    ed.captions = st;
}

fn act(ed: &mut Editor, st: &mut State, what: Do) {
    let go = match what {
        Do::Go(id, at) => Ok(Some((id, at))),
        Do::Split(id, how) => ed.edit().split_caption(id, how).map(|new| Some((new, 0))),
        Do::Join(ids, id, at) => ed.edit().join_captions(&ids).map(|_| Some((id, at))),
        Do::Delete(ids, next) => {
            ed.edit().delete(&ids, false);
            ed.sel.clear();
            Ok(next.map(|id| (id, usize::MAX)))
        }
    };
    match go {
        Ok(Some((id, at))) => {
            (st.grab, st.reveal) = (Some((id, at)), Some(id));
            select(ed, id);
        }
        Ok(None) => {}
        Err(e) => ed.say(e),
    }
}

/// a click on a caption goes to its moment
fn select(ed: &mut Editor, id: Id) {
    ed.sel = [id].into();
    if let Some(start) = ed.p.clip(id).map(|c| c.start) {
        ed.seek(start);
    }
}

fn open(ed: &mut Editor) {
    ed.act(crate::ui::Action::ImportCaptions);
}

fn add(ed: &mut Editor, st: &mut State) {
    let (like, at, name) = (look(&ed.p, false), ed.head(), st.name.clone());
    match ed.edit().add_caption(&name, at, &like) {
        Some(id) => {
            st.name = name;
            (st.grab, st.reveal) = (Some((id, usize::MAX)), Some(id));
            st.find.clear();
            select(ed, id);
        }
        None => ed.say("The track is locked"),
    }
}

/// tracks with nothing but texts, which could be captions as well
fn others(p: &Project) -> Vec<usize> {
    let main = p.of_kind(TrackKind::Video).first().copied();
    let text = |c: &Clip| c.words().is_some() && !crate::ui::inspector::text::is_emoji(c);
    let fits = |&t: &usize| !p.tracks[t].captions && Some(t) != main && !p.tracks[t].clips.is_empty() && p.tracks[t].clips.iter().all(text);
    p.of_kind(TrackKind::Video).into_iter().filter(fits).collect()
}

fn take(ed: &mut Editor, st: &mut State, t: usize) {
    ed.edit().tracks[t].captions = true;
    st.name = ed.p.tracks[t].name.clone();
    ed.sel.clear();
}

fn nothing(ed: &mut Editor, ui: &mut Ui, st: &mut State) {
    let all = ui.available_rect_before_wrap();
    let others = others(&ed.p);
    let lines = 3.0 + others.len().min(3) as f32;
    let high = lines * (theme::BAR + 4.0);
    let above = all.with_max_y((all.bottom() - high - 8.0).max(all.top()));
    let r = ui.interact(above, ui.scope_id().with("open"), Sense::click());
    widgets::empty(
        ui,
        above,
        icons::SUBTITLES,
        "No captions yet",
        "Let rustcut listen and write them, or drop an SRT, VTT or ASS file anywhere in the window",
    );
    let wide = (all.width() - 8.0).min(260.0);
    let mut hit = None;
    ui.scope_builder(UiBuilder::new().max_rect(all.with_min_y(above.bottom())).layout(Layout::top_down(Align::Center)), |ui| {
        let size = vec2(wide, theme::BAR);
        if ui.add(widgets::main("From speech").min_size(size)).on_hover_text(t!("Writes down what is said, on this computer")).clicked() {
            ed.act(crate::ui::Action::Listen);
        }
        if ui.add(widgets::big("Import a file").min_size(size)).clicked() {
            hit = Some(None);
        }
        if ui.add(widgets::big("Write the first one").min_size(size)).on_hover_text(t!("At the playhead")).clicked() {
            add(ed, st);
        }
        for &t in others.iter().take(3) {
            let name = widgets::seen(&crate::lang::given(&ed.p.tracks[t].name)).into_owned();
            let text = tf!("Use the texts on {name}");
            if ui.add(widgets::big(&text).min_size(size).truncate()).on_hover_text(t!("They stay as they are and get this list")).clicked()
            {
                hit = Some(Some(t));
            }
        }
    });
    match hit {
        Some(Some(t)) => take(ed, st, t),
        Some(None) => open(ed),
        None if r.clicked() => open(ed),
        None => {}
    }
}

/// which list, and what can be done with all of it
fn head(ed: &mut Editor, ui: &mut Ui, st: &mut State, count: usize) {
    let p = ed.p.clone();
    let mut names: Vec<&str> = vec![];
    for t in p.tracks.iter().filter(|t| t.captions && !t.clips.is_empty()) {
        if !names.contains(&&t.name[..]) {
            names.push(&t.name);
        }
    }
    let mut pick = None;
    ui.horizontal(|ui| {
        let shown = format!("{}, {}", widgets::seen(&crate::lang::given(&st.name)), many(count));
        dropdown("captions", ui.available_width() - 34.0, shown).show_ui(ui, |ui| {
            for n in &names {
                if ui.selectable_label(*n == st.name, widgets::seen(&crate::lang::given(n))).clicked() {
                    pick = Some(n.to_string());
                }
            }
            for t in others(&p) {
                let text = tf!("Use the texts on {} too", widgets::seen(&crate::lang::given(&p.tracks[t].name)));
                if ui.button(text).on_hover_text(t!("They stay as they are and get a list like this")).clicked() {
                    take(ed, st, t);
                }
            }
        });
        if sign(ui, icons::PLUS, "New caption").on_hover_text(t!("New caption at the playhead")).clicked() {
            add(ed, st);
        }
    });
    if let Some(name) = pick {
        (st.name, st.find) = (name, String::new());
        ed.sel.clear();
    }
    let ids = |ed: &Editor, st: &State, from: i64| -> BTreeSet<Id> {
        let clips = ed.p.caption_rows(&st.name).into_iter().map(|(t, i)| &ed.p.tracks[t].clips[i]);
        clips.filter(|c| c.end() > from).map(|c| c.id).collect()
    };
    ui.horizontal(|ui| {
        ui.menu_button(t!("New"), |ui| {
            ui.set_min_width(200.0);
            if ui.button(t!("From speech")).on_hover_text(t!("Writes down what is said, on this computer")).clicked() {
                ed.act(crate::ui::Action::Listen);
            }
            if ui.button(t!("From a file")).on_hover_text(t!("Another SRT, VTT or ASS file, it gets a list of its own")).clicked() {
                open(ed);
            }
        });
        ui.menu_button(t!("Save as"), |ui| {
            ui.set_min_width(200.0);
            for (kind, name, hint) in [
                (Ending::Srt, "SRT", t!("For YouTube and nearly every other program")),
                (Ending::Vtt, "VTT", t!("For players on websites")),
                (Ending::Ass, "ASS", t!("With colours and size, for players like VLC")),
            ] {
                if ui.add(Button::new(name).shortcut_text(RichText::new(hint).weak())).clicked() {
                    save(ed, &st.name, kind);
                }
            }
        });
        let r = ui.button(t!("Move")).on_hover_text(t!("When they come too early or too late"));
        Popup::from_toggle_button_response(&r).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_width(230.0);
            ui.horizontal(|ui| {
                ui.label(t!("By"));
                ui.add(DragValue::new(&mut st.shift).speed(0.02).range(0.0..=36_000.0).max_decimals(3).min_decimals(1).suffix(t!(" s")));
            });
            let row = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::hover()).0;
            let parts = [(t!("All"), t!("The whole list"), !st.rest), (t!("From the playhead on"), t!("Those before it stay"), st.rest)];
            if let Some(i) = widgets::choice(ui, row, &parts) {
                st.rest = i == 1;
            }
            ui.horizontal(|ui| {
                let wide = (ui.available_width() - 4.0) / 2.0;
                for (word, way) in [(t!("Earlier"), -1.0), (t!("Later"), 1.0)] {
                    if ui.add(Button::new(word).min_size(vec2(wide, theme::BAR))).clicked() {
                        let from = if st.rest { ed.head() } else { i64::MIN };
                        let ids = ids(ed, st, from);
                        shift(ed, &ids, way * st.shift);
                    }
                }
            });
        });
        if ui
            .button(t!("Style"))
            .on_hover_text(t!("Selects all of them, so the details change every one: letters, place, animation"))
            .clicked()
        {
            ed.sel = ids(ed, st, i64::MIN);
            (ed.show_panel, ed.open_tab) = (Some(Panel::Details), Some("Text"));
        }
    });
}

fn shift(ed: &mut Editor, ids: &BTreeSet<Id>, secs: f64) {
    let by = (secs * ed.p.fps.f64()).round() as i64;
    match ed.edit().shift_captions(ids, by) {
        Err(e) => ed.say(e),
        Ok((far, lost)) => {
            if far != by {
                ed.say(tf!("There was only room for {:.2} s", ed.p.fps.secs(far.abs())));
            }
            if lost > 0 {
                ed.say(match lost {
                    1 => t!("1 caption would begin before the video and went. Undo brings them back").into(),
                    n => tf!("{n} captions would begin before the video and went. Undo brings them back"),
                });
            }
        }
    }
}

fn search(ed: &mut Editor, ui: &mut Ui, st: &mut State, shown: &[&Clip]) {
    let cross = if st.find.is_empty() { 0.0 } else { 34.0 };
    ui.horizontal(|ui| {
        ui.add(TextEdit::singleline(&mut st.find).hint_text(t!("Search captions")).desired_width(ui.available_width() - cross));
        if cross > 0.0 && sign(ui, icons::X, "Show all again").on_hover_text(t!("Show all again")).clicked() {
            st.find.clear();
        }
    });
    if st.find.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let n = shown.iter().filter(|c| replaced(c.words().unwrap(), &st.find, "").is_some()).count();
            let go = ui.add_enabled(n > 0, Button::new(tf!("Replace in {n}"))).clicked();
            ui.add(TextEdit::singleline(&mut st.with).hint_text(t!("Replace with")).desired_width(ui.available_width()));
            if go {
                let ids: BTreeSet<Id> = shown.iter().map(|c| c.id).collect();
                let tracks = ed.edit().tracks.iter_mut().filter(|t| t.captions && !t.lock);
                for c in tracks.flat_map(|t| &mut t.clips).filter(|c| ids.contains(&c.id)) {
                    if let Some(new) = c.words().and_then(|w| replaced(w, &st.find, &st.with)) {
                        c.write(new);
                    }
                }
                st.find.clear();
            }
        });
    });
}

fn notes(ui: &mut Ui, st: &mut State) {
    if st.notice.is_empty() {
        return;
    }
    let most = (ui.available_height() * 0.3).clamp(18.0, 84.0);
    let r = egui::Frame::new().fill(theme::BACK).corner_radius(theme::ROUND).inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 2.0;
        ScrollArea::vertical().id_salt("notes").max_height(most).show(ui, |ui| {
            ui.set_width(ui.available_width() - 24.0);
            for n in &st.notice {
                ui.label(RichText::new(n).font(theme::SMALL).color(theme::KEY));
            }
        });
    });
    let cross = Rect::from_min_size(r.response.rect.right_top() + vec2(-24.0, 2.0), vec2(22.0, 22.0));
    if icon_at(ui, cross, ui.scope_id().with("seen"), icons::X, None, "Close").clicked() {
        st.notice.clear();
    }
}

/// The first word of a caption that was not understood well, and that nobody has looked at yet.
fn doubt(c: &Clip) -> Option<Spoken> {
    // nearly none has one, so the words of most are not looked for
    c.said.iter().any(|w| w.sure < UNCLEAR).then(|| c.spoken().into_iter().find(|w| w.sure < UNCLEAR))?
}

/// The way through all words that are in doubt.
fn check(ed: &mut Editor, ui: &mut Ui, all: &[&Clip]) -> Option<Do> {
    let left: Vec<(usize, Spoken)> = all.iter().enumerate().filter_map(|(i, c)| Some((i, doubt(c)?))).collect();
    if left.is_empty() {
        return None;
    }
    let now = all.iter().position(|c| ed.sel.contains(&c.id));
    let next = left.iter().find(|l| now.is_none_or(|n| l.0 > n)).or(left.first())?;
    let go = || {
        let (c, w) = (all[next.0], &next.1);
        Some(Do::Go(c.id, c.words().unwrap_or("")[..w.at.start].chars().count()))
    };
    ui.horizontal(|ui| {
        ui.label(if left.len() == 1 { t!("1 to check").into() } else { tf!("{} to check", left.len()) })
            .on_hover_text(t!("Captions with underlined words. Those were not understood well, listen to them again"));
        let to = ui.button(t!("Next")).on_hover_text(t!("Go to the next one")).clicked();
        let mine = now.filter(|n| left.iter().any(|l| l.0 == *n));
        let right = ui
            .add_enabled(mine.is_some(), Button::new(t!("It is right")))
            .on_hover_text(t!("Takes the lines away and goes to the next one"));
        if right.clicked()
            && let Some(n) = mine
        {
            ed.edit().clip_mut(all[n].id).into_iter().for_each(|c| c.trust());
            return if left.len() > 1 { go() } else { None };
        }
        if to { go() } else { None }
    })
    .inner
}

/// The words as they are written, with a line under those in doubt.
fn marked(ui: &Ui, text: &str, doubts: &[std::ops::Range<usize>], wide: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wide;
    let plain = egui::TextFormat::simple(theme::BODY, theme::TEXT);
    let mut at = 0;
    for d in doubts.iter().filter(|d| text.get((*d).clone()).is_some()) {
        job.append(&text[at..d.start], 0.0, plain.clone());
        let line = egui::Stroke::new(1.5, theme::KEY);
        job.append(&text[d.clone()], 0.0, egui::TextFormat { underline: line, ..plain.clone() });
        at = d.end;
    }
    job.append(&text[at..], 0.0, plain);
    ui.ctx().fonts_mut(|f| f.layout_job(job))
}

/// Only what is on screen is drawn, all lines are equally high but the one that is written in.
fn list(ed: &mut Editor, ui: &mut Ui, st: &mut State, shown: &[&Clip], focus: Option<Id>) -> Option<Do> {
    if shown.is_empty() {
        ui.weak(t!("No caption has these letters"));
        return None;
    }
    let place = |id: Id| shown.iter().position(|c| c.id == id);
    let big = focus.and_then(place);
    let head = ed.head();
    let now = shown.iter().find(|c| c.start <= head && head < c.end()).map(|c| c.id);
    if now != st.now && ed.rate != 0.0 && focus.is_none() {
        st.reveal = now.or(st.reveal);
    }
    st.now = now;
    let mut out = None;
    ui.spacing_mut().item_spacing.y = 0.0;
    ScrollArea::vertical().id_salt("list").auto_shrink(false).show_viewport(ui, |ui, view| {
        // how much more room the one that is written in needs, from the frame before
        let more_id = ui.scope_id().with("more");
        let more = if big.is_some() { ui.data(|d| d.get_temp::<f32>(more_id)).unwrap_or(0.0) } else { 0.0 };
        let top = ui.max_rect().top();
        let y = |i: usize| i as f32 * HIGH + if big.is_some_and(|b| i > b) { more } else { 0.0 };
        ui.set_height(y(shown.len()));
        let width = ui.available_width();
        let left = ui.max_rect().left();
        let rect = |i: usize| Rect::from_min_max(pos2(left, top + y(i)), pos2(left + width, top + y(i + 1)));
        if let Some(i) = st.reveal.take().and_then(place) {
            let near = shown.len() > i && rect(i).top() >= top + view.top() && rect(i).bottom() <= top + view.bottom();
            if !near {
                ui.scroll_to_rect_animation(rect(i), Some(Align::Center), egui::style::ScrollAnimation::none());
            }
        }
        let first = ((view.top() - more) / HIGH).floor().max(0.0) as usize;
        let last = ((view.bottom() / HIGH).ceil() as usize).min(shown.len());
        let mut draw: Vec<usize> = (first.min(last)..last).collect();
        // these keep or take the keyboard, also outside of what one sees
        draw.extend([big, st.grab.and_then(|g| place(g.0))].into_iter().flatten().filter(|i| !(first..last).contains(i)));
        draw.dedup();
        for i in draw {
            let need = line(ed, ui, st, shown, i, rect(i), now == Some(shown[i].id), &mut out);
            if Some(shown[i].id) == focus {
                let new = (need - HIGH).max(0.0);
                if new != more {
                    ui.data_mut(|d| d.insert_temp(more_id, new));
                    ui.ctx().request_repaint();
                }
            }
        }
    });
    out
}

/// One caption. Returns how high it wants to be.
#[expect(clippy::too_many_arguments)]
fn line(ed: &mut Editor, ui: &mut Ui, st: &mut State, shown: &[&Clip], i: usize, rect: Rect, now: bool, out: &mut Option<Do>) -> f32 {
    let c = shown[i];
    let fps = ed.p.fps;
    let lock = ed.p.find(c.id).is_none_or(|(t, _)| ed.p.tracks[t].lock);
    let on = ed.sel.contains(&c.id);
    let ground = rect.shrink2(vec2(0.0, 1.0));
    let r = ui.interact(ground, ui.scope_id().with(("line", c.id)), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, c.words().unwrap_or("")));
    under(ui.painter(), ground, &r, false, if on { theme::RAISED } else { Color32::TRANSPARENT });
    if now {
        ui.painter().rect_filled(ground.with_max_x(ground.left() + 2.0), 0.0, theme::accent());
    }
    let times = Rect::from_min_size(ground.min + vec2(6.0, 1.0), vec2(TIMES - 6.0, 36.0));
    let ends = [c.start, c.end()].map(|t| fps.secs(t));
    if on && ed.sel.len() == 1 && !lock {
        for (k, secs) in ends.into_iter().enumerate() {
            let mut v = secs;
            let area = Rect::from_min_size(times.min + vec2(-4.0, k as f32 * 18.0), vec2(TIMES - 6.0, 18.0));
            let mut ui = ui.new_child(UiBuilder::new().id_salt(("time", c.id, k)).max_rect(area));
            ui.spacing_mut().interact_size = area.size();
            ui.spacing_mut().button_padding = vec2(3.0, 0.0);
            let drag = DragValue::new(&mut v).speed(0.02).range(0.0..=360_000.0).custom_formatter(|v, _| stamp(v)).custom_parser(unstamp);
            let r = ui.put(area, drag).on_hover_text([t!("Begins here. Drag it or type"), t!("Ends here. Drag it or type")][k]);
            if r.changed() && (v - secs).abs() > 1e-9 {
                let (to, id) = ((v * fps.f64()).round() as i64, c.id);
                ed.redo_drag(|p| if k == 0 { p.trim_start(id, to, false) } else { p.trim_end(id, to, false) });
            }
        }
    } else {
        for (k, secs) in ends.into_iter().enumerate() {
            let color = if k == 0 { theme::TEXT } else { theme::DIM };
            elide(ui.painter(), pos2(times.left(), times.top() + 9.0 + k as f32 * 18.0), times.width(), &stamp(secs), theme::BODY, color);
        }
    }
    if r.clicked() {
        let keys = ui.input(|i| i.modifiers);
        let from = st.from.and_then(|f| shown.iter().position(|c| c.id == f));
        if let Some(from) = from.filter(|_| keys.shift) {
            ed.sel = shown[from.min(i)..=from.max(i)].iter().map(|c| c.id).collect();
        } else if keys.command {
            if !ed.sel.remove(&c.id) {
                ed.sel.insert(c.id);
            }
            st.from = Some(c.id);
        } else {
            st.from = Some(c.id);
            select(ed, c.id);
        }
    }

    // the words
    let id = field(c.id);
    let area = Rect::from_min_max(ground.min + vec2(TIMES, 0.0), ground.max - vec2(2.0, 0.0));
    let mut ui = ui.new_child(UiBuilder::new().id_salt(("words", c.id)).max_rect(area));
    let has = ui.memory(|m| m.has_focus(id));
    // two whole lines, not the upper half of a third
    ui.shrink_clip_rect(if has { area } else { area.with_max_y(area.top() + 36.0) });
    let caret = has.then(|| TextEditState::load(ui.ctx(), id)?.cursor.char_range()).flatten();
    if let Some(caret) = caret.filter(|_| !lock) {
        *out = keys(&mut ui, c, shown, i, caret).or(out.take());
    }
    let mut text = c.words().unwrap_or("").to_string();
    let doubts: Vec<_> = match doubt(c) {
        Some(_) => c.spoken().into_iter().filter(|w| w.sure < UNCLEAR).map(|w| w.at).collect(),
        None => vec![],
    };
    let mut layout = |ui: &Ui, text: &dyn egui::TextBuffer, wide: f32| marked(ui, text.as_str(), &doubts, wide);
    let edit = TextEdit::multiline(&mut text)
        .layouter(&mut layout)
        .id(id)
        .desired_rows(1)
        .desired_width(area.width())
        .min_size(area.size())
        .lock_focus(true)
        .interactive(!lock)
        .hint_text(t!("What is said"))
        .frame(egui::Frame::new().inner_margin(4).corner_radius(theme::ROUND).fill(if has { theme::BACK } else { Color32::TRANSPARENT }));
    let shown_text = edit.show(&mut ui);
    let r = &shown_text.response.response;
    if r.changed() && out.is_none() {
        if let Some(c) = ed.edit().clip_mut(c.id) {
            c.write(text);
        }
    }
    if r.gained_focus() && st.grab.is_none_or(|g| g.0 != c.id) {
        st.from = Some(c.id);
        select(ed, c.id);
    }
    if let Some((_, at)) = st.grab.filter(|g| g.0 == c.id) {
        st.grab = None;
        let mut state = shown_text.state;
        let end = c.words().unwrap_or("").chars().count();
        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(at.min(end)))));
        state.store(ui.ctx(), id);
        ui.memory_mut(|m| m.request_focus(id));
        ui.ctx().request_repaint();
    } else if let Some(caret) = caret {
        // out of the first and the last line one gets to the next caption
        let row = shown_text.galley.layout_from_cursor(caret.primary).row;
        let still = ui.input(|i| i.modifiers.is_none());
        let press = |key| still && ui.input(|i| i.key_pressed(key));
        if press(Key::ArrowUp) && row == 0 && i > 0 {
            *out = Some(Do::Go(shown[i - 1].id, usize::MAX));
        } else if press(Key::ArrowDown) && row + 1 >= shown_text.galley.rows.len() && i + 1 < shown.len() {
            *out = Some(Do::Go(shown[i + 1].id, 0));
        }
    }
    if !has && shown_text.galley.rows.len() > 2 {
        let paint = ui.painter().with_clip_rect(area);
        icons::paint(&paint, area.right_bottom() - vec2(8.0, 6.0), icons::DOTS_THREE, 14.0, theme::DIM, false);
    }
    shown_text.galley.size().y + 10.0
}

/// Keys that mean something else here than in other texts. They are taken away, so the text does not see them.
fn keys(ui: &mut Ui, c: &Clip, shown: &[&Clip], i: usize, caret: CCursorRange) -> Option<Do> {
    let text = c.words()?;
    let (at, all) = (caret.primary.index.0, text.chars().count());
    let empty = caret.is_empty();
    let byte = |n: usize| text.char_indices().nth(n).map_or(text.len(), |x| x.0);
    let take = |key: Key, shift: bool, held: bool| {
        ui.input_mut(|i| {
            let hit = |e: &Event| {
                matches!(e, Event::Key { key: k, pressed: true, repeat, modifiers: m, .. }
                if *k == key && m.shift == shift && !m.ctrl && !m.command && !m.alt && (held || !repeat))
            };
            let n = i.events.len();
            i.events.retain(|e| !hit(e));
            n != i.events.len()
        })
    };
    let before = i.checked_sub(1).map(|i| shown[i]);
    let after = shown.get(i + 1).copied();
    if take(Key::Tab, false, true) || (at == 0 && all > 0 || at >= all) && empty && take(Key::Enter, false, true) {
        return Some(after.map_or(Do::Go(c.id, usize::MAX), |c| Do::Go(c.id, usize::MAX)));
    }
    if take(Key::Tab, true, true) {
        return before.map(|c| Do::Go(c.id, usize::MAX));
    }
    if empty && take(Key::Enter, false, true) {
        return Some(Do::Split(c.id, SplitAt::Letter(byte(at))));
    }
    // a key that is held to clear the text stops at its end
    if empty && at == 0 && take(Key::Backspace, false, false) {
        let Some(b) = before else { return None };
        let end = b.words().unwrap_or("").trim().chars().count();
        return Some(if all == 0 {
            Do::Delete([c.id].into(), Some(b.id))
        } else {
            Do::Join([b.id, c.id].into(), b.id, if end == 0 { 0 } else { end + 1 })
        });
    }
    if empty && at >= all && all > 0 && take(Key::Delete, false, false) {
        return after.map(|a| Do::Join([c.id, a.id].into(), c.id, at));
    }
    None
}

/// what can be done with the selected ones
fn foot_line(ed: &mut Editor, ui: &mut Ui, shown: &[&Clip]) -> Option<Do> {
    let sel: BTreeSet<Id> = shown.iter().map(|c| c.id).filter(|id| ed.sel.contains(id)).collect();
    let one = sel.first().copied().filter(|_| sel.len() == 1);
    let next = one.and_then(|id| shown.iter().position(|c| c.id == id)).and_then(|i| shown.get(i + 1)).map(|c| c.id);
    let mut out = None;
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        if ui
            .add_enabled(one.is_some(), Button::new(t!("Split")))
            .on_hover_text(t!("At the playhead, or press Enter between two words"))
            .clicked()
        {
            out = one.map(|id| Do::Split(id, SplitAt::Frame(ed.head())));
        }
        let r = ui.add_enabled(sel.len() > 1 || next.is_some(), Button::new(t!("Join")));
        let hint = if sel.len() > 1 {
            t!("Makes one of the selected ones")
        } else {
            t!("With the next one. Or press Backspace at the start of a caption")
        };
        if r.on_hover_text(hint).clicked() {
            let mut ids = sel.clone();
            ids.extend(next.filter(|_| sel.len() == 1));
            let first = shown.iter().find(|c| ids.contains(&c.id)).unwrap().id;
            out = Some(Do::Join(ids, first, usize::MAX));
        }
        if ui.add_enabled(!sel.is_empty(), Button::new(t!("Delete"))).clicked() {
            out = Some(Do::Delete(sel.clone(), None));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(id) = one
                && sign(ui, icons::PLAY, "Hear it").on_hover_text(t!("Play this caption, then come back")).clicked()
            {
                ed.listen_to(id);
            }
            if sel.len() > 1 {
                ui.weak(tf!("{} selected", sel.len()));
            }
        });
    });
    out
}
