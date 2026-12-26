use crate::model::{Param, Slot};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TextStyle {
    pub text: String,
    pub font: String,
    /// pixels on a canvas 1080 high
    pub size: f32,
    /// distance between baselines in multiples of the font size
    #[serde(default = "default_line_spacing")]
    pub line_spacing: f32,
    pub color: [u8; 4],
    pub bold: bool,
    pub italic: bool,
    pub align: i8,
    pub outline: f32,
    pub outline_color: [u8; 4],
    pub shadow: f32,
    pub back: Option<[u8; 4]>,
}

fn default_line_spacing() -> f32 {
    Param::LineSpacing.info().default
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            text: "Text".into(),
            font: String::new(),
            size: 96.0,
            line_spacing: default_line_spacing(),
            color: [255; 4],
            bold: true,
            italic: false,
            align: 0,
            outline: 0.0,
            outline_color: [0, 0, 0, 255],
            shadow: 0.0,
            back: None,
        }
    }
}

impl TextStyle {
    /// one of the numbers in `Param::TEXT`, None for any other
    pub fn get(&self, p: Param) -> Option<f32> {
        Some(match p {
            Param::TextSize => self.size,
            Param::LineSpacing => self.line_spacing,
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
            Param::LineSpacing => self.line_spacing = Slot::Clip(p).limit(v),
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
