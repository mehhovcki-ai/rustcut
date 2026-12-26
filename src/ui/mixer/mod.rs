//! A strip with fader, pan, meter and effects for every track that sounds, and one for the whole mix.
mod effects;
mod learning;
mod live;
pub mod loud;
mod parts;
mod pictures;
mod settings;
mod ways;

pub use effects::{for_clip, lower_music, make_old};
pub use settings::window;
pub use ways::lines;

use crate::audio::{Whose, pan};
use crate::model::*;
use crate::ui::widgets::{dropdown, empty, icon_at, icons};
use crate::ui::workspace::move_mixer;
use crate::ui::{Editor, keys, theme};
use eframe::egui::{self, Color32, Id, Pos2, Rect, ScrollArea, Ui, UiBuilder, pos2, vec2};
use parts::Needle;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const STRIP: f32 = 96.0;
const GAP: f32 = 3.0;

/// which settings window is open
#[derive(Clone, Copy, PartialEq)]
enum Open {
    Effect(Whose, usize),
    Duck(usize),
}

/// What outlives the panel: a clip has effects too, and they are set in the same window.
#[derive(Default)]
pub struct State {
    open: Option<Open>,
    /// where the window comes up
    at: Pos2,
    /// the band picked in the equaliser
    band: usize,
    /// what the open effect does right now
    watched: Needle,
    /// how strips treat moves while playing, by their number
    modes: HashMap<usize, Record>,
    pub live: Vec<live::Live>,
    learning: Option<learning::Learning>,
    /// effects that found nothing to listen to, and the project as it was then
    gave_up: Vec<(Whose, usize, Arc<Project>)>,
    /// the project in which nothing was left to learn
    looked: Option<Arc<Project>>,
}

impl State {
    /// another timeline is open, its strips have the same numbers and are others
    pub fn forget(&mut self) {
        (self.learning, self.looked) = (None, None);
        self.gave_up.clear();
        self.modes.clear();
        self.live.clear();
        self.close();
    }
    /// a file is there again that was away, so there may be something to listen to
    pub fn listen_again(&mut self) {
        self.looked = None;
        self.gave_up.clear();
    }
    /// an effect listens to its sound right now
    #[cfg(test)]
    pub fn listens(&self) -> bool {
        self.learning.is_some()
    }
    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
    #[cfg(test)]
    pub fn open_effect(&mut self, strip: usize, i: usize) {
        self.open = Some(Open::Effect(Whose::Strip(strip), i));
    }
    /// close the window with the settings of an effect
    pub fn close(&mut self) {
        self.open = None;
    }
}

/// what is only on screen and belongs to no project
#[derive(Default)]
struct View {
    /// one per lane of the meters, the master first
    needles: Vec<Needle>,
    /// the sample the meters were read up to
    seen: i64,
}

/// can anything on this track ever sound
fn audible(p: &Project, t: &Track) -> bool {
    t.kind == TrackKind::Audio || t.clips.iter().any(|c| p.media_of(c).is_some_and(|m| m.audio))
}

/// Faders, pan, meters and effects of every track.
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let view = ui.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<View>>>(Id::unique("mixer")).clone());
    let view = &mut *view.lock().unwrap();
    view.read(ed);
    loud::follow(ed);

    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, egui::Sense::hover());
    let master = area.with_min_x(area.right() - STRIP.max(area.width().min(700.0) * 0.18));
    let tracks = area.with_max_x(master.left() - 8.0);
    let n = ed.p.tracks.len();
    let shown: Vec<usize> = (0..n + ed.p.buses.len()).filter(|&t| t >= n || audible(&ed.p, &ed.p.tracks[t])).collect();
    let count = shown.len();
    let mut left = ui.new_child(place(tracks).id_salt("tracks"));
    left.style_mut().always_scroll_the_only_direction = true;
    if shown.is_empty() {
        empty(&left, tracks, icons::WAVEFORM, "Every track with sound gets a fader here.", "");
    }
    ScrollArea::horizontal().auto_shrink(false).show(&mut left, |ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        ui.horizontal_top(|ui| {
            for t in shown {
                let rect = ui.allocate_exact_size(vec2(STRIP, tracks.height()), egui::Sense::hover()).0;
                if ui.is_rect_visible(rect) {
                    let mut ui = ui.new_child(place(rect).id_salt(t));
                    strip(ed, view, &mut ui, t);
                }
            }
            if count > 0 {
                let rect = ui.allocate_exact_size(vec2(30.0, tracks.height()), egui::Sense::hover()).0;
                ways::more(ed, ui, rect.with_max_y(rect.top() + theme::BAR));
            }
        });
    });
    let mut right = ui.new_child(place(master).id_salt("master"));
    whole(ed, view, &mut right);
    // beside the strips or under the panel, not over what it changes
    let used = tracks.left() + (STRIP + GAP) * count as f32 + 38.0;
    if !matches!(ed.mixer.open, Some(Open::Effect(Whose::Clip(_), _))) {
        ed.mixer.at = match () {
            _ if used + 380.0 < master.left() => pos2(used, area.top() + 4.0),
            // a tall mixer has the player on its left
            _ if area.height() > 300.0 && area.left() > 410.0 => pos2(area.left() - 402.0, area.top() + 4.0),
            _ => pos2(area.left(), (area.top() - 470.0).max(50.0)),
        };
    }
}

