//! What moves a value besides its keys: chosen with a right click on it, and set in a few lines below it.
use super::Sel;
use super::row::{GAP, Num, Row, each, inside, line, plain, take};
use crate::model::*;
use crate::ui::widgets::{choice, dropdown, elide, fold, icon_at, icons};
use crate::ui::{Action, Editor, theme};
use eframe::egui::{self, Rect, RichText, SetOpenCommand, TextEdit, Ui, UiBuilder};

/// a right click on the place of a value opens the menu for it
pub fn right_click(ed: &mut Editor, ui: &mut Ui, sel: &Sel, rect: Rect, s: Slot) {
    if s.address().is_none() {
        return;
    }
    let hit = ui.rect_contains_pointer(rect) && ui.input(|i| i.pointer.secondary_clicked());
    let r = ui.interact(rect, ui.scope_id().with(("drive", s)), egui::Sense::hover());
    let popup = egui::Popup::menu(&r).at_pointer_fixed().open_memory(hit.then_some(SetOpenCommand::Bool(true)));
    popup.show(|ui| choices(ed, ui, sel, s));
}

pub fn choices(ed: &mut Editor, ui: &mut Ui, sel: &Sel, s: Slot) {
    let Some(first) = sel.clips().next().cloned() else { return };
    ui.set_min_width(200.0);
    ui.weak(s.name());
    let mut pick = None;
    let mut item = |ui: &mut Ui, on: bool, name: &str, hint: &str, by: Source| {
        if ui.add_enabled(on, egui::Button::new(name)).on_hover_text(hint).clicked() {
            pick = Some(by);
        }
    };
    let sound = Source::Sound { hear: Hear::Mix, tones: Tones::Low, smooth: 0.15 };
    if !s.heard() {
        item(ui, true, t!("Follow the music"), t!("More when it is loud, first of all the bass"), sound);
    }
    item(ui, true, t!("Follow the beat"), t!("A push on every beat"), Source::Beat { hear: Hear::Mix, every: 1, fall: 0.4 });
    let other = others(&ed.p, sel, s).into_iter().next();
    let by = other.map(|(of, v)| Source::Value(of, v)).unwrap_or(Source::Formula("value".into()));
    item(ui, matches!(by, Source::Value(..)), t!("Follow another value"), t!("Of this clip or of another one"), by);
    item(ui, true, t!("Formula"), t!("Like value + wiggle(3, 20)"), Source::Formula("value".into()));
    if first.drive(s).is_some() {
        ui.separator();
        if ui.button(t!("Let nothing move it")).clicked() {
            each(ed, sel, s, |c, s, _| c.set_drive(s, None));
        }
    }
    let Some(by) = pick else { return };
    let beat = matches!(by, Source::Beat { .. });
    let link = matches!(by, Source::Value(..));
    let factor = if link { 1.0 } else { amount(&first, s, inside(&first, ed.head())) };
    each(ed, sel, s, |c, s, _| {
        c.set_drive(s, s.address().map(|what| Drive { what, by: by.clone(), factor, offset: 0.0, replace: false }));
    });
    if beat && ed.p.beat_around(Hear::Mix, 1, ed.p.duration() as f64).is_none() {
        ed.act(Action::FindBeats);
    }
}

/// so much that one sees it, and in the direction where there is room
fn amount(c: &Clip, s: Slot, t: i64) -> f32 {
    let i = s.info();
    let by = match s {
        Slot::Clip(Param::X | Param::Y) => 5.0,
        Slot::Clip(Param::Scale | Param::Width | Param::Height) => 20.0,
        Slot::Clip(Param::Rotation) => 10.0,
        _ => ((i.max - i.min) * i.show * 0.3).clamp(0.01, 200.0),
    };
    let full = c.get(s, t as f64) >= i.max - (i.max - i.min) * 0.05;
    if full { -by } else { by }
}

/// clips and values that can be followed: the first value of another kind, for a start
fn others(p: &Project, sel: &Sel, s: Slot) -> Vec<(Id, Address)> {
    let Some(first) = sel.clips().next() else { return vec![] };
    let near = |c: &Clip| c.start < first.end() && first.start < c.end();
    let mut out = vec![];
    let all = p.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.clips);
    let (mut same, rest): (Vec<&Clip>, Vec<&Clip>) = all.filter(|c| !sel.ids.contains(&c.id)).partition(|c| near(c));
    same.extend(rest);
    for c in same {
        if !out.iter().any(|x: &(Id, Address)| x.0 == c.family()) {
            out.extend(c.like(first, s).or(Some(Slot::Clip(Param::X))).and_then(|s| s.address()).map(|a| (c.family(), a)));
        }
    }
    let own = if s == Slot::Clip(Param::X) { Param::Y } else { Param::X };
    out.push((first.family(), Address::Clip(own)));
    out
}

