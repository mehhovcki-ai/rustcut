#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// first, the others use its macros
#[macro_use]
mod lang;

mod audio;
mod capture;
mod checkup;
mod cli;
mod export;
mod fetch;
mod freesound;
mod lock;
mod media;
mod model;
mod presence;
mod render;
mod speech;
mod template;
mod ui;
mod update;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if cli::wants(&args) {
        std::process::exit(cli::run(&args));
    }
    if let Err(e) = ui::start(args.first().map(Into::into)) {
        // without a console this is the only way to tell anyone
        rfd::MessageDialog::new().set_title("rustcut").set_level(rfd::MessageLevel::Error).set_description(&e).show();
        std::process::exit(1);
    }
}
