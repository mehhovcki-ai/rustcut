use super::{by, full};
use crate::model::*;

const GROUP: &str = "Cover";

pub static ALL: &[EffectKind] = &[
    EffectKind {
        key: "hide",
        name: "Hide an area",
        group: GROUP,
        search: "censor face number plate blur pixelate mosaic privacy redact",
        values: &[
            Value::choice("kind", "With", &["Blur", "Pixels", "Colour"]),
            Value::length("strength", "Strength", 0.3, 0.05),
            Value::choice("shape", "Shape", &["Ellipse", "Rectangle"]),
            Value::length("width", "Width", 4.0, 0.3),
            Value::length("height", "Height", 4.0, 0.4),
            Value::angle("turn", "Turn", 0.0),
            Value::share("soft", "Soft edge", 0.15),
            Value::switch("other", "All but this", false),
            Value::colour("colour", "Colour", [0.0, 0.0, 0.0, 1.0]),
            Value::point("centre", "Place"),
        ],
        passes: &[by("across", "strength"), by("down", "strength"), full("hide")],
        room: Room::No,
        shader: include_str!("../../render/effects/hide.wgsl"),
    },
    EffectKind {
        key: "backdrop",
        name: "Blur behind",
        group: GROUP,
        search: "blurred background fill bars vertical portrait 9:16 canvas behind",
        values: &[
            Value::length("radius", "Blur", 0.4, 0.08),
            Value::share("dark", "Darker", 0.25),
            Value::both_ways("vivid", "Colours", 0.1),
        ],
        passes: &[by("across", "radius"), by("down", "radius"), full("done")],
        room: Room::No,
        shader: include_str!("../../render/effects/backdrop.wgsl"),
    },
];
