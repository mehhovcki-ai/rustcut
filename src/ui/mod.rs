mod actions;
#[cfg(test)]
mod agree;
mod alike;
mod app;
mod captions;
mod editor;
mod export;
mod fetching;
mod files;
mod history;
mod inspector;
mod inspector_animation;
mod keyframes;
mod keys;
#[cfg(test)]
mod lang_tests;
mod layouts;
mod library;
mod lines;
mod listen;
mod loudness;
#[cfg(target_os = "macos")]
mod mac;
mod mark;
mod mixer;
mod music;
mod preview;
mod prompter;
mod record;
mod room;
mod saved;
mod scopes;
mod search;
mod settings;
mod source;
mod spectrum;
mod speech;
#[cfg(test)]
mod tests;
mod theme;
mod thumbs;
mod timeline;
mod tracing;
mod transport;
mod trouble;
mod tutorial;
mod updating;
mod widgets;
pub(crate) use widgets::clock;
mod workspace;

pub use actions::Action;
pub use app::start;
pub use editor::{Ask, Drop, Editor, Msg, Swap};
pub use settings::{Settings, config_dir};
