use super::{by, full};
use crate::model::*;

const GROUP: &str = "Light";

pub static ALL: &[EffectKind] = &[
    EffectKind {
        key: "glow",
        name: "Glow",
        group: GROUP,
        search: "bloom shine neon light halo dreamy",
        values: &[
            Value::share("amount", "Strength", 0.5).upto(3.0),
            Value::length("radius", "Radius", 0.5, 0.08),
            Value::share("above", "Threshold", 0.7),
            Value::colour("tint", "Tint", [1.0; 4]),
        ],
        passes: &[Pass { run: "bright", size: PassSize::Half }, by("across", "radius"), by("down", "radius"), full("add")],
        room: Room::Soft(&[("radius", 1.0)]),
        shader: include_str!("../../render/effects/glow.wgsl"),
    },
    EffectKind {
        key: "bloom",
        name: "Bloom",
        group: GROUP,
        search: "mist dream haze soft light diffusion",
        values: &[
            Value::share("amount", "Strength", 0.6).upto(3.0),
            Value::length("radius", "Radius", 0.8, 0.3),
            Value::share("above", "Threshold", 0.55),
            Value::share("warm", "Warmth", 0.3),
            Value::share("haze", "Haze", 0.3),
        ],
        passes: &[Pass { run: "bright", size: PassSize::Half }, by("gather", "radius"), by("fill", "radius"), full("add")],
        room: Room::Soft(&[("radius", 0.5)]),
        shader: include_str!("../../render/effects/bloom.wgsl"),
    },
    EffectKind {
        key: "rays",
        name: "Light rays",
        group: GROUP,
        search: "god rays beams sun shafts volumetric",
        values: &[
            Value::share("amount", "Strength", 0.5).upto(3.0),
            Value::share("long", "Length", 0.6),
            Value::share("above", "Threshold", 0.6),
            Value::share("beams", "Beams", 0.4),
            Value::colour("tint", "Tint", [1.0, 0.9, 0.75, 1.0]),
            Value::point("centre", "Comes from").at(0.0, -0.35),
        ],
        passes: &[
            Pass { run: "bright", size: PassSize::Half },
            Pass { run: "first", size: PassSize::Half },
            Pass { run: "second", size: PassSize::Half },
            full("add"),
        ],
        room: Room::No,
        shader: include_str!("../../render/effects/rays.wgsl"),
    },
    EffectKind {
        key: "flare",
        name: "Lens flare",
        group: GROUP,
        search: "sun anamorphic streak reflection light",
        values: &[
            Value::share("amount", "Strength", 0.8).upto(3.0),
            Value::number("size", "Size", 0.2, 4.0, 1.0),
            Value::share("streak", "Streak", 0.5),
            Value::share("ghosts", "Reflections", 0.6),
            Value::colour("tint", "Tint", [1.0, 0.72, 0.4, 1.0]),
            Value::point("place", "Light").at(-0.24, -0.22),
        ],
        passes: &[full("flare")],
        room: Room::No,
        shader: include_str!("../../render/effects/flare.wgsl"),
    },
    EffectKind {
        key: "leaks",
        name: "Light leaks",
        group: GROUP,
        search: "film burn warm retro orange camera",
        values: &[
            Value::share("amount", "Strength", 0.7).upto(2.0),
            Value::share("reach", "Reach", 0.5),
            Value::number("speed", "Speed", 0.0, 4.0, 1.0),
            Value::choice("side", "Side", &["Left", "Right", "Both"]),
            Value::colour("colour", "Colour", [1.0, 0.38, 0.1, 1.0]),
            Value::colour("second", "Second colour", [0.9, 0.12, 0.35, 1.0]),
        ],
        passes: &[full("leaks")],
        room: Room::No,
        shader: include_str!("../../render/effects/leaks.wgsl"),
    },
];
