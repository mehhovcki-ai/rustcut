use crate::ui::Action;
use eframe::egui::{Context, Event, Key, KeyboardShortcut, Modifiers};
use std::collections::BTreeMap;

/// "Ctrl+Shift+Z" to a shortcut and back. Empty means unbound.
pub fn parse(s: &str) -> Option<KeyboardShortcut> {
    let mut m = Modifiers::NONE;
    let mut key = None;
    for part in s.split('+').map(str::trim) {
        match part {
            "Ctrl" => m = m | Modifiers::COMMAND,
            "Shift" => m = m | Modifiers::SHIFT,
            "Alt" => m = m | Modifiers::ALT,
            k => key = Some(Key::from_name(k)?),
        }
    }
    Some(KeyboardShortcut::new(m, key?))
}

pub fn write(m: Modifiers, key: Key) -> String {
    let mut s = String::new();
    for (on, name) in [(m.command || m.ctrl, "Ctrl+"), (m.shift, "Shift+"), (m.alt, "Alt+")] {
        if on {
            s += name;
        }
    }
    s + key.name()
}

/// What each action is bound to: the default, unless the user changed it.
pub fn bound(custom: &BTreeMap<Action, String>, a: Action) -> &str {
    custom.get(&a).map_or(a.info().1, |s| s.as_str())
}

/// Holding the key does these again and again. The others would flicker, or race up to 8x.
fn repeats(a: Action) -> bool {
    use Action::*;
    matches!(a, StepBack | StepForward | JumpBack | JumpForward | PrevCut | NextCut | Undo | Redo | ZoomIn | ZoomOut)
}

/// Actions whose keys were pressed since the last frame.
pub fn pressed(ctx: &Context, custom: &BTreeMap<Action, String>) -> Vec<Action> {
    // while typing only what can not be meant for the text
    use Action::*;
    let typing = ctx.text_edit_focused();
    let allowed = |a: Action| !typing || matches!(a, New | Open | Save | SaveAs | Import | Export | Settings);
    let mut out = vec![];
    ctx.input_mut(|i| {
        // egui turns the clipboard keys into events of their own
        let mut keys: Vec<(Modifiers, Key, bool)> = vec![];
        i.events.retain(|e| {
            let k = match e {
                Event::Copy => (Modifiers::COMMAND, Key::C, false),
                Event::Cut => (Modifiers::COMMAND, Key::X, false),
                Event::Paste(_) => (Modifiers::COMMAND, Key::V, false),
                Event::Key { key, pressed: true, modifiers, repeat, .. } => (*modifiers, *key, *repeat),
                _ => return true,
            };
            keys.push(k);
            true
        });
        // with the stop key held down, the play keys go one frame at a time
        let slow = parse(bound(custom, Stop)).is_some_and(|k| i.key_down(k.logical_key));
        for (m, key, again) in keys {
            let name = write(m, key);
            let hit = Action::ALL.iter().copied().filter(|a| allowed(*a) && bound(custom, *a) == name);
            let hit = hit.map(|a| match a {
                PlayForward if slow => StepForward,
                PlayBack if slow => StepBack,
                a => a,
            });
            out.extend(hit.filter(|a| !again || repeats(*a)));
        }
    });
    // a clipboard key can arrive twice, as a key and as an event. Other repeats are real presses
    out.dedup_by(|a, b| a == b && matches!(a, Copy | Cut | Paste));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_unique() {
        let mut seen = BTreeMap::new();
        for a in Action::ALL {
            let k = a.info().1;
            let s = parse(k).unwrap_or_else(|| panic!("{a:?}: {k}"));
            assert_eq!(write(s.modifiers, s.logical_key), k);
            if let Some(other) = seen.insert(k, a) {
                panic!("{a:?} and {other:?} both use {k}");
            }
        }
    }
}
