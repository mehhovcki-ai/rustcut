use crate::export::*;

/// Rough size of the finished file in bytes. With a quality instead of a bitrate the real one
/// depends on the footage and is easily half or double of this.
pub fn estimate(set: &Settings, frames: i64) -> u64 {
    let secs = set.fps.secs(frames);
    let pixels = set.w as f64 * set.h as f64 * frames as f64;
    let sound = set.sound_bitrate as f64 * 1000.0 / 8.0 * secs;
    let q = set.quality.min(100) as f64 / 100.0;
    let bits = match set.format {
        // one of them, 32 bits a sample
        Format::Wav if set.folder() => return (384_000.0 * secs) as u64,
        Format::Wav => return (192_000.0 * secs) as u64,
        Format::Flac => return (110_000.0 * secs) as u64,
        Format::Mp3 => return sound as u64,
        Format::Png => return set.w as u64 * set.h as u64 * 3 / 2,
        Format::Frames => return (pixels * 1.5) as u64,
        Format::ProRes | Format::Dnxhr => {
            let bits = set.format.profile(&set.profile).map_or(0.0, |p| p.bits);
            return (pixels * bits / 8.0 + 288_000.0 * secs) as u64;
        }
        Format::Gif => return (pixels * 0.35) as u64,
        // half the bits for every 6 steps up the scale that `rate_args` uses
        Format::H264 => 0.08 * ((23.0 - (38.0 - 24.0 * q)) / 6.0).exp2(),
        Format::Hevc => 0.055 * ((23.0 - (38.0 - 24.0 * q)) / 6.0).exp2(),
        Format::Av1 => 0.045 * ((32.0 - (50.0 - 32.0 * q)) / 8.0).exp2(),
    };
    let picture = set.bitrate.map_or(pixels * bits / 8.0, |b| b as f64 * 1000.0 / 8.0 * secs);
    (picture + sound) as u64
}
