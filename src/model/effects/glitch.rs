use super::full;
use crate::model::*;

const GROUP: &str = "Glitch";

pub static ALL: &[EffectKind] = &[
    EffectKind {
        key: "rgb_split",
        name: "RGB split",
        group: GROUP,
        search: "chromatic aberration colour fringe shift glitch 3d",
        values: &[
            Value::length("distance", "Distance", 0.3, 0.015),
            Value::angle("angle", "Angle", 0.0),
            Value::share("lens", "At edges", 0.0),
        ],
        passes: &[full("split")],
        room: Room::Soft(&[("distance", 1.0)]),
        shader: include_str!("../../render/effects/rgb_split.wgsl"),
    },
    EffectKind {
        key: "vhs",
        name: "VHS",
        group: GROUP,
        search: "tape retro 80s 90s camcorder analog video old",
        values: &[
            Value::share("wear", "Wear", 0.6),
            Value::share("bleed", "Colour bleed", 0.5),
            Value::share("noise", "Noise", 0.4),
            Value::share("tracking", "Tracking", 0.4),
        ],
        passes: &[full("tape")],
        room: Room::No,
        shader: include_str!("../../render/effects/vhs.wgsl"),
    },
    EffectKind {
        key: "scan_lines",
        name: "Old screen",
        group: GROUP,
        search: "scan lines crt tv monitor tube retro arcade",
        values: &[
            Value::share("amount", "Lines", 0.5),
            Value::number("count", "Number", 60.0, 1080.0, 240.0),
            Value::share("mask", "Colour dots", 0.3),
            Value::share("bend", "Bent glass", 0.4),
            Value::share("flicker", "Flicker", 0.4),
        ],
        passes: &[full("scan")],
        room: Room::No,
        shader: include_str!("../../render/effects/scan_lines.wgsl"),
    },
    EffectKind {
        key: "digital",
        name: "Digital noise",
        group: GROUP,
        search: "glitch datamosh broken signal blocks compression error",
        values: &[
            Value::share("amount", "Strength", 0.7),
            Value::share("often", "How often", 0.6),
            Value::share("size", "Blocks", 0.3),
            Value::share("colours", "Colour split", 0.5),
        ],
        passes: &[full("broken")],
        room: Room::No,
        shader: include_str!("../../render/effects/digital.wgsl"),
    },
];
