use super::full;
use crate::model::*;

const GROUP: &str = "Glitch";

pub static ALL: &[EffectKind] = &[EffectKind {
    key: "rgb_split",
    name: "RGB split",
    group: GROUP,
    search: "chromatic aberration colour fringe shift glitch 3d",
    values: &[
        Value::length("distance", "Distance", 0.3, 0.012),
        Value::angle("angle", "Angle", 0.0),
        Value::share("lens", "Only near the edge", 0.0),
    ],
    passes: &[full("split")],
    room: Room::Soft(&[("distance", 1.0)]),
    shader: include_str!("../../render/effects/rgb_split.wgsl"),
}];
