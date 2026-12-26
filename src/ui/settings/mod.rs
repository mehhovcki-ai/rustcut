mod check;
mod presets;
#[cfg(test)]
mod tests;
mod window;

#[cfg(test)]
pub use presets::all as sets;
pub use window::{Section, View, all, go, show};

use crate::ui::shared::{Lists, Was, both};
use crate::ui::{Action, export, keys, prompter, record, speech};
use crate::update::Channel;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// When normal playback shows the small copies. Scrubbing always does, unless there are none.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum UseProxies {
    /// where the real pictures come too late
    #[default]
    Auto,
    Always,
    /// do not even make them
    Never,
}

/// how the sound tools were used last
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Tools {
    pub sync_mute: bool,
    pub sync_group: bool,
    pub sync_clock: bool,
}

impl Default for Tools {
    fn default() -> Self {
        Tools { sync_mute: true, sync_group: true, sync_clock: true }
    }
}

/// What the user chose for the whole program. Every field needs a default, so older files keep loading.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// only the shortcuts that differ from the defaults
    #[serde(deserialize_with = "known_keys")]
    pub keys: BTreeMap<Action, String>,
    /// code of a language, empty: that of the system
    pub language: String,
    /// a crash costs at most this much work
    pub autosave_secs: u64,
    pub hwaccel: bool,
    /// the scope that was looked at last
    pub scope: usize,
    /// lines of the preview picture, lower is faster
    pub preview_height: u32,
    pub proxies: UseProxies,
    /// while playing the picture gets smaller when the computer can not keep up
    pub smooth: bool,
    /// moving the playhead by hand plays what is there
    pub scrub_sound: bool,
    pub cache_gb: u64,
    pub undo_steps: usize,
    /// a click on a card of the library adds it, otherwise it only selects and a double click adds
    pub one_click: bool,
    /// a track goes when its last clip does
    pub drop_empty_tracks: bool,
    /// seconds of a new transition
    pub transition: f64,
    pub ui_scale: f32,
    pub accent: [u8; 3],
    /// security fixes are announced without it too
    pub ask_update: bool,
    /// keep looking while the program is open, every so many minutes
    pub poll_update: bool,
    pub poll_minutes: u32,
    /// for updates only, empty: as the system is set up
    pub proxy: String,
    /// what freesound.org gave this person, empty: none, or the one this version was built with
    pub freesound_key: String,
    /// sounds from there that were used last
    pub sounds: Vec<crate::freesound::Found>,
    /// None: the channel this version comes from
    pub channel: Option<Channel>,
    /// the version that ran last, to say when it has changed
    pub last_version: String,
    pub recent: Vec<PathBuf>,
    /// computers in the network whose files may be opened
    pub computers: Vec<String>,
    /// what was used last from the search, by `search::What::key`
    pub searched: Vec<String>,
    /// show them when rustcut opens without a project
    pub start_page: bool,
    /// say in the Discord profile that rustcut is open
    pub discord: bool,
    /// what the last export used
    pub export: export::Choice,
    /// what the last recording used
    pub record: record::Choice,
    pub prompter: prompter::Choice,
    pub tools: Tools,
    pub speech: speech::Choice,
    pub export_presets: BTreeMap<String, export::Choice>,
    /// speed curves the user saved
    pub curves: BTreeMap<String, crate::model::Bend>,
    /// written by a newer rustcut, kept for it
    #[serde(flatten)]
    other: Map<String, Value>,
    #[serde(skip)]
    was: Was,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            keys: BTreeMap::new(),
            language: String::new(),
            autosave_secs: 5,
            hwaccel: true,
            scope: 0,
            preview_height: 720,
            proxies: UseProxies::Auto,
            smooth: true,
            scrub_sound: true,
            cache_gb: 20,
            undo_steps: 200,
            one_click: true,
            drop_empty_tracks: true,
            transition: 0.5,
            ui_scale: 1.0,
            accent: crate::ui::theme::ACCENTS[0].0,
            ask_update: true,
            poll_update: true,
            poll_minutes: 10,
            proxy: String::new(),
            freesound_key: String::new(),
            sounds: vec![],
            channel: None,
            last_version: String::new(),
            recent: vec![],
            computers: vec![],
            searched: vec![],
            start_page: true,
            discord: false,
            export: Default::default(),
            record: Default::default(),
            prompter: Default::default(),
            tools: Default::default(),
            speech: Default::default(),
            export_presets: BTreeMap::new(),
            curves: BTreeMap::new(),
            other: Map::new(),
            was: Default::default(),
        }
    }
}

