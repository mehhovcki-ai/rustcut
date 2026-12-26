use super::row::{self, GAP, Num, Row, changed, group, inside, keys, line, number, take};
use super::{Sel, strip, transition};
use crate::audio::even_out;
use crate::model::*;
use crate::ui::widgets::{dropdown, fold, icon_at, icons};
use crate::ui::{Editor, Msg, mixer, theme};
use eframe::egui::{Align2, Rect, Role, Sense, Ui, UiBuilder, WidgetInfo, vec2};

const QUIET: f64 = -60.0;

pub fn fits(_: &Track, c: &Clip, m: Option<&Media>) -> bool {
    m.is_some_and(|m| m.audio) && !c.freeze
}

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(fits) else { return };
    let fades = sel.clips().any(|c| c.fade_in > 0 || c.fade_out > 0);
    // pictures fade together with their sound
    if group(ui, "Volume and fade", changed(&sel, &[Param::Volume]) || fades || sel.clips().any(|c| c.muted)) {
        sel.change(ed, |c| {
            c.params.remove(&Param::Volume);
            (c.fade_in, c.fade_out, c.muted) = (0, 0, false);
        });
    }
    strip::sound(ed, ui, &sel);
    lengths(ed, ui, &sel);
    volume(ed, ui, &sel);

    enhance(ed, ui, &sel);
    voices(ed, ui, &sel);
    let first = sel.ids.first().copied().unwrap_or(0);
    if group(ui, "Sound effects", sel.clips().any(|c| !c.sound_effects.is_empty())) {
        sel.change(ed, |c| c.sound_effects.clear());
    }
    let names = |c: &Clip| c.sound_effects.iter().map(|e| e.fx.name()).collect::<Vec<_>>();
    if sel.same(names).1 {
        ui.weak(t!("These clips have different effects, this is the list of the first one."));
        if ui.button(t!("Give all of them these")).clicked() {
            let list = sel.clips().next().map(|c| c.sound_effects.clone()).unwrap_or_default();
            sel.change(ed, |c| c.sound_effects = list.clone());
        }
    }
    mixer::for_clip(ed, ui, first);
    loudness(ed, ui, &sel);
    if let [c] = sel.clips().collect::<Vec<_>>()[..] {
        if !c.takes.is_empty() {
            group(ui, "Takes", false);
            crate::ui::record::takes(ed, ui, c);
        }
        if let Some(m) = sel.p.media_of(c).filter(|m| !m.video || !m.beats.at.is_empty()) {
            group(ui, "Beats", false);
            crate::ui::music::details(ed, ui, m);
        }
    }

    if group(ui, "Left and right", changed(&sel, &[Param::Pan]) || sel.clips().any(|c| c.side != Channel::Both)) {
        sel.change(ed, |c| {
            c.params.remove(&Param::Pan);
            c.side = Channel::Both;
        });
    }
    row::show(ed, ui, &sel, "Balance", Param::Pan);
    source(ed, ui, &sel);
    // pictures have theirs in the video tab
    if let Some(sound) = sel.only(|t, _, _| t.kind == TrackKind::Audio) {
        transition::show(ed, ui, &sound);
    }
}

/// the length of both fades under their corners
fn lengths(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let rect = line(ui, theme::ROW);
    let (w, paint) = (58.0, ui.painter().clone());
    let (left, right) = (rect.with_max_x(rect.left() + w), rect.with_min_x(rect.right() - w));
    strip::length(ed, ui, left, sel, true);
    strip::length(ed, ui, right, sel, false);
    let words = [t!("fade in"), t!("fade out")].map(|w| paint.layout_no_wrap(w.into(), theme::SMALL, theme::DIM));
    let size = [words[0].size(), words[1].size()];
    // they stand below the corners they are about, that has to do where there is no room for both words
    if size[0].x + size[1].x + 20.0 < right.left() - left.right() {
        let [one, two] = words;
        paint.galley(left.right_center() + vec2(6.0, -size[0].y / 2.0), one, theme::DIM);
        paint.galley(right.left_center() - vec2(6.0 + size[1].x, size[1].y / 2.0), two, theme::DIM);
    }
}

