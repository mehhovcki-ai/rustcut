use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum TransKind {
    Dissolve,
    Black,
    WipeLeft,
    WipeRight,
    WipeUp,
    WipeDown,
    PushLeft,
    PushRight,
    PushUp,
    PushDown,
    Zoom,
}

impl TransKind {
    pub const ALL: [(TransKind, &'static str); 11] = [
        (TransKind::Dissolve, "Dissolve"),
        (TransKind::Black, "Fade through black"),
        (TransKind::WipeLeft, "Wipe left"),
        (TransKind::WipeRight, "Wipe right"),
        (TransKind::WipeUp, "Wipe up"),
        (TransKind::WipeDown, "Wipe down"),
        (TransKind::PushLeft, "Push left"),
        (TransKind::PushRight, "Push right"),
        (TransKind::PushUp, "Push up"),
        (TransKind::PushDown, "Push down"),
        (TransKind::Zoom, "Zoom"),
    ];
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Trans {
    pub kind: TransKind,
    pub len: i64,
}
