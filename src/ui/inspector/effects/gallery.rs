//! Six reference stills for this editing session. Only registered GPU textures
//! are retained, so the project, undo stack and exported picture stay unchanged.
use super::{Editor, theme};
use crate::model::Project;
use crate::ui::widgets::{clock, slider};
use eframe::egui::{self, Align2, Color32, Painter, Rect, Sense, Stroke, TextureId, Ui, pos2, vec2};
use eframe::{egui_wgpu, wgpu};
use std::sync::{Arc, Weak};

const LIMIT: usize = 6;
const EDGE: u32 = 960;

fn key() -> egui::Id {
    egui::Id::unique("Still gallery")
}

#[derive(Clone)]
struct Still {
    texture: TextureId,
    aspect: f32,
    time: String,
}

#[derive(Clone)]
struct Capture {
    project: Weak<Project>,
    frame: i64,
    when: f64,
}

#[derive(Clone, Default)]
struct Gallery {
    stills: Vec<Still>,
    selected: usize,
    /// Retire the texture after egui has finished displaying its last thumbnail.
    retired: Vec<(TextureId, u64)>,
    pending: Option<Capture>,
    compare: bool,
    position: f32,
    shown: u64,
    message: Option<&'static str>,
}

impl Gallery {
    fn request(&mut self, ed: &Editor) {
        self.pending = Some(Capture { project: Arc::downgrade(&ed.p), frame: ed.head(), when: ed.ctx.input(|i| i.time) });
        self.message = None;
        ed.ctx.request_repaint();
    }

    fn remove(&mut self, pass: u64) {
        let old = self.stills.remove(self.selected);
        self.retired.push((old.texture, pass));
        self.selected = self.selected.min(self.stills.len().saturating_sub(1));
        self.compare = false;
    }
}

fn fit(area: Rect, aspect: f32) -> Rect {
    let w = (area.height() * aspect).min(area.width());
    Rect::from_center_size(area.center(), vec2(w, w / aspect))
}

fn paint(still: &Still, painter: &Painter, area: Rect) {
    painter.rect_filled(area, 0., theme::BACK);
    let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
    painter.image(still.texture, fit(area, still.aspect), uv, Color32::WHITE);
}

pub(super) fn show(ed: &Editor, ui: &mut Ui) {
    let mut gallery = ui.data(|d| d.get_temp::<Gallery>(key())).unwrap_or_default();
    let pass = ui.ctx().cumulative_pass_nr();
    gallery.shown = pass;
    if let Some(request) = &gallery.pending {
        let elapsed = ui.input(|i| i.time) - request.when;
        if elapsed > 5. {
            gallery.pending = None;
            gallery.message = Some("Open the preview and try capturing again.");
        } else {
            ui.ctx().request_repaint_after_secs((5.1 - elapsed) as f32);
        }
    }
    let full = gallery.stills.len() == LIMIT;
    let pause = ed.rate != 0.0 || ed.skim.is_some();
    let can = !full && !pause && gallery.pending.is_none();
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(can, egui::Button::new("Capture still")).clicked() {
            gallery.request(ed);
        }
        if !gallery.stills.is_empty() && ui.button("Delete still").clicked() {
            gallery.remove(pass);
            ui.ctx().request_repaint();
        }
    });
    let text = if let Some(msg) = gallery.message {
        msg
    } else if gallery.pending.is_some() {
        "Waiting for the preview frame…"
    } else if full {
        "Six stills in this session. Delete one to capture another."
    } else if pause {
        "Pause the timeline to capture a still."
    } else {
        "Keep up to six preview frames for this session."
    };
    ui.weak(text);
    if !gallery.stills.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for (i, still) in gallery.stills.iter().enumerate() {
                let (area, r) = ui.allocate_exact_size(vec2(68., 42.), Sense::click());
                if r.clicked() {
                    gallery.selected = i;
                }
                let active = gallery.selected == i;
                let label = format!("Still {} · {}", i + 1, still.time);
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label.clone()));
                paint(still, ui.painter(), area);
                if active || r.hovered() || r.has_focus() {
                    let color = if active { theme::accent() } else { theme::TEXT };
                    ui.painter().rect_stroke(area, 0., Stroke::new(1.5, color), egui::StrokeKind::Inside);
                }
                r.on_hover_text(label);
            }
        });
        ui.checkbox(&mut gallery.compare, "Compare in preview");
        if gallery.compare {
            ui.label("Still on the left, live picture on the right");
            slider(ui, egui::Slider::new(&mut gallery.position, 0.0..=100.0).text("Wipe").suffix("%"));
        }
    }
    ui.data_mut(|d| d.insert_temp(key(), gallery));
}

