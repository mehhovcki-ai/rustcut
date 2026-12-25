use super::{by, full};
use crate::model::*;

const GROUP: &str = "Blur";

pub static ALL: &[EffectKind] = &[
    EffectKind {
        key: "blur",
        name: "Gaussian blur",
        group: GROUP,
        search: "soft defocus smooth unsharp",
        values: &[Value::length("radius", "Radius", 0.5, 0.03)],
        passes: &[by("across", "radius"), by("down", "radius"), full("done")],
        room: Room::Soft(&[("radius", 1.0)]),
        shader: include_str!("../../render/effects/blur.wgsl"),
    },
    EffectKind {
        key: "motion_blur",
        name: "Directional blur",
        group: GROUP,
        search: "motion speed smear linear streak",
        values: &[Value::length("length", "Length", 1.0, 0.1), Value::angle("angle", "Angle", 0.0)],
        passes: &[full("fine"), full("wide")],
        room: Room::Soft(&[("length", 0.5)]),
        shader: include_str!("../../render/effects/motion_blur.wgsl"),
    },
];
