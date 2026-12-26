use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Param {
    X,
    Y,
    Scale,
    Rotation,
    AnchorX,
    AnchorY,
    Opacity,
    CropL,
    CropT,
    CropR,
    CropB,
    Volume,
    Pan,
    /// Seconds from `src_in` to what is shown. A clip that has this one is played by it and nothing else.
    Time,
    // of a text, what its `TextStyle` says counts until one of these is there
    TextSize,
    LineSpacing,
    TextR,
    TextG,
    TextB,
    TextA,
    Outline,
    OutlineR,
    OutlineG,
    OutlineB,
    OutlineA,
    Shadow,
    BackR,
    BackG,
    BackB,
    BackA,
    // of a visualiser, with the original Visual as its starting values
    VisualShape,
    VisualSides,
    VisualBoth,
    VisualStrength,
    VisualSmooth,
    VisualFrom,
    VisualTo,
    VisualCount,
    VisualThick,
    VisualHigh,
    VisualR,
    VisualG,
    VisualB,
    VisualA,
    VisualTopR,
    VisualTopG,
    VisualTopB,
    VisualTopA,
}

pub struct ParamInfo {
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub unit: &'static str,
    /// stored value * show = value on screen
    pub show: f32,
}

impl Param {
    pub const PICTURE: [Param; 11] = [
        Param::X,
        Param::Y,
        Param::Scale,
        Param::Rotation,
        Param::Opacity,
        Param::AnchorX,
        Param::AnchorY,
        Param::CropL,
        Param::CropT,
        Param::CropR,
        Param::CropB,
    ];
    pub const SOUND: [Param; 2] = [Param::Volume, Param::Pan];
    /// numbers that are one thing together: red, green, blue, alpha
    pub const COLOURS: [[Param; 4]; 3] = [
        [Param::TextR, Param::TextG, Param::TextB, Param::TextA],
        [Param::OutlineR, Param::OutlineG, Param::OutlineB, Param::OutlineA],
        [Param::BackR, Param::BackG, Param::BackB, Param::BackA],
    ];
    /// what a list shows of a text, one for each colour
    pub const TEXT_ROWS: [Param; 7] =
        [Param::TextSize, Param::TextR, Param::Outline, Param::OutlineR, Param::Shadow, Param::BackR, Param::LineSpacing];
    pub const TEXT: [Param; 16] = [
        Param::TextSize,
        Param::LineSpacing,
        Param::TextR,
        Param::TextG,
        Param::TextB,
        Param::TextA,
        Param::Outline,
        Param::OutlineR,
        Param::OutlineG,
        Param::OutlineB,
        Param::OutlineA,
        Param::Shadow,
        Param::BackR,
        Param::BackG,
        Param::BackB,
        Param::BackA,
    ];
    pub const VISUAL_COLOURS: [[Param; 4]; 2] = [
        [Param::VisualR, Param::VisualG, Param::VisualB, Param::VisualA],
        [Param::VisualTopR, Param::VisualTopG, Param::VisualTopB, Param::VisualTopA],
    ];
    pub const VISUAL_ROWS: [Param; 12] = [
        Param::VisualShape,
        Param::VisualSides,
        Param::VisualBoth,
        Param::VisualStrength,
        Param::VisualSmooth,
        Param::VisualFrom,
        Param::VisualTo,
        Param::VisualR,
        Param::VisualTopR,
        Param::VisualCount,
        Param::VisualThick,
        Param::VisualHigh,
    ];

    pub fn visual(self) -> bool {
        Self::VISUAL_ROWS.contains(&self) || Self::VISUAL_COLOURS.iter().any(|c| c.contains(&self))
    }

