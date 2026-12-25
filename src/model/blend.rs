use serde::{Deserialize, Serialize};

/// How a layer mixes with the picture below it. Saved by name, and the number is the one in render/blend.wgsl.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Blend {
    #[default]
    Normal,
    Darken,
    Multiply,
    ColourBurn,
    LinearBurn,
    Lighten,
    Screen,
    ColourDodge,
    Add,
    Overlay,
    SoftLight,
    HardLight,
    VividLight,
    LinearLight,
    PinLight,
    HardMix,
    Difference,
    Exclusion,
    Subtract,
    Divide,
    Hue,
    Saturation,
    Colour,
    Luminosity,
}

impl Blend {
    /// grouped by what they do, as in every other editor
    pub const GROUPS: [&'static [(Blend, &'static str)]; 6] = [
        &[(Blend::Normal, "Normal")],
        &[(Blend::Darken, "Darken"), (Blend::Multiply, "Multiply"), (Blend::ColourBurn, "Colour burn"), (Blend::LinearBurn, "Linear burn")],
        &[(Blend::Lighten, "Lighten"), (Blend::Screen, "Screen"), (Blend::ColourDodge, "Colour dodge"), (Blend::Add, "Add")],
        &[
            (Blend::Overlay, "Overlay"),
            (Blend::SoftLight, "Soft light"),
            (Blend::HardLight, "Hard light"),
            (Blend::VividLight, "Vivid light"),
            (Blend::LinearLight, "Linear light"),
            (Blend::PinLight, "Pin light"),
            (Blend::HardMix, "Hard mix"),
        ],
        &[(Blend::Difference, "Difference"), (Blend::Exclusion, "Exclusion"), (Blend::Subtract, "Subtract"), (Blend::Divide, "Divide")],
        &[(Blend::Hue, "Hue"), (Blend::Saturation, "Saturation"), (Blend::Colour, "Colour"), (Blend::Luminosity, "Luminosity")],
    ];
}
