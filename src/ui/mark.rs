//! The mark of rustcut: Ferris, whose arms are a pair of scissors. tools/icon.sh makes the pictures.
use eframe::egui::{self, ColorImage, TextureOptions, Ui, vec2};

pub fn show(ui: &mut Ui) {
    let id = egui::Id::unique("mark");
    let texture = ui.data(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
        let i = read(include_bytes!("../../assets/icon/bar.png"));
        let image = ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba);
        let t = ui.ctx().load_texture("mark", image, TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(id, t.clone()));
        t
    });
    ui.add(egui::Image::new((texture.id(), vec2(26.0, 26.0))));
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
