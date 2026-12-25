use super::{by, full};
use crate::model::*;

const GROUP: &str = "Stylise";

pub static ALL: &[EffectKind] = &[
    EffectKind {
        key: "vignette",
        name: "Vignette",
        group: GROUP,
        search: "dark corners edges frame lens",
        values: &[
            Value::share("amount", "Strength", 0.6),
            Value::share("size", "Size", 0.5),
            Value::share("soft", "Softness", 0.6),
            Value::share("round", "Roundness", 0.3),
            Value::point("centre", "Centre"),
            Value::colour("colour", "Colour", [0.0, 0.0, 0.0, 1.0]),
        ],
        passes: &[full("shade")],
        room: Room::No,
        shader: include_str!("../../render/effects/vignette.wgsl"),
    },
    EffectKind {
        key: "pixelate",
        name: "Pixelate",
        group: GROUP,
        search: "mosaic censor blocks 8 bit retro",
        values: &[Value::length("size", "Size", 0.5, 0.03), Value::choice("shape", "Shape", &["Squares", "Hexagons", "Dots"])],
        passes: &[by("small", "size"), full("blocks")],
        room: Room::Soft(&[("size", 1.0)]),
        shader: include_str!("../../render/effects/pixelate.wgsl"),
    },
    EffectKind {
        key: "grain",
        name: "Film grain",
        group: GROUP,
        search: "noise film analog dust texture",
        values: &[
            Value::share("amount", "Strength", 0.35),
            Value::number("size", "Size", 0.5, 5.0, 1.0),
            Value::share("colour", "Colour", 0.25),
            Value::share("light", "In bright parts", 0.35),
            Value::switch("still", "Stands still", false),
        ],
        passes: &[full("grain")],
        room: Room::No,
        shader: include_str!("../../render/effects/grain.wgsl"),
    },
];
