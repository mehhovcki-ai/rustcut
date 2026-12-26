//! A computer that is left alone goes to sleep, in the middle of an export that was meant to run over night.
use std::process::{Child, Command, Stdio};

/// The computer stays awake as long as this is kept, the screen may go dark.
pub(super) struct Awake(Option<Child>);

impl Awake {
    pub fn new() -> Awake {
        windows(true);
        // Both keep it awake as long as the program they start runs. `cat` does until the pipe is closed, also by a crash.
        let words: &[&str] = match std::env::consts::OS {
            _ if cfg!(test) => return Awake(None),
            "macos" => &["caffeinate", "-i", "cat"],
            "linux" => &["systemd-inhibit", "--what=idle:sleep", "--who=rustcut", "--why=Exporting a video", "cat"],
            _ => return Awake(None),
        };
        let mut c = Command::new(words[0]);
        c.args(&words[1..]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        // who does not have it goes on without
        Awake(c.spawn().ok())
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        windows(false);
        if let Some(c) = &mut self.0 {
            _ = c.wait(); // closes the pipe first
        }
    }
}

/// Windows asks for that from every thread by itself, and forgets it with the thread.
fn windows(_on: bool) {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetThreadExecutionState(flags: u32) -> u32;
        }
        const CONTINUOUS: u32 = 0x8000_0000;
        const SYSTEM_REQUIRED: u32 = 1;
        unsafe { SetThreadExecutionState(if _on { CONTINUOUS | SYSTEM_REQUIRED } else { CONTINUOUS }) };
    }
}
