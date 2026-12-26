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
    // of a clip that stands in space, see space.rs
    Z,
    TurnX,
    TurnY,
    // stretched along its own axes, beside `Scale`, see `Clip::scales`
    Width,
    Height,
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
    pub const PICTURE: [Param; 13] = [
        Param::X,
        Param::Y,
        Param::Scale,
        Param::Width,
        Param::Height,
        Param::Rotation,
        Param::Opacity,
        Param::AnchorX,
        Param::AnchorY,
        Param::CropL,
        Param::CropT,
        Param::CropR,
        Param::CropB,
    ];
    pub const SPACE: [Param; 3] = [Param::Z, Param::TurnX, Param::TurnY];
    pub const SOUND: [Param; 2] = [Param::Volume, Param::Pan];
    /// numbers that are one thing together: red, green, blue, alpha
    pub const COLOURS: [[Param; 4]; 3] = [
        [Param::TextR, Param::TextG, Param::TextB, Param::TextA],
        [Param::OutlineR, Param::OutlineG, Param::OutlineB, Param::OutlineA],
        [Param::BackR, Param::BackG, Param::BackB, Param::BackA],
    ];
    /// what a list shows of a text, one for each colour
    pub const TEXT_ROWS: [Param; 6] = [Param::TextSize, Param::TextR, Param::Outline, Param::OutlineR, Param::Shadow, Param::BackR];
    pub const TEXT: [Param; 15] = [
        Param::TextSize,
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

    /// two of these are compared by how many times as large one is, all others by how far apart they are
    pub fn grows(self) -> bool {
        matches!(self, Param::Scale | Param::Width | Param::Height)
    }

    pub fn info(self) -> ParamInfo {
        let (name, min, max, default, unit, show) = match self {
            Param::X => ("Position X", -2.0, 2.0, 0.0, "%", 100.0),
            Param::Y => ("Position Y", -2.0, 2.0, 0.0, "%", 100.0),
            Param::Z => ("Position Z", -50.0, 50.0, 0.0, "%", 100.0),
            Param::TurnX => ("Rotation X", -3600.0, 3600.0, 0.0, "°", 1.0),
            Param::TurnY => ("Rotation Y", -3600.0, 3600.0, 0.0, "°", 1.0),
            Param::Scale => ("Scale", 0.01, 10.0, 1.0, "%", 100.0),
            Param::Width => ("Width", 0.01, 10.0, 1.0, "%", 100.0),
            Param::Height => ("Height", 0.01, 10.0, 1.0, "%", 100.0),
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
            Param::Outline => ("Outline", 0.0, 40.0, 0.0, "", 1.0),
            Param::Shadow => ("Shadow", 0.0, 100.0, 0.0, "", 1.0),
            // the names are those of the whole colour, one part is never shown alone
            Param::TextR | Param::TextG | Param::TextB | Param::TextA => ("Colour", 0.0, 1.0, 1.0, "%", 100.0),
            Param::OutlineA => ("Outline colour", 0.0, 1.0, 1.0, "%", 100.0),
            Param::OutlineR | Param::OutlineG | Param::OutlineB => ("Outline colour", 0.0, 1.0, 0.0, "%", 100.0),
            Param::BackA => ("Box", 0.0, 1.0, 160.0 / 255.0, "%", 100.0),
            Param::BackR | Param::BackG | Param::BackB => ("Box", 0.0, 1.0, 0.0, "%", 100.0),
        };
        ParamInfo { name, min, max, default, unit, show }
    }
}