/// what can be followed on a clip, a point as x and y
fn values(c: &Clip) -> Vec<Slot> {
    let text = matches!(c.kind, Kind::Text(_)).then_some(Param::TextSize);
    let own = Param::PICTURE.into_iter().chain(Param::SPACE).chain(text).map(Slot::Clip);
    own.chain(c.picture_slots()).filter(|s| s.address().is_some()).collect()
}

/// The settings of everything that moves one of these values, below their row.
pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel, slots: &[Slot]) {
    for &s in slots {
        let Some(first) = sel.clips().next().cloned() else { return };
        if let Some(d) = first.drive(s) {
            ui.push_id(("drive", s), |ui| one(ed, ui, sel, s, &first, d));
            ui.add_space(6.0);
        }
    }
}

fn one(ed: &mut Editor, ui: &mut Ui, sel: &Sel, s: Slot, c: &Clip, old: &Drive) {
    let mut d = old.clone();
    let p = ed.p.clone();
    let t = inside(c, ed.head()) as f64;
    let bank = ed.bank.clone();
    let now = p.driven(c, old, t, &|what, t| bank.ask(&p, what, t + 0.5, false).ok());

    // what it is, what comes out right now, and a way out
    let mut head = line(ui, theme::ROW);
    let cross = head.with_min_x(head.right() - 24.0);
    head.max.x = cross.left() - GAP;
    ui.painter().rect_filled(head.with_max_x(cross.right()), theme::ROUND, theme::RAISED);
    let (sign, what) = match &d.by {
        Source::Sound { .. } => (icons::WAVEFORM, t!("follows the music")),
        Source::Beat { .. } => (icons::WAVEFORM, t!("follows the beat")),
        Source::Value(..) => (icons::LINK_SIMPLE_HORIZONTAL, "follows"),
        Source::Formula(_) => (icons::MAGIC_WAND, t!("follows a formula")),
        Source::Marks { .. } => (icons::FLAG_PENNANT, t!("follows markers")),
    };
    icons::paint(ui.painter(), head.left_center() + egui::vec2(12.0, 0.0), sign, 14.0, theme::KEY, false);
    let shown = now.as_ref().map_or(String::new(), |v| tf!("{:.1}{}", v, t!(s.info().unit)));
    let value = ui.painter().text(head.right_center() - egui::vec2(4.0, 0.0), egui::Align2::RIGHT_CENTER, shown, theme::SMALL, theme::DIM);
    let from = head.left_center() + egui::vec2(24.0, 0.0);
    elide(ui.painter(), from, value.left() - from.x - 6.0, &format!("{} {what}", s.name()), theme::BODY, theme::TEXT);
    if icon_at(ui, cross, ui.scope_id().with("gone"), icons::X, None, "Let nothing move it")
        .on_hover_text(t!("Let nothing move it"))
        .clicked()
    {
        each(ed, sel, s, |c, s, _| c.set_drive(s, None));
        return;
    }

    let i = s.info();
    let wide = ((i.max - i.min) * i.show).min(400.0) as f64;
    let wide = if matches!(s, Slot::Clip(Param::X | Param::Y | Param::Scale | Param::Width | Param::Height)) { 100.0 } else { wide };
    let number = |slide: (f64, f64), unit| Num { min: -1e5, max: 1e5, slide, log: false, step: wide / 400.0, decimals: 2, unit };
    let secs = |ui: &mut Ui, name: &str, v: &mut f32| {
        let n = Num { min: 0.02, max: 2.0, slide: (0.02, 2.0), log: true, step: 0.01, decimals: 2, unit: " s" };
        plain(ui, name, (*v as f64, false), &n, 0.15).into_iter().for_each(|x| *v = x as f32);
    };
    let much = |ui: &mut Ui, v: &mut f32| {
        plain(ui, "Amount", (*v as f64, false), &number((-wide, wide), i.unit), 0.0).into_iter().for_each(|x| *v = x as f32);
    };
    if matches!(d.by, Source::Beat { .. } | Source::Marks { .. }) {
        pushes(ui, &p, &mut d.by);
    }
    match &mut d.by {
        Source::Marks { fall, .. } => {
            much(ui, &mut d.factor);
            secs(ui, t!("Falls in"), fall);
            fold(ui, "More", "drive", |ui| add(ui, &mut d.replace));
        }
        Source::Sound { hear, tones, smooth } => {
            const ALL: [(&str, &str, Tones); 4] = [
                ("All", "How loud it is", Tones::All),
                ("Bass", "Kick and bass, below 160 Hz", Tones::Low),
                ("Voice", "Voices and most instruments", Tones::Mid),
                ("Treble", "Cymbals and hiss", Tones::High),
            ];
            let rect = line(ui, theme::ROW);
            if let Some(i) = choice(ui, rect, &ALL.map(|(name, hint, t)| (name, hint, t == *tones))) {
                *tones = ALL[i].2;
            }
            much(ui, &mut d.factor);
            fold(ui, "More", "drive", |ui| {
                listen(ui, &p, hear);
                secs(ui, t!("Falls in"), smooth);
                add(ui, &mut d.replace);
            });
        }
        Source::Beat { hear, every, fall } => {
            let rect = line(ui, theme::ROW);
            let all = [(1, t!("Every beat")), (2, t!("Every 2nd")), (4, t!("Every 4th")), (8, t!("Every 8th"))];
            if let Some(i) = choice(ui, rect, &all.map(|(n, name)| (name, "", n == *every))) {
                *every = all[i].0;
            }
            much(ui, &mut d.factor);
            if p.beat_around(*hear, 1, p.duration() as f64).is_none() {
                ui.horizontal(|ui| {
                    ui.weak(t!("No beats are known yet"));
                    if ui.button(t!("Find them")).clicked() {
                        ed.act(Action::FindBeats);
                    }
                });
            }
            fold(ui, "More", "drive", |ui| {
                listen(ui, &p, hear);
                secs(ui, t!("Falls in"), fall);
                add(ui, &mut d.replace);
            });
        }
        Source::Value(of, what) => {
            link(ui, &p, sel, s, ed.head(), of, what);
            plain(ui, "Times", (d.factor as f64, false), &Num { step: 0.01, ..number((-5.0, 5.0), "") }, 1.0)
                .into_iter()
                .for_each(|x| d.factor = x as f32);
            plain(ui, "Plus", (d.offset as f64, false), &number((-wide, wide), i.unit), 0.0).into_iter().for_each(|x| d.offset = x as f32);
            add(ui, &mut d.replace);
        }
        Source::Formula(text) => {
            let edit = TextEdit::multiline(text).desired_rows(2).desired_width(ui.available_width()).char_limit(LONGEST);
            ui.add(edit.font(theme::BODY).hint_text(t!("value + wiggle(3, 20)")));
            if let Err(e) = &now {
                ui.add(egui::Label::new(RichText::new(tf!("{e}. Until then its own value counts")).color(theme::BAD)).wrap());
            }
            fold(ui, "What it can use", "formula", |ui| help(ui, text));
        }
    }
    if d != *old {
        each(ed, sel, s, |c, s, _| c.set_drive(s, Some(d.clone())));
    }
}

