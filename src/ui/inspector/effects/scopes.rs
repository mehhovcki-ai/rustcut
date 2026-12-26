//! The inspector and preview may appear in either order in a saved workspace.
//! Request a chart while it is on screen and let the preview supply its texture.
use super::{Editor, theme};
use crate::render::{Scope, Scopes};
use crate::ui::widgets::dropdown;
use eframe::egui::{self, Align2, Color32, Rect, Sense, TextureId, Ui, pos2, vec2};
use eframe::{egui_wgpu, wgpu};
use std::sync::Arc;

const VIEWS: [(Scope, &str, &str); 7] = [
    (Scope::Waveform, "Waveform", "Luma from 0% at the bottom to 100% at the top. Left and right follow the picture."),
    (Scope::Parade, "RGB parade", "Red, green and blue side by side. Each rises from 0% to 100%."),
    (Scope::Vector, "Vectorscope", "Grey at the centre, more saturation further out. Red up, blue right. Boxes mark 75% colour bars."),
    (Scope::Histogram, "RGB histogram", "Shadows on the left, highlights on the right. Height shows the square root of the pixel count."),
    (Scope::FalseColour, "False colour", "Luma below 3% is purple, below 10% blue, 40–45% green, 90–97% yellow and 97% or higher red."),
    (Scope::Clipping, "RGB clipping", "A channel at 0 shows rising blue stripes, at 255 falling orange stripes. Crosses mark both."),
    (
        Scope::Legal,
        "Legal range",
        "Preview luma below 16 shows blue stripes and above 235 orange. Export encoding can change these levels.",
    ),
];

fn key() -> egui::Id {
    egui::Id::unique("Colour scopes")
}

#[derive(Clone, Copy, Default)]
struct Request {
    scope: Scope,
    pass: Option<u64>,
}

#[derive(Clone)]
struct Live {
    resources: Arc<Scopes>,
    texture: TextureId,
    pass: u64,
}

#[cfg(test)]
pub(crate) fn scope_texture(ctx: &egui::Context) -> Option<TextureId> {
    ctx.data(|d| d.get_temp::<Live>(key()).map(|live| live.texture))
}

pub(super) fn show(ed: &Editor, ui: &mut Ui) {
    let id = key();
    let pass = ui.ctx().cumulative_pass_nr();
    let mut request = ui.data(|d| d.get_temp::<Request>(id)).unwrap_or_default();
    let previous = request.scope;
    dropdown(id, ui.available_width(), VIEWS[previous as usize].1).show_ui(ui, |ui| {
        for (scope, title, _) in VIEWS {
            ui.selectable_value(&mut request.scope, scope, title);
        }
    });
    let mode = request.scope;
    let aspect = match mode {
        Scope::Vector => 1.0,
        Scope::Clipping | Scope::Legal | Scope::FalseColour => ed.p.w as f32 / ed.p.h.max(1) as f32,
        _ => 2.0,
    };
    let width = ui.available_width().min(aspect * 280.0);
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width(), width / aspect), Sense::hover());
    if ui.is_rect_visible(outer) {
        if previous != mode || request.pass.is_none_or(|last| pass > last + 1) {
            ui.ctx().request_repaint();
        }
        request.pass = Some(pass);
        let rect = Rect::from_center_size(outer.center(), vec2(width, outer.height()));
        let live = ui.data(|d| d.get_temp::<Live>(id));
        if let Some(live) = live.filter(|live| pass <= live.pass + 1) {
            let full = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
            ui.painter().image(live.texture, rect, full, Color32::WHITE);
        } else {
            let error = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
            let text = if error { "GPU scopes unavailable" } else { "Waiting for preview" };
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, theme::BODY, theme::DIM);
        }
    }
    ui.data_mut(|d| d.insert_temp(id, request));
    if matches!(mode, Scope::Clipping | Scope::Legal) {
        ui.weak("Full-range preview · 8-bit RGB");
    } else {
        ui.weak("Sampled preview · 8-bit RGB");
    }
    ui.label(VIEWS[mode as usize].2);
}

/// Called from Screen::draw after the preview has been submitted. No readback,
/// changes to the timeline, or work on export frames.
pub(crate) fn update_scopes(ed: &Editor, state: &egui_wgpu::RenderState) {
    let id = key();
    let Some(request) = ed.ctx.data(|d| d.get_temp::<Request>(id)) else { return };
    let pass = ed.ctx.cumulative_pass_nr();
    let live = ed.ctx.data(|d| d.get_temp::<Live>(id));
    if request.pass.is_none_or(|last| pass > last + 1) {
        if let Some(old) = live {
            ed.ctx.data_mut(|d| d.remove::<Live>(id));
            state.renderer.write().free_texture(&old.texture);
        }
        return;
    }
    let mut live = if let Some(live) = live {
        live
    } else {
        if ed.ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
            return;
        }
        let resources = match Scopes::new(&state.device) {
            Ok(resources) => Arc::new(resources),
            Err(message) => {
                eprintln!("Could not start colour scopes: {message}");
                ed.ctx.data_mut(|d| d.insert_temp(id, true));
                ed.ctx.request_repaint();
                return;
            }
        };
        let view = resources.output.create_view(&Default::default());
        let texture = state.renderer.write().register_native_texture(&state.device, &view, wgpu::FilterMode::Linear);
        ed.ctx.request_repaint();
        Live { resources, texture, pass }
    };
    live.resources.draw(&ed.renderer.gpu, &ed.renderer.target, request.scope);
    live.pass = pass;
    ed.ctx.data_mut(|d| d.insert_temp(id, live));
}
