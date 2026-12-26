mod clips;
mod drag;
mod headers;
mod line;
mod menu;
mod overview;
mod ruler;
mod speed;

pub use clips::{thumbs, wave};
pub use drag::Level;
pub use menu::colors;

use crate::lock::Mutex;
use crate::model::*;
use crate::ui::transport::timecode;
use crate::ui::widgets::{self, icon_button, icons, item, tip};
use crate::ui::{Action, Editor, theme, tutorial};
use drag::Drag;
use eframe::egui::{self, Pos2, Rect, Response, Sense, Stroke, pos2, vec2};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// width of the track headers, in a normal and in a narrow panel
const HEAD: [f32; 2] = [88.0, 34.0];
/// strip with the whole project, left out when the panel is low
const STRIP: f32 = 25.0;
const RULER: f32 = 26.0;
/// room above and below the tracks, a clip dropped there gets a new track
const SPACE: f32 = 30.0;
/// between the video and the audio tracks
const GAP: f32 = 6.0;
/// how much taller the main track is than its height says
const MAIN: f32 = 20.0;
const TALL: f32 = 100.0;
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
    /// how long everything was when no button was down the last time, and whether all of it was in view
    all: (i64, bool),
    drag: Option<Drag>,
    /// where the snap line goes
    snap: Option<i64>,
    /// what was selected one frame ago
    sel: BTreeSet<Id>,
    /// `Lanes::tall` one frame ago
    tall: Option<usize>,
    /// clip under the mouse
    hover: Option<Id>,
    /// clip that gets the effect that is held over it
    target: Option<Id>,
    /// clip the right click menu was opened on, and the keyframe
    menu: Option<Id>,
    menu_key: Option<i64>,
    /// track and frame it was opened at
    menu_at: Option<(usize, i64)>,
    rename: Option<(usize, String)>,
    /// marker that is being edited, where, and whether its name still has to take the keyboard
    marker: Option<(Mark, Pos2, bool)>,
    /// clip and frame where the blade would cut
    cut: Option<(Id, i64)>,
    /// value that is being dragged, shown next to the mouse
    note: Option<String>,
    /// moving the mouse over clips shows their frames in the player
    skim: bool,
    /// the clip that shows the file under the mouse instead of its own, as long as Alt is down
    swap: Option<Id>,
    /// `ed.p` holds something from the library that was not let go yet
    dropping: bool,
    /// it was let go just now, on a track that may be new and half out of sight
    dropped: bool,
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
    /// the track of a clip whose sounds are looked for is higher, they have to be seen
    tall: Option<usize>,
}

