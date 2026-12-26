use super::full;
use crate::model::*;

pub static ALL: &[EffectKind] = &[
    EffectKind {
        key: "colour",
        name: "Colour",
        group: COLOUR,
        search: "color correction exposure contrast warm cold tint fade temperature grade brightness white balance black and white sepia split toning shadows highlights duotone invert negative lighter darker",
        values: &[
            Value { unit: " EV", ..Value::number("exposure", "Exposure", -5.0, 5.0, 0.0) },
            Value::both_ways("contrast", "Contrast", 0.0),
            Value::both_ways("highlights", "Highlights", 0.0),
            Value::both_ways("shadows", "Shadows", 0.0),
            Value::both_ways("saturation", "Saturation", 0.0),
            Value::both_ways("vibrance", "Vibrance", 0.0),
            Value::both_ways("temperature", "Warmth", 0.0),
            Value::both_ways("tint", "Tint", 0.0).more(),
            Value::share("fade", "Fade", 0.0).more(),
            Value::share("tone_dark", "Dark tone", 0.0).more(),
            Value::colour("dark", "Dark colour", [0.05, 0.25, 0.3, 1.0]).more(),
            Value::share("tone_light", "Light tone", 0.0).more(),
            Value::colour("light", "Light colour", [1.0, 0.75, 0.45, 1.0]).more(),
            Value::share("negative", "Negative", 0.0).more(),
        ],
        passes: &[full("grade")],
        room: Room::No,
        shader: include_str!("../../render/effects/colour.wgsl"),
    },
    EffectKind {
        key: LUT,
        name: "LUT",
        group: COLOUR,
        search: "cube 3d lookup table color colour grade grading film look preset log rec709 conversion",
        values: &[],
        passes: &[full("look_up")],
        room: Room::No,
        shader: include_str!("../../render/effects/lut.wgsl"),
    },
];
