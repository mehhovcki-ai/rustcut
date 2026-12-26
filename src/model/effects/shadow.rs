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
            Value::colour("colour", "Colour", [0.0, 0.0, 0.0, 0.7]),
            Value::length("distance", "Distance", 0.5, 0.025),
            Value::angle("angle", "Angle", 45.0),
            Value::length("soft", "Softness", 0.3, 0.03),
            Value::switch("alone", "Hide clip", false),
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
            Value::length("width", "Width", 0.1, 0.012),
            Value::colour("colour", "Colour", [1.0; 4]),
            Value::choice("side", "Where", &["Outside", "Inside", "Middle"]),
        ],
        passes: &[by("across", "width"), by("down", "width"), full("draw")],
        room: Room::Open(&[("width", 1.0)]),
        shader: include_str!("../../render/effects/outline.wgsl"),
    },
    EffectKind {
        key: "rounded",
        name: "Rounded corners",
        group: GROUP,
        search: "round border radius circle pill crop",
        values: &[
            Value::share("radius", "Radius", 0.15),
            Value::share("calm", "Smooth", 0.6),
            Value::length("inset", "Inset", 0.4, 0.0),
            Value::length("soft", "Soft edge", 0.3, 0.0),
        ],
        passes: &[full("corners")],
        room: Room::No,
        shader: include_str!("../../render/effects/rounded.wgsl"),
    },
    EffectKind {
        key: "reflection",
        name: "Reflection",
        group: GROUP,
        search: "mirror floor water below",
        values: &[
            Value::share("amount", "Strength", 0.45),
            Value::length("length", "Length", 1.0, 0.3),
            Value { min: -0.3, ..Value::length("gap", "Gap", 0.3, 0.005) },
            Value::length("soft", "Softness", 0.1, 0.012),
        ],
        passes: &[full("reflect_down")],
        room: Room::Open(&[("length", 1.0), ("gap", 1.0)]),
        shader: include_str!("../../render/effects/reflection.wgsl"),
    },
    EffectKind {
        key: "long_shadow",
        name: "Long shadow",
        group: GROUP,
        search: "flat design extrude 45 depth",
        values: &[
            Value::length("length", "Length", 1.0, 0.25),
            Value::angle("angle", "Angle", 45.0),
            Value::share("fade", "Fades out", 0.6),
            Value::colour("colour", "Colour", [0.0, 0.0, 0.0, 0.6]),
        ],
        passes: &[full("a"), full("b"), full("c"), full("d"), full("f"), full("g"), full("h"), full("i"), full("under")],
        room: Room::Open(&[("length", 1.0)]),
        shader: include_str!("../../render/effects/long_shadow.wgsl"),
    },
];
