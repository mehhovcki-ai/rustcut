pub mod draw;
pub mod handles;
pub mod mask;
mod meter;
pub mod pipette;
#[cfg(test)]
mod tests;
mod vertical;

use crate::model::Id;
use crate::ui::widgets::{self, big, drop_frame, icons};
use crate::ui::{Action, Editor, library, theme, transport};
use eframe::egui::{self, Color32, CursorIcon, PointerButton, Rect, Sense, Vec2, ViewportCommand, pos2, vec2};
use eframe::{egui_wgpu, wgpu};
use handles::{Drag, View};

/// what the view menu puts over the picture
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Overlay {
    pub thirds: bool,
    pub safe: bool,
    /// what a phone would show of it
    pub tall: bool,
    pub vertical: vertical::Zones,
    /// the sound level at the right edge
    pub meter: bool,
}

/// How the finished picture gets from our renderer into egui, and how the user looks at it.
pub struct Screen {
    pub state: egui_wgpu::RenderState,
    id: Option<egui::TextureId>,
    size: (u32, u32),
    /// 1 fits the space there is
    zoom: f32,
    pan: Vec2,
    drag: Option<Drag>,
    level: [meter::Level; 2],
    /// what the window was last told
    full: bool,
    quality: PlaybackQuality,
}

impl Screen {
    pub fn new(state: egui_wgpu::RenderState) -> Screen {
        Screen {
            state,
            id: None,
            size: (0, 0),
            zoom: 1.0,
            pan: Vec2::ZERO,
            drag: None,
            level: Default::default(),
            full: false,
            quality: Default::default(),
        }
    }

    /// draw frame `head` and return the texture that shows it
    pub fn draw(&mut self, ed: &mut Editor, head: i64) -> egui::TextureId {
        let wanted = ed.settings.preview_height.clamp(144, 4320).min(ed.p.h);
        let limit = if ed.settings.low_memory && ed.rate != 0.0 { wanted.min(360) } else { wanted };
        let adaptive = ed.settings.adaptive_preview && ed.rate == 1.0;
        let (h, changed) = self.quality.observe(limit, adaptive.then_some(head), ed.p.fps.f64());
        if changed {
            ed.say(format!("Playback fell behind. Preview lowered to {h}p until you pause"));
        }
        let size = ((ed.p.w * h / ed.p.h).max(2) / 2 * 2, h / 2 * 2);
        let trial = ed.trial.take();
        ed.tried = trial.is_some();
        let p = trial.unwrap_or(ed.p.clone());
        let ready = ed.renderer.draw(&p, head, size, false);
        if !ready {
            ed.ctx.request_repaint_after(std::time::Duration::from_millis(8)); // a decoder is still busy
        }
        if self.id.is_none() || self.size != size {
            let view = ed.renderer.target.create_view(&Default::default());
            let mut r = self.state.renderer.write();
            if let Some(old) = self.id.take() {
                r.free_texture(&old);
            }
            self.id = Some(r.register_native_texture(&self.state.device, &view, wgpu::FilterMode::Linear));
            self.size = size;
        }
        crate::ui::inspector::effects::update_scopes(ed, &self.state);
        crate::ui::inspector::effects::update_gallery(ed, &self.state, head, ready);
        self.id.unwrap()
    }
}