/// Keep the longest edge at or below 960. Even six square stills together
/// occupy at most 21.1 MiB. Source pixels never leave the GPU.
fn capture(state: &egui_wgpu::RenderState, source: &wgpu::Texture) -> TextureId {
    let device = &state.device;
    let edge = source.width().max(source.height()).max(EDGE);
    let scale = |n: u32| ((n * EDGE + edge / 2) / edge).max(1);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Reference still"),
        size: wgpu::Extent3d { width: scale(source.width()), height: scale(source.height()), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let mut enc = device.create_command_encoder(&Default::default());
    let view = tex.create_view(&Default::default());
    let blit = wgpu::util::TextureBlitterBuilder::new(device, format).sample_type(wgpu::FilterMode::Linear).build();
    blit.copy(device, &mut enc, &source.create_view(&Default::default()), &view);
    state.queue.submit([enc.finish()]);
    state.renderer.write().register_native_texture(device, &view, wgpu::FilterMode::Linear)
}

pub(crate) fn update_gallery(ed: &Editor, state: &egui_wgpu::RenderState, head: i64, ready: bool) {
    let Some(mut gallery) = ed.ctx.data(|d| d.get_temp::<Gallery>(key())) else { return };
    if gallery.retired.is_empty() && gallery.pending.is_none() {
        return;
    }
    let pass = ed.ctx.cumulative_pass_nr();
    gallery.retired.retain(|(id, last)| {
        if pass > *last {
            state.renderer.write().free_texture(id);
            false
        } else {
            true
        }
    });
    if let Some(request) = gallery.pending.take() {
        if request.frame != head
            || !request.project.ptr_eq(&Arc::downgrade(&ed.p))
            || ed.rate != 0.0
            || ed.tried
            || pass > gallery.shown + 1
        {
            gallery.message = Some("The picture changed. Pause and capture the frame again.");
        } else if !ready && ed.ctx.input(|i| i.time) - request.when < 5. {
            gallery.pending = Some(request);
        } else if !ready {
            gallery.message = Some("This preview frame is still loading. Try again when it is ready.");
        } else if gallery.stills.len() < LIMIT {
            let texture = capture(state, &ed.renderer.target);
            let time = clock(ed.p.fps.secs(head));
            let aspect = ed.p.w as f32 / ed.p.h.max(1) as f32;
            gallery.selected = gallery.stills.len();
            gallery.stills.push(Still { texture, time, aspect });
            gallery.position = 50.;
        }
        if gallery.pending.is_none() {
            ed.ctx.request_repaint();
        }
    }
    ed.ctx.data_mut(|d| d.insert_temp(key(), gallery));
}

pub(crate) fn comparison(ed: &Editor, painter: &Painter, canvas: Rect) {
    let Some(gallery) = ed.ctx.data(|d| d.get_temp::<Gallery>(key())) else { return };
    if !gallery.compare || ed.ctx.cumulative_pass_nr() > gallery.shown + 1 {
        return;
    }
    let Some(still) = gallery.stills.get(gallery.selected) else { return };
    let split = canvas.left() + canvas.width() * gallery.position / 100.;
    if split <= canvas.left() {
        return;
    }
    paint(still, &painter.with_clip_rect(canvas.with_max_x(split)), canvas);
    if split < canvas.right() {
        painter.vline(split, canvas.y_range(), Stroke::new(3., Color32::BLACK));
        painter.vline(split, canvas.y_range(), Stroke::new(1., Color32::WHITE));
    }
    let at = canvas.left_top() + vec2(8., 8.);
    let label = format!("Still {}", gallery.selected + 1);
    let painter = painter.with_clip_rect(canvas.with_max_x(split));
    painter.rect_filled(Rect::from_min_size(at, vec2(52., 20.)), 2., theme::BACK);
    painter.text(at + vec2(5., 10.), Align2::LEFT_CENTER, label, theme::BODY, theme::TEXT);
}