/// the beat, or the markers that a search has put there, when there are any
fn pushes(ui: &mut Ui, p: &Project, by: &mut Source) {
    let all = p.found_marks();
    let now = if let Source::Marks { name, .. } = by { Some(name.clone()) } else { None };
    if all.is_empty() && now.is_none() {
        return;
    }
    let area = Row::new(ui, "On").wide();
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area).id_salt("pushes"));
    dropdown("pushes", area.width() - 8.0, now.clone().unwrap_or(t!("Every beat").into())).height(300.0).show_ui(&mut ui, |ui| {
        if ui.selectable_label(now.is_none(), t!("Every beat")).clicked() && now.is_some() {
            *by = Source::Beat { hear: Hear::Mix, every: 1, fall: 0.4 };
        }
        for (name, ..) in all {
            if ui.selectable_label(now.as_ref() == Some(&name), &name).clicked() {
                *by = Source::Marks { name, fall: 0.4 };
            }
        }
    });
}

/// which sound
pub fn listen(ui: &mut Ui, p: &Project, hear: &mut Hear) {
    let song = |t: &Track| t.clips.iter().any(|c| p.media_of(c).is_some_and(|m| m.audio));
    let name: String = match *hear {
        Hear::Mix => t!("Everything").into(),
        Hear::Track(id) => p.tracks.iter().find(|t| t.id == id).map_or("?".into(), |t| crate::lang::given(&t.name).into()),
        Hear::Clip(id) => p.clip(id).map_or("?".into(), |c| p.shown(c).into()),
    };
    let row = Row::new(ui, "Listens to");
    let area = row.wide();
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area).id_salt("listen"));
    dropdown("sound", area.width() - 8.0, name).height(300.0).show_ui(&mut ui, |ui| {
        ui.selectable_value(hear, Hear::Mix, t!("Everything"));
        for t in p.tracks.iter().filter(|t| t.id != 0 && song(t)) {
            ui.selectable_value(hear, Hear::Track(t.id), crate::lang::given(&t.name));
        }
        ui.separator();
        for c in p.tracks.iter().flat_map(|t| &t.clips).filter(|c| p.sounds(c)).take(100) {
            ui.selectable_value(hear, Hear::Clip(c.id), p.shown(c));
        }
    });
}