impl Lanes {
    fn new(ed: &Editor, v: &View, rect: Rect) -> Lanes {
        let tall = ed.p.tracks.iter().position(|t| t.clips.iter().any(|c| ed.searched(c)));
        Lanes { rect, scale: ed.scale, scroll: ed.scroll, main: rect.center().y - (56.0 + MAIN) / 2.0 - v.y, tall }
    }
    fn x(&self, frame: i64) -> f32 {
        self.rect.left() + ((frame as f64 - self.scroll) * self.scale as f64) as f32
    }
    fn frame(&self, x: f32) -> f64 {
        self.scroll + ((x - self.rect.left()) / self.scale) as f64
    }
    /// All tracks from top to bottom: the last video track first, the main track, those for backgrounds, then the audio tracks.
    fn rows(&self, p: &Project) -> Vec<Row> {
        let mut out = Vec::with_capacity(p.tracks.len());
        let high = |t: usize| if self.tall == Some(t) { p.tracks[t].height.max(TALL) } else { p.tracks[t].height };
        let mut top = self.main;
        let video = p.of_kind(TrackKind::Video);
        for &t in video.iter().skip(1) {
            let low = top - line::room(&p.tracks[t]);
            out.push(Row { t, top: low - high(t), bottom: low });
            top = low - high(t);
        }
        out.reverse();
        let mut y = self.main;
        if let Some(&t) = video.first() {
            out.push(Row { t, top: y, bottom: y + high(t) + MAIN });
            y += high(t) + MAIN + line::room(&p.tracks[t]);
        }
        for t in p.under() {
            out.push(Row { t, top: y, bottom: y + high(t) });
            y += high(t) + line::room(&p.tracks[t]);
        }
        y += GAP;
        for t in p.of_kind(TrackKind::Audio) {
            out.push(Row { t, top: y, bottom: y + high(t) });
            y += high(t) + line::room(&p.tracks[t]);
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

/// Tracks, clips, ruler and playhead.
pub fn show(ed: &mut Editor, ui: &mut egui::Ui) {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| inside(ed, ui));
}

fn inside(ed: &mut Editor, ui: &mut egui::Ui) {
    let id = egui::Id::unique("timeline");
    let mut v = ui.data_mut(|d| d.remove_temp::<View>(id)).unwrap_or_default();
    toolbar(ed, ui);
    crate::ui::lines::line(ed, ui);
    crate::ui::alike::bar(ed, ui);

    let all = ui.available_rect_before_wrap();
    ui.allocate_rect(all, Sense::hover());
    let strip = if all.height() > 220.0 { STRIP } else { 0.0 };
    let corner = pos2(all.left() + HEAD[(all.width() < 420.0) as usize], all.top() + strip + RULER);
    let rect = Rect::from_min_max(corner, all.max);
    let above = Rect::from_min_max(pos2(corner.x, all.top() + strip), pos2(all.right(), corner.y));
    let whole = Rect::from_min_max(pos2(corner.x, all.top()), pos2(all.right(), all.top() + (strip - 3.0).max(0.0)));
    let heads = Rect::from_min_max(pos2(all.left(), corner.y), pos2(corner.x, all.bottom()));
    let sense = Sense::CLICK | Sense::DRAG;
    let bar = ui.interact(above, id.with("ruler"), sense);
    let area = ui.interact(rect, id.with("lanes"), sense);
    let strip = ui.interact(whole, id.with("strip"), sense);

    tutorial::spot(ui, "ruler", above);

    navigate(ed, &mut v, ui, all, rect);
    let l = Lanes::new(ed, &v, rect);
    v.note = None;
    overview::input(ed, &mut v, &l, ui, &strip);
    let bar = ruler::input(ed, &mut v, &l, ui, bar);
    drag::begin(ed, &mut v, &l, ui, &area);
    drag::from_library(ed, &mut v, &l, ui, &area);
    drag::update(ed, &mut v, &l, ui);
    area.context_menu(|ui| menu::show(ed, &mut v, ui));
    skim(ed, &v, &l, &area);
    keep_head_visible(ed, &mut v, rect);
    find_missing(ed, &mut v);

    // everything above may have moved things, so the picture is drawn from fresh numbers
    let l = Lanes::new(ed, &v, rect);
    headers::show(ed, &mut v, &l, ui, heads);
    ui.painter().rect_filled(rect, 0.0, theme::BACK);
    crate::ui::library::materials::refresh(ed);
    clips::paint(ed, &v, &l, ui);
    line::heads(ed, &l, ui, heads);
    line::show(ed, &mut v, &l, ui);
    out_of_sight(ed, &mut v, &l, ui, heads);
    ruler::paint(ed, &v, &l, ui, above);
    overview::paint(ed, &v, &l, ui, whole);
    ruler::edit_marker(ed, &mut v, &bar);
    overlay(ed, &v, &l, ui, above);
    ui.data_mut(|d| d.insert_temp(id, v));
}

/// A 3D scene brings five tracks at once, and nothing else says that there are more than one sees. A button at the end of the
/// heads counts those with something on them and goes there.
fn out_of_sight(ed: &Editor, v: &mut View, l: &Lanes, ui: &mut egui::Ui, heads: Rect) {
    let rows = l.rows(&ed.p);
    let full = |r: &&Row| !ed.p.tracks[r.t].clips.is_empty();
    let up = rows.iter().filter(full).filter(|r| (r.top + r.bottom) / 2.0 < l.rect.top()).count();
    let down = rows.iter().filter(full).filter(|r| (r.top + r.bottom) / 2.0 > l.rect.bottom()).count();
    let wide = heads.width() - 4.0;
    let places = [
        (up, icons::ARROW_UP, heads.top() - RULER + 1.0, true, f32::MIN),
        (down, icons::ARROW_DOWN, heads.bottom() - RULER + 1.0, false, f32::MAX),
    ];
    for (n, sign, y, above, to) in places.into_iter().filter(|p| p.0 > 0) {
        let rect = Rect::from_min_size(pos2(heads.left(), y), vec2(wide, RULER - 3.0));
        let tip = match above {
            true if n == 1 => t!("1 more track above").into(),
            true => tf!("{n} more tracks above"),
            false if n == 1 => t!("1 more track below").into(),
            false => tf!("{n} more tracks below"),
        };
        if ui.push_id(above, |ui| widgets::toggle(ui, rect, sign, &n.to_string(), false)).inner.on_hover_text(tip).clicked() {
            v.y = to; // `navigate` knows where that ends
            ui.ctx().request_repaint();
        }
    }
}

/// What does not fit into a narrow panel goes into the menu at the end, the least used first.
fn toolbar(ed: &mut Editor, ui: &mut egui::Ui) {
    use Action::*;
    const WIDE: f32 = 33.0;
    let (any, some) = (!ed.sel.is_empty(), ed.p.end() > 0);
    let (undo, redo, blade) = (ed.can_undo(), ed.can_redo(), ed.blade);
    let (link, snap, magnetic) = (ed.p.linked, ed.snap, ed.p.magnetic);
    // action, icon, how early it is left out, enabled, lit
    let left = [
        (Select, icons::CURSOR, 1, true, Some(!blade)),
        (Blade, icons::KNIFE, 2, true, Some(blade)),
        (Undo, icons::ARROW_U_UP_LEFT, 3, undo, None),
        (Redo, icons::ARROW_U_UP_RIGHT, 8, redo, None),
        (Split, icons::SCISSORS, 0, some, None),
        (TrimStart, icons::ALIGN_LEFT_SIMPLE, 9, some, None),
        (TrimEnd, icons::ALIGN_RIGHT_SIMPLE, 10, some, None),
        (Delete, icons::TRASH, 4, any, None),
        (Freeze, icons::SNOWFLAKE, 13, some, None),
        (Marker, icons::FLAG_PENNANT, 12, true, None),
    ];
    let right = [
        (ZoomFit, icons::ARROWS_HORIZONTAL, 5, some, None),
        (ZoomIn, icons::MAGNIFYING_GLASS_PLUS, 14, true, None),
        (ZoomOut, icons::MAGNIFYING_GLASS_MINUS, 15, true, None),
        (Link, icons::LINK_SIMPLE_HORIZONTAL, 11, true, Some(link)),
        (Snap, icons::ARROW_LINE_RIGHT, 7, true, Some(snap)),
        (Magnetic, icons::MAGNET_STRAIGHT, 6, true, Some(magnetic)),
        (ScrubSound, icons::EAR, 16, true, Some(ed.settings.scrub_sound)),
    ];
    // one place is for the menu, or for the space between the groups when everything fits
    let room = (ui.available_width() / WIDE) as i32 - 1;
    let count = (left.len() + right.len()) as i32;
    let room = room.min(count);
    let gap = |ui: &mut egui::Ui| ui.add_space(if room == count { 14.0 } else { 0.0 });
    // what everybody looks for first has its word on it, the others have to do with their signs
    let words = ui.available_width() > (count + 4) as f32 * WIDE;
    let button = |ed: &mut Editor, ui: &mut egui::Ui, (a, icon, order, on, lit): (Action, &str, i32, bool, Option<bool>)| {
        if order < room {
            let draw = |ui: &mut egui::Ui| match a {
                Split if words => {
                    let word = crate::lang::text_in("timeline", "Split");
                    let rect = ui.allocate_space(vec2(widgets::toggle_room(ui, word, 66.0), theme::BAR)).1;
                    widgets::toggle(ui, rect, icon, word, false)
                }
                _ => icon_button(ui, icon, lit, a.name()),
            };
            let r = ui.add_enabled_ui(on, draw).inner;
            tutorial::spot(ui, a.info().0, r.rect);
            let tip = tip(ed, a);
            if r.on_hover_text(&tip).on_disabled_hover_text(&tip).clicked() {
                ed.act(a);
            }
        }
    };
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = WIDE - 30.0;
        for (i, b) in left.into_iter().enumerate() {
            // tools, undo, cutting, the rest
            if [2, 4, 7].contains(&i) {
                gap(ui);
            }
            button(ed, ui, b);
        }
        if room < count {
            let more = icon_button(ui, icons::DOTS_THREE, None, "More").on_hover_text(t!("More"));
            egui::Popup::menu(&more).show(|ui| {
                ui.set_min_width(230.0);
                for (a, _, order, on, lit) in left.into_iter().chain(right.into_iter().rev()) {
                    if order >= room {
                        ui.scope(|ui| {
                            if lit == Some(true) {
                                ui.visuals_mut().widgets.inactive.weak_bg_fill = theme::ON;
                            }
                            item(ed, ui, a, on);
                        });
                    }
                }
            });
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            button(ed, ui, right[0]);
            button(ed, ui, right[1]);
            if room == count && ui.available_width() > 5.0 * WIDE + 130.0 {
                let mut scale = ed.scale;
                ui.spacing_mut().slider_width = 120.0;
                let least = smallest(&ed.p, ui.ctx().content_rect().width()).min(scale);
                let zoom = egui::Slider::new(&mut scale, least..=*ZOOM.end()).logarithmic(true).show_value(false).trailing_fill(false);
                if widgets::slider(ui, zoom).on_hover_text(t!("Zoom")).changed() {
                    ed.zoom(scale / ed.scale);
                }
            }
            button(ed, ui, right[2]);
            gap(ui);
            right[3..].iter().for_each(|b| button(ed, ui, *b));
        });
    });
    ui.add_space(1.0);
}

