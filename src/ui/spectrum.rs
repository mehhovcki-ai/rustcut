//! The frequencies of a clip over time, and repairing them by painting: a cough, a phone, a chair.
use crate::audio::{Pcm, spectrogram};
use crate::model::*;
use crate::ui::inspector::{Num, number};
use crate::ui::widgets::{choice, clock, empty, icon_button, icons, readout};
use crate::ui::{Editor, keys, theme};
use eframe::egui::{
    self, Align2, ColorImage, CursorIcon, Painter, PointerButton, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, pos2,
    vec2,
};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// widest view of the tones in Hz
const LOW: f32 = 30.0;
const HIGH: f32 = 22000.0;
const RULER: f32 = 18.0;
const SCALE: f32 = 40.0;

#[derive(Clone, Copy, PartialEq, Default)]
enum Tool {
    #[default]
    Brush,
    Box,
    Lasso,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Look {
    /// seconds of the file at the left and right edge
    time: (f64, f64),
    hz: (f32, f32),
}

type Made = (Look, ColorImage);

#[derive(Default)]
pub struct State {
    clip: Option<Id>,
    look: Look,
    /// the picture, what it shows, and of which sound
    tex: Option<(TextureHandle, Look, usize)>,
    job: Option<(Receiver<Made>, Look, usize)>,
    tool: Tool,
    cure: Option<Cure>,
    /// how much quieter "Lower" makes it
    db: f32,
    /// radius of the brush in points
    brush: f32,
    /// what is being painted
    line: Vec<Pos2>,
}

impl State {
    /// another project is opened
    pub fn forget(&mut self) {
        self.clip = None;
    }
}

/// where seconds and Hz are on the screen
#[derive(Clone, Copy)]
struct Map {
    rect: Rect,
    look: Look,
}

impl Map {
    fn x(&self, t: f64) -> f32 {
        self.rect.left() + ((t - self.look.time.0) / (self.look.time.1 - self.look.time.0)) as f32 * self.rect.width()
    }
    fn y(&self, hz: f64) -> f32 {
        let (lo, hi) = (self.look.hz.0.ln(), self.look.hz.1.ln());
        self.rect.bottom() - ((hz.max(1.0) as f32).ln() - lo) / (hi - lo) * self.rect.height()
    }
    fn t(&self, x: f32) -> f64 {
        self.look.time.0 + ((x - self.rect.left()) / self.rect.width()) as f64 * (self.look.time.1 - self.look.time.0)
    }
    fn hz(&self, y: f32) -> f64 {
        let (lo, hi) = (self.look.hz.0.ln(), self.look.hz.1.ln());
        ((lo + (self.rect.bottom() - y) / self.rect.height() * (hi - lo)) as f64).exp()
    }
    fn at(&self, s: Spot) -> Pos2 {
        pos2(self.x(s[0]), self.y(s[1]))
    }
    fn spot(&self, p: Pos2) -> Spot {
        [self.t(p.x), self.hz(p.y)]
    }
}

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let all = ui.available_rect_before_wrap();
    let clip = {
        let has = |c: &&Clip| ed.p.media_of(c).is_some_and(|m| m.audio) && !c.freeze;
        let sel: Vec<&Clip> =
            ed.p.tracks.iter().filter(|t| !t.lock).flat_map(|t| &t.clips).filter(|c| ed.sel.contains(&c.id)).filter(has).collect();
        // the last one stays while something else is selected
        sel.first().copied().or_else(|| ed.p.clip(ed.spectrum.clip?).filter(has)).cloned()
    };
    let Some(c) = clip else {
        return empty(
            ui,
            all,
            icons::WAVEFORM,
            "Select a clip with sound to see its tones.",
            "Then paint over a cough or a phone to take it out.",
        );
    };
    let m = ed.p.media_of(&c).unwrap().clone();
    let part = c.part(ed.p.fps);
    let own = (part.0, part.1.min(m.dur).max(part.0 + 0.01));
    if ed.spectrum.clip != Some(c.id) {
        let s = &mut ed.spectrum;
        if s.db == 0.0 {
            (s.db, s.brush, s.cure) = (-12.0, 14.0, Some(Cure::Fill));
        }
        (s.clip, s.look, s.tex, s.job) = (Some(c.id), Look { time: own, hz: (LOW, HIGH) }, None, None);
        s.line.clear();
    }
    tools(ed, ui, &c, own);

