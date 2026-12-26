//! What remains when rustcut dies: a note in the folder of the settings, shown by the next start and by "Check this computer".
//! It is written where nobody may allocate or wait for a lock. The report and the exit code of the system stay as they are.
use crate::checkup::tidy;
use crate::model::replace_file;
use std::fmt::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering::*};

const NEW: &str = "crash.txt";
const SEEN: &str = "crash-seen.txt";
const DEEP: usize = 24;

/// 1 while somebody writes the note, 2 when it is there
static WRITTEN: AtomicU8 = AtomicU8::new(0);
static PANIC: [AtomicU8; 600] = [const { AtomicU8::new(0) }; 600];
static PANIC_LEN: AtomicUsize = AtomicUsize::new(0);

// stays English
/// From here on. `dir` is where the note goes, without one only to stderr.
pub fn watch(dir: Option<&Path>) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let file = dir.and_then(|d| std::fs::File::options().append(true).create(true).open(d.join(NEW)).ok());
        system::watch(file);
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |p| {
            before(p);
            let what = p.payload_as_str().unwrap_or("something unknown");
            // the one before it is the reason
            if what.starts_with("panic in a ") {
                return ended();
            }
            let place = p.location().map_or(String::new(), |l| place(l.file(), l.line()));
            let text = format!("{}\n{place}", tidy(what));
            PANIC_LEN.store(0, Relaxed);
            PANIC.iter().zip(text.bytes()).for_each(|(to, b)| to.store(b, Relaxed));
            PANIC_LEN.store(text.len().min(PANIC.len()), Release);
        }));
    });
}

// stays English
/// The panic that came last ends the program.
pub fn ended() {
    note(format_args!("ended by a panic"), &[]);
}

// stays English
/// files of libraries come with folders of the computer that built this, the end says enough
pub fn place(file: &str, line: u32) -> String {
    let parts: Vec<&str> = file.split(['/', '\\']).collect();
    format!("at {}:{line}", parts[parts.len().saturating_sub(4)..].join("/"))
}

/// What the last run died of, once.
pub fn left(dir: &Path) -> Option<String> {
    let text = read(&dir.join(NEW))?;
    let _ = replace_file(&dir.join(SEEN), text.as_bytes());
    // Not deleted: another window may have it open for its own end
    let _ = std::fs::File::options().write(true).open(dir.join(NEW)).and_then(|f| f.set_len(0));
    Some(text)
}
/// The last crash there was, however long ago.
pub fn last(dir: &Path) -> Option<String> {
    read(&dir.join(NEW)).or_else(|| read(&dir.join(SEEN)))
}
fn read(file: &Path) -> Option<String> {
    let all = std::fs::read(file).ok()?;
    let end = String::from_utf8_lossy(&all[all.len().saturating_sub(4000)..]).into_owned();
    let from = end.rfind(HEAD).unwrap_or(0);
    Some(end[from..].trim().to_string()).filter(|t| !t.is_empty())
}
const HEAD: &str = concat!("rustcut ", env!("CARGO_PKG_VERSION"), ", ");

/// One line, on the stack: the little there is after a stack overflow has to do.
struct Line {
    text: [u8; 160],
    len: usize,
}
impl Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let room = &mut self.text[self.len..];
        let n = s.len().min(room.len());
        room[..n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}
fn line(what: fmt::Arguments) {
    let mut l = Line { text: [0; 160], len: 0 };
    let _ = l.write_fmt(what);
    l.len = l.len.min(l.text.len() - 1);
    l.text[l.len] = b'\n';
    system::write(&l.text[..=l.len]);
}

/// letters somewhere in memory that nobody else touches any more
struct Name<'a>(&'a [AtomicU8]);
impl fmt::Display for Name<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        // whatever is not plain could be half a letter
        self.0.iter().map(|b| b.load(Relaxed)).take_while(|b| *b != 0).try_for_each(|b| {
            f.write_char(match b {
                b' '..=b'~' => b as char,
                _ => '?',
            })
        })
    }
}

