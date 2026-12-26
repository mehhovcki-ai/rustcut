//! Every effect there is, one file per group. The shader of an entry is render/effects/<its key>.wgsl.
use crate::model::*;

mod blur;
mod colour;
mod cover;
mod distort;
mod glitch;
mod key;
mod light;
mod particles;
mod repair;
mod shadow;
mod stylise;
mod time;
pub mod transition;

impl EffectKind {
    /// in the order lists show them, groups stay together. Materials are not in here, they are no effects.
    pub fn all() -> impl Iterator<Item = &'static EffectKind> {
        [
            colour::ALL,
            blur::ALL,
            light::ALL,
            stylise::ALL,
            glitch::ALL,
            time::ALL,
            distort::ALL,
            particles::ALL,
            shadow::ALL,
            cover::ALL,
            key::ALL,
            repair::ALL,
        ]
        .into_iter()
        .flatten()
    }
}

const fn full(run: &'static str) -> Pass {
    Pass { run, size: PassSize::Full }
}
const fn half(run: &'static str) -> Pass {
    Pass { run, size: PassSize::Half }
}
/// small enough that `length` is 16 pixels or less
const fn by(run: &'static str, length: &'static str) -> Pass {
    Pass { run, size: PassSize::By(length) }
}