    let area = Rect::from_min_max(pos2(all.left() + SCALE, ui.cursor().top()), all.max - vec2(0.0, RULER));
    if area.height() < 40.0 || area.width() < 60.0 {
        return;
    }
    let pcm = ed.bank.sound(&ed.p, &m, &c, false);
    let r = ui.interact(area, ui.scope_id().with("tones"), Sense::click_and_drag());
    navigate(ed, ui, &r, area, own);
    let map = Map { rect: area, look: ed.spectrum.look };
    picture(ed, ui, map, pcm);
    paint_over(ed, ui, &r, map, &c);
    scales(ui, map);

    // the playhead, and a click under the picture moves it
    let head = c.moment((ed.head() - c.start) as f64, ed.p.fps);
    let clip = ui.painter().with_clip_rect(area.with_max_y(all.bottom()));
    if (c.start..c.end()).contains(&ed.head()) {
        clip.vline(map.x(head), area.top()..=all.bottom(), Stroke::new(1.5, theme::accent()));
    }
    let bar = Rect::from_min_max(area.left_bottom(), pos2(area.right(), all.bottom()));
    let bar = ui.interact(bar, ui.scope_id().with("time"), Sense::click_and_drag());
    if let Some(p) = bar.interact_pointer_pos() {
        // with keyframes a moment can come several times, then the one closest to the playhead
        let (t, now) = (map.t(p.x).clamp(own.0, own.1), (ed.head() - c.start) as f64);
        let all = c.when(&[t], ed.p.fps).into_iter().map(|w| w.1);
        let Some(k) = all.min_by(|a, b| (a - now).abs().total_cmp(&(b - now).abs())) else { return };
        let to = c.start + (k.round() as i64).clamp(0, c.len - 1);
        if to != ed.head() {
            ed.scrub(to);
        }
    }
}

fn tools(ed: &mut Editor, ui: &mut Ui, c: &Clip, own: (f64, f64)) {
    let count = c.repairs.len();
    let s = &mut ed.spectrum;
    let mut whole = false;
    let mut back = false;
    ui.horizontal_wrapped(|ui| {
        for (tool, icon, name) in [
            (Tool::Brush, icons::PAINT_BRUSH, t!("Brush: paint over what should go")),
            (Tool::Box, icons::SELECTION, t!("Box: from here to there, between these tones")),
            (Tool::Lasso, icons::LASSO, t!("Lasso: draw around it")),
        ] {
            if icon_button(ui, icon, Some(s.tool == tool), name).on_hover_text(name).clicked() {
                s.tool = tool;
            }
        }
        ui.add_space(6.0);
        let (_, area) = ui.allocate_space(vec2(180.0, theme::BAR));
        let is = |i: usize| match s.cure {
            Some(Cure::Lower(_)) => i == 2,
            Some(Cure::Remove) => i == 1,
            _ => i == 0,
        };
        let all = [
            (crate::lang::text_in("place", "Fill"), t!("Put what is heard around it in its place"), is(0)),
            (t!("Remove"), t!("Take it out completely"), is(1)),
            (t!("Lower"), t!("Only make it quieter"), is(2)),
        ];
        if let Some(i) = choice(ui, area, &all) {
            s.cure = Some([Cure::Fill, Cure::Remove, Cure::Lower(s.db)][i]);
        }
        if let Some(Cure::Lower(_)) = s.cure {
            let (_, area) = ui.allocate_space(vec2(60.0, theme::ROW));
            let n = Num { min: -60.0, max: 24.0, slide: (-60.0, 24.0), log: false, step: 0.2, decimals: 0, unit: " dB" };
            if let Some(v) = number(ui, area, "", (s.db as f64, false), &n) {
                s.db = v as f32;
                s.cure = Some(Cure::Lower(s.db));
            }
        }
        if s.tool == Tool::Brush {
            let (_, area) = ui.allocate_space(vec2(60.0, theme::ROW));
            let n = Num { min: 2.0, max: 120.0, slide: (2.0, 120.0), log: false, step: 0.3, decimals: 0, unit: " px" };
            if let Some(v) = number(ui, area, "", (s.brush as f64, false), &n) {
                s.brush = v as f32;
            }
        }
        whole = icon_button(ui, icons::CORNERS_OUT, None, "Show the whole clip").on_hover_text(t!("Show the whole clip")).clicked();
        if count > 0 {
            back = ui.button(t!("Take all back")).on_hover_text(t!("Right click a single one to take only that back")).clicked();
            ui.weak(if count == 1 { t!("1 repair").into() } else { tf!("{count} repairs") });
        }
    });
    if whole {
        s.look = Look { time: own, hz: (LOW, HIGH) };
    }
    if back && let Some(c) = ed.edit().clip_mut(c.id) {
        c.repairs.clear();
    }
}