/// The picture at the playhead, and handles to move the selected clip.
pub fn show(ed: &mut Editor, screen: &mut Screen, ui: &mut egui::Ui) {
    if ed.fullscreen != screen.full {
        screen.full = ed.fullscreen;
        ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(ed.fullscreen));
    }
    let all = ui.available_rect_before_wrap();
    ui.painter().rect_filled(all, 0.0, theme::BACK);
    let area = if ed.overlay.meter && !ed.fullscreen { all.with_max_x(all.max.x - meter::WIDTH) } else { all };
    let painter = ui.painter_at(area);
    let size = vec2(ed.p.w as f32, ed.p.h as f32);
    // a little air, so handles at the edge of the picture can be seen and held
    let air = if ed.fullscreen { 0.0 } else { 16.0 };
    let fit = ((area.size() - Vec2::splat(air)) / size).min_elem().max(0.001);
    if ed.p.end() == 0 && !ed.fullscreen && ed.draw.tool.is_none() && ed.layouts.open.is_none() {
        screen.drag = None;
        empty(ed, ui, area);
        return;
    }
    if ed.fullscreen {
        screen.drag = None;
        let head = shown(ed);
        let tex = screen.draw(ed, head);
        picture(&painter, tex, Rect::from_center_size(area.center(), size * fit));
        meter::show(ed, &mut screen.level, ui, all);
        fullscreen_bar(ed, ui, area);
        return;
    }

    let r = ui.interact(area, ui.scope_id().with("picture"), Sense::click_and_drag());
    let by = ui.input(|i| i.zoom_delta()).sqrt(); // a full step of the wheel is a lot
    if by != 1.0
        && let Some(at) = r.hover_pos()
    {
        // 5% to 1600%, and the spot under the mouse stays where it is
        let now = fit * screen.zoom * ui.ctx().pixels_per_point();
        let by = (now * by).clamp(now.min(0.05), now.max(16.0)) / now;
        screen.zoom *= by;
        screen.pan = (at - area.center()) * (1.0 - by) + screen.pan * by;
    }
    if r.dragged_by(PointerButton::Middle) {
        screen.pan += r.drag_delta();
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
    let k = fit * screen.zoom;
    let most = ((size * k + area.size()) / 2.0 - Vec2::splat(40.0)).max(Vec2::ZERO);
    screen.pan = screen.pan.clamp(-most, most);
    let view = View { canvas: Rect::from_center_size(area.center() + screen.pan, size * k), k, head: ed.head(), pick: true };

    let picking = pipette::edit(ed, &r, view, ui);
    let drawing = !picking && draw::edit(ed, &r, view, ui);
    draw::whole(ed);
    if !picking && !drawing && !mask::edit(ed, &r, view, ui) && handles::edit(ed, &mut screen.drag, &r, view, ui) {
        (screen.zoom, screen.pan) = (1.0, Vec2::ZERO);
    }
    let head = shown(ed);
    let tex = screen.draw(ed, head);
    picture(&painter, tex, view.canvas);
    if !drawing && !picking && ed.masking.on.is_none() && !ed.cropping {
        crate::ui::inspector::effects::comparison(ed, &painter, view.canvas);
    }
    handles::overlays(ed.overlay, view.canvas, &painter);
    pipette::first_guess(ed);
    draw::dropped(ed, &r, view, &painter);
    crate::ui::layouts::fields(ed, &r, view, ui, &painter);
    if picking {
        pipette::paint(ed, &r, view, &painter);
        return;
    }
    if drawing {
        draw::paint(ed, &r, view, area, &painter);
        return;
    }
    // handles are for the picture at the playhead
    if (ed.skim.is_none() || ed.rate != 0.0) && !mask::paint(ed, view, area, ui, &painter) {
        handles::paint(ed, &screen.drag, view, area, ui, &painter);
    }

    if screen.zoom != 1.0 || screen.pan != Vec2::ZERO {
        let text = format!("{:.0}%", k * ui.ctx().pixels_per_point() * 100.0);
        let spot = Rect::from_min_size(area.min + vec2(8.0, 8.0), vec2(56.0, theme::ROW));
        if ui.put(spot, egui::Button::new(text)).on_hover_text("Fit the picture again").clicked() {
            (screen.zoom, screen.pan) = (1.0, Vec2::ZERO);
        }
    }
    crate::ui::record::overlay(ed, &painter, area);
    if ed.capture {
        let on = screen.drag.as_ref().is_some_and(|d| d.recording());
        let words = if on { "Recording" } else { "Drag, turn or scale a clip to record how it moves" };
        let text = painter.layout_no_wrap(words.into(), theme::BODY, theme::TEXT);
        let back = Rect::from_min_size(pos2(area.center().x - text.size().x / 2.0 - 15.0, area.min.y + 8.0), text.size() + vec2(30.0, 8.0));
        painter.rect_filled(back, theme::ROUND, theme::BACK.gamma_multiply(0.8));
        let dot = pos2(back.left() + 12.0, back.center().y);
        painter.circle(dot, 4.5, if on { theme::BAD } else { Color32::TRANSPARENT }, egui::Stroke::new(1.5, theme::BAD));
        painter.galley(pos2(back.left() + 24.0, back.top() + 4.0), text, theme::TEXT);
    }
    crate::ui::music::overlay(ed, &painter, area);
    meter::show(ed, &mut screen.level, ui, all);
}