/// a part of the panel with its contents under each other
fn place(rect: Rect) -> UiBuilder {
    UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min))
}

/// takes rows off the top and the bottom of a strip
struct Rows(Rect);

impl Rows {
    fn new(ui: &Ui) -> Rows {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, theme::ROUND, theme::BACK);
        Rows(rect.shrink2(vec2(6.0, 5.0)))
    }
    fn top(&mut self, h: f32) -> Rect {
        let r = self.0.with_max_y(self.0.top() + h);
        self.0.min.y += h + GAP;
        r
    }
    fn bottom(&mut self, h: f32) -> Rect {
        let r = self.0.with_min_y(self.0.bottom() - h);
        self.0.max.y -= h + GAP;
        r
    }
}

/// `n` equal parts next to each other
fn split(r: Rect, n: usize) -> impl Iterator<Item = Rect> {
    let w = (r.width() - GAP * (n - 1) as f32) / n as f32;
    (0..n).map(move |i| Rect::from_min_size(pos2(r.left() + (w + GAP) * i as f32, r.top()), vec2(w, r.height())))
}

/// a track or a bus
fn strip(ed: &mut Editor, view: &mut View, ui: &mut Ui, t: usize) {
    let mut rows = Rows::new(ui);
    let p = ed.p.clone();
    let Some(tr) = p.strip(t) else { return };
    let small = rows.0.height() < 340.0;
    let mut head = rows.top(18.0);
    if small {
        // faders are short enough there, so this goes next to the name
        ways::button(ed, ui, head.with_min_x(head.right() - 24.0).expand2(vec2(0.0, 1.0)), t);
        head.max.x -= 28.0;
    }
    parts::title(ui, head, &crate::lang::given(&tr.name), if p.hears(tr) { theme::TEXT } else { theme::DIM });
    let mut side = rows.top(theme::ROW);
    if p.speakers.wide() {
        ways::room_button(ed, ui, side.with_min_x(side.right() - 24.0), t);
        side.max.x -= 26.0;
    }
    if let Some(v) = parts::pan(ui, side, ed.strip_value(t, Lane::Pan)) {
        ed.set_strip(t, Lane::Pan, v);
    }

    let rest = rows.0.height() - 3.0 * theme::ROW - 3.0 * GAP;
    let mut keys = split(rows.top(theme::ROW), if small { 4 } else { 3 });
    if parts::toggle(ui, keys.next().unwrap(), "M", tr.mute, theme::MUTED, "Mute").clicked() {
        ed.edit().strip_mut(t).unwrap().mute = !tr.mute;
    }
    let hint = tf!("Solo: hear only this one. {}+click: and none of the others", keys::CTRL);
    if parts::toggle(ui, keys.next().unwrap(), "S", tr.solo, theme::KEY, &hint).clicked() {
        let only = ui.input(|i| i.modifiers.command);
        let p = ed.edit();
        for (i, tr) in p.tracks.iter_mut().chain(&mut p.buses).enumerate() {
            tr.solo = if i == t { !tr.solo || only } else { tr.solo && !only };
        }
    }
    ways::automation(ed, ui, keys.next().unwrap(), t);
    if let Some(key) = keys.next() {
        effects::button(ed, ui, key, t);
    } else {
        ways::button(ed, ui, rows.top(theme::ROW), t);
        effects::list(ed, ui, rows.top((rest * 0.42).clamp(68.0, 230.0)), Whose::Strip(t));
    }
    if let Some(v) = fader(ui, rows, view.needles.get_mut(t + 1), ed.strip_value(t, Lane::Volume), &crate::lang::given(&tr.name)) {
        ed.set_strip(t, Lane::Volume, v);
    }
}

/// fader, meter and the number under it, fills what is left of the strip
fn fader(ui: &mut Ui, mut rows: Rows, needle: Option<&mut Needle>, volume: f32, name: &str) -> Option<f32> {
    let typed = parts::decibels(ui, rows.bottom(theme::ROW), volume);
    typed.or(parts::fader(ui, rows.0, needle, volume, name))
}

