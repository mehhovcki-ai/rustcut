use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::sync::atomic::AtomicBool;

pub static HWACCEL: AtomicBool = AtomicBool::new(true);

/// ffmpeg next to our exe wins over the one on PATH
pub fn tool(name: &str) -> Command {
    static DIR: LazyLock<Option<PathBuf>> = LazyLock::new(|| Some(std::env::current_exe().ok()?.parent()?.to_path_buf()));
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let near = DIR.as_ref().map(|d| d.join(&file)).filter(|p| p.is_file());
    let mut c = Command::new(near.unwrap_or_else(|| file.into()));
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no console window
    c
}

pub fn ffmpeg() -> Command {
    let mut c = tool("ffmpeg");
    c.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
    c
}

/// The same program, but everything else on the computer goes first.
pub(super) fn gentle(mut c: Command) -> Command {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000 | 0x4000); // no console window, below normal priority
    #[cfg(not(windows))]
    {
        let mut nice = Command::new("nice");
        nice.args(["-n", "10"]).arg(c.get_program()).args(c.get_args());
        c = nice;
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    }
    c
}

/// `file:` keeps a project from pointing ffmpeg at a url or another protocol
pub fn input(path: &Path) -> std::ffi::OsString {
    let mut s = std::ffi::OsString::from("file:");
    s.push(path);
    s
}