/// The speaker mutes, then a slider and the number in decibels.
fn volume(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let all = line(ui, theme::ROW);
    let mut rest = all;
    let (muted, _) = sel.same(|c| c.muted);
    let (sign, name) = if muted { (icons::SPEAKER_SLASH, t!("Unmute")) } else { (icons::SPEAKER_HIGH, t!("Mute")) };
    if icon_at(ui, take(&mut rest, 26.0), ui.scope_id().with("mute"), sign, Some(muted), name).on_hover_text(name).clicked() {
        sel.change(ed, |c| c.muted = !muted);
    }
    let side = if all.width() < 300.0 { 18.0 } else { 60.0 };
    let head = ed.head();
    let (v, mixed) = sel.same(|c| c.get(Param::Volume, inside(c, head) as f64));
    let most = Param::Volume.info().max as f64;
    let top = most.log10() * 20.0;
    let n = Num { min: QUIET, max: top, slide: (QUIET, top), log: false, step: 0.1, decimals: 1, unit: " dB" };
    let db = ((v as f64).max(1e-9).log10() * 20.0).max(QUIET);
    let wide = (rest.width() - 64.0 - side - 2.0 * GAP).min(206.0);
    let slid = row::slider(ui, take(&mut rest, wide), db, &n);
    let field = take(&mut rest, 64.0);
    let typed = number(ui, field, "", (db, mixed), &n);
    super::drive::right_click(ed, ui, sel, field, Param::Volume.into());
    if let Some(db) = typed.or(slid) {
        // zero is easy to find again
        let db = if typed.is_none() && db.abs() < 0.8 { 0.0 } else { db };
        row::set(ed, sel, Param::Volume, if db <= QUIET { 0.0 } else { 10f64.powf(db / 20.0).min(most) as f32 });
    }
    let hint = tf!("{:.0}%. Can also be typed that way", v * 100.0);
    ui.interact(field, ui.scope_id().with("percent"), eframe::egui::Sense::HOVER).on_hover_text(hint);
    keys(ed, ui, take(&mut rest, side), all, sel, &[Param::Volume]);
}

/// One switch and one slider for speech, the effect behind it is in the list too.
pub fn enhance(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let amount = |c: &Clip| c.sound_effects.iter().find_map(|e| if let Fx::Enhance(x) = e.fx { Some((x.amount, e.off)) } else { None });
    let (now, mixed) = sel.same(amount);
    let on = now.is_some_and(|(_, off)| !off) && !mixed;
    let mut row = Row::new(ui, "Voice");
    let mut rect = row.all();
    let button = take(&mut rect, 126.0);
    let r = crate::ui::widgets::toggle(&row.ui, button, icons::MAGIC_WAND, "Enhance voice", on);
    if r.on_hover_text(t!("One click: less noise and hum, clearer, even and loud enough")).clicked() {
        sel.change(ed, |c| match c.sound_effects.iter_mut().find(|e| matches!(e.fx, Fx::Enhance(_))) {
            Some(e) => e.off = on,
            None => _ = c.add_sound_effect(Effect::new(Fx::Enhance(Enhance::default()))),
        });
    }
    if let (true, Some((v, _))) = (on, now) {
        let n = Num { min: 0.0, max: 100.0, slide: (0.0, 100.0), log: false, step: 0.5, decimals: 0, unit: "%" };
        let field = rect.with_min_x((rect.right() - 48.0).max(rect.left()));
        let slide = rect.with_max_x(field.left() - GAP);
        let shown = ((v * 100.0) as f64, false);
        let slid = if slide.width() > 30.0 { row::slider(&mut row.ui, slide, shown.0, &n) } else { None };
        if let Some(v) = number(&mut row.ui, field, "", shown, &n).or(slid) {
            sel.change(ed, |c| {
                for e in &mut c.sound_effects {
                    if let Fx::Enhance(x) = &mut e.fx {
                        x.amount = (v / 100.0) as f32;
                    }
                }
            });
        }
    }
}

