use eframe::egui::{self, Color32, CornerRadius, Stroke};

pub const BACK: Color32 = Color32::from_rgb(18, 19, 20);
pub const PANEL: Color32 = Color32::from_rgb(28, 29, 31);
pub const RAISED: Color32 = Color32::from_rgb(42, 44, 47);
pub const LINE: Color32 = Color32::from_rgb(54, 56, 60);
pub const TEXT: Color32 = Color32::from_rgb(222, 222, 218);
pub const DIM: Color32 = Color32::from_rgb(152, 153, 150);
/// playhead, selection and the export button, nothing else
pub const ACCENT: Color32 = Color32::from_rgb(244, 121, 52);
pub const SNAP: Color32 = Color32::from_rgb(255, 214, 92);
pub const KEY: Color32 = Color32::from_rgb(255, 214, 92);
pub const BAD: Color32 = Color32::from_rgb(232, 84, 72);
pub const GOOD: Color32 = Color32::from_rgb(110, 190, 110);
pub const VIDEO_CLIP: Color32 = Color32::from_rgb(47, 84, 107);
pub const AUDIO_CLIP: Color32 = Color32::from_rgb(45, 99, 74);
pub const TEXT_CLIP: Color32 = Color32::from_rgb(125, 82, 42);

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.options_mut(|o| o.zoom_with_keyboard = false); // those keys zoom the timeline
    ctx.global_style_mut(|s| {
        let v = &mut s.visuals;
        v.panel_fill = PANEL;
        v.window_fill = PANEL;
        v.extreme_bg_color = BACK;
        v.faint_bg_color = RAISED;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = ACCENT.gamma_multiply(0.45);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(6);
        v.window_shadow = egui::Shadow::NONE;
        v.popup_shadow = egui::Shadow::NONE;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        for (w, fill) in
            [(&mut v.widgets.inactive, RAISED), (&mut v.widgets.hovered, LINE), (&mut v.widgets.active, LINE), (&mut v.widgets.open, LINE)]
        {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::NONE;
            w.corner_radius = CornerRadius::same(3);
            w.expansion = 0.0;
        }
        s.spacing.item_spacing = egui::vec2(6.0, 5.0);
        s.spacing.button_padding = egui::vec2(8.0, 3.0);
        s.interaction.selectable_labels = false;
    });
}
