mod clips;
mod drag;
mod headers;
mod icons;
mod menu;
mod ruler;

use crate::model::*;
use crate::ui::{Action, Editor, keys, theme};
use drag::Drag;
use eframe::egui::{self, Pos2, Rect, Response, Sense, Stroke, pos2, vec2};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// width of the track headers
const HEAD: f32 = 88.0;
const RULER: f32 = 26.0;
/// room above and below the tracks, a clip dropped there gets a new track
const SPACE: f32 = 30.0;
/// between the video and the audio tracks
const GAP: f32 = 6.0;
/// how much taller the main track is than its height says
const MAIN: f32 = 20.0;
/// frames per second go up to 240 and projects run for hours
const ZOOM: std::ops::RangeInclusive<f32> = 0.002..=60.0;

/// what the timeline remembers between frames
#[derive(Clone, Default)]
struct View {
    /// vertical scroll in points
    y: f32,
    /// the playhead one frame ago, to notice when it leaves the screen
    head: i64,
    rate: f64,
    /// zoom one frame ago
    scale: f32,
    drag: Option<Drag>,
    /// where the snap line goes
    snap: Option<i64>,
    /// clip under the mouse
    hover: Option<Id>,
    /// clip the right click menu was opened on
    menu: Option<Id>,
    rename: Option<(usize, String)>,
    /// marker that is being edited, where, and whether its name still has to take the keyboard
    marker: Option<(usize, Pos2, bool)>,
    /// clip and frame where the blade would cut
    cut: Option<(Id, i64)>,
    /// `ed.p` holds a clip from the media bin that was not let go yet
    dropping: bool,
    missing: Arc<Mutex<BTreeSet<PathBuf>>>,
    checked: Option<Instant>,
}

/// where frames and tracks are on the screen
#[derive(Clone, Copy)]
struct Lanes {
    rect: Rect,
    scale: f32,
    scroll: f64,
    /// Upper edge of the main track. Everything else is stacked up and down from here, so new tracks
    /// never push away what is under the mouse.
    main: f32,
}

impl Lanes {
    fn new(ed: &Editor, v: &View, rect: Rect) -> Lanes {
        Lanes { rect, scale: ed.scale, scroll: ed.scroll, main: rect.center().y - (56.0 + MAIN) / 2.0 - v.y }
    }
    fn x(&self, frame: i64) -> f32 {
        self.rect.left() + ((frame as f64 - self.scroll) * self.scale as f64) as f32
    }
    fn frame(&self, x: f32) -> f64 {
        self.scroll + ((x - self.rect.left()) / self.scale) as f64
    }
    /// All tracks from top to bottom: the last video track first, the main track, then the audio tracks.
    fn rows(&self, p: &Project) -> Vec<Row> {
        let mut out = Vec::with_capacity(p.tracks.len());
        let mut top = self.main;
        let video = p.of_kind(TrackKind::Video);
        for &t in video.iter().skip(1) {
            out.push(Row { t, top: top - p.tracks[t].height, bottom: top });
            top -= p.tracks[t].height;
        }
        out.reverse();
        let mut y = self.main;
        if let Some(&t) = video.first() {
            out.push(Row { t, top: y, bottom: y + p.tracks[t].height + MAIN });
            y += p.tracks[t].height + MAIN;
        }
        y += GAP;
        for t in p.of_kind(TrackKind::Audio) {
            out.push(Row { t, top: y, bottom: y + p.tracks[t].height });
            y += p.tracks[t].height;
        }
        out
    }
}

/// one track on the screen
struct Row {
    t: usize,
    top: f32,
    bottom: f32,
}

