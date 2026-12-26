//! Effects of the Improve group: sharpen, noise reduction, lens correction, shake and flicker removal.
use super::full;
use crate::model::*;

const GROUP: &str = "Improve";

pub static ALL: &[EffectKind] = &[
    EffectKind {
        key: "sharpen",
        name: "Sharpen",
        group: GROUP,
        search: "unsharp crisp detail clear focus",
        values: &[
            Value::share("amount", "Strength", 0.5).upto(3.0),
            Value::length("radius", "Radius", 0.01, 0.0014),
            Value::share("calm", "Skip noise", 0.3),
        ],
        passes: &[full("sharpen")],
        room: Room::No,
        shader: include_str!("../../render/effects/sharpen.wgsl"),
    },
    EffectKind {
        key: "denoise",
        name: "Noise reduction",
        group: GROUP,
        search: "denoise grain clean iso dark smooth",
        values: &[
            Value::share("amount", "Strength", 0.4),
            Value::share("colours", "Colour noise", 0.6),
            Value::share("detail", "Keep detail", 0.3),
        ],
        passes: &[full("first"), full("second"), full("third"), full("done")],
        room: Room::No,
        shader: include_str!("../../render/effects/denoise.wgsl"),
    },
    EffectKind {
        key: "lens_fix",
        name: "Lens correction",
        group: GROUP,
        search: "barrel distortion wide angle gopro straight fringe vignetting",
        values: &[
            Value::both_ways("bend", "Straighten", 0.25),
            Value::both_ways("fringe", "Fringes", 0.0),
            Value::share("corners", "Corners", 0.0),
            Value::switch("fill", "Fill frame", true),
        ],
        passes: &[full("straight")],
        room: Room::No,
        shader: include_str!("../../render/effects/lens_fix.wgsl"),
    },
    EffectKind {
        key: "steady",
        name: "Shake reduction",
        group: GROUP,
        search: "stabilise stabilize steady warp shaky handheld camera smooth gimbal",
        values: &[Value::share("amount", "Strength", 0.5), Value::share("most", "Crop limit", 0.15).upto(0.5)],
        passes: &[full("steady")],
        room: Room::No,
        shader: include_str!("../../render/effects/steady.wgsl"),
    },
    EffectKind {
        key: "deflicker",
        name: "Flicker removal",
        group: GROUP,
        search: "deflicker flickering light lamp timelapse exposure pumping",
        values: &[Value::share("amount", "Strength", 1.0)],
        passes: &[full("even")],
        room: Room::No,
        shader: include_str!("../../render/effects/deflicker.wgsl"),
    },
];

impl EffectKind {
    /// Has to know the whole file first: how the camera moves in it and how bright it is. A still picture has nothing of that.
    pub fn knows_footage(&self) -> bool {
        ["steady", "deflicker"].contains(&self.key)
    }
}
