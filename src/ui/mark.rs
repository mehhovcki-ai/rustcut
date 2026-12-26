//! The mark of rustcut: Ferris, whose arms are a pair of scissors. tools/icon.sh makes the pictures.
use eframe::egui::{self, ColorImage, TextureOptions, Ui, vec2};

pub fn show(ui: &mut Ui) {
    draw(ui, "mark", include_bytes!("../../assets/icon/bar.png"), 26.0);
}

/// beside the words of a window
pub fn large(ui: &mut Ui, size: f32) {
    draw(ui, "large_mark", include_bytes!("../../assets/icon/ferris.png"), size);
}

fn draw(ui: &mut Ui, name: &str, png: &[u8], size: f32) {
    let id = egui::Id::unique(name);
    let texture = ui.data(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
        let i = read(png);
        let image = ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba);
        let t = ui.ctx().load_texture(name, image, TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(id, t.clone()));
        t
    });
    ui.add(egui::Image::new((texture.id(), vec2(size, size))));
}

pub fn window_icon() -> egui::IconData {
    read(include_bytes!("../../assets/icon/rustcut.png"))
}

/// without the ground of the icon
pub fn ferris() -> egui::IconData {
    read(include_bytes!("../../assets/icon/ferris.png"))
}

fn read(png: &[u8]) -> egui::IconData {
    eframe::icon_data::from_png_bytes(png).expect("tools/icon.sh wrote it")
}

#[test]
fn pictures_can_be_read() {
    assert_eq!((window_icon().width, ferris().width), (256, 236));
    assert_eq!(read(include_bytes!("../../assets/icon/bar.png")).width, 52);
}