// stays English
/// `what` ended the program, at the first of these addresses, which was called from the others.
fn note(what: fmt::Arguments, at: &[usize]) {
    if WRITTEN.compare_exchange(0, 1, SeqCst, SeqCst).is_err() {
        // two threads at once: the first one has a moment for its note, then the program may end
        (0..200).take_while(|_| WRITTEN.load(SeqCst) == 1).for_each(|_| system::sleep());
        return;
    }
    line(format_args!("{HEAD}{} {}", std::env::consts::OS, std::env::consts::ARCH));
    line(what);
    system::thread(|name| line(format_args!("thread {name}")));
    let again = |i: usize| i > 0 && at[i] == at[i - 1];
    at.iter()
        .enumerate()
        .filter(|(i, _)| !again(*i))
        .for_each(|(_, a)| system::module(*a, |name, from| line(format_args!("  {name}+{from:#x}"))));
    let len = PANIC_LEN.load(Acquire);
    if len > 0 {
        line(format_args!("last panic:"));
        PANIC[..len].split(|b| b.load(Relaxed) == b'\n').for_each(|l| line(format_args!("  {}", Name(l))));
    }
    line(format_args!(""));
    WRITTEN.store(2, SeqCst);
}

// stays English
#[cfg(unix)]
mod system {
    use super::*;
    use libc::{c_int, c_void, siginfo_t};
    use std::cell::UnsafeCell;
    use std::os::fd::IntoRawFd;
    use std::sync::atomic::AtomicI32;

    const SIGNALS: [(c_int, &str); 4] =
        [(libc::SIGSEGV, "SIGSEGV"), (libc::SIGBUS, "SIGBUS"), (libc::SIGILL, "SIGILL"), (libc::SIGABRT, "SIGABRT")];
    static FILE: AtomicI32 = AtomicI32::new(-1);

    /// only touched by the one thread that writes the note, and by `watch` before there is one
    struct Mine<T>(UnsafeCell<T>);
    unsafe impl<T> Sync for Mine<T> {}
    /// what looked at the signals before us: Rust knows when a stack was too small
    static BEFORE: Mine<[Option<libc::sigaction>; 4]> = Mine(UnsafeCell::new([None; 4]));

    pub fn watch(file: Option<std::fs::File>) {
        file.into_iter().for_each(|f| FILE.store(f.into_raw_fd(), Relaxed));
        #[cfg(target_os = "macos")]
        learn();
        for (i, (signal, _)) in SIGNALS.iter().enumerate() {
            unsafe {
                let mut new: libc::sigaction = std::mem::zeroed();
                new.sa_sigaction = died as *const () as usize;
                new.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
                let mut old: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(*signal, std::ptr::null(), &mut old) == 0 {
                    (*BEFORE.0.get())[i] = Some(old);
                    libc::sigaction(*signal, &new, std::ptr::null_mut());
                }
            }
        }
    }

