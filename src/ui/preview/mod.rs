pub mod draw;
pub mod globe;
pub mod handles;
pub mod mask;
mod meter;
pub mod pipette;
mod smooth;
pub mod space;
#[cfg(test)]
mod tests;
pub mod trace;
pub mod typing;

use crate::model::{Id, Project};
use crate::ui::widgets::{self, big, drop_frame, icons};
use crate::ui::{Action, Editor, library, theme, transport};
use eframe::egui::{self, Color32, CursorIcon, PointerButton, Rect, Sense, Vec2, ViewportCommand, pos2, vec2};
use eframe::{egui_wgpu, wgpu};
use handles::{Drag, View};
use std::sync::Arc;

/// what the view menu puts over the picture
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Overlay {
    pub thirds: bool,
    pub safe: bool,
    /// what a phone would show of it
    pub tall: bool,
    /// the sound level at the right edge
    pub meter: bool,
    /// a 360° timeline as somebody sees it who looks around in it, and not all of it at once
    pub around: bool,
}

/// How the finished picture gets from our renderer into egui, and how the user looks at it.
pub struct Screen {
    pub state: egui_wgpu::RenderState,
    id: Option<egui::TextureId>,
    /// what the texture shows, once nothing of it is on its way any more: project, frame, size, speed and whether it was quick
    shown: Option<(Arc<Project>, i64, (u32, u32), i64, bool)>,
    size: (u32, u32),
    smooth: smooth::Smooth,
    /// how many pictures there were, for those who look at them too
    pub pictures: u64,
    /// 1 fits the space there is
    zoom: f32,
    pan: Vec2,
    drag: Option<Drag>,
    /// where a camera is while the mouse moves it
    film: Option<[f64; 5]>,
    /// the same for a 360° clip
    globe: Option<[f32; 2]>,
    look: globe::Look,
    /// how one looked at what `id` shows, None for the picture itself
    looked: Option<globe::Look>,
    level: [meter::Level; 2],
    /// what the window was last told
    full: bool,
}

impl Screen {
    pub fn new(state: egui_wgpu::RenderState) -> Screen {
        Screen {
            state,
            id: None,
            shown: None,
            size: (0, 0),
            pictures: 0,
            smooth: Default::default(),
            zoom: 1.0,
            pan: Vec2::ZERO,
            drag: None,
            film: None,
            globe: None,
            look: globe::Look::default(),
            looked: None,
            level: Default::default(),
            full: false,
        }
    }

    /// nothing of the picture is on its way any more
    #[cfg(debug_assertions)]
    pub fn finished(&self) -> bool {
        self.shown.is_some()
    }

