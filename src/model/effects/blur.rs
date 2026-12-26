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
    EffectKind {
        key: "spin_blur",
        name: "Radial blur",
        group: GROUP,
        search: "spin rotate turn circular whirl",
        values: &[Value::angle("angle", "Strength", 20.0), Value::share("clear", "Sharp middle", 0.0), Value::point("centre", "Centre")],
        passes: &[full("fine"), full("wide")],
        room: Room::Soft(&[("angle", 0.004)]),
        shader: include_str!("../../render/effects/spin_blur.wgsl"),
    },
    EffectKind {
        key: "zoom_blur",
        name: "Zoom blur",
        group: GROUP,
        search: "speed rush radial burst focus",
        values: &[Value::share("amount", "Strength", 0.3), Value::share("clear", "Sharp middle", 0.3), Value::point("centre", "Centre")],
        passes: &[full("fine"), full("wide")],
        room: Room::Soft(&[("amount", 0.3)]),
        shader: include_str!("../../render/effects/zoom_blur.wgsl"),
    },
    EffectKind {
        key: "lens_blur",
        name: "Lens blur",
        group: GROUP,
        search: "bokeh defocus depth camera aperture dof",
        values: &[
            Value::length("radius", "Radius", 0.15, 0.02),
            Value::share("bright", "Highlights", 0.5),
            Value::choice("shape", "Shape", &["Round", "Six blades", "Eight blades", "Five blades"]),
        ],
        passes: &[by("disc", "radius"), by("fill", "radius"), full("done")],
        room: Room::Soft(&[("radius", 1.15)]),
        shader: include_str!("../../render/effects/lens_blur.wgsl"),
    },
    EffectKind {
        key: "tilt_shift",
        name: "Tilt-shift",
        group: GROUP,
        search: "miniature model toy focus band",
        values: &[
            Value::length("radius", "Blur", 0.2, 0.025),
            Value::share("width", "Sharp area", 0.22),
            Value::share("soft", "Transition", 0.3),
            Value::share("vivid", "Colours", 0.3),
            Value::angle("angle", "Angle", 0.0),
            Value::point("centre", "Centre"),
        ],
        passes: &[by("across", "radius"), by("down", "radius"), full("done")],
        room: Room::No,
        shader: include_str!("../../render/effects/tilt_shift.wgsl"),
    },
];