    extern "C" fn died(signal: c_int, info: *mut siginfo_t, context: *mut c_void) {
        let i = SIGNALS.iter().position(|s| s.0 == signal).unwrap_or(0);
        let (at, stack) = registers(context);
        let sent = unsafe { (*info).si_code } <= 0;
        let (mut all, mut n) = ([at; DEEP], 1);
        // Without the tables of every library nobody knows for sure who called whom. What lies on the stack and looks like a way
        // back is noted, some of it was over long ago.
        #[cfg(target_os = "linux")]
        for word in learn(stack).step_by(8).take(1 << 14) {
            let word = unsafe { *(word as *const usize) };
            if n < DEEP && called(word) {
                (all[n], n) = (word, n + 1);
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (stack, &mut n);
        if sent {
            note(format_args!("{}", SIGNALS[i].1), &all[..n]);
        } else {
            note(format_args!("{} at the address {:#x}", SIGNALS[i].1, unsafe { (*info).si_addr() } as usize), &all[..n]);
        }
        unsafe {
            if sent {
                // sent by `abort` or somebody else, it does not come again by itself
                libc::signal(signal, libc::SIG_DFL);
                libc::raise(signal);
            } else if let Some(old) = &(*BEFORE.0.get())[i] {
                // the same instruction fails again as soon as this returns, and is told to whoever would have heard it without us
                libc::sigaction(signal, old, std::ptr::null_mut());
            }
        }
    }

    fn registers(context: *mut c_void) -> (usize, usize) {
        let c = context as *const libc::ucontext_t;
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        return unsafe {
            let all = &(*c).uc_mcontext.gregs;
            (all[libc::REG_RIP as usize] as usize, all[libc::REG_RSP as usize] as usize)
        };
        #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
        return unsafe { ((*c).uc_mcontext.pc as usize, (*c).uc_mcontext.sp as usize) };
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        return unsafe { ((*(*c).uc_mcontext).__ss.__pc as usize, (*(*c).uc_mcontext).__ss.__sp as usize) };
        #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
        return unsafe { ((*(*c).uc_mcontext).__ss.__rip as usize, (*(*c).uc_mcontext).__ss.__rsp as usize) };
        #[allow(unreachable_code)]
        {
            let _ = c;
            (0, 0)
        }
    }

    pub fn write(text: &[u8]) {
        for to in [FILE.load(Relaxed), 2] {
            unsafe { libc::write(to, text.as_ptr().cast(), text.len()) };
        }
    }
    pub fn sleep() {
        unsafe { libc::poll(std::ptr::null_mut(), 0, 10) };
    }
    pub fn thread(say: impl FnOnce(&Name)) {
        let name = [const { AtomicU8::new(0) }; 64];
        #[cfg(target_os = "linux")]
        unsafe {
            libc::prctl(libc::PR_GET_NAME, name.as_ptr())
        };
        #[cfg(target_os = "macos")]
        unsafe {
            libc::pthread_getname_np(libc::pthread_self(), name.as_ptr() as *mut _, name.len())
        };
        say(&Name(&name));
    }

    /// a piece of memory with code in it, and the file it came from
    struct Module {
        from: AtomicUsize,
        to: AtomicUsize,
        base: AtomicUsize,
        name: [AtomicU8; 48],
    }
    static MODULES: [Module; 1024] = [const {
        Module { from: AtomicUsize::new(0), to: AtomicUsize::new(0), base: AtomicUsize::new(0), name: [const { AtomicU8::new(0) }; 48] }
    }; 1024];
    static COUNT: AtomicUsize = AtomicUsize::new(0);

    fn add(from: usize, to: usize, base: usize, name: &[u8]) {
        let n = COUNT.load(Relaxed);
        let Some(m) = MODULES.get(n) else { return };
        m.from.store(from, Relaxed);
        m.to.store(to, Relaxed);
        m.base.store(base, Relaxed);
        (0..m.name.len() - 1).for_each(|i| m.name[i].store(name.get(i).copied().unwrap_or(0), Relaxed));
        COUNT.store(n + 1, Release);
    }
    fn find(at: usize) -> Option<&'static Module> {
        let all = &MODULES[..COUNT.load(Acquire)];
        // on a Mac nobody says where one ends, so it is the one that begins last before it
        all.iter().filter(|m| (m.from.load(Relaxed)..m.to.load(Relaxed)).contains(&at)).max_by_key(|m| m.from.load(Relaxed))
    }
    pub fn module(at: usize, say: impl FnOnce(&Name, usize)) {
        match find(at) {
            Some(m) => say(&Name(&m.name), at - m.base.load(Relaxed)),
            None => say(&Name(&[]), at),
        }
    }

    /// Is this a place right behind a call, in memory with code?
    #[cfg(target_os = "linux")]
    fn called(at: usize) -> bool {
        if find(at).is_none_or(|m| at - m.from.load(Relaxed) < 7) {
            return false;
        }
        let byte = |back: usize| unsafe { *((at - back) as *const u8) };
        if cfg!(target_arch = "x86_64") {
            byte(5) == 0xe8 || [2, 3, 4, 6, 7].iter().any(|b| byte(*b) == 0xff && byte(*b - 1) >> 3 & 7 == 2)
        } else {
            true
        }
    }

    /// Reads where everything lies, and says what there is of the stack from this address on. When it was too small the address is
    /// a little below it, where nobody may look.
    #[cfg(target_os = "linux")]
    fn learn(stack: usize) -> std::ops::Range<usize> {
        static ROOM: Mine<[u8; 4096]> = Mine(UnsafeCell::new([0; 4096]));
        static NAME: Mine<[u8; 48]> = Mine(UnsafeCell::new([0; 48]));
        static TAKEN: AtomicU8 = AtomicU8::new(0);
        if TAKEN.swap(1, SeqCst) != 0 {
            return 0..0;
        }
        let (room, name) = unsafe { (&mut *ROOM.0.get(), &mut *NAME.0.get()) };
        let file = unsafe { libc::open(c"/proc/self/maps".as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC) };
        // from-to rights offset device number name
        let (mut field, mut value, mut fields, mut rights, mut len, mut base) = (0, 0usize, [0usize; 4], [0; 4], 0, 0);
        let mut found = 0..0;
        loop {
            let n = unsafe { libc::read(file, room.as_mut_ptr().cast(), room.len()) };
            if n <= 0 {
                break;
            }
            for b in &room[..n as usize] {
                match (*b, field) {
                    (b'\n', _) => {
                        let [from, to, _, offset] = fields;
                        if offset == 0 {
                            base = from;
                        }
                        if found.is_empty() && rights[0] == b'r' && to > stack && from < stack + (1 << 20) {
                            found = from.max(stack)..to;
                        }
                        if rights[0] == b'r' && rights[2] == b'x' && len > 0 {
                            add(from, to, base, &name[..len]);
                        }
                        (field, value, rights, len) = (0, 0, [0; 4], 0);
                    }
                    (b'-', 0) | (b' ', 1..=3) => {
                        fields[field] = value;
                        (field, value) = (field + 1, 0);
                    }
                    (b, 2) => rights = [rights[1], rights[2], rights[3], b],
                    (b, 0..=3) => value = value << 4 | (b as char).to_digit(16).unwrap_or(0) as usize,
                    // only the name of the file, folders say who somebody is
                    (b'/', _) => (field, len) = (5, 0),
                    (b, 5) if len < name.len() => {
                        name[len] = b;
                        len += 1;
                    }
                    _ => {}
                }
            }
        }
        unsafe { libc::close(file) };
        found
    }

    /// What is loaded now. Asking takes a lock, so not when it is too late.
    #[cfg(target_os = "macos")]
    #[allow(deprecated)]
    pub fn learn() {
        COUNT.store(0, Release);
        for i in 0..unsafe { libc::_dyld_image_count() } {
            let (base, name) = unsafe { (libc::_dyld_get_image_header(i) as usize, libc::_dyld_get_image_name(i)) };
            if base != 0 && !name.is_null() {
                let name = unsafe { std::ffi::CStr::from_ptr(name) }.to_bytes();
                add(base, usize::MAX, base, name.rsplit(|b| *b == b'/').next().unwrap_or(name));
            }
        }
    }
}

// stays English
#[cfg(windows)]
mod system {
    use super::*;
    use std::os::windows::io::IntoRawHandle;

