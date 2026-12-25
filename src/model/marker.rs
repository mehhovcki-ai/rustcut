use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Marker {
    pub t: i64,
    pub name: String,
    pub note: String,
    pub color: [u8; 3],
}
