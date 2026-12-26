use super::*;
use crate::ui::keys;

#[test]
fn broken_files_keep_what_can_be_read() {
    let mut s = Settings { undo_steps: 77, ui_scale: 1.25, recent: vec!["/a/b.rustcut".into()], ..Default::default() };
    s.keys.insert(Action::Split, "S".into());
    s.export.quality = 33;
    let text = serde_json::to_string_pretty(&s).unwrap();
    assert_eq!(read(&text), (s.clone(), true));

    // a wrong type, an action and a key nobody knows, a number out of range, something from the future
    let odd = r#"{"undo_steps": "many", "ui_scale": 1.25, "autosave_secs": 0, "cache_gb": 99999999999999,
        "keys": {"Split": "S", "Fly": "F", "Play": "Ctrl+Foo", "Stop": "", "Loop": 3}, "tomorrow": [1]}"#;
    let (r, whole) = read(odd);
    assert!(!whole);
    assert_eq!((r.undo_steps, r.ui_scale, r.autosave_secs, r.cache_gb), (200, 1.25, 1, 2000));
    assert_eq!(r.keys, [(Action::Split, "S".into()), (Action::Stop, String::new())].into());
    assert!(serde_json::to_string(&r).unwrap().contains("tomorrow"), "a newer rustcut wants it back");

    // cut off in the middle, or a comma too many
    for t in [&text[..text.find("ui_scale").unwrap() + 15], &text.replace("\"keys\"", ",\"keys\"")] {
        let (r, whole) = read(t);
        assert!(!whole);
        assert_eq!((r.undo_steps, r.keys), (77, s.keys.clone()), "{t}");
    }
    assert_eq!(read("no json at all"), (Settings::default(), false));
}

#[test]
fn presets_have_no_double_keys() {
    for (name, keys) in presets::all() {
        let mut seen = std::collections::BTreeMap::new();
        for &a in Action::ALL {
            let k = keys::bound(&keys, a);
            if k.is_empty() {
                continue;
            }
            let s = keys::parse(k).unwrap_or_else(|| panic!("{name}: {k}"));
            assert_eq!(keys::write(s.modifiers, s.logical_key), k, "{name}");
            assert_eq!(seen.insert(k.to_string(), a), None, "{name}: {k}");
        }
    }
    // taking a key over leaves the other action without one, and defaults are not stored
    let mut k = Default::default();
    presets::bind(&mut k, Action::Play, "Ctrl+B");
    assert_eq!((keys::bound(&k, Action::Split), presets::user_of(&k, "Ctrl+B", Action::Split)), ("", Some(Action::Play)));
    presets::bind(&mut k, Action::Split, "Ctrl+B");
    presets::bind(&mut k, Action::Play, "Space");
    assert!(k.is_empty(), "{k:?}");
}

#[test]
fn older_settings_keep_the_system_cache_and_custom_choices_round_trip() {
    let (mut settings, whole) = read(r#"{"cache_gb":42,"proxies":"Always"}"#);
    assert!(whole);
    assert_eq!((settings.cache_parent.as_ref(), settings.cache_gb, settings.proxies), (None, 42, UseProxies::Always));
    settings.cache_parent = Some(std::env::temp_dir().join("Cache ą"));
    assert_eq!(read(&serde_json::to_string(&settings).unwrap()), (settings, true));
    let (settings, whole) = read(r#"{"cache_parent":42,"cache_gb":7}"#);
    assert!(!whole);
    assert_eq!((settings.cache_parent, settings.cache_gb), (None, 7));
}
