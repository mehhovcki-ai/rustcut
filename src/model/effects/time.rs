use super::full;
use crate::model::*;

const GROUP: &str = "Time";

/// These also get earlier pictures of the clip, straight from its file and before any other effect. `EffectNow::earlier` says
/// which, the pass `older` runs once for each. One before
/// it, `moves`, makes a pixel for every block of `size`.
pub static ALL: &[EffectKind] = &[
    EffectKind {
        key: "echo",
        name: "Echo",
        group: GROUP,
        search: "trails ghost after image motion light painting long exposure",
        values: &[
            Value::number("copies", "Copies", 1.0, 24.0, 6.0),
            Value::number("gap", "Between them", 0.01, 0.5, 0.08).unit(" s"),
            Value::share("stay", "Stays", 0.8),
            Value::choice("kind", "Shows", &["Everything", "What is bright", "What is dark"]),
        ],
        passes: &[full("older"), full("done")],
        room: Room::No,
        shader: include_str!("../../render/effects/echo.wgsl"),
    },
    EffectKind {
        key: "slit_scan",
        name: "Time slices",
        group: GROUP,
        search: "slit scan displacement delay rolling shutter warp",
        values: &[
            Value::number("delay", "Delay", 0.05, 2.0, 0.8).unit(" s"),
            Value::choice("kind", "Latest at the", &["Top", "Bottom", "Left", "Right", "Middle", "Clouds"]),
        ],
        passes: &[full("older"), full("done")],
        room: Room::No,
        shader: include_str!("../../render/effects/slit_scan.wgsl"),
    },
    EffectKind {
        key: "datamosh",
        name: "Datamosh",
        group: GROUP,
        search: "glitch melt smear broken video compression blocks",
        values: &[
            Value::number("back", "Remembers", 0.1, 2.0, 0.6).unit(" s"),
            Value::share("drag", "Drags along", 0.8),
            Value::share("heal", "Heals", 0.25),
            Value::length("size", "Blocks", 0.2, 0.03),
        ],
        passes: &[full("moves"), full("older"), full("done")],
        room: Room::No,
        shader: include_str!("../../render/effects/datamosh.wgsl"),
    },
];

/// more would not fit into the memory of a small graphics card
const MOST: i64 = 32;

impl EffectKind {
    /// shows earlier pictures too, see `EffectNow::earlier`
    pub fn looks_back(&self) -> bool {
        self.group == GROUP
    }
}

impl EffectNow {
    /// Which earlier pictures of the clip it needs, in frames before now, the oldest first. Empty for almost every effect.
    pub fn earlier(&self, fps: Fps) -> Vec<i64> {
        let frames = |key| (self.get(key) as f64 * fps.f64()).round().max(1.0) as i64;
        let (many, gap) = match self.kind.key {
            "echo" => (self.get("copies").round().max(1.0) as i64, frames("gap")),
            "slit_scan" => (frames("delay").min(MOST), (frames("delay") + MOST - 1) / MOST),
            "datamosh" => (frames("back").min(MOST), (frames("back") + MOST - 1) / MOST),
            _ => return vec![],
        };
        (1..=many).rev().map(|i| i * gap).collect()
    }
}
