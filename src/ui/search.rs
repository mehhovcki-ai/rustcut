//! One field for everything: commands, all that can be added, the files and clips of the project, settings. Enter does it, the
//! same way its key, its card or a click on it would.
use crate::lang;
use crate::model::*;
use crate::ui::inspector::{Sel, sound};
use crate::ui::layouts::{self, LAYOUTS, Layout};
use crate::ui::library::{effects, emoji, freesound, looks, luts, materials, media, shapes, space, text, transitions, visuals};
use crate::ui::settings::{self, Section};
use crate::ui::widgets::{self, icons};
use crate::ui::workspace::Panel;
use crate::ui::{Action, Editor, keys, saved, theme};
use eframe::egui::{
    self, Align2, Color32, Key, Modifiers, Painter, Rect, Role, ScrollArea, Sense, TextEdit, TextureHandle, Ui, pos2, vec2,
};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

/// what one finds
#[derive(Clone)]
enum What {
    Panel(Panel),
    Run(Action),
    /// a clip, and where it begins
    Clip(Id, i64),
    /// a marker, and the clip it is on
    Marker(i64, Option<Id>),
    File(Id),
    Effect(&'static EffectKind),
    Look(String, Vec<VisualEffect>),
    Lut(String, PathBuf),
    Turn(&'static TransKind),
    Text(usize),
    Solid(&'static SolidPreset),
    Shape(&'static ShapePreset),
    Material(&'static MaterialPreset),
    Scene(&'static SpacePreset),
    Layout(&'static Layout),
    Visual(usize),
    Voice(&'static str),
    Sound(&'static str),
    Emoji(&'static Emoji),
    Setting(Section, String),
    /// what was typed, at freesound.org
    Freesound,
}

/// In this order when two are as good.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Group {
    Commands,
    Clips,
    Markers,
    Files,
    Effects,
    Looks,
    Transitions,
    Texts,
    Shapes,
    Materials,
    Space,
    Layouts,
    Visualisers,
    Voices,
    Sounds,
    Emoji,
    Settings,
    Elsewhere,
}

impl Group {
    fn name(self) -> &'static str {
        match self {
            Group::Files => "Files, onto the timeline",
            Group::Texts => "Text styles",
            Group::Space => "3D",
            Group::Voices => "Voices, for the selected clip",
            Group::Sounds => "Sound effects, for the selected clip",
            Group::Commands => "Commands",
            Group::Clips => "Clips on the timeline",
            Group::Markers => "Markers",
            Group::Effects => "Effects",
            Group::Looks => "Looks",
            Group::Transitions => "Transitions",
            Group::Shapes => "Shapes",
            Group::Materials => "Materials",
            Group::Layouts => "Layouts",
            Group::Visualisers => "Visualisers",
            Group::Emoji => "Emoji",
            Group::Settings => "Settings",
            Group::Elsewhere => "Not here? On the internet",
        }
    }
}

impl What {
    fn group(&self) -> Group {
        match self {
            What::Panel(_) | What::Run(_) => Group::Commands,
            What::Clip(..) => Group::Clips,
            What::Marker(..) => Group::Markers,
            What::File(_) => Group::Files,
            What::Effect(_) => Group::Effects,
            What::Look(..) | What::Lut(..) => Group::Looks,
            What::Turn(_) => Group::Transitions,
            What::Text(_) => Group::Texts,
            What::Shape(_) => Group::Shapes,
            What::Material(_) => Group::Materials,
            What::Scene(_) | What::Solid(_) => Group::Space,
            What::Layout(_) => Group::Layouts,
            What::Visual(_) => Group::Visualisers,
            What::Voice(_) => Group::Voices,
            What::Sound(_) => Group::Sounds,
            What::Emoji(_) => Group::Emoji,
            What::Setting(..) => Group::Settings,
            What::Freesound => Group::Elsewhere,
        }
    }
    /// what it is called in the list of those used last, None for what belongs to one project
    fn key(&self, name: &str) -> Option<String> {
        match self {
            What::Clip(..) | What::Marker(..) | What::File(_) | What::Freesound => None,
            What::Run(a) => Some(format!("Run {a:?}")),
            _ => Some(format!("{:?} {name}", self.group())),
        }
    }
}

/// one thing that can be found
struct Entry {
    what: What,
    /// in English when it belongs to rustcut, that is what it is remembered by
    name: String,
    /// the name as one sees it
    shown: String,
    /// at the right: its key, what kind it is, or where it lies
    hint: String,
    /// the name in small letters, and what it is in English when that is another word
    low: Vec<String>,
    /// what else it is found by, in small letters
    words: String,
}

impl Entry {
    /// something of rustcut, `words` are other words for it
    fn new(what: What, name: &str, words: &[&str], hint: &str) -> Entry {
        let words = words.iter().map(|w| lang::both(w)).collect::<Vec<_>>().join(" ");
        let shown = t!(name).to_string();
        let mut low = vec![lang::low(&shown), lang::low(name)];
        low.dedup();
        Entry { low, words, hint: t!(hint).into(), name: name.into(), shown, what }
    }
    /// something somebody gave a name to
    fn own(what: What, name: String, words: &str, hint: String) -> Entry {
        Entry { low: vec![lang::low(&name)], words: lang::low(words), hint, shown: name.clone(), name, what }
    }
}

/// and what else people call them, the others have a command
const PANELS: [(Panel, &str); 7] = [
    (Panel::Keyframes, "curves graph editor animation dope sheet"),
    (Panel::Mixer, "audio faders volume tracks"),
    (Panel::Library, "effects media browser project bin"),
    (Panel::Source, "viewer monitor clip"),
    (Panel::Player, "preview program monitor viewer"),
    (Panel::Details, "inspector effect controls properties"),
    (Panel::Timeline, "sequence tracks"),
];

fn panels() -> impl Iterator<Item = Entry> {
    PANELS.into_iter().map(|(p, words)| {
        let mut e = Entry::new(What::Panel(p), &(p.name().to_string() + " panel"), &[p.name(), words, "show open"], "");
        e.shown = tf!("{} panel", t!(p.name()));
        e.low.insert(0, lang::low(&e.shown));
        e
    })
}

/// what lies on the timeline, and its markers
fn timeline(p: &Project) -> Vec<Entry> {
    let mut out = vec![];
    let one_line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    for t in &p.tracks {
        for c in &t.clips {
            let extra = c.words().or(p.media_of(c).map(|m| m.name.as_str())).unwrap_or("");
            let hint = format!("{}, {}", crate::lang::given(&t.name), widgets::clock(p.fps.secs(c.start)));
            out.push(Entry::own(What::Clip(c.id, c.start), one_line(&p.shown(c)), &one_line(extra), hint));
        }
    }
    for (frame, mark, m) in p.marks() {
        let clip = match mark {
            Mark::Line(_) => None,
            Mark::Clip(id, _) => Some(id),
        };
        let name = if m.name.is_empty() { t!("Marker") } else { &m.name };
        let name = if m.note.is_empty() { name.to_string() } else { format!("{name}: {}", one_line(&m.note)) };
        out.push(Entry::own(What::Marker(frame, clip), name, &lang::both("marker"), widgets::clock(p.fps.secs(frame))));
    }
    out.sort_by_key(|e| match e.what {
        What::Clip(_, t) | What::Marker(t, _) => t,
        _ => 0,
    });
    out
}

/// what people from other programs call a setting
const SETTINGS: [(&str, &str); 10] = [
    ("Save at least every", "autosave auto-save"),
    ("Size of texts and buttons", "ui interface scale zoom font"),
    ("Accent colour", "theme color"),
    ("Preview quality", "playback resolution"),
    ("Smooth before sharp", "playback stutter lag slow adaptive quality"),
    ("Use the graphics card to read videos", "gpu hardware acceleration decoding"),
    ("Sound while moving the playhead", "audio scrubbing"),
    ("Use at most", "cache disk space"),
    ("Show rustcut in Discord", "rpc rich presence status activity"),
    ("Shortcuts", "keyboard keys hotkeys keymap"),
];

/// for the layouts with a small picture in a large one
const SMALL: [&str; 2] = ["picture in picture pip facecam", "layout"];

/// everything there is, `settings` as `settings::all` says it
fn everything(ed: &mut Editor, settings: Vec<(Section, String, String)>) -> Vec<Entry> {
    let mut out: Vec<Entry> = panels().collect();
    for &a in Action::ALL.iter().filter(|a| **a != Action::Search) {
        let key = keys::bound(&ed.settings.keys, a);
        out.push(Entry::new(What::Run(a), a.info().0, &[a.words(), &keys::typed_out(key)], &keys::pretty(key)));
    }
    out.extend(timeline(&ed.p));
    for m in &ed.p.media {
        let (kind, long) = (t!(media::kind(m)), if m.still { String::new() } else { format!(", {}", widgets::length(m.dur)) });
        out.push(Entry::own(What::File(m.id), m.shown().into(), &lang::both(media::kind(m)), format!("{kind}{long}")));
    }
    out.extend(EffectKind::all().map(|k| Entry::new(What::Effect(k), k.name, &[k.group, k.search, "effect"], k.group)));
    for l in Look::ALL {
        out.push(Entry::new(What::Look(l.key.into(), l.effects()), l.name, &[l.group, l.search, "look filter"], l.group));
    }
    for item in saved::all::<Vec<VisualEffect>>(&ed.ctx).iter() {
        let (key, effects) = looks::mine(item);
        out.push(Entry::own(What::Look(key, effects), item.name.clone(), &lang::both("yours saved look preset"), t!("Yours").into()));
    }
    for (name, path) in luts::all(ed) {
        out.push(Entry::own(What::Lut(name.clone(), path), name, &lang::both("lut look cube grade"), "LUT".into()));
    }
    out.extend(TransKind::all().map(|k| Entry::new(What::Turn(k), k.look.name, &[k.look.search, "transition"], k.look.group)));
    out.extend(text::styles().iter().enumerate().map(|(i, s)| Entry::new(What::Text(i), s.0, &[&s.1.text, "text title style"], "")));
    out.extend(SHAPE_PRESETS.iter().map(|s| Entry::new(What::Shape(s), s.name, &[s.search, "shape"], "")));
    for m in &MATERIAL_PRESETS {
        out.push(Entry::new(What::Material(m), m.name, &[m.kind().name, m.search, "material background"], m.kind().name));
    }
    out.extend(SPACE_PRESETS.iter().map(|s| Entry::new(What::Scene(s), s.name, &[s.search, "3d space"], "Scene")));
    out.extend(SOLID_PRESETS.iter().map(|s| Entry::new(What::Solid(s), s.name, &[s.search, "3d thick title text"], "Thick")));
    for l in &LAYOUTS {
        let small: &[&str] = if l.name.starts_with("Small") { &SMALL } else { &[t!("split screen"), "layout"] };
        out.push(Entry::new(What::Layout(l), l.name, &[&[l.hint], small].concat(), ""));
    }
    let visuals = visuals::styles();
    out.extend(
        visuals.iter().enumerate().map(|(i, v)| Entry::new(What::Visual(i), v.0, &["visualiser visualizer music sound spectrum"], "")),
    );
    out.extend(voices().map(|v| Entry::new(What::Voice(v), v, &["voice changer sound"], "")));
    for (group, names) in GROUPS {
        let hint = |n: &str| Fx::by_name(n).map_or("", |f| f.hint());
        out.extend(names.iter().map(|n| Entry::new(What::Sound(n), n, &[group, hint(n), "sound effect audio"], group)));
    }
    let all = crate::model::emoji().iter();
    out.extend(all.map(|e| {
        let mut found = Entry::new(What::Emoji(e), &capital(e.name), &[&e.found_by(), e.sign, "emoji"], e.group);
        found.shown = e.shown();
        found.low.insert(0, lang::low(&found.shown));
        found
    }));
    out.push(Entry::new(What::Freesound, "Search sounds at freesound.org", &[], ""));
    for (section, name, about) in settings {
        let words = SETTINGS.iter().find(|s| s.0 == name).map_or("", |s| s.1);
        out.push(Entry::new(What::Setting(section, name.clone()), &name, &[words, &about], ""));
    }
    out
}

fn split(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// How well this fits, 0 is best. None when a word is nowhere in it.
fn fit(e: &Entry, whole: &str) -> Option<u32> {
    let command = e.what.group() == Group::Commands;
    let word = |w: &str| {
        let (mut best, begins) = (None, |text: &str| split(text).any(|t| t.starts_with(w)));
        let mut say = |n: u32, yes: bool| best = best.or(yes.then_some(n));
        // what people call a command elsewhere is as good as its name
        say(2, command && split(&e.words).any(|t| t == w));
        say(3, e.low.iter().any(|l| begins(l)));
        say(4, split(&e.words).chain(e.words.split_whitespace()).any(|t| t == w));
        say(5, begins(&e.words));
        // a letter or two are in the middle of everything
        say(6, w.chars().count() > 2 && e.low.iter().any(|l| l.contains(w)));
        // signs, like those of emoji and of keys
        say(6, !w.chars().all(char::is_alphanumeric) && e.words.contains(w));
        best
    };
    let all = whole.split_whitespace().try_fold(0, |worst, w| Some(worst.max(word(w)?)))?;
    let n = match e.what {
        _ if e.low.iter().any(|l| l == whole) => 1,
        // the plain one of several: "blur" is the Gaussian one
        What::Effect(k) if k.key == whole => 1,
        _ if e.low.iter().any(|l| l.starts_with(whole)) => 2,
        _ if whole.contains(' ') && e.words.contains(whole) => 3,
        _ => all,
    };
    // who types a word that is a command wants that, rather than an effect that has the same name
    Some(n - command as u32)
}

/// How many letters are wrong, missing, too many or swapped until `typed` is how `word` begins.
fn wrong(typed: &[char], word: &str) -> usize {
    let word: Vec<char> = word.chars().take(typed.len() + 2).collect();
    let (mut before, mut last): (Vec<usize>, Vec<usize>) = (vec![], (0..=word.len()).collect());
    for i in 1..=typed.len() {
        let mut row = vec![i];
        for j in 1..=word.len() {
            let same = typed[i - 1] == word[j - 1];
            let mut n = (last[j - 1] + !same as usize).min(last[j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && typed[i - 1] == word[j - 2] && typed[i - 2] == word[j - 1] {
                n = n.min(before[j - 2] + 1);
            }
            row.push(n);
        }
        before = std::mem::replace(&mut last, row);
    }
    last.into_iter().min().unwrap_or(usize::MAX)
}

/// The same with typing mistakes, for when nothing fits as it is written.
fn nearly(e: &Entry, whole: &str) -> Option<u32> {
    whole.split_whitespace().try_fold(0, |sum, w| {
        let w: Vec<char> = w.chars().collect();
        let most = [0, 1, 2][(w.len() / 4).min(2)];
        let long = |t: &&str| t.chars().count() + most >= w.len();
        let close = |text: &str| split(text).filter(long).map(|t| wrong(&w, t)).min().filter(|n| *n <= most);
        let n = e.low.iter().filter_map(|l| close(l)).min().map(|n| 2 * n).or(close(&e.words).map(|n| 2 * n + 1))?;
        Some(sum + n as u32)
    })
}

/// a line of the list
#[derive(Clone, Copy, PartialEq, Debug)]
enum Line {
    Head(&'static str),
    Hit(usize),
    /// so many more in this group
    More(Group, usize),
}

/// as many of a group are shown until somebody wants to see the others
const FEW: usize = 5;

/// The lines for what was typed. `last` are the ones used last, `open` the groups that show everything.
fn find(all: &[Entry], typed: &str, last: &[String], open: &BTreeSet<Group>) -> Vec<Line> {
    let whole = lang::low(typed.trim());
    let mut out = vec![];
    // the later it was used the smaller, so the last one comes first
    let used = |e: &Entry| e.what.key(&e.name).and_then(|k| last.iter().position(|l| *l == k)).unwrap_or(last.len());
    // it is there whatever was typed, and always last
    let sounds = all.iter().position(|e| matches!(e.what, What::Freesound));
    if whole.is_empty() {
        let mut recent: Vec<(usize, usize)> = all.iter().enumerate().map(|(i, e)| (used(e), i)).filter(|r| r.0 < last.len()).collect();
        recent.sort();
        if !recent.is_empty() {
            out.push(Line::Head(t!("Used last")));
            out.extend(recent.into_iter().map(|r| Line::Hit(r.1)));
        }
        out.push(Line::Head(Group::Commands.name()));
        let commands = |panel: bool| {
            let mine = move |e: &Entry| e.what.group() == Group::Commands && matches!(e.what, What::Panel(_)) == panel;
            all.iter().enumerate().filter(move |(_, e)| mine(e)).map(|(i, _)| Line::Hit(i))
        };
        out.extend(commands(false).chain(commands(true)));
        return out;
    }
    let rate = |fit: fn(&Entry, &str) -> Option<u32>| -> Vec<(u32, usize, usize)> {
        let mut hits: Vec<_> =
            all.iter().enumerate().filter(|(i, _)| Some(*i) != sounds).filter_map(|(i, e)| Some((fit(e, &whole)?, used(e), i))).collect();
        // somebody who used it before means it again rather than something new that fits a little better
        hits.iter_mut().filter(|h| h.1 < last.len()).for_each(|h| h.0 = h.0.saturating_sub(1));
        hits.sort();
        hits
    };
    let mut hits = rate(fit);
    if hits.is_empty() {
        hits = rate(nearly);
        // the closest ones only, or a slip of the finger finds half of the emoji
        let best = hits.first().map_or(0, |h| h.0);
        hits.retain(|h| h.0 <= best + 1);
    }
    let mut groups: Vec<(u32, Group)> = vec![];
    for (n, _, i) in &hits {
        let g = all[*i].what.group();
        if !groups.iter().any(|o| o.1 == g) {
            groups.push((*n, g));
        }
    }
    groups.sort();
    for (_, g) in &groups {
        let mine: Vec<usize> = hits.iter().map(|h| h.2).filter(|i| all[*i].what.group() == *g).collect();
        // one more line that says "1 more" would be no shorter
        let few = if groups.len() == 1 || open.contains(g) || mine.len() == FEW + 1 { mine.len() } else { FEW };
        out.push(Line::Head(g.name()));
        out.extend(mine.iter().take(few).map(|i| Line::Hit(*i)));
        if mine.len() > few {
            out.push(Line::More(*g, mine.len() - few));
        }
    }
    if let Some(i) = sounds {
        out.extend([Line::Head(Group::Elsewhere.name()), Line::Hit(i)]);
    }
    out
}

#[derive(Default)]
pub struct Search {
    typed: String,
    /// made when it opens, and again when the project is another one
    all: Vec<Entry>,
    of: Option<Arc<Project>>,
    lines: Vec<Line>,
    open: BTreeSet<Group>,
    /// the line Enter is for
    at: usize,
    seen: bool,
}

/// how high a line is
const HIGH: f32 = 30.0;
const HEAD: f32 = 24.0;

impl Search {
    fn again(&mut self, last: &[String]) {
        self.lines = find(&self.all, &self.typed, last, &self.open);
    }
    /// to the next line somebody can choose, `by` lines on
    fn step(&mut self, by: i64) {
        let can: Vec<usize> = (0..self.lines.len()).filter(|i| !matches!(self.lines[*i], Line::Head(_))).collect();
        let now = can.iter().position(|i| *i >= self.at).unwrap_or(0) as i64;
        self.at = can.get((now + by).clamp(0, (can.len() as i64 - 1).max(0)) as usize).copied().unwrap_or(0);
    }
    /// to the first line of the next group or the one before
    fn jump(&mut self, on: bool) {
        let mut heads = (0..self.lines.len()).filter(|i| matches!(self.lines[*i], Line::Head(_)));
        let to = if on { heads.find(|i| *i > self.at) } else { heads.rfind(|i| *i + 1 < self.at) };
        self.at = to.map_or(self.at, |i| i + 1);
    }
    /// how high the lines before this one are
    fn top(&self, line: usize) -> f32 {
        self.lines[..line].iter().map(high).sum()
    }
}

fn high(l: &Line) -> f32 {
    if matches!(l, Line::Head(_)) { HEAD } else { HIGH }
}

/// the window, open while `ed.search` is there
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let Some(mut s) = ed.search.take() else { return };
    // the key that opened it closes it
    let own = keys::bound(&ed.settings.keys, Action::Search).to_string();
    let again = |e: &egui::Event, m| keys::typed(e, m).is_some_and(|(m, k)| !own.is_empty() && keys::write(m, k) == own);
    let mut close = s.seen && ctx.input(|i| i.events.iter().any(|e| again(e, i.modifiers)));
    let take = |m, key| ctx.input_mut(|i| i.count_and_consume_key(m, key)) as i64;
    let none = Modifiers::NONE;
    close |= take(none, Key::Escape) > 0;
    let enter = take(none, Key::Enter) > 0;
    let by = take(none, Key::ArrowDown) - take(none, Key::ArrowUp) + 8 * (take(none, Key::PageDown) - take(none, Key::PageUp));
    // the one with Shift first, or the other takes both
    let (back, on) = (take(Modifiers::SHIFT, Key::Tab) > 0, take(none, Key::Tab) > 0);
    let mut chosen = None;
    let wide = (ctx.content_rect().width() - 64.0).clamp(220.0, 600.0);
    let r = widgets::modal(ctx, "search", wide, |ui| {
        let new = !s.seen;
        if s.of.as_ref().is_none_or(|p| !Arc::ptr_eq(p, &ed.p)) {
            let settings = settings::all(ed, ui);
            s.all = everything(ed, settings);
            s.of = Some(ed.p.clone());
            s.again(&ed.settings.searched);
        }
        let hint = t!("Search commands, effects, clips, emoji, settings");
        let r = ui.add(
            TextEdit::singleline(&mut s.typed)
                .id(egui::Id::unique("search field"))
                .font(theme::strong(theme::TITLE))
                .hint_text(hint)
                .desired_width(f32::INFINITY)
                .margin(8.0),
        );
        if !r.has_focus() {
            r.request_focus();
        }
        if r.changed() || new {
            s.open.clear();
            s.again(&ed.settings.searched);
            s.at = 0;
            s.step(0);
        }
        if by != 0 {
            s.step(by);
        }
        if on || back {
            s.jump(on);
        }
        ui.add_space(6.0);
        let room = (ctx.content_rect().height() - 190.0).clamp(HIGH * 2.0, 440.0);
        let area = ui.allocate_exact_size(vec2(ui.available_width(), room), Sense::hover()).0;
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(area));
        let moved = r.changed() || new || by != 0 || on || back;
        chosen = list(ed, &mut inner, &mut s, moved);
        ui.add_space(6.0);
        ui.weak(t!("Up and Down to choose, Enter does it, Tab goes to the next group"));
        if enter {
            chosen = Some(s.at);
        }
        if chosen.is_some() || close {
            // or the next key would still go to a field that is not there any more
            r.surrender_focus();
        }
    });
    s.seen = true;
    match chosen.and_then(|i| s.lines.get(i).copied()) {
        Some(Line::Hit(i)) => {
            let e = &s.all[i];
            if matches!(e.what, What::Freesound) {
                return freesound::look_for(ed, &s.typed);
            }
            remember(ed, e);
            return run(ed, e);
        }
        Some(Line::More(g, _)) => {
            s.open.insert(g);
            // the cursor is on the first of the new ones then
            s.again(&ed.settings.searched);
        }
        _ => {}
    }
    if !close && !r.should_close() {
        ed.search = Some(s);
    }
}

/// The lines, only those on screen are drawn. Says which one was clicked.
fn list(ed: &mut Editor, ui: &mut Ui, s: &mut Search, moved: bool) -> Option<usize> {
    let (mut hit, mut left) = (None, 2);
    // a mouse that only lies there does not choose anything
    let mouse = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
    ScrollArea::vertical().auto_shrink(false).show_viewport(ui, |ui, view| {
        let wide = ui.available_width() - 10.0;
        ui.set_height(s.top(s.lines.len()));
        let from = ui.max_rect().min;
        if moved {
            // with the heading above it
            let first = s.at > 0 && matches!(s.lines[s.at - 1], Line::Head(_));
            let top = s.top(s.at) - if first { HEAD } else { 0.0 };
            ui.scroll_to_rect(Rect::from_min_max(from + vec2(0.0, top), from + vec2(wide, s.top(s.at) + HIGH)), None);
        }
        let mut y = 0.0;
        for n in 0..s.lines.len() {
            let line = s.lines[n];
            let rect = Rect::from_min_size(from + vec2(0.0, y), vec2(wide, high(&line)));
            y += rect.height();
            if y < view.top() || y - rect.height() > view.bottom() {
                continue;
            }
            let name = match line {
                Line::Head(name) => {
                    ui.painter().text(rect.left_bottom() + vec2(8.0, -5.0), Align2::LEFT_BOTTOM, t!(name), theme::SMALL, theme::DIM);
                    continue;
                }
                Line::Hit(i) => s.all[i].shown.clone(),
                Line::More(_, n) => tf!("{n} more"),
            };
            let r = ui.interact(rect, ui.scope_id().with(n), Sense::click());
            r.widget_info(|| egui::WidgetInfo::selected(Role::Button, true, n == s.at, &name));
            if r.hovered() && mouse {
                s.at = n;
            }
            if r.clicked() {
                hit = Some(n);
            }
            if n == s.at {
                ui.painter().rect_filled(rect, theme::ROUND, theme::ON);
            }
            let Line::Hit(i) = line else {
                ui.painter().text(rect.left_center() + vec2(64.0, 0.0), Align2::LEFT_CENTER, name, theme::BODY, theme::DIM);
                continue;
            };
            let pic = Rect::from_min_size(rect.min + vec2(8.0, 3.0), vec2(43.0, 24.0));
            picture(ed, ui, pic, &s.all[i].what, &mut left);
            let e = &s.all[i];
            let can = !matches!(e.what, What::Run(a) if !ed.can(a));
            let hint = widgets::elided(ui.painter(), wide * 0.4, &e.hint, theme::SMALL, theme::DIM);
            let start = rect.right() - 10.0 - hint.size().x;
            ui.painter().galley(pos2(start, rect.center().y - hint.size().y / 2.0), hint, theme::DIM);
            let at = rect.left_center() + vec2(64.0, 0.0);
            widgets::elide(ui.painter(), at, start - 10.0 - at.x, &e.shown, theme::BODY, if can { theme::TEXT } else { theme::DIM });
        }
    });
    hit
}

/// What it looks like, the same pictures as on its card. They are made one after the other.
fn picture(ed: &mut Editor, ui: &Ui, rect: Rect, what: &What, left: &mut u32) {
    let paint = &ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let icon = |sign: &str| icons::paint(paint, rect.center(), sign, icons::SIZE, theme::DIM, false);
    let show = |tex: Option<TextureHandle>| {
        let Some(t) = tex else {
            paint.rect_filled(rect, theme::ROUND, theme::BACK);
            return;
        };
        let k = (rect.size() / t.resolution_vec2()).min_elem();
        let uv = Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0));
        paint.image(t.id(), Rect::from_center_size(rect.center(), t.resolution_vec2() * k), uv, Color32::WHITE);
    };
    match what {
        What::Panel(_) => icon(icons::LAYOUT),
        What::Run(_) => icon(icons::CARET_RIGHT),
        What::Setting(..) => icon(icons::GEAR_SIX),
        What::Marker(..) => icon(icons::FLAG_PENNANT),
        What::Sound(_) => icon(icons::EQUALIZER),
        What::Voice(v) => icon(sound::sign(v)),
        What::Lut(..) => icon(icons::PALETTE),
        What::Freesound => icon(icons::MAGNIFYING_GLASS),
        What::Clip(id, _) => {
            let p = ed.p.clone();
            let Some(c) = p.clip(*id) else { return };
            match ed.strip(c) {
                Some(s) if s.aspect > 0.0 => still(paint, rect, s, c.moment(c.len as f64 / 3.0, p.fps)),
                _ if matches!(c.kind, Kind::Text(_)) => icon(icons::TEXT_T),
                _ if p.sounds(c) => icon(icons::WAVEFORM),
                _ => icon(icons::FILM_STRIP),
            }
        }
        What::File(id) => {
            let p = ed.p.clone();
            p.media(*id).into_iter().for_each(|m| media::picture(ed, paint, rect, m, None));
        }
        What::Effect(k) => {
            effects::film(ed);
            let what = effects::example(k).unwrap_or_else(|| vec![VisualEffect::new(1, k)]);
            show(effects::still(ed, ui, k.key, &what, left));
        }
        What::Look(key, all) => {
            effects::film(ed);
            show(effects::still(ed, ui, &format!("look {key}"), all, left));
        }
        What::Turn(k) => show(transitions::small(ed, ui, k, left)),
        What::Text(i) => {
            paint.rect_filled(rect, theme::ROUND, theme::LINE);
            let tex = text::pictures(ed, ui).get(i).cloned();
            show(tex);
        }
        What::Shape(s) => {
            paint.rect_filled(rect, theme::ROUND, theme::LINE);
            show(Some(shapes::picture(ed, ui, s, false)));
        }
        What::Material(m) => show(materials::still(ed, ui, m, left)),
        What::Scene(s) => show(space::scene_picture(ed, ui, s, left)),
        What::Solid(s) => show(space::solid_picture(ed, ui, s, left)),
        What::Layout(l) => layouts::sketch(paint, rect.shrink2(vec2(2.0, 0.0)), l, &ed.layouts.looks, 16.0 / 9.0),
        What::Visual(i) => {
            paint.rect_filled(rect, theme::ROUND, theme::BACK);
            visuals::styles().get(*i).into_iter().for_each(|v| visuals::draw(paint, rect, &v.1, 0.0));
        }
        What::Emoji(e) => show(emoji::picture(ed, ui, e.sign, left)),
    }
}

fn still(paint: &Painter, rect: Rect, s: &crate::ui::thumbs::Strip, secs: f64) {
    let k = (rect.width() / s.aspect).min(rect.height());
    paint.image(s.tex.id(), Rect::from_center_size(rect.center(), vec2(k * s.aspect, k)), s.uv(secs), Color32::WHITE);
}

/// what was used last is first the next time
fn remember(ed: &mut Editor, e: &Entry) {
    const KEPT: usize = 8;
    let Some(key) = e.what.key(&e.name) else { return };
    let last = &mut ed.settings.searched;
    last.retain(|l| *l != key);
    last.insert(0, key);
    last.truncate(KEPT);
    if let Err(e) = ed.settings.save() {
        ed.complain(e);
    }
}

fn run(ed: &mut Editor, e: &Entry) {
    match &e.what {
        What::Panel(p) => ed.show_panel = Some(*p),
        What::Run(a) => {
            let (can, said) = (ed.can(*a), ed.toasts.len());
            ed.act(*a);
            if !can && ed.toasts.len() == said {
                let missing = match a {
                    Action::Paste | Action::PasteSettings => t!("Copy something first"),
                    Action::LeaveTimeline => t!("This is the outermost timeline"),
                    _ => t!("Select a clip for it first"),
                };
                ed.say(format!("{}: {}", e.shown, t!(missing).to_lowercase()));
            }
        }
        What::Clip(id, at) => go(ed, *at, Some(*id)),
        What::Marker(at, clip) => go(ed, *at, *clip),
        What::File(id) if ed.p.media(*id).is_some_and(|m| m.is_line()) => ed.open_line(*id),
        What::File(id) => media::add(ed, *id),
        What::Effect(k) => effects::put(ed, k),
        What::Look(_, all) => {
            let ids = looks::clips(ed);
            looks::wear(ed, ids, all)
        }
        What::Lut(name, path) => {
            let ids = looks::clips(ed);
            luts::wear(ed, ids, name.clone(), path.clone())
        }
        What::Turn(k) => transitions::add_one(ed, k),
        What::Text(i) => text::put(ed, &text::styles()[*i]),
        What::Solid(s) => space::thicken(ed, s),
        What::Shape(s) => shapes::put(ed, s.clip(ed.p.fps)),
        What::Material(m) => materials::put(ed, m),
        What::Scene(s) => space::put(ed, s),
        What::Layout(l) => layouts::choose(ed, l),
        What::Visual(i) => visuals::put(ed, &visuals::styles()[*i].1, visuals::styles()[*i].2),
        What::Voice(v) => {
            if let Some(sel) = heard(ed) {
                sound::wear_voice(ed, &sel, Some(v));
            }
        }
        What::Sound(name) => {
            if let (Some(sel), Some(fx)) = (heard(ed), Fx::by_name(name)) {
                sel.change(ed, |c| _ = c.add_sound_effect(Effect::new(fx.clone())));
            }
        }
        What::Emoji(e) => emoji::add(ed, e),
        What::Setting(section, name) => settings::go(ed, *section, name),
        What::Freesound => {} // `show` has the words for it
    }
}

/// The playhead goes there. A clip on a locked track is shown, but not selected.
fn go(ed: &mut Editor, at: i64, clip: Option<Id>) {
    ed.play(0.0);
    ed.sel = clip.into_iter().filter(|id| ed.p.find(*id).is_some_and(|(t, _)| !ed.p.tracks[t].lock)).collect();
    ed.seek(at);
}

/// The selected clips with sound, or those at the playhead. They are selected then, and the details show what was done.
fn heard(ed: &mut Editor) -> Option<Sel> {
    let ids = if ed.sel.is_empty() { ed.under_head(ed.head()).into_iter().collect() } else { ed.selected() };
    let sel = Sel::new(&ed.p, &ids, sound::fits);
    if sel.ids.is_empty() {
        ed.say("This is for a clip with sound. Select one, or move the playhead over it.");
        return None;
    }
    (ed.sel, ed.open_tab) = (sel.ids.clone(), Some("Sound"));
    Some(sel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Gpu, Renderer};
    use eframe::egui::{Context, Event, RawInput};

    fn editor(p: Project) -> Editor {
        let ctx = Context::default();
        theme::apply(&ctx);
        let mut ed = Editor::new(ctx, Renderer::new(Gpu::headless().unwrap()));
        ed.settings = Default::default();
        ed.replace_project(p, None);
        ed
    }
    fn all_of(ed: &mut Editor) -> Vec<Entry> {
        let (ctx, mut all) = (ed.ctx.clone(), vec![]);
        ctx.run_ui(RawInput::default(), |ui| all = settings::all(ed, ui)).textures_delta.clear();
        everything(ed, all)
    }
    fn film() -> Project {
        let mut p = Project { magnetic: false, ..Default::default() };
        p.media.push(Media { id: 1, name: "Evening walk.mp4".into(), dur: 60.0, video: true, audio: true, ..Default::default() });
        p.media.push(Media { id: 2, name: "Drums.wav".into(), dur: 60.0, audio: true, ..Default::default() });
        let mut walk = Clip::new(3, Kind::Media(1), 0, 300);
        walk.marks.push(Marker { t: 40, name: "Dog".into(), ..Default::default() });
        let mut title = Clip::new(4, Kind::Text(TextStyle { text: "Zażółć\ngęślą".into(), ..Default::default() }), 300, 90);
        title.name = "Opening".into();
        p.tracks[0].clips = vec![walk, title];
        p.markers.push(Marker { t: 200, name: "Chorus".into(), note: "louder here".into(), ..Default::default() });
        p.next_id = 10;
        p
    }
    fn names(all: &[Entry], typed: &str) -> Vec<String> {
        let hit = |l| {
            if let Line::Hit(i) = l
                && !matches!(all[i].what, What::Freesound)
            {
                Some(format!("{:?}: {}", all[i].what.group(), all[i].name))
            } else {
                None
            }
        };
        find(all, typed, &[], &Default::default()).into_iter().filter_map(hit).collect()
    }

    #[test]
    fn words_find_what_people_mean() {
        let mut ed = editor(film());
        let all = all_of(&mut ed);
        let mut bad = vec![];
        for (typed, first) in [
            // what other editors call it
            ("blade", "Commands: Blade: click to cut"),
            ("razor", "Commands: Blade: click to cut"),
            ("crop", "Commands: Crop in the player"),
            ("lut", "Effects: LUT"),
            ("keyframe", "Commands: Keyframes panel"),
            ("keyframes", "Commands: Keyframes panel"),
            ("picture in picture", "Layouts: Small picture"),
            ("pip", "Layouts: Small picture"),
            ("nest", "Commands: Make a compound clip"),
            ("precompose", "Commands: Make a compound clip"),
            ("render", "Commands: Export"),
            ("subtitles", "Commands: Import captions"),
            ("voiceover", "Commands: Record your voice"),
            ("time remapping", "Commands: Speed curve on the clip"),
            ("vectorscope", "Commands: Scopes: measure the colours"),
            ("preferences", "Commands: Settings"),
            ("chroma key", "Effects: Green screen"),
            ("stabilize", "Effects: Shake reduction"),
            // names, parts of them, and a key
            ("split", "Commands: Split at playhead"),
            ("SPLIT at", "Commands: Split at playhead"),
            (if cfg!(target_os = "macos") { "cmd+b" } else { "ctrl+b" }, "Commands: Split at playhead"),
            ("gaussian", "Effects: Gaussian blur"),
            ("blur", "Effects: Gaussian blur"),
            ("noir", "Looks: Noir"),
            ("whip", "Transitions: Whip pan"),
            ("arrow", "Shapes: Arrow"),
            ("effect on timeline", "Commands: Add adjustment layer"),
            ("adjustment", "Commands: Add adjustment layer"),
            ("fire", "Emoji: Fire"),
            ("🔥", "Emoji: Fire"),
            ("lower third", "Texts: Lower third"),
            ("helium", "Voices: Helium"),
            ("reverb", "Sounds: Reverb"),
            ("autosave", "Settings: Save at least every"),
            ("one click", "Settings: One click adds from the library"),
            ("size of texts", "Settings: Size of texts and buttons"),
            // the project
            ("evening", "Clips: Evening walk.mp4"),
            ("opening", "Clips: Opening"),
            ("zażółć gęślą", "Clips: Opening"),
            ("dog", "Markers: Dog"),
            ("louder", "Markers: Chorus: louder here"),
            ("drums", "Files: Drums.wav"),
            // slips of the finger, only when nothing is written like that
            ("trasnition", "Transitions: Dissolve"),
            ("gausian", "Effects: Gaussian blur"),
            ("vingette", "Effects: Vignette"),
        ] {
            let found = names(&all, typed);
            if found.first().map(|s| s.as_str()) != Some(first) {
                bad.push(format!("{typed}: {:?} instead of {first}", &found[..found.len().min(4)]));
            }
        }
        assert!(bad.is_empty(), "\n{}", bad.join("\n"));
        assert_eq!(names(&all, "qwxzy"), [""; 0]);
    }

    #[test]
    fn every_command_and_setting_is_there() {
        let mut ed = editor(film());
        let all = all_of(&mut ed);
        for a in Action::ALL.iter().filter(|a| **a != Action::Search) {
            let hits = find(&all, a.info().0, &[], &Default::default());
            let first = hits.iter().find_map(|l| if let Line::Hit(i) = l { Some(&all[*i].what) } else { None });
            assert!(matches!(first, Some(What::Run(b)) if b == a), "{a:?}");
        }
        let settings: Vec<&str> = all.iter().filter(|e| matches!(e.what, What::Setting(..))).map(|e| e.name.as_str()).collect();
        assert!(SETTINGS.iter().all(|s| settings.contains(&s.0)), "{settings:?}");
        for name in ["One click adds from the library", "Accent colour", "Proxies", "Use at most", "Shortcuts"] {
            assert!(settings.contains(&name), "{settings:?}");
        }
        // what it is remembered by is there once
        let mut seen = BTreeSet::new();
        for k in all.iter().filter_map(|e| e.what.key(&e.name)) {
            assert!(seen.insert(k.clone()), "{k}");
        }
    }

    #[test]
    fn groups_show_a_few_and_what_was_used_last_comes_first() {
        let mut ed = editor(film());
        let all = all_of(&mut ed);
        let find = |typed: &str, last: &[&str], open: &[Group]| {
            let last: Vec<String> = last.iter().map(|s| s.to_string()).collect();
            super::find(&all, typed, &last, &open.iter().copied().collect())
        };
        let name = |l: Line| if let Line::Hit(i) = l { all[i].name.as_str() } else { "" };
        // nothing typed
        let lines = find("", &["Emoji Fire", "Run Split", "Look Gone"], &[]);
        assert_eq!((lines[0], name(lines[1]), name(lines[2])), (Line::Head("Used last"), "Fire", "Split at playhead"));
        assert_eq!(lines[3], Line::Head("Commands"));
        assert!(lines.len() > Action::ALL.len());
        assert_eq!(find("", &[], &[])[0], Line::Head("Commands"));
        // of those that are as good the last one is first
        let hearts = |last: &[&str]| {
            let lines = find("heart", last, &[]);
            let at = lines.iter().position(|l| *l == Line::Head("Emoji")).unwrap();
            name(lines[at + 1]).to_string()
        };
        assert_ne!(hearts(&[]), "Blue heart");
        assert_eq!(hearts(&["Emoji Blue heart"]), "Blue heart");
        // a long group is short until somebody wants all of it
        let few = find("heart", &[], &[]);
        let more = few.iter().find_map(|l| if let Line::More(Group::Emoji, n) = l { Some(*n) } else { None }).unwrap();
        assert_eq!(find("heart", &[], &[Group::Emoji]).len(), few.len() + more - 1);
    }

    #[test]
    fn it_is_quick_with_everything_in_it() {
        let mut p = film();
        for i in 0..500 {
            p.tracks[1]
                .clips
                .push(Clip { name: format!("Take {i} of the evening"), ..Clip::new(1000 + i, Kind::Media(2), i as i64 * 20, 20) });
        }
        p.next_id = 5000;
        let mut ed = editor(p);
        let start = std::time::Instant::now();
        let all = all_of(&mut ed);
        let made = start.elapsed();
        assert!(all.len() > 2600, "{}", all.len());
        let mut worst = std::time::Duration::ZERO;
        for typed in ["e", "ev", "evening take 4", "heart", "gausian", "qwertyuiop", ""] {
            let start = std::time::Instant::now();
            find(&all, typed, &[], &Default::default());
            worst = worst.max(start.elapsed());
            println!("{typed}: {:?}", start.elapsed());
        }
        println!("{} things: {made:?} to open, at most {worst:?} for a letter", all.len());
        // without optimisation on a busy machine, a person sees nothing below 0.1 s in the real one
        assert!(made.as_secs_f64() < 3.0 && worst.as_secs_f64() < 2.0);
    }

    /// what the window does with these keys, one list for each frame
    fn press(ed: &mut Editor, frames: Vec<Vec<Event>>) {
        let ctx = ed.ctx.clone();
        for events in frames {
            let screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1100.0, 650.0)));
            ctx.run_ui(RawInput { events, screen_rect, ..Default::default() }, |_| show(ed, &ctx)).textures_delta.clear();
        }
    }
    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    #[test]
    fn enter_does_it_and_one_undo_takes_it_back() {
        let mut ed = editor(film());
        let before = ed.p.clone();
        let go = |ed: &mut Editor, typed: &str, keys: &[Key]| {
            ed.act(Action::Search);
            let keys = keys.iter().map(|k| vec![key(*k, Modifiers::NONE)]);
            press(
                ed,
                [vec![], vec![Event::Text(typed.into())]].into_iter().chain(keys).chain([vec![key(Key::Enter, Modifiers::NONE)]]).collect(),
            );
            assert!(ed.search.is_none(), "{typed}");
            ed.settle();
        };
        ed.sel = [3].into();
        go(&mut ed, "gaussian blur", &[]);
        assert_eq!(ed.p.clip(3).unwrap().effects[0].kind, "blur");
        ed.undo();
        assert_eq!(*ed.p, *before);
        go(&mut ed, "opening", &[]);
        assert_eq!((ed.head(), ed.sel.clone()), (300, [4].into()));
        go(&mut ed, "chorus louder", &[]);
        assert_eq!(ed.head(), 200);
        go(&mut ed, "split at", &[]);
        assert_eq!(ed.p.tracks[0].clips.len(), 3);
        ed.undo();
        go(&mut ed, "helium", &[]);
        assert!(ed.p.clip(3).unwrap().worn_voice().is_some());
        ed.undo();
        assert_eq!(*ed.p, *before);
        // the second line, and one that opens the rest of its group
        let texts = |p: &Project| p.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| c.words()).map(String::from).collect::<Vec<_>>();
        go(&mut ed, "red heart", &[Key::ArrowDown, Key::ArrowUp]);
        assert!(texts(&ed.p).contains(&"❤️".to_string()), "{:?}", texts(&ed.p));
        assert_eq!(ed.settings.searched[0], "Emoji Red heart");
        go(&mut ed, "proxies", &[]);
        assert!(ed.show_settings);
    }

    #[test]
    fn it_opens_and_closes_with_its_key_in_every_set() {
        for (name, keys) in settings::sets() {
            assert_eq!(keys::bound(&keys, Action::Search), "Ctrl+P", "{name}");
        }
        let mut ed = editor(film());
        let before = ed.p.clone();
        for out in [vec![key(Key::Escape, Modifiers::NONE)], vec![key(Key::P, Modifiers::COMMAND | Modifiers::CTRL)]] {
            ed.act(Action::Search);
            // the key that opened it is still there in this frame
            press(&mut ed, vec![vec![key(Key::P, Modifiers::COMMAND)], vec![Event::Text("spl".into())]]);
            assert_eq!(ed.search.as_ref().unwrap().typed, "spl");
            press(&mut ed, vec![out]);
            assert!(ed.search.is_none() && *ed.p == *before && ed.ctx.memory(|m| m.focused()).is_none());
        }
    }
}
