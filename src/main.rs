#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod cli;
mod export;
mod media;
mod model;
mod render;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if cli::wants(&args) {
        std::process::exit(cli::run(&args));
    }
}
