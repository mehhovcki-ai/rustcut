use crate::ui::{Action, Editor};
use eframe::egui;
use serde::{Deserialize, Serialize};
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

/// What the user chose for the whole program. Every field needs a default, so older files keep loading.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// only the shortcuts that differ from the defaults
    pub keys: BTreeMap<Action, String>,
    pub autosave_secs: u64,
    pub hwaccel: bool,
    /// lines of the preview picture, lower is faster
    pub preview_height: u32,
    pub proxies: UseProxies,
    pub cache_gb: u64,
    pub undo_steps: usize,
    pub ui_scale: f32,
    pub recent: Vec<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            keys: BTreeMap::new(),
            autosave_secs: 20,
            hwaccel: true,
            preview_height: 720,
            proxies: UseProxies::Auto,
            cache_gb: 20,
            undo_steps: 200,
            ui_scale: 1.0,
            recent: vec![],
        }
    }
}

pub fn config_dir() -> PathBuf {
    let base = if cfg!(windows) { std::env::var_os("APPDATA") } else { std::env::var_os("XDG_CONFIG_HOME") };
    let base = base.map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")));
    let dir = base.unwrap_or_else(std::env::temp_dir).join("rustcut");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

impl Settings {
    pub fn load() -> Settings {
        let s = std::fs::read(config_dir().join("settings.json")).ok();
        s.and_then(|s| serde_json::from_slice(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let _ = std::fs::write(config_dir().join("settings.json"), serde_json::to_vec_pretty(self).unwrap_or_default());
    }
}

/// The settings window, open while `ed.show_settings` is set.
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let _ = (ed, ctx);
}
