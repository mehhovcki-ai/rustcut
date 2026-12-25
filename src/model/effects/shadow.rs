use super::{by, full};
use crate::model::*;

const GROUP: &str = "Shadow and edge";

pub static ALL: &[EffectKind] = &[
    EffectKind {
        key: "shadow",
        name: "Drop shadow",
        group: GROUP,
        search: "depth lift behind",
        values: &[
            Value::colour("colour", "Colour", [0.0, 0.0, 0.0, 0.6]),
            Value::length("distance", "Distance", 0.5, 0.02),
            Value::angle("angle", "Angle", 45.0),
            Value::length("soft", "Softness", 0.3, 0.03),
            Value::switch("alone", "Only the shadow", false),
        ],
        passes: &[by("across", "soft"), by("down", "soft"), full("under")],
        room: Room::Open(&[("distance", 1.0), ("soft", 1.0)]),
        shader: include_str!("../../render/effects/shadow.wgsl"),
    },
    EffectKind {
        key: "outline",
        name: "Outline",
        group: GROUP,
        search: "stroke border edge sticker contour frame",
        values: &[
            Value::length("width", "Width", 0.1, 0.008),
            Value::colour("colour", "Colour", [1.0; 4]),
            Value::choice("side", "Where", &["Outside", "Inside", "Middle"]),
        ],
        passes: &[by("across", "width"), by("down", "width"), full("draw")],
        room: Room::Open(&[("width", 1.0)]),
        shader: include_str!("../../render/effects/outline.wgsl"),
    },
];