pub fn config_dir() -> PathBuf {
    if cfg!(test) {
        // not those of whoever runs the tests
        let dir = std::env::temp_dir().join("rustcut-test");
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    crate::media::our_dir("APPDATA", "Library/Application Support", ("XDG_CONFIG_HOME", ".config"))
}

impl Settings {
    /// is there a file with them? Not before rustcut has run once
    pub fn there() -> bool {
        config_dir().join("settings.json").exists()
    }
    pub fn load() -> Settings {
        let file = config_dir().join("settings.json");
        let mut s = Settings::default();
        if let Ok(bytes) = std::fs::read(&file) {
            let whole;
            (s, whole) = read(&String::from_utf8_lossy(&bytes));
            if !whole {
                let _ = std::fs::write(config_dir().join("settings.broken.json"), bytes);
            }
        }
        s.was = Was::now(&s);
        s.computers.iter().for_each(|c| crate::model::away::allow(c));
        s
    }
    /// what this window has changed, see shared.rs
    pub fn save(&mut self) -> Result<(), String> {
        let mut was = std::mem::take(&mut self.was);
        let lists: Lists = |k, w, t, m| ["recent", "sounds", "searched"].contains(&k).then(|| both(w, t, m));
        let r = was.save(&config_dir().join("settings.json"), self, lists);
        self.was = was;
        r.map_err(|e| tf!("could not save the settings: {e}"))
    }
}

/// Take every field that makes sense and the default for the others. False when something was dropped.
fn read(text: &str) -> (Settings, bool) {
    let file = serde_json::from_str::<Map<String, Value>>(text);
    let mut whole = file.is_ok();
    let Ok(Value::Object(mut good)) = serde_json::to_value(Settings::default()) else { return Default::default() };
    for (k, v) in file.unwrap_or_else(|_| lines(text, &good)) {
        let old = good.insert(k.clone(), v);
        if serde_json::from_value::<Settings>(Value::Object(good.clone())).is_err() {
            whole = false;
            match old {
                Some(o) => good.insert(k, o),
                None => good.remove(&k),
            };
        }
    }
    let mut s: Settings = serde_json::from_value(Value::Object(good)).unwrap_or_default();
    s.autosave_secs = s.autosave_secs.clamp(1, 600);
    s.preview_height = s.preview_height.clamp(144, 4320);
    s.cache_gb = s.cache_gb.clamp(1, 2000);
    s.undo_steps = s.undo_steps.clamp(10, 10_000);
    s.transition = s.transition.clamp(0.04, 10.0);
    s.ui_scale = s.ui_scale.clamp(0.5, 3.0);
    s.prompter.speed = s.prompter.speed.clamp(40.0, 320.0);
    s.prompter.size = s.prompter.size.clamp(20.0, 200.0);
    s.poll_minutes = s.poll_minutes.clamp(5, 1440); // GitHub allows 60 looks an hour for everyone behind one address
    (s, whole)
}

/// The file is cut off or has a typo. We write one value per line, so read it line by line.
fn lines(text: &str, known: &Map<String, Value>) -> Map<String, Value> {
    let (mut out, mut keys) = (Map::new(), Map::new());
    for l in text.lines() {
        let l = l.trim().trim_matches(',');
        for (k, v) in serde_json::from_str::<Map<String, Value>>(&format!("{{{l}}}")).unwrap_or_default() {
            if serde_json::from_value::<Action>(Value::String(k.clone())).is_ok() {
                keys.insert(k, v);
            } else if known.contains_key(&k) {
                out.insert(k, v);
            }
        }
    }
    if !keys.is_empty() {
        out.insert("keys".into(), Value::Object(keys));
    }
    out
}

/// one unknown action or key must not cost all the others
fn known_keys<'d, D: Deserializer<'d>>(d: D) -> Result<BTreeMap<Action, String>, D::Error> {
    let all = Map::<String, Value>::deserialize(d)?;
    Ok(all
        .into_iter()
        .filter_map(|(a, k)| {
            let k = k.as_str()?.to_string();
            let a = serde_json::from_value(Value::String(a)).ok()?;
            let k = if k.is_empty() { k } else { keys::parse(&k).map(|s| keys::write(s.modifiers, s.logical_key))? };
            Some((a, k))
        })
        .collect())
}
