use crate::ui::{Editor, theme};
use eframe::egui::{self, Rect, vec2};
use eframe::{egui_wgpu, wgpu};

/// How the finished picture gets from our renderer into egui.
pub struct Screen {
    pub state: egui_wgpu::RenderState,
    id: Option<egui::TextureId>,
    size: (u32, u32),
}

impl Screen {
    pub fn new(state: egui_wgpu::RenderState) -> Screen {
        Screen { state, id: None, size: (0, 0) }
    }

    /// draw frame `head` and return the texture that shows it
    pub fn draw(&mut self, ed: &mut Editor, head: i64) -> egui::TextureId {
        let h = ed.settings.preview_height.clamp(144, 4320).min(ed.p.h);
        let size = ((ed.p.w * h / ed.p.h).max(2) / 2 * 2, h / 2 * 2);
        let p = ed.p.clone();
        if !ed.renderer.draw(&p, head, size, false) {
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
        self.id.unwrap()
    }
}

/// The picture at the playhead, and handles to move the selected clip.
pub fn show(ed: &mut Editor, screen: &mut Screen, ui: &mut egui::Ui) {
    let area = ui.available_rect_before_wrap();
    ui.painter().rect_filled(area, 0.0, theme::BACK);
    let (w, h) = (ed.p.w as f32, ed.p.h as f32);
    let k = (area.width() / w).min(area.height() / h);
    let rect = Rect::from_center_size(area.center(), vec2(w, h) * k);
    let head = ed.head();
    let tex = screen.draw(ed, head);
    ui.painter().image(tex, rect, Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
}