/// the wheel zooms into time, with Alt into the tones, the middle button moves
fn navigate(ed: &mut Editor, ui: &Ui, r: &egui::Response, area: Rect, own: (f64, f64)) {
    let look = &mut ed.spectrum.look;
    let map = Map { rect: area, look: *look };
    if let Some(p) = r.hover_pos() {
        let (wheel, zoom, alt) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.modifiers.alt));
        let by = if zoom != 1.0 { zoom } else { (wheel.y / 200.0).exp() };
        if by != 1.0 && alt {
            let mid = map.hz(p.y) as f32;
            let (lo, hi) = (mid * (look.hz.0 / mid).powf(1.0 / by), mid * (look.hz.1 / mid).powf(1.0 / by));
            if hi / lo > 1.3 {
                look.hz = (lo.max(LOW), hi.min(HIGH));
            }
        } else if by != 1.0 {
            let mid = map.t(p.x);
            let span = (look.time.1 - look.time.0) / by as f64;
            if span > 0.02 {
                look.time = (mid - (mid - look.time.0) / by as f64, mid + (look.time.1 - mid) / by as f64);
            }
        }
        if wheel.x != 0.0 {
            let d = -wheel.x as f64 / area.width() as f64 * (look.time.1 - look.time.0);
            look.time = (look.time.0 + d, look.time.1 + d);
        }
    }
    if r.dragged_by(PointerButton::Middle) {
        let d = r.drag_delta();
        let t = -d.x as f64 / area.width() as f64 * (look.time.1 - look.time.0);
        look.time = (look.time.0 + t, look.time.1 + t);
        let k = (look.hz.1 / look.hz.0).powf(d.y / area.height());
        if look.hz.0 * k >= LOW && look.hz.1 * k <= HIGH {
            look.hz = (look.hz.0 * k, look.hz.1 * k);
        }
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
    // stay on the clip
    let span = (look.time.1 - look.time.0).min(own.1 - own.0);
    let from = look.time.0.clamp(own.0, own.1 - span);
    look.time = (from, from + span);
}

