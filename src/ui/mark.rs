//! The mark of rustcut: a clip with a slanted cut through it, the part behind the cut moved out of line.
use crate::ui::theme;
use eframe::egui::{self, Color32, Pos2, Shape, Stroke, Ui, pos2, vec2};

/// corners in a square from 0 to 1, clockwise
const PARTS: [([[f32; 2]; 4], Color32); 2] = [
    ([[0.06, 0.16], [0.60, 0.16], [0.40, 0.68], [0.06, 0.68]], theme::TEXT),
    ([[0.72, 0.32], [0.94, 0.32], [0.94, 0.84], [0.52, 0.84]], theme::ACCENT),
];

pub fn show(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 20.0), egui::Sense::hover());
    let at = |[x, y]: [f32; 2]| -> Pos2 { rect.min + vec2(x, y) * 20.0 };
    for (corners, color) in PARTS {
        ui.painter().add(Shape::convex_polygon(corners.map(at).to_vec(), color, Stroke::NONE));
    }
}

/// `size` x `size` pixels, the mark on a dark ground so it shows on a light taskbar too
fn picture(size: u32) -> Vec<u8> {
    const FINE: u32 = 4; // squared, points looked at for each pixel
    let inside = |c: &[[f32; 2]; 4], x: f32, y: f32| {
        (0..4).all(|i| {
            let ([ax, ay], [bx, by]) = (c[i], c[(i + 1) % 4]);
            (bx - ax) * (y - ay) - (by - ay) * (x - ax) >= 0.0
        })
    };
    let at = |x: u32, y: u32| {
        let p = |v: u32| (v as f32 + 0.5) / (size * FINE) as f32;
        let (x, y) = (p(x), p(y));
        // round corners
        let far = |v: f32| (0.16 - v.min(1.0 - v)).max(0.0);
        if pos2(far(x), far(y)).to_vec2().length() > 0.16 {
            return Color32::TRANSPARENT;
        }
        let m = |v: f32| (v - 0.5) / 0.8 + 0.5;
        PARTS.iter().find(|p| inside(&p.0, m(x), m(y))).map_or(theme::PANEL, |p| p.1)
    };
    let mut out = vec![];
    for (y, x) in (0..size).flat_map(|y| (0..size).map(move |x| (y, x))) {
        let mut sum = [0u32; 4];
        for i in 0..FINE * FINE {
            let c = at(x * FINE + i % FINE, y * FINE + i / FINE);
            for (s, v) in sum.iter_mut().zip([c.r(), c.g(), c.b()]) {
                *s += v as u32 * c.a() as u32 / 255;
            }
            sum[3] += c.a() as u32;
        }
        let a = sum[3].max(1);
        out.extend([sum[0] * 255 / a, sum[1] * 255 / a, sum[2] * 255 / a, a / (FINE * FINE)].map(|v| v.min(255) as u8));
    }
    out
}

pub fn window_icon() -> egui::IconData {
    egui::IconData { rgba: picture(64), width: 64, height: 64 }
}

/// The same picture for the .exe, build.rs puts it in. Writes the file anew when the mark was changed.
#[test]
fn icon_file_shows_the_mark() {
    let sizes = [16u32, 24, 32, 48, 64];
    let mut head: Vec<u8> = [0u16, 1, sizes.len() as u16].iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut data = vec![];
    for s in sizes {
        let mask = s.div_ceil(32) * 4 * s;
        head.extend([s as u8, s as u8, 0, 0, 1, 0, 32, 0]);
        head.extend((40 + s * s * 4 + mask).to_le_bytes());
        head.extend((6 + 16 * sizes.len() as u32 + data.len() as u32).to_le_bytes());
        data.extend([40, s, s * 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0].iter().flat_map(|v: &u32| v.to_le_bytes()));
        // from the bottom up, blue first
        picture(s).chunks(s as usize * 4).rev().flat_map(|l| l.chunks(4)).for_each(|p| data.extend([p[2], p[1], p[0], p[3]]));
        data.extend(vec![0; mask as usize]);
    }
    head.extend(data);
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/rustcut.ico");
    if std::fs::read(file).ok().as_ref() != Some(&head) {
        std::fs::write(file, head).unwrap();
        panic!("the mark has changed, assets/rustcut.ico is new now, commit it");
    }
}
