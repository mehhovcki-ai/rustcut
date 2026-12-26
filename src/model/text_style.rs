use crate::model::{Lit, Param, Say};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TextStyle {
    pub text: String,
    pub font: String,
    /// pixels on a canvas 1080 high
    pub size: f32,
    pub color: [u8; 4],
    pub bold: bool,
    pub italic: bool,
    pub align: i8,
    pub outline: f32,
    pub outline_color: [u8; 4],
    pub shadow: f32,
    pub back: Option<[u8; 4]>,
    /// How long its lines get at 100 %, as a part of the width of the canvas. None: as long as they are, on a canvas it fits on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wide: Option<f32>,
    /// how the word that is being said looks, None: like all others
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub say: Option<Say>,
    /// which word that is, only filled in by `Clip::style`
    #[serde(skip)]
    pub lit: Option<Lit>,
}

/// `TextStyle::wide` goes from here
pub const LINES_FROM: f32 = 0.02;
pub const LINES_TO: f32 = 2.0;

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            text: "Text".into(),
            font: String::new(),
            size: 96.0,
            color: [255; 4],
            bold: true,
            italic: false,
            align: 0,
            outline: 0.0,
            outline_color: [0, 0, 0, 255],
            shadow: 0.0,
            back: None,
            wide: None,
            say: None,
            lit: None,
        }
    }
}

impl TextStyle {
    /// one of the numbers in `Param::TEXT`, None for any other
    pub fn get(&self, p: Param) -> Option<f32> {
        Some(match p {
            Param::TextSize => self.size,
            Param::Outline => self.outline,
            Param::Shadow => self.shadow,
            p => {
                let (which, part) = colour_part(p)?;
                [self.color, self.outline_color, self.back.unwrap_or_default()][which][part] as f32 / 255.0
            }
        })
    }
    /// a background that is switched off stays off
    pub fn set(&mut self, p: Param, v: f32) {
        match p {
            Param::TextSize => self.size = v,
            Param::Outline => self.outline = v,
            Param::Shadow => self.shadow = v,
            p => {
                let colours = [Some(&mut self.color), Some(&mut self.outline_color), self.back.as_mut()];
                if let Some((which, part)) = colour_part(p)
                    && let Some(c) = colours.into_iter().nth(which).flatten()
                {
                    c[part] = (v * 255.0).round() as u8;
                }
            }
        }
    }
}

fn colour_part(p: Param) -> Option<(usize, usize)> {
    Param::COLOURS.iter().enumerate().find_map(|(i, c)| Some((i, c.iter().position(|x| *x == p)?)))
}