/// what a voice looks like on its tile
pub fn sign(voice: &str) -> &'static str {
    match voice {
        "Deep" => icons::ARROW_DOWN,
        "High" => icons::ARROW_UP,
        "Chipmunk" => icons::RABBIT,
        "Helium" => icons::BALLOON,
        "Giant" => icons::FOOTPRINTS,
        "Monster" => icons::SKULL,
        "Robot" => icons::ROBOT,
        "Alien" => icons::ALIEN,
        "Whisper" => icons::WIND,
        "Anonymous" => icons::DETECTIVE,
        "Phone" => icons::PHONE,
        "Radio" => icons::RADIO,
        "Old radio" => icons::BROADCAST,
        "Old cassette" => icons::CASSETTE_TAPE,
        "Old record" => icons::VINYL_RECORD,
        "Megaphone" => icons::MEGAPHONE,
        "Under water" => icons::WAVES,
        "Next room" => icons::DOOR,
        "Cave" => icons::MOUNTAINS,
        "Stadium" => icons::COURT_BASKETBALL,
        _ => icons::PROHIBIT,
    }
}

/// Ready-made voices. One click puts one on and plays a few seconds of the clip, the next click plays the same words.
fn voices(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (now, mixed) = sel.same(|c| c.worn_voice().map(String::from));
    let name = match &now {
        _ if mixed => t!("Voice changer: mixed").into(),
        Some(v) => tf!("Voice changer: {v}"),
        None => t!("Voice changer").to_string(),
    };
    fold(ui, &name, "voices", |ui| voice_tiles(ed, ui, sel));
}