    /// draw frame `head` and return the texture that shows it
    pub fn draw(&mut self, ed: &mut Editor, head: i64) -> egui::TextureId {
        // of a 360° picture a quarter fills the player when one looks around in it
        let more = 1 + (ed.p.globe && ed.overlay.around) as u32;
        let wanted = (ed.settings.preview_height * more).clamp(144, 4320).min(ed.p.h);
        let playing = ed.rate != 0.0 && !ed.held && ed.settings.smooth;
        let every = playing.then(|| {
            let screen = ed.ctx.input(|i| i.viewport().monitor_refresh_rate).filter(|hz| *hz >= 24.0).unwrap_or(60.0);
            1.0 / (ed.p.fps.f64() * ed.rate.abs()).min(screen as f64)
        });
        let (h, news) = self.smooth.lines(wanted, every, ed.ctx.input(|i| i.time));
        if news {
            ed.say("This is a lot for your computer, so the player is less sharp until you stop. The export stays as it is");
        }
        let of = |h: u32| ((ed.p.w * h / ed.p.h).max(2) / 2 * 2, h / 2 * 2);
        let size = of(h);
        ed.renderer.footage = (h != wanted).then(|| of(wanted));
        ed.sharp = h;
        let trial = ed.trial.take();
        ed.tried = trial.is_some();
        let p = trial.unwrap_or(ed.p.clone());
        let quick = ed.rate != 0.0 || ed.ctx.input(|i| i.pointer.is_decidedly_dragging());
        let now = (p, head, size, ed.renderer.pool.step, quick);
        // The window is drawn whenever the mouse moves over it. The picture stays the same, and it can be a lot of work
        let same = |s: &(Arc<Project>, i64, (u32, u32), i64, bool)| {
            Arc::ptr_eq(&s.0, &now.0) && (s.1, s.2, s.3, s.4) == (now.1, now.2, now.3, now.4)
        };
        let now_globe = now.0.globe;
        let mut drawn = !self.shown.as_ref().is_some_and(same);
        // A new effect has to be built by the driver first. Until then the last picture stays, and the window goes on
        if drawn && !ed.renderer.warm_for(&now.0, head, ed.renderer.footage.unwrap_or(size)) {
            ed.ctx.request_repaint_after(std::time::Duration::from_millis(30));
            (drawn, self.shown) = (false, None);
            if let Some(id) = self.id {
                return id;
            }
        }
        if drawn {
            ed.renderer.quick = quick;
            let ready = ed.renderer.draw(&now.0, head, size, false);
            self.shown = (ready && !ed.renderer.looking).then_some(now);
            self.pictures += 1;
            if ed.renderer.looking {
                ed.ctx.request_repaint_after(std::time::Duration::from_millis(200)); // somebody looks for people in it
            }
            // their panel may be drawn before the player
            if ed.scopes.open(ed.ctx.cumulative_pass_nr()) {
                ed.ctx.request_repaint();
            }
            if !ready {
                ed.ctx.request_repaint_after(std::time::Duration::from_millis(8)); // a decoder is still busy
            }
        }
        let look = (now_globe && ed.overlay.around).then_some(self.look);
        let mut fresh = self.id.is_none() || self.size != size || look.is_some() != self.looked.is_some();
        if let Some(l) = look.filter(|l| drawn || fresh || self.looked != Some(*l)) {
            fresh |= ed.renderer.look_around(&l.now(), size);
        }
        self.looked = look;
        if fresh {
            let view = ed.renderer.shown(look.is_some()).create_view(&Default::default());
            let mut r = self.state.renderer.write();
            if let Some(old) = self.id.take() {
                r.free_texture(&old);
            }
            self.id = Some(r.register_native_texture(&self.state.device, &view, wgpu::FilterMode::Linear));
            // before the first picture there is only a speck
            self.size = if self.pictures > 0 { size } else { (0, 0) };
        }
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

    crate::ui::tutorial::spot(ui, "picture", view.canvas.intersect(area));

    let picking = pipette::edit(ed, &r, view, ui) || trace::edit(ed, &r, view, ui);
    let writing = !picking && typing::edit(ed, &r, view, ui);
    let drawing = !picking && !writing && draw::edit(ed, &r, view, ui);
    draw::whole(ed);
    let around = ed.p.globe && ed.overlay.around;
    let filming = !picking
        && !writing
        && !drawing
        && (around && screen.look.moved(&r, view, ui)
            || space::film(ed, &mut screen.film, &r, view, ui)
            || globe::look(ed, &mut screen.globe, &r, view, ui));
    if !picking
        && !writing
        && !drawing
        && !filming
        && !around
        && !mask::edit(ed, &r, view, ui)
        && handles::edit(ed, &mut screen.drag, &r, view, ui)
    {
        (screen.zoom, screen.pan) = (1.0, Vec2::ZERO);
    }
    let head = shown(ed);
    let tex = screen.draw(ed, head);
    picture(&painter, tex, view.canvas);
    handles::overlays(ed.overlay, view.canvas, &painter);
    pipette::first_guess(ed);
    draw::dropped(ed, &r, view, &painter);
    crate::ui::layouts::fields(ed, &r, view, ui, &painter);
    if picking {
        pipette::paint(ed, &r, view, &painter);
        trace::paint(ed, &r, view, area, &painter);
        return;
    }
    if drawing {
        draw::paint(ed, &r, view, area, &painter);
        return;
    }
    trace::paint(ed, &r, view, area, &painter);
    globe::hint(ed, area, &painter);
    globe::switch(ed, ui, area);
    // handles are for the picture at the playhead, and not where they would be for somebody who looks around
    let marking = ed.tracing.open.is_some_and(|o| ed.sel.contains(&o.0)) || ed.tracing.pick.is_some();
    if !around && !marking && (ed.skim.is_none() || ed.rate != 0.0) && !mask::paint(ed, view, area, ui, &painter) {
        handles::paint(ed, &screen.drag, view, area, ui, &painter);
        typing::paint(ed, view, ui, &painter);
        space::hint(ed, area, &painter);
    }

    if screen.zoom != 1.0 || screen.pan != Vec2::ZERO {
        let text = format!("{:.0}%", k * ui.ctx().pixels_per_point() * 100.0);
        let spot = Rect::from_min_size(area.min + vec2(8.0, 8.0), vec2(56.0, theme::ROW));
        if ui.put(spot, egui::Button::new(text)).on_hover_text(t!("Fit the picture again")).clicked() {
            (screen.zoom, screen.pan) = (1.0, Vec2::ZERO);
        }
    }
    crate::ui::record::overlay(ed, &painter, area);
    if ed.capture {
        let on = screen.drag.as_ref().is_some_and(|d| d.recording());
        let words = if on { t!("Recording") } else { t!("Drag, turn or scale a clip to record how it moves") };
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
    let text = if first { t!("Drop videos, pictures or music here") } else { t!("Drag something from the left here") };
    widgets::empty(ui, area.translate(vec2(0.0, -20.0)), icons::FILM_STRIP, text, "The first video sets the size and frame rate");
    let button = Rect::from_center_size(area.center() + vec2(0.0, 44.0), vec2(96.0, theme::BAR));
    if ui.put(button, big("Import")).on_hover_text(t!("Choose files on this computer")).clicked() {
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