fn add(ui: &mut Ui, replace: &mut bool) {
    let mut rect = line(ui, theme::ROW);
    take(&mut rect, 72.0);
    let all = [
        (t!("Add"), t!("To the value and its keyframes"), !*replace),
        (t!("Replace"), t!("The value and its keyframes do not count"), *replace),
    ];
    if let Some(i) = choice(ui, rect, &all) {
        *replace = i == 1;
    }
}

/// which value of which clip
fn link(ui: &mut Ui, p: &Project, sel: &Sel, s: Slot, head: i64, of: &mut Id, what: &mut Address) {
    let lead = p.lead(*of, head as f64);
    let area = line(ui, theme::ROW);
    let half = (area.width() - GAP) / 2.0;
    let (a, b) = (area.with_max_x(area.left() + half), area.with_min_x(area.right() - half));
    let name = lead.map_or(t!("gone").into(), |c| p.shown(c));
    let mut left = ui.new_child(UiBuilder::new().max_rect(a).id_salt("clip"));
    dropdown("clip", half - 8.0, name).height(300.0).show_ui(&mut left, |ui| {
        for (id, first) in others(p, sel, s) {
            let Some(c) = p.lead(id, head as f64) else { continue };
            let own = if sel.ids.contains(&c.id) { t!("This clip").into() } else { p.shown(c) };
            if ui.selectable_label(id == *of, own).clicked() && id != *of {
                *of = id;
                // the same value when it has it
                if c.slot(what).is_none() || sel.ids.contains(&c.id) {
                    *what = first;
                }
            }
        }
    });
    let Some(c) = lead else { return };
    let mut right = ui.new_child(UiBuilder::new().max_rect(b).id_salt("value"));
    dropdown("value", half - 8.0, c.slot(what).map_or(t!("gone").into(), |s| s.name())).height(300.0).show_ui(&mut right, |ui| {
        for v in values(c).into_iter().filter(|v| !(sel.ids.contains(&c.id) && *v == s)) {
            let Some(a) = v.address() else { continue };
            if ui.selectable_label(a == *what, v.name()).clicked() {
                *what = a;
            }
        }
    });
}

/// names and functions, a click writes them at the end
fn help(ui: &mut Ui, text: &mut String) {
    const WORDS: [(&str, &str); 14] = [
        ("value", "what it is by itself, with its keyframes"),
        ("time", "seconds since the start of the video"),
        ("since", "seconds since the start of the clip"),
        ("left", "seconds until its end"),
        ("start", "when the clip starts, in seconds"),
        ("length", "how long it is, in seconds"),
        ("frame", "number of the frame"),
        ("beat", "1 on every beat, then down to 0"),
        ("sound", "how loud it is, 0 to 1"),
        ("bass", "the same for kick and bass"),
        ("voice", "the same for voices"),
        ("treble", "the same for cymbals"),
        ("rotation", "x, y, scale, rotation, opacity of this clip"),
        ("\"name\".x", "a value of another clip, by its name"),
    ];
    for (word, about) in WORDS.iter().chain(&FUNCTIONS) {
        let mut rest = line(ui, 20.0);
        let r = ui.interact(rest, ui.scope_id().with(word), egui::Sense::click());
        let name = take(&mut rest, 128.0);
        let color = if r.hovered() { theme::TEXT } else { theme::DIM };
        elide(ui.painter(), name.left_center(), name.width(), word, theme::BODY, theme::TEXT);
        elide(ui.painter(), rest.left_center(), rest.width(), t!(about), theme::SMALL, color);
        if r.on_hover_text(tf!("{}\nClick to add it", t!(about))).clicked() && text.len() + word.len() + 3 <= LONGEST {
            let gap = if text.is_empty() || text.ends_with([' ', '(', '+', '-', '*', '/']) { "" } else { " + " };
            text.push_str(&format!("{gap}{word}"));
        }
    }
}
