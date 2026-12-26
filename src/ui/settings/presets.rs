//! Shortcut sets of other editors, and how a key is given to an action.
use crate::ui::{Action, keys};
use std::collections::BTreeMap;

type Keys = BTreeMap<Action, String>;

/// Shortcuts of other editors for what rustcut can do too, as their makers ship them, Cmd read as Ctrl.
/// Our own defaults are CapCut's. Actions without a counterpart keep our key, unless it is taken.
pub fn all() -> [(&'static str, Keys); 6] {
    use Action::*;
    let premiere = [
        (New, "Ctrl+Alt+N"),
        (Export, "Ctrl+M"),
        (SaveAs, "Ctrl+Shift+S"),
        (RippleDelete, "Shift+Delete"),
        (Split, "Ctrl+K"),
        (DetachAudio, "Ctrl+L"),
        (RangeClear, "Ctrl+Shift+X"),
        (ZoomIn, "Equals"),
        (ZoomOut, "Minus"),
        (ZoomFit, "Backslash"),
        (Snap, "S"),
        (Blade, "C"),
        (Select, "V"),
        (Ripple, "B"),
        (Fullscreen, "Ctrl+Backtick"),
        (OnOff, "Shift+E"),
        (MatchBack, "Shift+R"),
        (SelectBefore, "Shift+A"),
        (SelectAfter, "A"),
    ];
    let resolve = [
        (SaveAs, "Ctrl+Shift+S"),
        (RippleDelete, "Shift+Delete"),
        (TrimStart, "Shift+OpenBracket"),
        (TrimEnd, "Shift+CloseBracket"),
        (Freeze, "Shift+R"),
        (DetachAudio, "Ctrl+Alt+L"),
        (RangeClear, "Alt+X"),
        (Loop, "Ctrl+Slash"),
        (Fullscreen, "Shift+F"),
        (OnOff, "D"),
        (SelectAfter, "Alt+Y"),
        (SelectBefore, "Ctrl+Alt+Y"),
        (SelectAfterHere, "Y"),
        (SelectBeforeHere, "Ctrl+Y"),
    ];
    let final_cut = [
        (Delete, "Shift+Delete"),
        (RippleDelete, "Delete"),
        (TrimStart, "Alt+OpenBracket"),
        (TrimEnd, "Alt+CloseBracket"),
        (Freeze, "Alt+F"),
        (MatchFrame, "Shift+F"),
        (MakeCompound, "Alt+G"),
        (RangeClear, "Alt+X"),
        (Fullscreen, "Ctrl+Shift+F"),
    ];
    let vegas = [
        (SaveAs, "Ctrl+Shift+S"),
        (Split, "S"),
        (TrimStart, "Alt+OpenBracket"),
        (TrimEnd, "Alt+CloseBracket"),
        (Group, "G"),
        (Ungroup, "U"),
        (PrevCut, "Ctrl+Alt+Left"),
        (NextCut, "Ctrl+Alt+Right"),
        (Start, "Ctrl+Home"),
        (End, "Ctrl+End"),
        (Loop, "Q"),
        (ZoomIn, "Up"),
        (ZoomOut, "Down"),
        (Snap, "F8"),
        (Ripple, "Ctrl+L"),
    ];
    let after_effects = [
        (New, "Ctrl+Alt+N"),
        (SaveAs, "Ctrl+Shift+S"),
        (Export, "Ctrl+M"),
        (Settings, "Ctrl+Alt+Semicolon"),
        (Split, "Ctrl+Shift+D"),
        (TrimStart, "Alt+OpenBracket"),
        (TrimEnd, "Alt+CloseBracket"),
        (Group, "Ctrl+Shift+C"),
        (StepBack, "PageUp"),
        (StepForward, "PageDown"),
        (JumpBack, "Shift+PageUp"),
        (JumpForward, "Shift+PageDown"),
        (RangeIn, "B"),
        (RangeOut, "N"),
        (ZoomIn, "Equals"),
        (ZoomOut, "Minus"),
        (Select, "V"),
    ];
    [
        ("CapCut", Keys::new()),
        ("Premiere", with(&premiere)),
        ("Resolve", with(&resolve)),
        ("Final Cut", with(&final_cut)),
        ("Vegas", with(&vegas)),
        ("After Effects", with(&after_effects)),
    ]
}

fn with(list: &[(Action, &str)]) -> Keys {
    let mut m = Keys::new();
    for &(a, k) in list {
        bind(&mut m, a, k);
    }
    m
}

pub fn user_of(keys: &Keys, key: &str, not: Action) -> Option<Action> {
    Action::ALL.iter().copied().find(|&a| a != not && !key.is_empty() && keys::bound(keys, a) == key)
}

/// Give an action a key and take it from whoever had it.
pub fn bind(keys: &mut Keys, a: Action, key: &str) {
    while let Some(other) = user_of(keys, key, a) {
        keys.insert(other, String::new());
    }
    if key == a.info().1 {
        keys.remove(&a)
    } else {
        keys.insert(a, key.into())
    };
}