/// The last picture is stretched to where it belongs until the exact one is ready.
fn picture(ed: &mut Editor, ui: &Ui, map: Map, pcm: Option<Arc<Pcm>>) {
    let s = &mut ed.spectrum;
    if let Some((rx, look, of)) = &s.job
        && let Ok((_, image)) = rx.try_recv()
    {
        s.tex = Some((ui.ctx().load_texture("tones", image, Default::default()), *look, *of));
        s.job = None;
    }
    let paint = ui.painter_at(map.rect);
    paint.rect_filled(map.rect, 0.0, theme::BACK);
    if let Some((tex, look, _)) = &s.tex {
        let old = Rect::from_min_max(pos2(map.x(look.time.0), map.y(look.hz.1 as f64)), pos2(map.x(look.time.1), map.y(look.hz.0 as f64)));
        paint.image(tex.id(), old, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), egui::Color32::WHITE);
    }
    let Some(pcm) = pcm else {
        ui.ctx().request_repaint_after(Duration::from_millis(200));
        return;
    };
    let of = Arc::as_ptr(&pcm) as usize;
    let fresh = s.tex.as_ref().is_some_and(|t| t.1 == map.look && t.2 == of);
    if fresh || s.job.is_some() {
        return;
    }
    let (tx, rx) = channel();
    let (look, ctx) = (map.look, ui.ctx().clone());
    let (w, h) = ((map.rect.width() as usize).clamp(16, 2400), (map.rect.height() as usize).clamp(16, 1200));
    std::thread::spawn(move || {
        let v = spectrogram(pcm.samples(), look.time, look.hz, w, h);
        let image = ColorImage::new([w, h], v.into_iter().map(theme::heat).collect());
        let _ = tx.send((look, image));
        ctx.request_repaint();
    });
    s.job = Some((rx, look, of));
}

fn paint_over(ed: &mut Editor, ui: &Ui, r: &egui::Response, map: Map, c: &Clip) {
    let paint = ui.painter_at(map.rect);
    let hover = r.hover_pos();
    // what is there already, the one under the mouse stands out
    let under = hover.map(|p| map.spot(p)).and_then(|s| c.repairs.iter().rposition(|x| x.area.at(s[0], s[1]) > 0.0));
    for (i, x) in c.repairs.iter().enumerate() {
        let line = Stroke::new(1.0, theme::TEXT.gamma_multiply(if under == Some(i) { 0.9 } else { 0.35 }));
        outline(&paint, map, &x.area, line);
    }
    let s = &mut ed.spectrum;
    let mut finished = None;
    if r.dragged_by(PointerButton::Primary) || r.drag_started_by(PointerButton::Primary) {
        if let Some(p) = r.interact_pointer_pos() {
            if s.line.is_empty() {
                s.line.extend(ui.input(|i| i.pointer.press_origin()));
            }
            let p = p.clamp(map.rect.min, map.rect.max);
            if s.line.last().is_none_or(|l| l.distance(p) > 2.0) {
                s.line.push(p);
            }
        }
    } else if r.clicked() && s.tool == Tool::Brush {
        s.line.extend(r.interact_pointer_pos());
        finished = Some(std::mem::take(&mut s.line));
    }
    if r.drag_stopped() {
        finished = Some(std::mem::take(&mut s.line));
    }
    let span = map.look.time.1 - map.look.time.0;
    let octaves = (map.look.hz.1 / map.look.hz.0).log2() as f64;
    let reach = [s.brush as f64 / map.rect.width() as f64 * span, s.brush as f64 / map.rect.height() as f64 * octaves];
    let area = |tool: Tool, l: &[Pos2]| -> Option<Area> {
        let (first, last) = (map.spot(*l.first()?), map.spot(*l.last()?));
        Some(match tool {
            Tool::Brush => Area::Brush(l.iter().map(|p| map.spot(*p)).collect(), reach),
            Tool::Box => Area::Box([first[0].min(last[0]), first[1].min(last[1])], [first[0].max(last[0]), first[1].max(last[1])]),
            Tool::Lasso if l.len() > 2 => Area::Lasso(l.iter().map(|p| map.spot(*p)).collect()),
            Tool::Lasso => return None,
        })
    };
    let strong = Stroke::new(1.5, theme::TEXT);
    if let Some(now) = area(s.tool, &s.line) {
        paint.extend(match &now {
            Area::Brush(..) => vec![Shape::line(s.line.clone(), Stroke::new(s.brush * 2.0, theme::TEXT.gamma_multiply(0.3)))],
            _ => vec![],
        });
        outline(&paint, map, &now, strong);
    }
    if let Some(p) = hover {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        if s.tool == Tool::Brush {
            paint.circle_stroke(p, s.brush, theme::edge(1.0));
            paint.circle_stroke(p, s.brush, Stroke::new(1.0, theme::TEXT));
        }
        let [t, hz] = map.spot(p);
        readout(ui.painter(), p, map.rect, format!("{}.{:02}  {}", clock(t), (t.fract() * 100.0) as u32, tone(hz)));
    }
    let made = finished.and_then(|l| area(s.tool, &l));
    let cure = s.cure.unwrap_or(Cure::Fill);
    if let Some(area) = made
        && let Some(c) = ed.edit().clip_mut(c.id)
    {
        c.repairs.push(Repair { area, cure });
    }
    // the menu has to remember what it was opened on
    let id = r.id.with("repair");
    if r.secondary_clicked() {
        ui.data_mut(|d| d.insert_temp(id, under));
    }
    r.context_menu(|ui| {
        let on: Option<usize> = ui.data(|d| d.get_temp(id)).flatten();
        if ui.add_enabled(on.is_some(), egui::Button::new(t!("Take this repair back"))).clicked()
            && let Some(c) = ed.edit().clip_mut(c.id)
        {
            c.repairs.remove(on.unwrap_or(0).min(c.repairs.len() - 1));
        }
        ui.weak(tf!("Wheel: closer. {} and wheel: closer to a tone. Middle button: move", keys::ALT));
    });
}

