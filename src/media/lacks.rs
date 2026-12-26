//! There is no ffmpeg, or it does not start: what to tell.
use crate::media::tool;
use std::process::{Command, Stdio};

/// Why files can neither be read nor written here, and what helps.
#[derive(Clone, PartialEq, Debug)]
pub struct Lacks {
    pub why: String,
    pub what_to_do: String,
    /// for the terminal
    pub command: Option<&'static str>,
}

impl Lacks {
    fn new(name: &str, e: &std::io::Error) -> Lacks {
        let why = match e.kind() {
            std::io::ErrorKind::NotFound => {
                tf!("{name} is missing. It is the program that reads and writes videos and sounds for rustcut.")
            }
            _ => tf!("{name}, the program that reads and writes videos and sounds for rustcut, does not start: {e}"),
        };
        let command =
            if cfg!(target_os = "linux") { installs(&std::fs::read_to_string("/etc/os-release").unwrap_or_default()) } else { None };
        let what_to_do = if command.is_some() {
            t!("Open a terminal, type this line and press Enter:")
        } else if cfg!(windows) {
            t!(
                "It belongs next to rustcut.exe. Unpack the whole download into a folder of its own and start rustcut there. If it is gone again after that, a virus scanner took it away."
            )
        } else if cfg!(target_os = "macos") {
            t!("It belongs inside rustcut. Download rustcut again and drag it into the Applications folder.")
        } else {
            t!("Install the package ffmpeg, the way you install other programs on this system.")
        };
        Lacks { why, what_to_do: what_to_do.into(), command }
    }

    /// all of it in one line
    pub fn text(&self) -> String {
        [&self.why, &self.what_to_do, self.command.unwrap_or("")].join(" ").trim().into()
    }
}

/// the words for an export or a sound that found no ffmpeg
pub fn no_start(name: &str, e: std::io::Error) -> String {
    Lacks::new(name, &e).text()
}

/// Starts both programs once. None when they work.
pub fn lacks() -> Option<Lacks> {
    ["ffmpeg", "ffprobe"].iter().find_map(|name| Some(Lacks::new(name, &starts(tool(name)).err()?)))
}

fn starts(mut c: Command) -> std::io::Result<()> {
    let out = c.arg("-version").stderr(Stdio::piped()).output()?;
    // a library is not there, or made for a newer system
    let said = || String::from_utf8_lossy(&out.stderr).lines().next().map_or(out.status.to_string(), String::from);
    if out.status.success() { Ok(()) } else { Err(std::io::Error::other(said())) }
}

// stays English
/// how ffmpeg gets onto this kind of Linux, by what /etc/os-release says
fn installs(about: &str) -> Option<&'static str> {
    let value = |key: &str| about.lines().find_map(|l| l.strip_prefix(key)).unwrap_or("").replace('"', "");
    let kinds = value("ID=") + " " + &value("ID_LIKE=");
    kinds.split_whitespace().find_map(|k| match k {
        "debian" | "ubuntu" => Some("sudo apt install ffmpeg"),
        "fedora" if value("ID=") == "fedora" => Some("sudo dnf install ffmpeg-free"),
        "arch" => Some("sudo pacman -S ffmpeg"),
        "suse" | "opensuse" => Some("sudo zypper install ffmpeg"),
        _ => None,
    })
}

#[test]
fn a_missing_ffmpeg_is_told_with_what_helps() {
    assert_eq!(lacks(), None);
    let e = starts(Command::new("rustcut-has-no-such-program")).unwrap_err();
    let text = no_start("ffprobe", e);
    assert!(text.starts_with("ffprobe is missing.") && !text.contains("os error"), "{text}");
    // one that is there and falls over is not missing
    #[cfg(unix)]
    assert!(no_start("ffmpeg", starts(Command::new("false")).unwrap_err()).contains("does not start: exit"));

    assert_eq!(installs("NAME=\"Linux Mint\"\nID=linuxmint\nID_LIKE=\"ubuntu debian\"\n"), Some("sudo apt install ffmpeg"));
    assert_eq!(installs("ID=debian\n"), Some("sudo apt install ffmpeg"));
    assert_eq!(installs("ID=fedora\n"), Some("sudo dnf install ffmpeg-free"));
    assert_eq!(installs("ID=endeavouros\nID_LIKE=arch\n"), Some("sudo pacman -S ffmpeg"));
    assert_eq!(installs("ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n"), Some("sudo zypper install ffmpeg"));
    // these have none in what they come with, and nothing is better than a line that fails
    assert_eq!(installs("ID=\"rhel\"\nID_LIKE=\"fedora\"\n"), None);
    assert_eq!((installs("ID=nixos\n"), installs("")), (None, None));
}