/// the strip of the master
fn whole(ed: &mut Editor, view: &mut View, ui: &mut Ui) {
    let mut rows = Rows::new(ui);
    let head = rows.top(18.0);
    parts::title(ui, head, t!("Master"), theme::TEXT);
    let corner = head.with_min_x(head.right() - 22.0).expand2(vec2(0.0, 2.0));
    let hint = t!("Move the mixer: beside the player for long faders, under the timeline for many tracks");
    if icon_at(ui, corner, Id::unique("move mixer button"), icons::ARROWS_OUT_CARDINAL, None, hint).clicked() {
        ui.data_mut(|d| d.insert_temp(move_mixer(), true));
    }
    let small = rows.0.height() < 290.0;
    if small {
        let rect = rows.top(theme::ROW);
        let mut ui = ui.new_child(place(rect).layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)).id_salt("more"));
        ui.spacing_mut().button_padding.x = 3.0;
        let menu = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let button = egui::Button::new(t!("Loudness")).min_size(rect.size());
        egui::containers::menu::MenuButton::from_button(button).config(menu).ui(&mut ui, |ui| {
            ui.set_width(170.0);
            master_settings(ed, view, ui)
        });
    } else {
        let rect = rows.top(142.0);
        let mut ui = ui.new_child(place(rect).id_salt("settings"));
        ui.set_clip_rect(rect.expand(2.0));
        master_settings(ed, view, &mut ui);
    }
    fader(ui, rows, view.needles.first_mut(), ed.p.master.volume, t!("Master")).map(|v| ed.edit().master.volume = v);
}

fn master_settings(ed: &mut Editor, view: &mut View, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 4.0;
    let mut m = ed.p.master;
    let w = ui.available_width();
    let cut = view.needles.first().map_or(0.0, |n| n.limited);
    let text = if m.limiter && cut > 0.05 { tf!("Limiter -{cut:.1}") } else { t!("Limiter").into() };
    let rect = ui.allocate_exact_size(vec2(w, theme::ROW), egui::Sense::hover()).0;
    let hint = tf!("Turns peaks down before they get over {} dB, so nothing is ever cut off", m.ceiling);
    let limiter = parts::toggle(ui, rect, &text, m.limiter, theme::ON, &hint);
    if limiter.clicked() {
        m.limiter = !m.limiter;
    }
    limiter.context_menu(|ui| {
        ui.label(t!("Nothing gets over"));
        ui.add(egui::DragValue::new(&mut m.ceiling).range(-20.0..=0.0).speed(0.05).max_decimals(1).suffix(t!(" dB")));
    });
    ed.loud.show(ui, m.match_loudness.then_some(m.target));
    let rect = ui.allocate_exact_size(vec2(w, theme::ROW), egui::Sense::hover()).0;
    let hint = t!("Match loudness on export: the finished file gets the loudness chosen below");
    if parts::toggle(ui, rect, "Match", m.match_loudness, theme::ON, hint).clicked() {
        m.match_loudness = !m.match_loudness;
    }
    let name = |t: f32| match t {
        -14.0 => t!("Online -14").into(),
        -23.0 => t!("TV -23").into(),
        t => tf!("{t:.1} LUFS"),
    };
    ui.spacing_mut().button_padding.x = 5.0;
    ui.add_enabled_ui(m.match_loudness, |ui| {
        dropdown("target", w, name(m.target)).show_ui(ui, |ui| {
            ui.selectable_value(&mut m.target, -14.0, t!("Online -14")).on_hover_text(t!("YouTube, TikTok, Spotify"));
            ui.selectable_value(&mut m.target, -23.0, t!("TV -23")).on_hover_text(t!("EBU R128, European broadcast"));
            ui.add(egui::DragValue::new(&mut m.target).range(-40.0..=-5.0).speed(0.05).max_decimals(1).suffix(t!(" LUFS")));
        });
    });
    if m != ed.p.master {
        ed.edit().master = m;
    }
}

impl View {
    /// move the meters on to the moment that is heard
    fn read(&mut self, ed: &Editor) {
        let ctx = &ed.ctx;
        let now = ed.p.fps.sample(ed.head());
        let from = if (now - self.seen).abs() < SR { self.seen } else { now };
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        self.seen = now;
        self.needles.resize_with(ed.p.strips().count() + 1, Needle::default);
        let speakers = ed.p.speakers.channels();
        let mut moving = false;
        for (lane, n) in self.needles.iter_mut().enumerate() {
            let r = if ed.rate != 0.0 { ed.player.meters().read(lane, from.min(now), from.max(now)) } else { Default::default() };
            moving |= n.follow(r, speakers, dt);
        }
        if moving {
            ctx.request_repaint();
        }
    }
}

/// where the balance of a pan stands, for its tooltip
fn pan_text(p: f32) -> String {
    let [l, r] = pan(p).map(to_db);
    let one = |v: f32| if v < -90.0 { t!("off").into() } else { tf!("{v:+.1} dB") };
    tf!("Left {}, right {}. Double click: back to the middle", one(l), one(r))
}

fn dim(c: Color32) -> Color32 {
    c.gamma_multiply(0.45)
}
