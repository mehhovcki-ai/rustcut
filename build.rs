//! Puts the icon into the .exe. Without windres the program is the same, only without a picture in the explorer.
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/rustcut.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::env::var("OUT_DIR").unwrap();
    let (rc, obj) = (format!("{out}/icon.rc"), format!("{out}/icon.o"));
    std::fs::write(&rc, "1 ICON \"assets/rustcut.ico\"\n").unwrap();
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let works = |name: String| Command::new(name).args([&rc, "-O", "coff", "-o", &obj]).status().is_ok_and(|s| s.success());
    if works(format!("{arch}-w64-mingw32-windres")) || works("windres".into()) {
        println!("cargo:rustc-link-arg-bins={obj}");
    } else {
        println!("cargo:warning=no windres, the .exe gets no icon");
    }
}