/// The furthest zoom out that still helps: the project takes half the width, an empty one shows 20 seconds.
fn smallest(p: &Project, width: f32) -> f32 {
    let len = (p.end() as f64).max(p.fps.f64() * 10.0) as f32;
    (width / (2.0 * len)).clamp(*ZOOM.start(), *ZOOM.end())
}

/// How far `len` frames can scroll when `wide` of them fit: not at all when everything is in view, else
/// until a little room is left after the last clip.
fn furthest(len: f64, wide: f64) -> f64 {
    if len <= wide { 0.0 } else { len - wide * 0.85 }
}

#[test]
fn scrolling_ends_with_the_project() {
    assert_eq!(furthest(1700.0, 2300.0), 0.0);
    assert_eq!(furthest(0.0, 100.0), 0.0);
    assert_eq!(furthest(1000.0, 100.0), 915.0);
}

/// wheel, zoom and "fit"
fn navigate(ed: &mut Editor, v: &mut View, ui: &egui::Ui, all: Rect, rect: Rect) {
    let len = ed.p.end() as f64;
    if ed.zoom_fit {
        ed.zoom_fit = false;
        ed.scroll = 0.0;
        if len > 0.0 {
            ed.scale = ((rect.width() - 40.0).max(50.0) / len as f32).clamp(*ZOOM.start(), *ZOOM.end());
        }
    }
    if ed.scale < v.scale {
        // only when zooming out, a cut that makes the project shorter must not move the view
        ed.scale = ed.scale.max(smallest(&ed.p, rect.width()).min(v.scale));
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
            ed.scale = (ed.scale * zoom).clamp(smallest(&ed.p, rect.width()).min(ed.scale), *ZOOM.end());
            ed.scroll = under - (x / ed.scale) as f64;
        }
        if wheel.x != 0.0 {
            ed.scroll -= (wheel.x / ed.scale) as f64;
        }
        v.y -= wheel.y;
    }
    // Whoever saw everything still does when something is added at the end: it would lie outside, as if nothing had happened.
    if !ui.input(|i| i.pointer.any_down()) {
        let end = ed.p.end();
        let seen = |ed: &Editor| ed.scroll < 1.0 && end as f64 <= (rect.width() / ed.scale) as f64;
        if v.all.1 && end > v.all.0 && !seen(ed) {
            ed.zoom_fit = true;
            ed.ctx.request_repaint();
        }
        v.all = (end, end > 0 && (seen(ed) || ed.zoom_fit));
    }
    ed.scroll = ed.scroll.clamp(0.0, furthest(len, (rect.width() / ed.scale) as f64));
    v.scale = ed.scale;
    let lanes = Lanes::new(ed, &View::default(), rect);
    let rows = lanes.rows(&ed.p);
    let above = rows.first().map_or(0.0, |r| r.top - SPACE - rect.top());
    let below = line::end(&ed.p, &lanes) + SPACE - rect.bottom();
    if v.sel != ed.sel {
        v.sel = ed.sel.clone();
        // something new, or chosen in the player: its track comes into view. What is clicked here must not run away
        let chosen = |r: &&Row| ed.p.tracks[r.t].clips.iter().any(|c| ed.sel.contains(&c.id));
        let seen = ui.rect_contains_pointer(all) && !v.dropped;
        for r in rows.iter().rev().filter(chosen).filter(|_| !seen) {
            v.y = v.y.max(r.bottom + 4.0 - rect.bottom()).min(r.top - 4.0 - rect.top());
        }
    }
    v.dropped = false;
    if v.tall != lanes.tall {
        v.tall = lanes.tall;
        // it has just grown
        for r in rows.iter().filter(|r| v.tall == Some(r.t)) {
            v.y = v.y.max(r.bottom + 4.0 - rect.bottom()).min(r.top - 4.0 - rect.top());
        }
    }
    v.y = v.y.clamp(above.min(0.0), below.max(0.0));
}

