//! Hard cuts in the part of a video used by a clip.
#[cfg(test)]
mod tests;

use crate::media::{Frame, Spec, Stream};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// First frame of the new shot, counted from the start of the clip.
pub struct SceneChange {
    pub at: i64,
    pub strength: f32,
}

/// Compare colour as well as brightness. Both NV12 and RGBA are bytes and the decoder
/// keeps the same format throughout a clip.
fn difference(a: &Frame, b: &Frame) -> f32 {
    let sum: u32 = if a.rgba {
        // The RGB behind a transparent pixel can change without anything happening on screen.
        let visible = |p: &[u8], i: usize| p[i] as u32 * p[3] as u32 / 255;
        let pixel = |(x, y): (&[u8], &[u8])| {
            let rgb = (0..3).map(|i| visible(x, i).abs_diff(visible(y, i))).sum::<u32>();
            rgb + x[3].abs_diff(y[3]) as u32
        };
        a.data.chunks_exact(4).zip(b.data.chunks_exact(4)).map(pixel).sum()
    } else {
        a.data.iter().zip(&b.data).map(|(x, y)| x.abs_diff(*y) as u32).sum()
    };
    sum as f32 / a.data.len() as f32
}

/// Read the same pictures as playback, before effects. Returning false from `keep` drops
/// the stream and stops its decoder, even when it is still waiting for the first picture.
pub fn scene_changes(
    mut spec: Spec,
    len: i64,
    source_fps: f64,
    mut keep: impl FnMut(i64) -> bool,
) -> Result<Vec<SceneChange>, &'static str> {
    if !keep(0) {
        return Err("Stopped");
    }
    // A small fixed size softens noise. Even for a reversed clip it takes only one forward pass.
    (spec.w, spec.h) = (64, 36);
    let backwards = spec.reverse.take().is_some();
    // At a higher timeline rate or a slower speed a flash may last several project frames.
    // Compare with at least one source picture on either side of the change.
    let radius = (spec.fps.f64() / source_fps.max(1.0) / spec.speed).ceil().clamp(1.0, 120.0) as usize;
    let mut jumps = vec![0.0f32; 2 * radius + 1];
    let mut stream = Stream::open(spec, 0, 0, 16);
    let mut last: Option<Arc<Frame>> = None;
    let mut cuts = vec![];
    for k in 0..len {
        let since = Instant::now();
        let now = loop {
            if !keep(k) {
                return Err("Stopped");
            }
            if let (Some((i, frame)), _) = stream.get(k, false, |_, _| {})
                && i == k
            {
                break frame;
            }
            // Playback holds the last picture after EOF. Never silently offer a partial scan.
            if stream.ended || since.elapsed() > Duration::from_secs(30) {
                return Err("Could not read the whole clip. Check the video file or try a shorter trim.");
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        if let Some(last) = last.replace(now.clone()) {
            jumps.rotate_left(1);
            jumps[2 * radius] = difference(&last, &now);
            let at = k - radius as i64;
            if at <= radius as i64 || jumps[radius] < 8.0 {
                continue;
            }
            // A jump must stand out from the movement on both sides. A one-frame flash
            // has two jumps next to one another, a fade has many small steps.
            let near = jumps[..radius].iter().chain(&jumps[radius + 1..]).copied().fold(0.0, f32::max);
            let strength = jumps[radius] - 1.5 * near;
            if strength >= 8.0 {
                if cuts.len() >= 4096 {
                    return Err("Too many scene changes. Try a shorter part of the video.");
                }
                cuts.push(SceneChange { at: if backwards { len - at } else { at }, strength });
            }
        }
    }
    if backwards {
        cuts.reverse();
    }
    Ok(cuts)
}
