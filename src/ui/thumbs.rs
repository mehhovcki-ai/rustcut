use crate::media::Thumbs;
use eframe::egui::{self, Rect, TextureHandle, pos2};

/// All small pictures of one file in one texture.
pub struct Strip {
    pub tex: TextureHandle,
    /// width / height of one picture
    pub aspect: f32,
    every: f64,
    count: usize,
}

const COLUMNS: usize = 10;

impl Strip {
    pub fn new(ctx: &egui::Context, t: &Thumbs) -> Strip {
        let (w, h) = (t.w as usize, t.h as usize);
        let rows = t.frames.len().div_ceil(COLUMNS);
        let mut px = vec![0u8; w * COLUMNS * h * rows * 4];
        for (i, f) in t.frames.iter().enumerate() {
            let (cx, cy) = (i % COLUMNS * w, i / COLUMNS * h);
            for y in 0..h {
                let to = ((cy + y) * w * COLUMNS + cx) * 4;
                px[to..to + w * 4].copy_from_slice(&f[y * w * 4..][..w * 4]);
            }
        }
        let image = egui::ColorImage::from_rgba_unmultiplied([w * COLUMNS, h * rows], &px);
        let tex = ctx.load_texture("thumbs", image, Default::default());
        Strip { tex, aspect: w as f32 / h as f32, every: t.every, count: t.frames.len() }
    }

    /// part of the texture that shows the file at `secs`
    pub fn uv(&self, secs: f64) -> Rect {
        let i = ((secs / self.every) as usize).min(self.count - 1);
        let rows = self.count.div_ceil(COLUMNS) as f32;
        let (x, y) = ((i % COLUMNS) as f32, (i / COLUMNS) as f32);
        let c = COLUMNS as f32;
        Rect::from_min_max(pos2(x / c, y / rows), pos2((x + 1.0) / c, (y + 1.0) / rows))
    }
}