/// tell the player which frame is under the mouse
fn skim(ed: &mut Editor, v: &View, l: &Lanes, area: &Response) {
    let on = v.skim && v.drag.is_none() && !v.dropping && v.hover.is_some() && ed.rate == 0.0;
    let to = area.hover_pos().filter(|_| on).map(|pos| l.frame(pos.x).floor() as i64);
    if to != ed.skim {
        ed.skim = to;
        ed.ctx.request_repaint();
    }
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
        let gone = p.media.iter().filter(|m| !m.is_line() && !m.path.exists()).map(|m| m.path.clone()).collect();
        let mut old = missing.lock().unwrap();
        if *old != gone {
            *old = gone;
            ctx.request_repaint();
        }
    });
    ed.ctx.request_repaint_after(EVERY);
}

/// What the video does not show and play any more, like the rest of the music, is darker.
fn behind_the_end(p: &Project, paint: &egui::Painter, rect: Rect, x: impl Fn(i64) -> f32) {
    let (end, all) = (p.duration(), p.end());
    if 0 < end && end < all {
        paint.rect_filled(Rect::from_x_y_ranges(x(end)..=x(all), rect.y_range()), 0.0, theme::BACK.gamma_multiply(0.6));
        paint.vline(x(end), rect.y_range(), Stroke::new(1.0, theme::DIM.gamma_multiply(0.6)));
    }
}

