use super::full;
use crate::model::*;

const GROUP: &str = "Distort";

pub static ALL: &[EffectKind] = &[
    EffectKind {
        key: "mirror",
        name: "Mirror",
        group: GROUP,
        search: "reflect symmetry kaleidoscope flip half",
        values: &[
            Value::choice("kind", "Kind", &["Half", "Quarter", "Kaleidoscope"]),
            Value::point("centre", "Centre"),
            Value::angle("angle", "Angle", 0.0),
            Value::number("parts", "Parts", 2.0, 24.0, 6.0),
        ],
        passes: &[full("mirror")],
        room: Room::No,
        shader: include_str!("../../render/effects/mirror.wgsl"),
    },
    EffectKind {
        key: "fisheye",
        name: "Fisheye",
        group: GROUP,
        search: "bulge lens barrel pincushion wide angle gopro",
        values: &[
            Value::both_ways("amount", "Strength", 0.5),
            Value::point("centre", "Centre"),
            Value::switch("fill", "Fill the frame", true),
        ],
        passes: &[full("bend")],
        room: Room::No,
        shader: include_str!("../../render/effects/fisheye.wgsl"),
    },
];