/// "01:02:03:04", hours, minutes, seconds, frames
fn timecode(frame: i64, fps: Fps) -> String {
    let n = (fps.f64().round() as i64).max(1);
    let s = frame / n;
    format!("{:02}:{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60, frame % n)
}

/// Tracks, clips, ruler and playhead.
pub fn show(ed: &mut Editor, ui: &mut egui::Ui) {
    let id = egui::Id::unique("timeline");
    let mut v = ui.data_mut(|d| d.remove_temp::<View>(id)).unwrap_or_default();
    toolbar(ed, ui);

    let all = ui.available_rect_before_wrap();
    ui.allocate_rect(all, Sense::hover());
    let corner = pos2(all.left() + HEAD, all.top() + RULER);
    let rect = Rect::from_min_max(corner, all.max);
    let above = Rect::from_min_max(pos2(corner.x, all.top()), pos2(all.right(), corner.y));
    let heads = Rect::from_min_max(pos2(all.left(), corner.y), pos2(corner.x, all.bottom()));
    let sense = Sense::CLICK | Sense::DRAG;
    let bar = ui.interact(above, id.with("ruler"), sense);
    let area = ui.interact(rect, id.with("lanes"), sense);

    navigate(ed, &mut v, ui, all, rect);
    let l = Lanes::new(ed, &v, rect);
    let bar = ruler::input(ed, &mut v, &l, ui, bar);
    drag::begin(ed, &mut v, &l, ui, &area);
    drag::from_bin(ed, &mut v, &l, ui, &area);
    drag::update(ed, &mut v, &l, ui);
    area.context_menu(|ui| menu::show(ed, &v, ui));
    keep_head_visible(ed, &mut v, rect);
    find_missing(ed, &mut v);

    // everything above may have moved things, so the picture is drawn from fresh numbers
    let l = Lanes::new(ed, &v, rect);
    headers::show(ed, &mut v, &l, ui, heads);
    ui.painter().rect_filled(rect, 0.0, theme::BACK);
    clips::paint(ed, &v, &l, ui);
    ruler::paint(ed, &l, ui, above);
    ruler::edit_marker(ed, &mut v, &bar);
    overlay(ed, &v, &l, ui, above);
    ui.data_mut(|d| d.insert_temp(id, v));
}

fn toolbar(ed: &mut Editor, ui: &mut egui::Ui) {
    use Action::*;
    let button = |ed: &mut Editor, ui: &mut egui::Ui, a: Action, icon, enabled: bool, lit: Option<bool>| {
        let color = match lit {
            Some(true) => theme::SNAP,
            Some(false) => theme::DIM,
            None => theme::TEXT,
        };
        let r = ui.add_enabled_ui(enabled, |ui| icons::button(ui, icon, vec2(30.0, 28.0), color, lit == Some(true), a.info().0)).inner;
        if tip(ed, r, a).clicked() {
            ed.act(a);
        }
    };
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let (any, some, blade) = (!ed.sel.is_empty(), ed.p.duration() > 0, ed.blade);
        button(ed, ui, Select, icons::SELECT, true, Some(!blade));
        button(ed, ui, Blade, icons::BLADE, true, Some(blade));
        ui.separator();
        let (undo, redo) = (ed.can_undo(), ed.can_redo());
        button(ed, ui, Undo, icons::UNDO, undo, None);
        button(ed, ui, Redo, icons::REDO, redo, None);
        ui.separator();
        button(ed, ui, Split, icons::SPLIT, some, None);
        button(ed, ui, TrimStart, icons::TRIM_START, some, None);
        button(ed, ui, TrimEnd, icons::TRIM_END, some, None);
        button(ed, ui, Delete, icons::DELETE, any, None);
        button(ed, ui, Freeze, icons::FREEZE, some, None);
        button(ed, ui, Marker, icons::MARKER, true, None);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            button(ed, ui, ZoomFit, icons::FIT, some, None);
            button(ed, ui, ZoomIn, icons::ZOOM_IN, true, None);
            let mut scale = ed.scale;
            ui.spacing_mut().slider_width = 120.0;
            if ui.add(egui::Slider::new(&mut scale, ZOOM).logarithmic(true).show_value(false)).on_hover_text("Zoom").changed() {
                ed.zoom(scale / ed.scale);
            }
            button(ed, ui, ZoomOut, icons::ZOOM_OUT, true, None);
            ui.separator();
            let (link, snap, magnetic) = (ed.p.linked, ed.snap, ed.p.magnetic);
            button(ed, ui, Link, icons::LINK, true, Some(link));
            button(ed, ui, Snap, icons::SNAP, true, Some(snap));
            button(ed, ui, Magnetic, icons::MAGNET, true, Some(magnetic));
        });
    });
    ui.add_space(1.0);
}

/// tooltip with the name of the action and its key
fn tip(ed: &Editor, r: Response, a: Action) -> Response {
    let key = keys::bound(&ed.settings.keys, a);
    let text = if key.is_empty() { a.info().0.to_string() } else { format!("{} ({key})", a.info().0) };
    r.on_hover_text(&text).on_disabled_hover_text(&text)
}