/// lines and boxes on top of the clips
fn overlay(ed: &Editor, v: &View, l: &Lanes, ui: &egui::Ui, ruler: Rect) {
    let paint = ui.painter().with_clip_rect(l.rect);
    let y = l.rect.y_range();
    for m in &ed.p.markers {
        paint.vline(l.x(m.t), y, Stroke::new(1.0, ruler::color(m.color).gamma_multiply(0.35)));
    }
    if let Some((a, b)) = ed.p.range {
        for f in [a, b] {
            paint.vline(l.x(f), y, Stroke::new(1.0, theme::DIM.gamma_multiply(0.6)));
        }
    }
    behind_the_end(&ed.p, &paint, l.rect, |f| l.x(f));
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
        paint.vline(l.x(f), y, Stroke::new(1.0, theme::KEY));
    }
    if let Some(f) = ed.skim {
        paint.vline(l.x(f), y, Stroke::new(1.0, theme::TEXT.gamma_multiply(0.6)));
    }
    if ed.p.end() == 0 {
        let at = pos2(l.rect.center().x, l.main + (56.0 + MAIN) / 2.0);
        paint.text(at, egui::Align2::CENTER_CENTER, t!("Drag media here to start"), theme::BODY, theme::DIM);
    }
    let x = l.x(v.head);
    let paint = ui.painter().with_clip_rect(ruler.union(l.rect));
    paint.vline(x, l.rect.y_range(), theme::edge(1.5));
    paint.vline(x, ruler.top() + 12.0..=l.rect.bottom(), Stroke::new(1.5, theme::accent()));
    if ruler.expand(2.0).x_range().contains(x) {
        let r = tag(ruler, x);
        ui.painter().rect_filled(r, theme::ROUND, theme::accent());
        let time = timecode(ed.p.fps, v.head);
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, time, theme::strong(theme::SMALL.size), theme::BACK);
    }
    if let Some((text, pos)) = v.note.clone().zip(ui.input(|i| i.pointer.latest_pos())) {
        widgets::readout(ui.painter(), pos, ruler.union(l.rect), text);
    }
}

/// The playhead carries the time it stands on. This is the place for it, whole at both ends of the ruler.
fn tag(ruler: Rect, x: f32) -> Rect {
    let size = vec2(72.0, 16.0);
    Rect::from_min_size(pos2((x - size.x / 2.0).min(ruler.right() - size.x).max(ruler.left()), ruler.top()), size)
}
