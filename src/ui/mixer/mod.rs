//! A strip with fader, pan, meter and effects for every track that sounds, and one for the whole mix.
mod effects;
mod loud;
mod parts;

use crate::audio::pan;
use crate::model::*;
use crate::ui::widgets::{dropdown, empty, icon_at, icons};
use crate::ui::workspace::move_mixer;
use crate::ui::{Editor, theme};
use eframe::egui::{self, Color32, Id, Rect, ScrollArea, Ui, UiBuilder, pos2, vec2};
use parts::Needle;
use std::sync::{Arc, Mutex};

const STRIP: f32 = 96.0;
const GAP: f32 = 3.0;

/// which settings window is open
#[derive(Clone, Copy, PartialEq)]
enum Open {
    Effect(usize, usize),
    Duck(usize),
}

/// what is only on screen and belongs to no project
#[derive(Default)]
struct View {
    /// one per lane of the meters, the master first
    needles: Vec<Needle>,
    /// the sample the meters were read up to
    seen: i64,
    open: Option<Open>,
    /// the band picked in the equaliser
    band: usize,
    loud: loud::Loud,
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
    view.loud.follow(ed);

    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, egui::Sense::hover());
    let master = area.with_min_x(area.right() - STRIP.max(area.width().min(700.0) * 0.18));
    let tracks = area.with_max_x(master.left() - 8.0);
    let shown: Vec<usize> = (0..ed.p.tracks.len()).filter(|&t| audible(&ed.p, &ed.p.tracks[t])).collect();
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
                    track(ed, view, &mut ui, t);
                }
            }
        });
    });
    let mut right = ui.new_child(place(master).id_salt("master"));
    whole(ed, view, &mut right);
    // beside the strips or under the panel, not over what it changes
    let used = tracks.left() + (STRIP + GAP) * count as f32 + 8.0;
    effects::window(
        ed,
        view,
        ui.ctx(),
        if used + 380.0 < master.left() { pos2(used, area.top() + 4.0) } else { pos2(area.left(), area.bottom() + 12.0) },
    );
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

fn track(ed: &mut Editor, view: &mut View, ui: &mut Ui, t: usize) {
    let mut rows = Rows::new(ui);
    let heard = ed.p.hears(&ed.p.tracks[t]);
    parts::title(ui, rows.top(18.0), &ed.p.tracks[t].name, if heard { theme::TEXT } else { theme::DIM });
    if let Some(v) = parts::pan(ui, rows.top(theme::ROW), ed.p.tracks[t].pan) {
        ed.edit().tracks[t].pan = v;
    }

    let rest = rows.0.height() - 2.0 * theme::ROW - 2.0 * GAP;
    let small = rest < 170.0;
    let mut keys = split(rows.top(theme::ROW), if small { 3 } else { 2 });
    let tr = &ed.p.tracks[t];
    let (mute, solo) = (tr.mute, tr.solo);
    if parts::toggle(ui, keys.next().unwrap(), "M", mute, theme::MUTED, "Mute").clicked() {
        ed.edit().tracks[t].mute = !mute;
    }
    let r = parts::toggle(ui, keys.next().unwrap(), "S", solo, theme::KEY, "Solo: hear only this one. Ctrl+click: and none of the others");
    if r.clicked() {
        let only = ui.input(|i| i.modifiers.command);
        for (i, tr) in ed.edit().tracks.iter_mut().enumerate() {
            tr.solo = if i == t { !solo || only } else { tr.solo && !only };
        }
    }
    if let Some(key) = keys.next() {
        effects::button(ed, view, ui, key, t);
    } else {
        effects::list(ed, view, ui, rows.top((rest * 0.42).clamp(68.0, 230.0)), t);
    }
    fader(ui, rows, view.needles.get_mut(t + 1), ed.p.tracks[t].volume, &ed.p.tracks[t].name).map(|v| ed.edit().tracks[t].volume = v);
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
    parts::title(ui, head, "Master", theme::TEXT);
    let corner = head.with_min_x(head.right() - 22.0).expand2(vec2(0.0, 2.0));
    let hint = "Move the mixer: beside the player for long faders, under the timeline for many tracks";
    if icon_at(ui, corner, Id::unique("move mixer button"), icons::ARROWS_OUT_CARDINAL, None, hint).clicked() {
        ui.data_mut(|d| d.insert_temp(move_mixer(), true));
    }
    let small = rows.0.height() < 290.0;
    if small {
        let rect = rows.top(theme::ROW);
        let mut ui = ui.new_child(place(rect).layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)).id_salt("more"));
        ui.spacing_mut().button_padding.x = 3.0;
        let menu = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let button = egui::Button::new("Loudness").min_size(rect.size());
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
    fader(ui, rows, view.needles.first_mut(), ed.p.master.volume, "Master").map(|v| ed.edit().master.volume = v);
}

