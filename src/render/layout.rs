use crate::media::Spec;
use crate::model::*;
use eframe::wgpu;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Uniform {
    pub ax: [f32; 4],
    pub origin: [f32; 4],
    pub crop: [f32; 4],
    pub window: [f32; 4],
    pub more: [f32; 4],
    pub texel: [f32; 4],
}

/// corners of a layer on the canvas, as fractions of the canvas, for the handles in the preview
pub fn outline(p: &Project, c: &Clip, frame: i64, natural: (f32, f32)) -> [[f32; 2]; 4] {
    let (w, h) = (p.w as f32, p.h as f32);
    let u = place(c, (frame - c.start) as f64, natural, (w, h));
    let at = |x: f32, y: f32| [(u.origin[0] + x * u.ax[0] + y * u.ax[2]) / w, (u.origin[1] + x * u.ax[1] + y * u.ax[3]) / h];
    let [l, t, r, b] = u.crop;
    [at(l, t), at(r, t), at(r, b), at(l, b)]
}

/// size of a picture at 100% scale: as big as fits on the canvas
pub fn fit(w: f32, h: f32, canvas: (f32, f32)) -> (f32, f32) {
    let s = (canvas.0 / w).min(canvas.1 / h);
    (w * s, h * s)
}

pub(super) fn place(c: &Clip, t: f64, natural: (f32, f32), canvas: (f32, f32)) -> Uniform {
    let g = |p| c.get(p, t);
    let scale = g(Param::Scale).max(0.0001);
    let (w, h) = (natural.0 * scale, natural.1 * scale);
    let (sin, cos) = g(Param::Rotation).to_radians().sin_cos();
    let (px, py) = (g(Param::AnchorX) * 0.5, g(Param::AnchorY) * 0.5);
    let ax = [cos * w, sin * w, -sin * h, cos * h];
    // the anchor stays where it is, the picture turns and scales around it
    let cx = canvas.0 * (0.5 + g(Param::X)) + px * natural.0;
    let cy = canvas.1 * (0.5 + g(Param::Y)) + py * natural.1;
    let (u, v) = (0.5 + px, 0.5 + py);
    let crop = [g(Param::CropL), g(Param::CropT), 1.0 - g(Param::CropR), 1.0 - g(Param::CropB)];
    Uniform {
        ax,
        origin: [cx - u * ax[0] - v * ax[2], cy - u * ax[1] - v * ax[3], canvas.0, canvas.1],
        crop: [crop[0], crop[1], crop[2].max(crop[0]), crop[3].max(crop[1])],
        window: [0.0, 0.0, canvas.0, canvas.1],
        more: [g(Param::Opacity).clamp(0.0, 1.0), 0.0, c.flip_h as u8 as f32, c.flip_v as u8 as f32],
        texel: [1.0; 4],
    }
}

/// biggest scale the clip reaches, rounded up to a power of two so dragging does not restart decoders
pub(super) fn detail(c: &Clip) -> f32 {
    let top =
        c.params.get(&Param::Scale).map_or(1.0, |a| a.keys.iter().map(|k| k.v).fold(if a.keys.is_empty() { a.v } else { 0.0 }, f32::max));
    2f32.powf(top.max(0.05).log2().ceil())
}

pub fn spec(p: &Project, c: &Clip, m: &Media, canvas: (u32, u32)) -> Spec {
    let (fw, fh) = fit(m.w as f32, m.h as f32, (canvas.0 as f32, canvas.1 as f32));
    let s = (fw * detail(c) / m.w as f32).min(1.0);
    let even = |x: f32| ((x / 2.0).round() as u32 * 2).max(2);
    let _ = fh;
    Spec {
        path: m.path.clone(),
        src_in: if m.still { 0.0 } else { c.src_in },
        speed: if m.still { 1.0 } else { c.speed },
        fps: p.fps,
        reverse: (c.reverse && !m.still && !c.freeze).then_some(c.len),
        hold: m.still || c.freeze,
        still: m.still,
        w: even(m.w as f32 * s),
        h: even(m.h as f32 * s),
        alpha: m.alpha,
        hdr: m.hdr,
        matrix: m.matrix.clone(),
        vcodec: m.vcodec.clone(),
        dur: m.dur,
    }
}
