use crate::ui::{Action, keys};
use std::collections::BTreeMap;

type Keys = BTreeMap<Action, String>;

/// Shortcuts of other editors for what rustcut can do too, as their makers ship them, Cmd read as Ctrl.
/// Our own defaults are CapCut's. Actions without a counterpart keep our key, unless it is taken.
pub fn all() -> [(&'static str, Keys); 4] {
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
    ];
    let final_cut = [
        (Delete, "Shift+Delete"),
        (RippleDelete, "Delete"),
        (TrimStart, "Alt+OpenBracket"),
        (TrimEnd, "Alt+CloseBracket"),
        (Freeze, "Alt+F"),
        (Group, "Alt+G"),
        (RangeClear, "Alt+X"),
        (Fullscreen, "Ctrl+Shift+F"),
    ];
    [("CapCut", Keys::new()), ("Premiere", with(&premiere)), ("Resolve", with(&resolve)), ("Final Cut", with(&final_cut))]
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
    if key == a.info().1 { keys.remove(&a) } else { keys.insert(a, key.into()) };
}
