use super::{full, half};
use crate::model::*;

const GROUP: &str = "Remove background";
const VIEW: Value = Value::choice("view", "Show", &["Result", "What stays"]);

pub static ALL: &[EffectKind] = &[
    EffectKind {
        key: "chroma_key",
        name: "Green screen",
        group: GROUP,
        search: "chroma key blue screen colour remove keying cut out transparent greenscreen bluescreen",
        values: &[
            Value::colour("colour", "Colour", [0.1, 0.7, 0.2, 1.0]),
            Value::share("strength", "Strength", 0.5),
            VIEW,
            Value::share("tolerance", "Tolerance", 0.5).more(),
            Value::share("edge", "Keep more", 0.1).more(),
            Value { min: -0.015, ..Value::length("shrink", "Shrink", 0.015, 0.0) }.more(),
            Value::length("soft", "Soften", 0.03, 0.0).more(),
            Value::share("spill", "Colour cast", 1.0).more(),
        ],
        passes: &[half("first"), half("across"), half("down"), full("again"), full("thin"), full("cut_out")],
        // nothing is drawn over the edge, but it is no full rectangle afterwards
        room: Room::Open(&[]),
        shader: include_str!("../../render/effects/chroma_key.wgsl"),
    },
    EffectKind {
        key: "luma_key",
        name: "Black screen",
        group: GROUP,
        search: "remove by brightness luma key black white background overlay smoke fire dark bright",
        values: &[
            Value::choice("which", "Remove", &["Dark", "Bright"]),
            Value::share("level", "Up to", 0.2),
            Value::share("soft", "Softness", 0.2),
            VIEW,
        ],
        passes: &[full("cut_out")],
        room: Room::Open(&[]),
        shader: include_str!("../../render/effects/luma_key.wgsl"),
    },
];