pub fn voice_tiles(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (now, mixed) = sel.same(|c| c.worn_voice().map(String::from));
    const GAP: f32 = 4.0;
    let all: Vec<Option<&str>> = std::iter::once(None).chain(crate::model::voices().map(Some)).collect();
    let wide = ui.available_width();
    let columns = ((wide + GAP) / (74.0 + GAP)).floor().max(1.0) as usize;
    let w = ((wide + GAP) / columns as f32 - GAP).floor();
    let mut pick = None;
    for line in all.chunks(columns) {
        let area = ui.allocate_exact_size(vec2(wide, 48.0), Sense::hover()).0;
        for (i, voice) in line.iter().enumerate() {
            let rect = Rect::from_min_size(area.min + vec2((w + GAP) * i as f32, 0.0), vec2(w, 46.0));
            let name = voice.map_or(t!("None"), |v| t!(v));
            let on = !mixed && now.as_deref() == *voice;
            let r = ui.interact(rect, ui.scope_id().with(name), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
            let color = crate::ui::widgets::under(ui.painter(), rect, &r, on, theme::RAISED);
            icons::paint(ui.painter(), rect.center_top() + vec2(0.0, 16.0), sign(voice.unwrap_or("")), 18.0, color, false);
            ui.painter().text(rect.center_bottom() - vec2(0.0, 6.0), Align2::CENTER_BOTTOM, name, theme::SMALL, color);
            if r.clicked() {
                pick = Some(*voice);
            }
        }
    }
    ui.add_space(4.0);
    if let Some(v) = pick {
        wear_voice(ed, sel, v);
    }
}

pub fn wear_voice(ed: &mut Editor, sel: &Sel, voice: Option<&str>) {
    sel.change(ed, |c| c.put_voice(voice));
    ed.mixer.close(); // the window of an effect that may be gone
    if let Some(id) = sel.ids.first() {
        ed.listen_to(*id);
    }
}

/// clip gain, and several clips brought to the same loudness
fn loudness(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let n = Num { min: -GAIN as f64, max: GAIN as f64, slide: (-24.0, 24.0), log: false, step: 0.1, decimals: 1, unit: " dB" };
    let (now, mixed) = sel.same(|c| c.gain);
    if let Some(v) = row::plain(ui, "Gain", (now as f64, mixed), &n, 0.0) {
        sel.change(ed, |c| c.set_gain(v as f32));
    }
    if sel.ids.len() < 2 {
        return;
    }
    let row = Row::new(ui, "Same level");
    let items = [
        (t!("By loudness"), t!("All of them sound equally loud, as the ear hears it"), false),
        (t!("By peak"), t!("The loudest moment of each gets the same height"), false),
    ];
    if let Some(i) = crate::ui::widgets::choice(&row.ui, row.all(), &items) {
        let (p, bank, ids) = (ed.p.clone(), ed.bank.clone(), sel.ids.iter().copied().collect::<Vec<_>>());
        ed.spawn_here(move || Msg::Gains(even_out(&p, &bank, &ids, i == 1, &Default::default())));
    }
}

/// which part of the file's sound is heard: one of its tracks, one of its channels
fn source(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let p = ed.p.clone();
    let sounds = sel.clips().filter_map(|c| p.media_of(c)).map(|m| &m.sounds).min_by_key(|s| s.len());
    let Some(sounds) = sounds.filter(|s| !s.is_empty()) else { return };
    let (now, mixed) = sel.same(|c| c.sound);
    if mixed || sounds.get(now as usize).is_some_and(|s| s.channels > 1) {
        let (side, mixed) = sel.same(|c| c.side);
        let all = [
            (crate::lang::text_in("channels", "Both"), t!("As it was recorded"), Channel::Both),
            (t!("Left"), t!("Only the left channel, out of both speakers"), Channel::Left),
            (t!("Right"), t!("Only the right channel, out of both speakers"), Channel::Right),
        ];
        let row = Row::new(ui, "Listen to");
        if let Some(i) = crate::ui::widgets::choice(&row.ui, row.wide(), &all.map(|(name, hint, s)| (name, hint, !mixed && s == side))) {
            sel.change(ed, |c| c.side = all[i].2);
        }
    }
    if let Some(n) = sounds.get(now as usize).map(|s| s.channels as usize).filter(|n| !mixed && *n > 2) {
        fold(ui, "Speakers", "route", |ui| route(ed, ui, sel, n));
    }
    if sounds.len() > 1 {
        let mut row = Row::new(ui, "Track");
        let area = row.wide();
        let shown = if mixed { "mixed" } else { sounds.get(now as usize).map_or("", |s| &s.name) };
        let mut pick = None;
        row.ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            dropdown("sound", area.width(), shown).show_ui(ui, |ui| {
                for (i, s) in sounds.iter().enumerate() {
                    if ui.selectable_label(!mixed && now as usize == i, &s.name).clicked() {
                        pick = Some(i as u8);
                    }
                }
            })
        });
        if let Some(i) = pick {
            sel.change(ed, |c| c.sound = i);
        }
    }
}

/// for every speaker of the project the channel of the file it plays
fn route(ed: &mut Editor, ui: &mut Ui, sel: &Sel, channels: usize) {
    let p = ed.p.clone();
    let names = p.speakers.names();
    let (mut now, _) = sel.same(|c| c.route.clone());
    let plain = now.is_empty();
    now.resize(names.len(), 0);
    let mut new = None;
    for (i, name) in names.iter().enumerate() {
        let mut row = Row::new(ui, name);
        let area = row.wide();
        let text = |c: u8| if c == 0 { t!("Nothing").to_string() } else { tf!("Channel {c}") };
        let shown = if plain { t!("As in the file").into() } else { text(now[i]) };
        row.ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            dropdown(("route", i), area.width(), shown).show_ui(ui, |ui| {
                for c in 0..=channels as u8 {
                    if ui.selectable_label(!plain && now[i] == c, text(c)).clicked() {
                        // the others keep what they had
                        let mut all = if plain {
                            (1..=names.len() as u8).map(|c| if c as usize <= channels { c } else { 0 }).collect()
                        } else {
                            now.clone()
                        };
                        all[i] = c;
                        new = Some(all);
                    }
                }
            })
        });
    }
    if !plain && ui.button(t!("As in the file")).clicked() {
        new = Some(vec![]);
    }
    if let Some(new) = new {
        sel.change(ed, |c| c.route = new.clone());
    }
}