fn master_settings(ed: &mut Editor, view: &mut View, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 4.0;
    let mut m = ed.p.master;
    let w = ui.available_width();
    let cut = view.needles.first().map_or(0.0, |n| n.limited);
    let text = if m.limiter && cut > 0.05 { format!("Limiter -{cut:.1}") } else { "Limiter".into() };
    let rect = ui.allocate_exact_size(vec2(w, theme::ROW), egui::Sense::hover()).0;
    let hint = format!("Turns peaks down before they get over {} dB, so nothing is ever cut off", m.ceiling);
    let limiter = parts::toggle(ui, rect, &text, m.limiter, theme::ON, &hint);
    if limiter.clicked() {
        m.limiter = !m.limiter;
    }
    limiter.context_menu(|ui| {
        ui.label("Nothing gets over");
        ui.add(egui::DragValue::new(&mut m.ceiling).range(-20.0..=0.0).speed(0.05).max_decimals(1).suffix(" dB"));
    });
    view.loud.show(ui, m.match_loudness.then_some(m.target));
    let rect = ui.allocate_exact_size(vec2(w, theme::ROW), egui::Sense::hover()).0;
    let hint = "Match loudness on export: the finished file gets the loudness chosen below";
    if parts::toggle(ui, rect, "Match", m.match_loudness, theme::ON, hint).clicked() {
        m.match_loudness = !m.match_loudness;
    }
    let name = |t: f32| match t {
        -14.0 => "Online -14".into(),
        -23.0 => "TV -23".into(),
        t => format!("{t:.1} LUFS"),
    };
    ui.spacing_mut().button_padding.x = 5.0;
    ui.add_enabled_ui(m.match_loudness, |ui| {
        dropdown("target", w, name(m.target)).show_ui(ui, |ui| {
            ui.selectable_value(&mut m.target, -14.0, "Online -14").on_hover_text("YouTube, TikTok, Spotify");
            ui.selectable_value(&mut m.target, -23.0, "TV -23").on_hover_text("EBU R128, European broadcast");
            ui.add(egui::DragValue::new(&mut m.target).range(-40.0..=-5.0).speed(0.05).max_decimals(1).suffix(" LUFS"));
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
        self.needles.resize_with(ed.p.tracks.len() + 1, Needle::default);
        let mut moving = false;
        for (lane, n) in self.needles.iter_mut().enumerate() {
            let r = if ed.rate != 0.0 { ed.player.meters().read(lane, from.min(now), from.max(now)) } else { Default::default() };
            moving |= n.follow(r, dt);
        }
        if moving {
            ctx.request_repaint();
        }
        ed.player.meters().watch(match self.open {
            Some(Open::Effect(t, i)) => Some((t, i)),
            _ => None,
        });
    }
}

/// where the balance of a pan stands, for its tooltip
fn pan_text(p: f32) -> String {
    let [l, r] = pan(p).map(to_db);
    let one = |v: f32| if v < -90.0 { "off".into() } else { format!("{v:+.1} dB") };
    format!("Left {}, right {}. Double click: back to the middle", one(l), one(r))
}

fn dim(c: Color32) -> Color32 {
    c.gamma_multiply(0.45)
}