/// Nothing to see yet, so say how to begin. Files dropped anywhere in the window land on the timeline.
fn empty(ed: &mut Editor, ui: &mut egui::Ui, area: Rect) {
    let r = ui.interact(area, ui.scope_id().with("drop"), Sense::hover());
    let over = r.dnd_hover_payload::<Id>().is_some() || ui.input(|i| !i.raw.hovered_files.is_empty());
    drop_frame(ui, area.shrink(16.0), over);
    if let Some(m) = r.dnd_release_payload::<Id>() {
        library::media::add(ed, *m);
        return;
    }
    // what was imported before waits in the bin
    let first = ed.p.media.is_empty();
    let text = if first { "Drop videos, pictures or music here" } else { "Drag something from the left here" };
    widgets::empty(ui, area.translate(vec2(0.0, -20.0)), icons::FILM_STRIP, text, "The first video sets the size and frame rate");
    let button = Rect::from_center_size(area.center() + vec2(0.0, 44.0), vec2(96.0, theme::BAR));
    if ui.put(button, big("Import")).on_hover_text("Choose files on this computer").clicked() {
        ed.act(Action::Import);
    }
}

/// the frame under the mouse in the timeline goes before the playhead
fn shown(ed: &Editor) -> i64 {
    ed.skim.filter(|_| ed.rate == 0.0).unwrap_or_else(|| ed.head())
}

fn picture(painter: &egui::Painter, tex: egui::TextureId, at: Rect) {
    painter.image(tex, at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// the transport comes up while the mouse moves
fn fullscreen_bar(ed: &mut Editor, ui: &mut egui::Ui, area: Rect) {
    const STAY: f32 = 2.0;
    let bar = Rect::from_min_max(pos2(area.min.x, area.max.y - 40.0), area.max);
    let (idle, at) = ui.input(|i| (i.pointer.time_since_last_movement(), i.pointer.latest_pos()));
    let used = at.is_some_and(|p| bar.contains(p)) || egui::Popup::is_any_open(ui.ctx()) || ui.ctx().text_edit_focused();
    if idle > STAY && !used {
        ui.ctx().set_cursor_icon(CursorIcon::None);
        return;
    }
    ui.ctx().request_repaint_after_secs(STAY - idle.min(STAY) + 0.05);
    ui.painter().rect_filled(bar, 0.0, theme::PANEL);
    ui.scope_builder(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(8.0, 2.0))), |ui| transport::show(ed, ui));
}

/// Compare distinct frames that reached the preview with the advancing audio clock. Extra repaints
/// of the same frame do not count as successful playback. Seeking starts a new measurement.
#[derive(Default)]
struct PlaybackQuality {
    last: Option<i64>,
    elapsed: i64,
    shown: i64,
    height: u32,
    requested: u32,
}

impl PlaybackQuality {
    fn observe(&mut self, requested: u32, at: Option<i64>, fps: f64) -> (u32, bool) {
        let before = self.height;
        let delta = at.zip(self.last).map(|(a, b)| a - b);
        self.last = at;
        if requested != self.requested || delta.is_none_or(|d| d < 0 || d as f64 > fps.max(5.0)) {
            self.requested = requested;
            self.height = requested;
            self.shown = 0;
            self.elapsed = 0;
        } else if let Some(d) = delta
            && d > 0
        {
            self.elapsed += d;
            self.shown += 1;
            if self.elapsed as f64 >= fps.max(12.0) {
                if self.shown * 5 < self.elapsed * 4 {
                    self.height = [1080, 720, 540, 360, 240].into_iter().find(|&v| v < self.height).unwrap_or(self.height);
                }
                self.elapsed = 0;
                self.shown = 0;
            }
        }
        (self.height, before > self.height && self.height < requested)
    }
}

#[test]
fn preview_quality_recovers_at_rest_and_ignores_duplicate_paints() {
    let mut q = PlaybackQuality::default();
    for f in 0..=30 {
        assert_eq!(q.observe(720, Some(f), 30.0), (720, false));
    }
    for f in (33..60).step_by(3) {
        for _ in 0..3 {
            assert_eq!(q.observe(720, Some(f), 30.0), (720, false));
        }
    }
    assert_eq!(q.observe(720, Some(60), 30.0), (540, true));
    assert_eq!(q.observe(720, Some(61), 30.0), (540, false));
    assert_eq!(q.observe(720, None, 30.0), (720, false));
    assert_eq!(q.observe(360, Some(1), 30.0), (360, false));
    assert_eq!(q.observe(360, Some(5000), 30.0), (360, false));
}
