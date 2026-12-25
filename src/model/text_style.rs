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
}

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
        }
    }
}