    #[repr(C)]
    struct Record {
        code: u32,
        flags: u32,
        next: usize,
        at: usize,
        count: u32,
        more: [usize; 15],
    }
    type Filter = unsafe extern "system" fn(*const *const Record) -> i32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetUnhandledExceptionFilter(filter: Option<Filter>) -> Option<Filter>;
        fn GetStdHandle(which: u32) -> usize;
        fn WriteFile(file: usize, text: *const u8, len: u32, done: *mut u32, _: usize) -> i32;
        fn RtlCaptureStackBackTrace(skip: u32, count: u32, all: *mut usize, _: usize) -> u16;
        fn VirtualQuery(at: usize, about: *mut [usize; 6], size: usize) -> usize;
        fn Sleep(ms: u32);
    }
    // these ask the system itself, those that everybody uses take locks
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryVirtualMemory(process: isize, at: usize, what: u32, out: *mut Text, size: usize, _: usize) -> i32;
        fn NtQueryInformationThread(thread: isize, what: u32, out: *mut Text, size: u32, _: usize) -> i32;
    }
    /// what they answer with: how long a text is, where, and the text
    #[repr(C)]
    struct Text {
        bytes: u16,
        room: u16,
        at: *const u16,
        text: [u16; 400],
    }
    impl Text {
        fn new() -> Text {
            Text { bytes: 0, room: 0, at: std::ptr::null(), text: [0; 400] }
        }
        /// its last part, folders say who somebody is
        fn name(&self) -> [AtomicU8; 64] {
            let out = [const { AtomicU8::new(0) }; 64];
            let len = if self.at.is_null() { 0 } else { self.bytes as usize / 2 };
            let from = self.at.addr().saturating_sub(self.text.as_ptr().addr()) / 2;
            let all = self.text.get(from..from + len).unwrap_or(&[]);
            let last = all.rsplit(|c| *c == b'\\' as u16).next().unwrap_or(all);
            out.iter().take(63).zip(last).for_each(|(to, c)| to.store(u8::try_from(*c).unwrap_or(b'?'), Relaxed));
            out
        }
    }

    static FILE: AtomicUsize = AtomicUsize::new(0);
    static ERRORS: AtomicUsize = AtomicUsize::new(0);
    static BEFORE: std::sync::OnceLock<Option<Filter>> = std::sync::OnceLock::new();

    pub fn watch(file: Option<std::fs::File>) {
        file.into_iter().for_each(|f| FILE.store(f.into_raw_handle() as usize, Relaxed));
        ERRORS.store(unsafe { GetStdHandle(-12i32 as u32) }, Relaxed);
        let _ = BEFORE.set(unsafe { SetUnhandledExceptionFilter(Some(died)) });
    }

    unsafe extern "system" fn died(all: *const *const Record) -> i32 {
        let r = unsafe { &**all };
        let mut calls = [0; DEEP + 1];
        let n = unsafe { RtlCaptureStackBackTrace(0, DEEP as u32, &mut calls[1], 0) } as usize + 1;
        // what is above it are we and the system on the way here
        let from = calls[1..n].iter().position(|c| *c == r.at).map_or(0, |i| i + 1);
        calls[from] = r.at;
        // reading, writing or running what is not there
        match r.code {
            0xC000_0005 | 0xC000_0006 => note(format_args!("exception {:#x} at the address {:#x}", r.code, r.more[1]), &calls[from..n]),
            code => note(format_args!("exception {code:#x}"), &calls[from..n]),
        }
        // 0: go on as if nobody had looked, with the report of Windows and this as the exit code
        BEFORE.get().copied().flatten().map_or(0, |f| unsafe { f(all) })
    }

    pub fn write(text: &[u8]) {
        for to in [&FILE, &ERRORS].map(|h| h.load(Relaxed)) {
            let mut done = 0;
            if to != 0 && to != usize::MAX {
                unsafe { WriteFile(to, text.as_ptr(), text.len() as u32, &mut done, 0) };
            }
        }
    }
    pub fn sleep() {
        unsafe { Sleep(10) };
    }
    pub fn thread(say: impl FnOnce(&Name)) {
        const NAME: u32 = 38;
        let mut t = Text::new();
        let known = unsafe { NtQueryInformationThread(-2, NAME, &mut t, size_of::<Text>() as u32, 0) } >= 0;
        let name = if known { t.name() } else { [const { AtomicU8::new(0) }; 64] };
        say(&Name(&name));
    }
    pub fn module(at: usize, say: impl FnOnce(&Name, usize)) {
        const FILE_NAME: u32 = 2;
        let (mut about, mut t) = ([0; 6], Text::new());
        unsafe {
            VirtualQuery(at, &mut about, size_of_val(&about));
            NtQueryVirtualMemory(-1, at, FILE_NAME, &mut t, size_of::<Text>(), 0);
        }
        say(&Name(&t.name()), at - about[1].min(at));
    }
}

