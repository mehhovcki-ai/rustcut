use crate::media::Thumbs;
use eframe::egui::{self, Color32, Rect, TextureHandle, pos2};

/// All small pictures of one file in one texture.
pub struct Strip {
    pub tex: TextureHandle,
    /// width / height of one picture
    pub aspect: f32,
    every: f64,
    count: usize,
    /// seconds after which the file begins again
    pub round: Option<f64>,
    /// the average of each picture
    colors: Vec<Color32>,
}

const COLUMNS: usize = 10;

impl Strip {
    pub fn new(ctx: &egui::Context, t: &Thumbs) -> Strip {
        let (w, h) = (t.w as usize, t.h as usize);
        // a single picture must not have empty ones next to it, they would show at its edge
        let columns = t.frames.len().clamp(1, COLUMNS);
        let rows = t.frames.len().div_ceil(COLUMNS);
        let mut px = vec![0u8; w * columns * h * rows * 4];
        for (i, f) in t.frames.iter().enumerate() {
            let (cx, cy) = (i % COLUMNS * w, i / COLUMNS * h);
            for y in 0..h {
                let to = ((cy + y) * w * columns + cx) * 4;
                px[to..to + w * 4].copy_from_slice(&f[y * w * 4..][..w * 4]);
            }
        }
        let colors = t.frames.iter().map(|f| average(f)).collect();
        let image = egui::ColorImage::from_rgba_unmultiplied([w * columns, h * rows], &px);
        let tex = ctx.load_texture("thumbs", image, Default::default());
        Strip { tex, aspect: w as f32 / h as f32, every: t.every, count: t.frames.len(), round: None, colors }
    }

    fn at(&self, secs: f64) -> usize {
        let secs = self.round.map_or(secs, |r| secs.rem_euclid(r));
        ((secs / self.every) as usize).min(self.count - 1)
    }

    pub fn color(&self, secs: f64) -> Color32 {
        self.colors[self.at(secs)]
    }

    /// part of the texture that shows the file at `secs`
    pub fn uv(&self, secs: f64) -> Rect {
        let i = self.at(secs);
        let rows = self.count.div_ceil(COLUMNS) as f32;
        let (x, y) = ((i % COLUMNS) as f32, (i / COLUMNS) as f32);
        let c = self.count.min(COLUMNS) as f32;
        Rect::from_min_max(pos2(x / c, y / rows), pos2((x + 1.0) / c, (y + 1.0) / rows))
    }
}

/// The average colour, strong ones count more: the mean of a whole picture is nearly always a muddy grey.
fn average(rgba: &[u8]) -> Color32 {
    let mut sum = [0u32; 4];
    for p in rgba.chunks(4).step_by(3) {
        let c = [p[0], p[1], p[2]];
        let strong = 16 + (c.iter().max().unwrap() - c.iter().min().unwrap()) as u32;
        (0..3).for_each(|i| sum[i] += c[i] as u32 * strong);
        sum[3] += strong;
    }
    let n = sum[3].max(1);
    Color32::from_rgb((sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8)
}

#[test]
fn average_keeps_the_colour_that_stands_out() {
    let (grey, red) = ([90, 90, 90, 255], [200, 20, 20, 255]);
    let c = average(&[grey, grey, grey, red, grey, grey].concat());
    assert!(c.r() > 100 && c.g() < 70, "{c:?}");
    assert_eq!(average(&grey), Color32::from_rgb(90, 90, 90));
}