/// wheel, zoom and "fit"
fn navigate(ed: &mut Editor, v: &mut View, ui: &egui::Ui, all: Rect, rect: Rect) {
    let len = ed.p.duration() as f64;
    if ed.zoom_fit {
        ed.zoom_fit = false;
        ed.scroll = 0.0;
        if len > 0.0 {
            ed.scale = ((rect.width() - 40.0).max(50.0) / len as f32).clamp(*ZOOM.start(), *ZOOM.end());
        }
    }
    // keys and buttons zoom around the playhead, which is of no use when that is somewhere else
    let (head, wide) = (ed.head() as f64, (rect.width() / ed.scale) as f64);
    if v.scale != 0.0 && v.scale != ed.scale && !(ed.scroll..=ed.scroll + wide).contains(&head) && ed.scroll > 0.0 {
        ed.scroll = head - wide / 2.0;
    }
    if ui.rect_contains_pointer(all) {
        let (wheel, zoom, pos) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.pointer.latest_pos()));
        if let Some(pos) = pos.filter(|_| zoom != 1.0) {
            let x = (pos.x - rect.left()).max(0.0);
            let under = ed.scroll + (x / ed.scale) as f64;
            ed.scale = (ed.scale * zoom).clamp(*ZOOM.start(), *ZOOM.end());
            ed.scroll = under - (x / ed.scale) as f64;
        }
        if wheel.x != 0.0 {
            let end = len - (rect.width() / ed.scale) as f64 * 0.5;
            ed.scroll = (ed.scroll - (wheel.x / ed.scale) as f64).min(end);
        }
        v.y -= wheel.y;
    }
    ed.scroll = ed.scroll.max(0.0);
    v.scale = ed.scale;
    let rows = Lanes::new(ed, &View::default(), rect).rows(&ed.p);
    let above = rows.first().map_or(0.0, |r| r.top - SPACE - rect.top());
    let below = rows.last().map_or(0.0, |r| r.bottom + SPACE - rect.bottom());
    v.y = v.y.clamp(above.min(0.0), below.max(0.0));
}

/// Turn the page when the playhead runs out of the picture. Someone who scrolled away while it plays is left alone,
/// also when it stops.
fn keep_head_visible(ed: &mut Editor, v: &mut View, rect: Rect) {
    let head = ed.head();
    let wide = (rect.width() / ed.scale) as f64;
    let seen = |f: i64| (ed.scroll..=ed.scroll + wide).contains(&(f as f64));
    let still = ed.rate == 0.0 && v.rate == 0.0;
    if head != v.head && !seen(head) && (still || seen(v.head)) {
        ed.scroll = (head as f64 - wide * if ed.rate < 0.0 { 0.9 } else { 0.1 }).max(0.0);
    }
    (v.head, v.rate) = (head, ed.rate);
}

/// look for lost files now and then, away from the ui thread because a network drive can take seconds
fn find_missing(ed: &Editor, v: &mut View) {
    const EVERY: Duration = Duration::from_secs(3);
    if v.checked.is_some_and(|t| t.elapsed() < EVERY) {
        return;
    }
    v.checked = Some(Instant::now());
    let (p, ctx, missing) = (ed.p.clone(), ed.ctx.clone(), v.missing.clone());
    std::thread::spawn(move || {
        let gone = p.media.iter().filter(|m| !m.path.exists()).map(|m| m.path.clone()).collect();
        let mut old = missing.lock().unwrap();
        if *old != gone {
            *old = gone;
            ctx.request_repaint();
        }
    });
    ed.ctx.request_repaint_after(EVERY);
}

/// lines and boxes on top of the clips
fn overlay(ed: &Editor, v: &View, l: &Lanes, ui: &egui::Ui, ruler: Rect) {
    let paint = ui.painter().with_clip_rect(l.rect);
    let y = l.rect.y_range();
    for m in &ed.p.markers {
        let [r, g, b] = m.color;
        paint.vline(l.x(m.t), y, Stroke::new(1.0, egui::Color32::from_rgb(r, g, b).gamma_multiply(0.35)));
    }
    if let Some((a, b)) = ed.p.range {
        for f in [a, b] {
            paint.vline(l.x(f), y, Stroke::new(1.0, theme::DIM.gamma_multiply(0.6)));
        }
    }
    if let Some(r) = v.drag.as_ref().and_then(|d| d.rubber_band(l, ui)) {
        paint.rect(r, 0.0, theme::TEXT.gamma_multiply(0.08), Stroke::new(1.0, theme::DIM), egui::StrokeKind::Inside);
    }
    if let Some((id, f)) = v.cut
        && let Some((t, _)) = ed.p.find(id)
        && let Some(r) = l.rows(&ed.p).iter().find(|r| r.t == t)
    {
        paint.vline(l.x(f), r.top - 3.0..=r.bottom + 2.0, Stroke::new(1.5, theme::TEXT));
    }
    if let Some(f) = v.snap {
        paint.vline(l.x(f), y, Stroke::new(1.0, theme::SNAP));
    }
    if ed.p.duration() == 0 {
        let at = pos2(l.rect.center().x, l.main + (56.0 + MAIN) / 2.0);
        paint.text(at, egui::Align2::CENTER_CENTER, "Drag media here to start", egui::FontId::proportional(15.0), theme::DIM);
    }
    let x = l.x(v.head);
    let paint = ui.painter().with_clip_rect(ruler.union(l.rect));
    paint.vline(x, ruler.top() + 12.0..=l.rect.bottom(), Stroke::new(1.5, theme::ACCENT));
    let grip = Rect::from_center_size(pos2(x, ruler.top() + 7.0), vec2(9.0, 12.0));
    paint.rect_filled(grip, 2.0, theme::ACCENT);
}
