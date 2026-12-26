#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// first, the others use its macros
#[macro_use]
mod lang;

mod audio;
mod capture;
mod checkup;
mod cli;
mod crash;
mod export;
mod fetch;
mod freesound;
mod lock;
mod media;
mod model;
mod presence;
mod render;
mod speech;
mod ui;
mod update;

fn main() {
    crash::watch(Some(&ui::config_dir()));
    let args: Vec<String> = std::env::args().skip(1).collect();
    if cli::wants(&args) {
        std::process::exit(cli::run(&args));
    }
    let end = std::panic::catch_unwind(|| ui::start(args.first().map(Into::into))).unwrap_or_else(|e| {
        crash::ended();
        std::panic::resume_unwind(e)
    });
    if let Err(e) = end {
        // without a console this is the only way to tell anyone
        rfd::MessageDialog::new().set_title("rustcut").set_level(rfd::MessageLevel::Error).set_description(&e).show();
        std::process::exit(1);
    }
}
