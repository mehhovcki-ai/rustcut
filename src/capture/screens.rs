//! What can be recorded, the key that ends a recording while another program is in front, and programs that end with us.
use std::process::Child;

/// a screen in pixels of the whole desktop
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Screen {
    /// what the system calls it, the same after a restart
    pub name: String,
    /// for Windows, others go by the place
    pub handle: u64,
    pub at: [i32; 2],
    pub size: [u32; 2],
    pub main: bool,
}

/// All screens, the main one first. Or why there is nothing to record here.
pub fn screens() -> Result<Vec<Screen>, String> {
    let mut all = system::screens()?;
    all.sort_by_key(|s| (!s.main, s.at));
    if all.is_empty() { Err(t!("No screen was found.").into()) } else { Ok(all) }
}

/// "Ctrl+Shift+R" in parts, as far as every system can listen for it everywhere
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Combo {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// a letter or a digit
    letter: Option<u8>,
    /// F1 to F12
    f: u8,
}

impl Combo {
    pub fn read(text: &str) -> Option<Combo> {
        let mut c = Combo { ctrl: false, shift: false, alt: false, letter: None, f: 0 };
        for part in text.split('+') {
            match part.as_bytes() {
                b"Ctrl" => c.ctrl = true,
                b"Shift" => c.shift = true,
                b"Alt" => c.alt = true,
                [l] if l.is_ascii_alphanumeric() => c.letter = Some(l.to_ascii_uppercase()),
                [b'F', n @ ..] => c.f = std::str::from_utf8(n).ok()?.parse().ok().filter(|n| (1..=12).contains(n))?,
                _ => return None,
            }
        }
        // a letter alone would be taken away from whoever is typing in the other program
        (c.f > 0 || c.letter.is_some() && (c.ctrl || c.alt)).then_some(c)
    }
}

pub use system::{Listener, together};

#[cfg(windows)]
mod system {
    use super::*;
    use std::ffi::c_void;
    use std::sync::OnceLock;

    #[repr(C)]
    struct Info {
        size: u32,
        all: [i32; 4],
        work: [i32; 4],
        flags: u32,
        name: [u16; 32],
    }
    type Each = unsafe extern "system" fn(isize, isize, *mut [i32; 4], isize) -> i32;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplayMonitors(dc: isize, clip: *const [i32; 4], each: Each, data: isize) -> i32;
        fn GetMonitorInfoW(monitor: isize, info: *mut Info) -> i32;
        fn RegisterHotKey(window: isize, id: i32, keys: u32, key: u32) -> i32;
        fn UnregisterHotKey(window: isize, id: i32) -> i32;
        fn PeekMessageW(message: *mut [u64; 6], window: isize, first: u32, last: u32, remove: u32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(security: *const c_void, name: *const u16) -> isize;
        fn SetInformationJobObject(job: isize, class: i32, info: *const c_void, size: u32) -> i32;
        fn AssignProcessToJobObject(job: isize, process: *mut c_void) -> i32;
    }

    pub fn screens() -> Result<Vec<Screen>, String> {
        unsafe extern "system" fn each(monitor: isize, _: isize, _: *mut [i32; 4], data: isize) -> i32 {
            let mut i = Info { size: size_of::<Info>() as u32, all: [0; 4], work: [0; 4], flags: 0, name: [0; 32] };
            // both pointers live as long as the call below
            unsafe {
                if GetMonitorInfoW(monitor, &mut i) != 0 {
                    let [l, t, r, b] = i.all;
                    let name = String::from_utf16_lossy(i.name.split(|c| *c == 0).next().unwrap_or(&[]));
                    let size = [(r - l).max(0) as u32, (b - t).max(0) as u32];
                    let s = Screen { name, handle: monitor as u64, at: [l, t], size, main: i.flags & 1 != 0 };
                    (*(data as *mut Vec<Screen>)).push(s);
                }
            }
            1
        }
        let mut all: Vec<Screen> = vec![];
        unsafe { EnumDisplayMonitors(0, std::ptr::null(), each, &mut all as *mut _ as isize) };
        Ok(all)
    }

    /// Listens for a key everywhere. Belongs to the thread that made it, Windows sends it there.
    pub struct Listener(bool);

    impl Listener {
        pub fn new(c: Combo) -> Listener {
            // alt 1, ctrl 2, shift 4, and no repeats while it is held
            let with = c.alt as u32 | (c.ctrl as u32) << 1 | (c.shift as u32) << 2 | 0x4000;
            let key = c.letter.map_or(0x6F + c.f as u32, |l| l as u32);
            Listener(unsafe { RegisterHotKey(0, 1, with, key) } != 0)
        }
        /// nobody else has it
        pub fn works(&self) -> bool {
            self.0
        }
        pub fn pressed(&mut self) -> bool {
            const HOTKEY: u32 = 0x312;
            self.0 && unsafe { PeekMessageW(&mut [0; 6], 0, HOTKEY, HOTKEY, 1) } != 0
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            if self.0 {
                unsafe { UnregisterHotKey(0, 1) };
            }
        }
    }