fn outline(paint: &Painter, map: Map, area: &Area, line: Stroke) {
    match area {
        Area::Box(a, b) => drop(paint.rect_stroke(Rect::from_two_pos(map.at(*a), map.at(*b)), 0.0, line, StrokeKind::Middle)),
        Area::Lasso(p) => drop(paint.add(Shape::closed_line(p.iter().map(|s| map.at(*s)).collect(), line))),
        Area::Brush(p, r) => {
            let at: Vec<Pos2> = p.iter().map(|s| map.at(*s)).collect();
            let radius = map.x(p[0][0] + r[0]) - map.x(p[0][0]);
            paint.circle_stroke(at[0], radius, line);
            if at.len() > 1 {
                paint.circle_stroke(at[at.len() - 1], radius, line);
                paint.add(Shape::line(at, line));
            }
        }
    }
}

fn tone(hz: f64) -> String {
    if hz < 1000.0 { tf!("{hz:.0} Hz") } else { tf!("{:.1} kHz", hz / 1000.0) }
}

fn scales(ui: &Ui, map: Map) {
    let paint = ui.painter();
    let mut last = f32::MAX;
    for hz in [50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0, 20000.0] {
        let y = map.y(hz);
        if map.rect.y_range().contains(y) && last - y > 14.0 {
            let name = if hz < 1000.0 { format!("{hz}") } else { tf!("{}k", hz / 1000.0) };
            paint.text(pos2(map.rect.left() - 5.0, y), Align2::RIGHT_CENTER, name, theme::SMALL, theme::DIM);
            last = y;
        }
    }
    let span = map.look.time.1 - map.look.time.0;
    let room = (map.rect.width() / 70.0).max(1.0) as f64;
    let steps = [0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 300.0, 900.0, 3600.0];
    let step = steps.into_iter().find(|s| span / s <= room).unwrap_or(7200.0);
    let mut t = (map.look.time.0 / step).ceil() * step;
    while t < map.look.time.1 {
        let x = map.x(t);
        paint.vline(x, map.rect.bottom()..=map.rect.bottom() + 4.0, Stroke::new(1.0, theme::DIM));
        let name = if step < 1.0 { format!("{}.{:02}", clock(t + 1e-6), ((t + 1e-6).fract() * 100.0) as u32) } else { clock(t + 1e-6) };
        if x + 40.0 < map.rect.right() {
            paint.text(pos2(x + 3.0, map.rect.bottom() + 9.0), Align2::LEFT_CENTER, name, theme::SMALL, theme::DIM);
        }
        t += step;
    }
}
