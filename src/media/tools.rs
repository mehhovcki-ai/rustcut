use crate::media::inside;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;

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
pub fn gentle(mut c: Command) -> Command {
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

/// Bytes of memory in this computer. One that does not say counts as a large one.
pub fn memory() -> u64 {
    static ALL: LazyLock<u64> = LazyLock::new(|| found("MemTotal:", 1).filter(|b| *b > 0).unwrap_or(16 << 30));
    *ALL
}

/// Bytes that programs can still take right now, None when the system does not say. RUSTCUT_FREE in MB for a debug build.
pub fn free_memory() -> Option<u64> {
    if cfg!(debug_assertions)
        && let Some(mb) = std::env::var("RUSTCUT_FREE").ok().and_then(|v| v.parse::<u64>().ok())
    {
        return Some(mb << 20);
    }
    if cfg!(target_os = "macos") { None } else { found("MemAvailable:", 2) }
}

#[cfg(windows)]
fn found(_: &str, place: usize) -> Option<u64> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(all: *mut [u64; 8]) -> i32;
    }
    // its size and the load in the first eight bytes, then what there is, then what is free
    let mut all = [0u64; 8];
    all[0] = size_of_val(&all) as u64;
    (unsafe { GlobalMemoryStatusEx(&mut all) } != 0).then_some(all[place])
}
#[cfg(target_os = "macos")]
fn found(_: &str, _: usize) -> Option<u64> {
    let out = Command::new("/usr/sbin/sysctl").args(["-n", "hw.memsize"]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}
#[cfg(not(any(windows, target_os = "macos")))]
fn found(name: &str, _: usize) -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix(name))?;
    Some(line.split_whitespace().next()?.parse::<u64>().ok()? * 1024)
}

/// How many bytes of pictures that were shown stay, so that going back a little is quick: 512 MB, half of it with 8 GB of memory.
pub fn room_for_pictures(memory: u64) -> usize {
    (memory / 28).clamp(128 << 20, 512 << 20) as usize
}

#[test]
fn a_small_computer_keeps_fewer_pictures() {
    println!("this one has {:.1} GB", memory() as f64 / 1e9);
    assert!((1 << 28..1 << 50).contains(&memory()));
    assert!(free_memory().is_none_or(|b| b > 0 && b < memory()));
    // what is told is less than what is in there, the graphics take some
    let of = |gb: f64| room_for_pictures((gb * (1u64 << 30) as f64) as u64) >> 20;
    assert_eq!((of(2.0), of(16.0), of(15.2), of(64.0)), (128, 512, 512, 512));
    assert!((256..300).contains(&of(7.7)));
}

/// `file:` keeps a project from pointing ffmpeg at a url or another protocol
pub fn input(path: &Path) -> std::ffi::OsString {
    let mut s = std::ffi::OsString::from("file:");
    s.push(path);
    s
}

/// How to open a file, for ffmpeg and ffprobe. A picture called "100%d.png" would be looked for as "1001.png" and so on.
pub fn open(c: &mut Command, path: &Path) {
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let picture = ["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "tga"].contains(&ext.as_str());
    if picture && path.file_name().is_some_and(|n| n.to_string_lossy().contains('%')) {
        c.args(["-f", "image2", "-pattern_type", "none"]);
    }
    c.arg("-i").arg(input(path));
}

/// hand the picture of the file that was opened last through these filters
pub(super) fn filter(c: &mut Command, path: &Path, filters: &str) {
    match inside(path).grid {
        Some(g) => c.args(["-filter_complex", &format!("[0:g:{}]{filters}", g.group)]),
        None => c.args(["-map", "0:V:0", "-vf", filters]),
    };
    c.args(["-fps_mode", "passthrough"]);
}