    pub fn info(self) -> ParamInfo {
        let (name, min, max, default, unit, show) = match self {
            Param::X => ("Position X", -2.0, 2.0, 0.0, "%", 100.0),
            Param::Y => ("Position Y", -2.0, 2.0, 0.0, "%", 100.0),
            Param::Scale => ("Scale", 0.01, 10.0, 1.0, "%", 100.0),
            Param::Rotation => ("Rotation", -3600.0, 3600.0, 0.0, "°", 1.0),
            Param::AnchorX => ("Anchor X", -1.0, 1.0, 0.0, "%", 100.0),
            Param::AnchorY => ("Anchor Y", -1.0, 1.0, 0.0, "%", 100.0),
            Param::Opacity => ("Opacity", 0.0, 1.0, 1.0, "%", 100.0),
            Param::CropL => ("Crop left", 0.0, 0.99, 0.0, "%", 100.0),
            Param::CropT => ("Crop top", 0.0, 0.99, 0.0, "%", 100.0),
            Param::CropR => ("Crop right", 0.0, 0.99, 0.0, "%", 100.0),
            Param::CropB => ("Crop bottom", 0.0, 0.99, 0.0, "%", 100.0),
            Param::Volume => ("Volume", 0.0, 4.0, 1.0, "%", 100.0),
            Param::Time => ("Source time", -1e6, 1e6, 0.0, "s", 1.0),
            Param::Pan => ("Pan", -1.0, 1.0, 0.0, "%", 100.0),
            Param::TextSize => ("Size", 4.0, 2000.0, 96.0, "", 1.0),
            Param::LineSpacing => ("Line spacing", 0.5, 3.0, 1.2, "%", 100.0),
            Param::Outline => ("Outline", 0.0, 40.0, 0.0, "", 1.0),
            Param::Shadow => ("Shadow", 0.0, 100.0, 0.0, "", 1.0),
            // the names are those of the whole colour, one part is never shown alone
            Param::TextR | Param::TextG | Param::TextB | Param::TextA => ("Colour", 0.0, 1.0, 1.0, "%", 100.0),
            Param::OutlineA => ("Outline colour", 0.0, 1.0, 1.0, "%", 100.0),
            Param::OutlineR | Param::OutlineG | Param::OutlineB => ("Outline colour", 0.0, 1.0, 0.0, "%", 100.0),
            Param::BackA => ("Box", 0.0, 1.0, 160.0 / 255.0, "%", 100.0),
            Param::BackR | Param::BackG | Param::BackB => ("Box", 0.0, 1.0, 0.0, "%", 100.0),
            Param::VisualShape => ("Shape", 0.0, 4.0, 0.0, "", 1.0),
            Param::VisualSides => ("Mirrored", 0.0, 1.0, 0.0, "", 1.0),
            Param::VisualBoth => ("Both ways", 0.0, 1.0, 0.0, "", 1.0),
            Param::VisualStrength => ("Strength", 0.0, 5.0, 1.0, "%", 100.0),
            Param::VisualSmooth => ("Falls in", 0.0, 2.0, 0.15, " s", 1.0),
            Param::VisualFrom => ("From", super::Tones::LOWEST, super::Tones::HIGHEST, 40.0, " Hz", 1.0),
            Param::VisualTo => ("To", super::Tones::LOWEST, super::Tones::HIGHEST, 12000.0, " Hz", 1.0),
            Param::VisualCount => ("Count", 4.0, super::Visual::MOST as f32, 48.0, "", 1.0),
            Param::VisualThick => ("Thickness", 0.02, 1.0, 0.6, "%", 100.0),
            Param::VisualHigh => ("Height", 0.02, 2.0, 0.4, "%", 100.0),
            Param::VisualR | Param::VisualG | Param::VisualB | Param::VisualA => ("Base colour", 0.0, 1.0, 1.0, "%", 100.0),
            Param::VisualTopR | Param::VisualTopG | Param::VisualTopB | Param::VisualTopA => ("Tip colour", 0.0, 1.0, 1.0, "%", 100.0),
        };
        ParamInfo { name, min, max, default, unit, show }
    }
}
