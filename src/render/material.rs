//! Draws a material into a texture of its own. From there it goes through effects, transform and blending like any picture.
use super::chain::{Chain, DEEP, Scene};
use crate::model::*;
use crate::render::Gpu;
use eframe::wgpu;

/// can one see through it somewhere
pub fn see_through(e: &EffectNow) -> bool {
    let clear = |(v, now): (&Value, &[f32; 4])| v.kind == ValueKind::Colour && now[3] < 1.0;
    matches!(e.kind.room, Room::Open(_)) || e.kind.values.iter().zip(&e.values).any(clear)
}

/// How many pixels it gets on a canvas, `sharp` times as many when the clip is scaled up. Never more than a graphics card
/// can take, and never so many that it has to work for things nobody sees.
pub(super) fn size(canvas: (f32, f32), sharp: f32, limit: u32) -> (u32, u32) {
    let most = (9e6 / (canvas.0 * canvas.1)).sqrt().max(1.0).min(limit as f32 / canvas.0.max(canvas.1));
    let k = sharp.min(most);
    ((canvas.0 * k).round().max(1.0) as u32, (canvas.1 * k).round().max(1.0) as u32)
}

/// `run` is how far it is, in seconds and frames. `old` is used again when it fits. None when the shader does not work.
pub(super) fn draw(
    gpu: &Gpu,
    chain: &mut Chain,
    e: &EffectNow,
    run: (f64, i64),
    size: (u32, u32),
    old: Option<wgpu::Texture>,
) -> Option<wgpu::Texture> {
    old.filter(|t| t.format() == DEEP).into_iter().for_each(|t| chain.shelf.give(t));
    let all = [0.0, 0.0, 1.0, 1.0];
    let (time, frame) = (run.0 as f32, run.1 as i32);
    let scene = Scene { rect: all, all, unit: 1.0, solid: false, time, frame, seed: 0, clip: 0, turn: [1.0; 3] };
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    let out = chain.paint(gpu, &mut enc, e, scene, size);
    gpu.queue.submit([enc.finish()]);
    out
}