    /// Ends the program when rustcut does, however that happens: nothing may go on recording after a crash. The system closes
    /// the job with our process, and ends all that is in it.
    pub fn together(child: &Child) {
        static JOB: OnceLock<isize> = OnceLock::new();
        let job = *JOB.get_or_init(|| unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            // JOBOBJECT_EXTENDED_LIMIT_INFORMATION, 144 bytes, its flags are the fifth word: kill on close
            let mut limits = [0u32; 36];
            limits[4] = 0x2000;
            SetInformationJobObject(job, 9, limits.as_ptr().cast(), size_of_val(&limits) as u32);
            job
        });
        unsafe { AssignProcessToJobObject(job, std::os::windows::io::AsRawHandle::as_raw_handle(child)) };
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    use super::*;
    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::randr::ConnectionExt as _;
    use x11rb::protocol::xproto::{ConnectionExt as _, GrabMode, ModMask};
    use x11rb::rust_connection::RustConnection;

    pub fn screens() -> Result<Vec<Screen>, String> {
        let has = |k: &str| std::env::var(k).unwrap_or_default();
        if has("XDG_SESSION_TYPE") == "wayland" || !has("WAYLAND_DISPLAY").is_empty() {
            return Err(t!(
                "This desktop runs on Wayland, where rustcut can not record the screen yet. Log in with an X11 (Xorg) session for that."
            )
            .into());
        }
        let ask = || -> Result<Vec<Screen>, Box<dyn std::error::Error>> {
            let (x, n) = x11rb::connect(None)?;
            let all = x.randr_get_monitors(x.setup().roots[n].root, true)?.reply()?;
            let one = |m: x11rb::protocol::randr::MonitorInfo| {
                let name = x.get_atom_name(m.name)?.reply()?.name;
                Ok(Screen {
                    name: String::from_utf8_lossy(&name).into_owned(),
                    handle: 0,
                    at: [m.x as i32, m.y as i32],
                    size: [m.width as u32, m.height as u32],
                    main: m.primary,
                })
            };
            all.monitors.into_iter().map(one).collect()
        };
        ask().map_err(|e| tf!("The screens could not be found: {e}"))
    }

    /// Listens for a key everywhere.
    pub struct Listener(Option<RustConnection>);

    impl Listener {
        pub fn new(c: Combo) -> Listener {
            let grab = || -> Option<RustConnection> {
                let (x, n) = x11rb::connect(None).ok()?;
                let (root, first, last) = (x.setup().roots[n].root, x.setup().min_keycode, x.setup().max_keycode);
                let wanted = c.letter.map_or(0xFFBD + c.f as u32, |l| l.to_ascii_lowercase() as u32);
                let map = x.get_keyboard_mapping(first, last - first + 1).ok()?.reply().ok()?;
                let mut rows = map.keysyms.chunks(map.keysyms_per_keycode.max(1) as usize);
                let code = first + rows.position(|r| r.contains(&wanted))? as u8;
                let on = |on: bool, m: ModMask| if on { m } else { ModMask::from(0u16) };
                let with = on(c.ctrl, ModMask::CONTROL) | on(c.shift, ModMask::SHIFT) | on(c.alt, ModMask::M1);
                // Caps Lock and Num Lock count as keys that are held
                for lock in [ModMask::from(0u16), ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2] {
                    x.grab_key(true, root, with | lock, code, GrabMode::ASYNC, GrabMode::ASYNC).ok()?.check().ok()?;
                }
                Some(x)
            };
            Listener(grab())
        }
        /// nobody else has it
        pub fn works(&self) -> bool {
            self.0.is_some()
        }
        pub fn pressed(&mut self) -> bool {
            let Some(x) = &self.0 else { return false };
            std::iter::from_fn(|| x.poll_for_event().ok().flatten()).any(|e| matches!(e, Event::KeyPress(_)))
        }
    }

    /// Nothing to do: what we start here writes to a pipe, and ends with it.
    pub fn together(_: &Child) {}
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;

    pub fn screens() -> Result<Vec<Screen>, String> {
        Err(t!("rustcut can not record the screen of a Mac yet. Record it with Cmd+Shift+5 and drop the video here.").into())
    }

    pub struct Listener;

    impl Listener {
        pub fn new(_: Combo) -> Listener {
            Listener
        }
        pub fn works(&self) -> bool {
            false
        }
        pub fn pressed(&mut self) -> bool {
            false
        }
    }

    pub fn together(_: &Child) {}
}
