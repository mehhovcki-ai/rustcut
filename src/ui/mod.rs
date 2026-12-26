mod actions;
mod app;
mod editor;
mod export;
mod files;
mod history;
mod inspector;
mod inspector_animation;
mod keyframes;
mod keys;
mod layouts;
mod library;
mod loudness;
#[cfg(target_os = "macos")]
mod mac;
mod mark;
mod mixer;
mod music;
mod preview;
mod record;
mod saved;
mod settings;
mod source;
mod spectrum;
#[cfg(test)]
mod tests;
mod theme;
mod thumbs;
mod timeline;
mod transport;
mod trouble;
mod updating;
mod widgets;
mod workspace;

pub use actions::Action;
pub use app::start;
pub use editor::{Ask, Drop, Editor, Msg, Swap};
pub use settings::Settings;
