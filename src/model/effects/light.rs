use super::{by, full};
use crate::model::*;

const GROUP: &str = "Light";

pub static ALL: &[EffectKind] = &[EffectKind {
    key: "glow",
    name: "Glow",
    group: GROUP,
    search: "bloom shine neon light halo dreamy",
    values: &[
        Value::share("amount", "Strength", 0.6).upto(3.0),
        Value::length("radius", "Radius", 0.5, 0.08),
        Value::share("above", "Brighter than", 0.6),
        Value::colour("tint", "Tint", [1.0; 4]),
    ],
    passes: &[Pass { run: "bright", size: PassSize::Half }, by("across", "radius"), by("down", "radius"), full("add")],
    room: Room::Soft(&[("radius", 1.0)]),
    shader: include_str!("../../render/effects/glow.wgsl"),
}];
