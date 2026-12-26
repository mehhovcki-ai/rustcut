//! What can be recorded, the key that ends a recording while another program is in front, and programs that end with us.
use std::process::Child;

/// a screen or a window, in pixels of the whole desktop
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Screen {
    /// what the system calls it, the same after a restart
    pub name: String,
    /// of a window, or a screen on Windows
    pub handle: u64,
    pub window: bool,
    pub at: [i32; 2],
    pub size: [u32; 2],
    pub main: bool,
    /// how many pixels are left out at the left, above, at the right and below
    pub crop: [u32; 4],
}

impl Screen {
    /// Only this part of it, from 0 to 1 from the left and from above to the right and down. Never less than 64 pixels.
    pub fn part(mut self, [l, t, r, b]: [f32; 4]) -> Screen {
        for (i, (from, to)) in [(l, r), (t, b)].into_iter().enumerate() {
            let all = self.size[i];
            let px = |v: f32| (v.clamp(0.0, 1.0) * all as f32).round() as u32;
            let wide = px(to).saturating_sub(px(from)).max(64).min(all);
            let from = px(from).min(all - wide);
            (self.crop[i], self.crop[i + 2]) = (from, all - wide - from);
        }
        self
    }
    /// how large the picture is
    pub fn seen(&self) -> [u32; 2] {
        [0, 1].map(|i| self.size[i].saturating_sub(self.crop[i] + self.crop[i + 2]) & !1)
    }
}

/// All windows one could record, those of rustcut are not among them.
pub fn windows() -> Vec<Screen> {
    let mut all = if screens().is_ok() { system::windows() } else { vec![] };
    all.retain(|w| w.size[0] >= 64 && w.size[1] >= 64 && !w.name.trim().is_empty());
    all.sort_by_key(|w| w.name.to_lowercase());
    all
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
        fn EnumWindows(each: unsafe extern "system" fn(isize, isize) -> i32, data: isize) -> i32;
        fn IsWindowVisible(window: isize) -> i32;
        fn IsIconic(window: isize) -> i32;
        fn GetWindow(window: isize, which: u32) -> isize;
        fn GetWindowTextW(window: isize, text: *mut u16, most: i32) -> i32;
        fn GetWindowRect(window: isize, at: *mut [i32; 4]) -> i32;
        fn GetWindowThreadProcessId(window: isize, process: *mut u32) -> u32;
        fn GetMonitorInfoW(monitor: isize, info: *mut Info) -> i32;
        fn RegisterHotKey(window: isize, id: i32, keys: u32, key: u32) -> i32;
        fn UnregisterHotKey(window: isize, id: i32) -> i32;
        fn PeekMessageW(message: *mut [u64; 6], window: isize, first: u32, last: u32, remove: u32) -> i32;
    }
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmGetWindowAttribute(window: isize, what: u32, value: *mut u32, size: u32) -> i32;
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
                    let main = i.flags & 1 != 0;
                    let s = Screen { name, handle: monitor as u64, at: [l, t], size, main, ..Default::default() };
                    (*(data as *mut Vec<Screen>)).push(s);
                }
            }
            1
        }
        let mut all: Vec<Screen> = vec![];
        unsafe { EnumDisplayMonitors(0, std::ptr::null(), each, &mut all as *mut _ as isize) };
        Ok(all)
    }

    pub fn windows() -> Vec<Screen> {
        unsafe extern "system" fn each(window: isize, data: isize) -> i32 {
            const OWNER: u32 = 4;
            const CLOAKED: u32 = 14;
            // all pointers live as long as the call below
            unsafe {
                let (mut process, mut cloaked, mut at, mut text) = (0, 0, [0; 4], [0u16; 256]);
                GetWindowThreadProcessId(window, &mut process);
                // apps that sleep and those on other desktops count as visible
                DwmGetWindowAttribute(window, CLOAKED, &mut cloaked, 4);
                let there = IsWindowVisible(window) != 0 && IsIconic(window) == 0 && cloaked == 0 && GetWindow(window, OWNER) == 0;
                let n = GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32);
                if there && process != std::process::id() && GetWindowRect(window, &mut at) != 0 {
                    let [l, t, r, b] = at;
                    let size = [(r - l).max(0) as u32, (b - t).max(0) as u32];
                    let name = String::from_utf16_lossy(&text[..n.max(0) as usize]);
                    let s = Screen { name, handle: window as u64, window: true, at: [l, t], size, ..Default::default() };
                    (*(data as *mut Vec<Screen>)).push(s);
                }
            }
            1
        }
        let mut all: Vec<Screen> = vec![];
        unsafe { EnumWindows(each, &mut all as *mut _ as isize) };
        all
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
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, GrabMode, MapState, ModMask};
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
                    at: [m.x as i32, m.y as i32],
                    size: [m.width as u32, m.height as u32],
                    main: m.primary,
                    ..Default::default()
                })
            };
            all.monitors.into_iter().map(one).collect()
        };
        ask().map_err(|e| tf!("The screens could not be found: {e}"))
    }

    pub fn windows() -> Vec<Screen> {
        let ask = || -> Result<Vec<Screen>, Box<dyn std::error::Error>> {
            let (x, n) = x11rb::connect(None)?;
            let root = x.setup().roots[n].root;
            let atom = |name: &str| -> Result<u32, Box<dyn std::error::Error>> { Ok(x.intern_atom(false, name.as_bytes())?.reply()?.atom) };
            let read = |w: u32, what: u32| Some(x.get_property(false, w, what, AtomEnum::ANY, 0, 4096).ok()?.reply().ok()?);
            let list = read(root, atom("_NET_CLIENT_LIST")?).and_then(|r| Some(r.value32()?.collect::<Vec<_>>())).unwrap_or_default();
            // without a window manager
            let list = if list.is_empty() { x.query_tree(root)?.reply()?.children } else { list };
            let (title, process) = (atom("_NET_WM_NAME")?, atom("_NET_WM_PID")?);
            let one = |w: u32| {
                let seen = x.get_window_attributes(w).ok()?.reply().ok()?.map_state == MapState::VIEWABLE;
                let own = read(w, process).and_then(|r| r.value32()?.next()) == Some(std::process::id());
                let name = [title, AtomEnum::WM_NAME.into()].into_iter().filter_map(|a| read(w, a)).find(|r| !r.value.is_empty())?.value;
                let g = x.get_geometry(w).ok()?.reply().ok()?;
                (seen && !own).then(|| Screen {
                    name: String::from_utf8_lossy(&name).into_owned(),
                    handle: w as u64,
                    window: true,
                    size: [g.width as u32, g.height as u32],
                    ..Default::default()
                })
            };
            Ok(list.into_iter().filter_map(one).collect())
        };
        ask().unwrap_or_default()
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

    pub fn windows() -> Vec<Screen> {
        vec![]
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