#[cfg(target_os = "macos")]
pub use system::learn;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::tests::{clear, dir};
    use std::process::{Command, Output, Stdio};

    /// Not a test: the others start it in a program of its own, and there it dies.
    #[test]
    #[ignore = "it ends the program"]
    fn dies() {
        let Some(how) = std::env::var_os("RUSTCUT_DIE") else { return };
        let dir = std::path::PathBuf::from(std::env::var_os("RUSTCUT_DIE_IN").unwrap());
        watch(Some(&dir));
        fn deeper(n: u64) -> u64 {
            let room = std::hint::black_box([n; 100]);
            if n == u64::MAX { 0 } else { deeper(n + 1) + room[(n % 100) as usize] }
        }
        match how.to_str().unwrap() {
            "nothing there" => unsafe { std::ptr::write_volatile(std::hint::black_box(0x18) as *mut u32, 1) },
            "too deep" => println!("{}", deeper(0)),
            "after a panic" => {
                let _ = std::panic::catch_unwind(|| panic!("no file /home/somebody/film.mp4 here"));
                unsafe { std::ptr::write_volatile(std::hint::black_box(0x18) as *mut u32, 1) }
            }
            "can not unwind" => {
                extern "C" fn no_way_back() {
                    panic!("in there");
                }
                no_way_back()
            }
            #[cfg(unix)]
            "abort" => unsafe { libc::abort() },
            #[cfg(windows)]
            "debug layer" => {
                #[link(name = "kernel32")]
                unsafe extern "system" {
                    fn RaiseException(code: u32, flags: u32, count: u32, more: usize);
                }
                unsafe { RaiseException(0x87D, 0, 0, 0) }
            }
            other => panic!("{other}?"),
        }
    }

    fn die(how: &str, d: &Path) -> Output {
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.args(["--exact", "crash::tests::dies", "--ignored", "--nocapture"]).env("RUSTCUT_DIE", how).env("RUSTCUT_DIE_IN", d);
        c.stdin(Stdio::null()).output().unwrap()
    }
    fn ends_with(o: &Output, unix: i32, windows: u32) {
        #[cfg(unix)]
        assert_eq!((std::os::unix::process::ExitStatusExt::signal(&o.status), windows > 0), (Some(unix), true));
        #[cfg(windows)]
        assert_eq!((o.status.code().map(|c| c as u32), unix > 0), (Some(windows), true));
    }

    #[test]
    fn whatever_ends_the_program_leaves_a_note() {
        let d = dir("crash");
        let segv = if cfg!(target_os = "macos") { "SIG" } else { "SIGSEGV" };
        let me = std::env::current_exe().unwrap();
        let me = me.file_name().unwrap().to_string_lossy();
        for (how, unix, windows, says) in [
            ("nothing there", 11, 0xC000_0005, [if cfg!(windows) { "exception 0xc0000005 at the address 0x18" } else { segv }, &*me]),
            ("too deep", 6, 0xC000_00FD, [if cfg!(windows) { "exception 0xc00000fd" } else { segv }, &*me]),
            ("after a panic", 11, 0xC000_0005, ["last panic:", "no file ... here"]),
            ("can not unwind", 6, 0xC000_0409, ["ended by a panic", "in there"]),
            #[cfg(unix)]
            ("abort", 6, 1, ["SIGABRT", &*me]),
            #[cfg(windows)]
            ("debug layer", 1, 0x87D, ["exception 0x87d", "+0x"]),
        ] {
            let _ = std::fs::remove_file(d.join(NEW));
            let o = die(how, &d);
            let note = std::fs::read_to_string(d.join(NEW)).unwrap();
            println!("{how}:\n{note}");
            ends_with(&o, unix, windows);
            assert!(note.starts_with(HEAD) && says.iter().all(|s| note.contains(s)), "{how}: {note}");
            assert!(!note.contains(['/', '\\']) || how == "can not unwind" || how == "after a panic", "{note}");
            assert!(!note.contains("somebody") && !note.contains("/home"), "{note}");
            assert!(String::from_utf8_lossy(&o.stderr).replace('\r', "").contains(note.trim()), "{how}");
            assert_eq!(left(&d).as_deref(), Some(note.trim()));
            assert_eq!((left(&d), last(&d).as_deref()), (None, Some(note.trim())));
        }
        clear(&d);
    }
}
