use crate::lock::Mutex;
use crate::model::{plain, replace_file};
use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Where releases come from. It has to be readable without an account.
const RELEASES: &str = "https://api.github.com/repos/rustcut/rustcut/releases?per_page=50";
/// Only files signed with the other half of this key are installed, whoever gets hold of the download page.
// stays English
const KEY: &str = "RWTxXQkIoiBMjg4anwdhfPbGZGTEL0f6ySj3wtNTNWkjjlldiAunhvr7";
const SYSTEM: &str = if cfg!(windows) {
    "windows"
} else if cfg!(target_os = "macos") {
    if cfg!(target_arch = "aarch64") { "macos" } else { "macos-intel" }
} else {
    "linux"
};
const PACKED: &str = if cfg!(windows) { "zip" } else { "tar.gz" };
/// Next to the program, so files can be moved into place in one go. On a Mac that is where all programs are.
const FOLDER: &str = if cfg!(target_os = "macos") { ".rustcut-update" } else { ".update" };

#[derive(Clone, Default, PartialEq, Debug)]
pub enum State {
    #[default]
    Idle,
    Looking,
    Newest,
    /// there is a newer one, the user decides
    Found(Offer),
    Loading(Offer),
    /// downloaded and checked, goes in when the program ends
    Ready(Ready),
    Failed(String),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Offer {
    pub version: String,
    /// what is new, as written on the release page
    pub notes: String,
    /// Why nobody should stay on this version, from a line "Required: ..." in the notes. It counts for every
    /// release that was skipped, not only for the newest.
    pub required: Option<String>,
    file: String,
    signature: String,
    /// bytes of the download, 0 when unknown
    size: u64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Ready {
    pub version: String,
    dir: PathBuf,
    mine: Option<Arc<Mine>>,
}

/// The folder of the update belongs to one window. Who has this lock may fill, install and empty it, the system lets go of it
/// however the window ends.
#[derive(Debug)]
struct Mine(#[expect(dead_code)] std::fs::File);
impl PartialEq for Mine {
    fn eq(&self, _: &Mine) -> bool {
        true
    }
}

/// Builds for development can try it with other releases: RUSTCUT_RELEASES and RUSTCUT_KEY
pub fn setting(name: &str, real: &str) -> String {
    std::env::var(name).ok().filter(|_| cfg!(debug_assertions)).unwrap_or(real.into())
}

/// shared with the thread that looks and downloads
pub type Update = Arc<Mutex<State>>;

/// How finished a version is. Someone on a channel gets everything from there up: beta also gets staging and
/// releases. The name stands in the version: 0.2.0-beta.3
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Channel {
    Alpha,
    Beta,
    Staging,
    Release,
}

impl Channel {
    pub const ALL: [(Channel, &'static str); 4] =
        [(Channel::Release, "Release"), (Channel::Staging, "Staging"), (Channel::Beta, "Beta"), (Channel::Alpha, "Alpha")];

    pub fn about(self) -> &'static str {
        match self {
            Channel::Release => "Finished and tested versions",
            Channel::Staging => "Nearly finished ones, in their last checks",
            Channel::Beta => "New things early. They mostly work",
            Channel::Alpha => "The newest of everything. Things will break, keep copies of your projects",
        }
    }
    /// what this program itself is, the channel of everyone who did not choose one
    pub fn mine() -> Channel {
        version(env!("CARGO_PKG_VERSION")).map_or(Channel::Release, |v| v.1)
    }
}

/// compares like this: 0.2.0-alpha.9 < 0.2.0-beta.1 < 0.2.0 < 0.2.1-alpha.1
type Version = ([u32; 3], Channel, u32);

fn version(s: &str) -> Option<Version> {
    let s = s.strip_prefix('v').unwrap_or(s);
    let (numbers, label) = s.split_once('-').unwrap_or((s, "release.0"));
    let mut parts = numbers.split('.').map(|p| p.parse().ok());
    let v = [parts.next()??, parts.next()??, parts.next()??];
    let (name, n) = label.split_once('.').unwrap_or((label, "0"));
    let channel = Channel::ALL.iter().find(|c| c.1.to_lowercase() == name)?.0;
    parts.next().is_none().then_some((v, channel, n.parse().ok()?))
}

/// Windows brings curl and tar since 2018, with the certificates of the system. The full path keeps
/// a program of the same name in another folder from being started instead.
fn tool(name: &str) -> Command {
    let mut c = if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into());
        Command::new(Path::new(&root).join("System32").join(format!("{name}.exe")))
    } else {
        Command::new(name)
    };
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no console window
    c
}

fn run(c: Command) -> Result<Vec<u8>, String> {
    tell(c, "")
}
/// Run it with these words on its stdin, for one that listens there.
fn tell(mut c: Command, words: &str) -> Result<Vec<u8>, String> {
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    // when it ended before it heard them, how it ended says more
    child.stdin.take().map(|mut i| i.write_all(words.as_bytes()));
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(o.stdout) } else { Err(String::from_utf8_lossy(&o.stderr).trim().to_string()) }
}

/// Downloads that run. They would outlive rustcut, and Windows does not let go of a file that somebody writes to.
static LOADING: Mutex<Vec<Child>> = Mutex::new(vec![]);
static LEAVING: AtomicBool = AtomicBool::new(false);

/// what `wait` says about something that somebody ended
const STOPPED: &str = "it was stopped";
/// for what nobody can stop but the end of rustcut
static GO_ON: AtomicBool = AtomicBool::new(false);
/// more than any release has
const MOST: u64 = 500_000_000;

/// Start something that writes into a file, `stop` ends it.
fn begin(mut c: Command) -> Result<u32, String> {
    let mut all = LOADING.lock().unwrap();
    if LEAVING.load(Ordering::Relaxed) {
        return Err(t!("rustcut was closed").into());
    }
    let child = c.stdout(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let id = child.id();
    all.push(child);
    Ok(id)
}
fn wait(id: u32, stop: &AtomicBool) -> Result<Vec<u8>, String> {
    loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if stop.load(Ordering::Relaxed) {
            end(|c| c.id() == id);
        }
        let mut all = LOADING.lock().unwrap();
        let Some(i) = all.iter().position(|c| c.id() == id) else { return Err(STOPPED.into()) };
        let Some(how) = all[i].try_wait().map_err(|e| e.to_string())? else { continue };
        let mut said = String::new();
        all.swap_remove(i).stderr.map(|mut e| e.read_to_string(&mut said));
        return if how.success() { Ok(vec![]) } else { Err(said.trim().to_string()) };
    }
}

/// End the download, rustcut is closed.
pub fn stop() {
    LEAVING.store(true, Ordering::Relaxed);
    end(|_| true);
}
fn end(which: impl Fn(&Child) -> bool) {
    for mut c in LOADING.lock().unwrap().extract_if(.., |c| which(c)) {
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// the way to GitHub for people who have trouble reaching it, empty: as the system is set up
static PROXY: Mutex<String> = Mutex::new(String::new());

/// Err says what is wrong with it, then nothing changes.
pub fn set_proxy(p: &str) -> Result<(), String> {
    let p = proxy(p)?;
    *PROXY.lock().unwrap() = p;
    Ok(())
}

/// an address as curl takes it
pub fn proxy(p: &str) -> Result<String, String> {
    let p = p.trim();
    if p.is_empty() {
        return Ok(String::new());
    }
    let (kind, rest) = p.split_once("://").unwrap_or(("http", p));
    let kind = match kind.to_lowercase().as_str() {
        // the h lets the proxy look up names too, where GitHub is blocked that is often half of it
        "socks" | "socks5" | "socks5h" => "socks5h",
        "socks4" | "socks4a" => "socks4a",
        "http" | "https" => "http",
        _ => return Err(t!("This has to begin with http:// or socks5://").into()),
    };
    let rest = rest.trim_end_matches('/');
    let port = rest.rsplit_once(':').filter(|(host, _)| !host.is_empty()).and_then(|(_, port)| port.parse::<u16>().ok());
    if port.is_none_or(|p| p == 0) || rest.contains(|c: char| c.is_whitespace() || c.is_control() || c == '/') {
        return Err(t!("This has to look like socks5://127.0.0.1:1080").into());
    }
    Ok(format!("{kind}://{rest}"))
}

/// What the system says when nobody typed anything. Browsers ask it, curl does not and only knows the variables of the environment,
/// which is all there is on Linux.
fn system_proxy() -> String {
    if ["https_proxy", "HTTPS_PROXY", "all_proxy", "ALL_PROXY"].iter().any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty())) {
        return String::new(); // curl takes it from there
    }
    let ask = |name: &str, args: &[&str]| {
        let mut c = tool(name);
        c.args(args);
        run(c).map(|o| String::from_utf8_lossy(&o).into_owned()).unwrap_or_default()
    };
    let found = if cfg!(windows) {
        of_windows(&ask("reg", &["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings"]))
    } else if cfg!(target_os = "macos") {
        of_mac(&ask("scutil", &["--proxy"]))
    } else {
        None
    };
    found.and_then(|p| proxy(&p).ok()).unwrap_or_default()
}

/// `ProxyEnable REG_DWORD 0x1` and `ProxyServer REG_SZ` with one address for all, or some like `https=127.0.0.1:1;socks=127.0.0.1:2`.
/// ponytail: a script that picks the proxy (AutoConfigURL) is not run, then one has to type it
fn of_windows(text: &str) -> Option<String> {
    let value = |name: &str| {
        let mut words = text.lines().map(str::split_whitespace).find(|w| w.clone().next() == Some(name))?;
        words.nth(2).map(str::to_string)
    };
    let all = value("ProxyServer").filter(|_| value("ProxyEnable").is_some_and(|v| v != "0x0"))?;
    let part = |kind: &str| all.split(';').find_map(|p| p.trim().strip_prefix(kind)?.strip_prefix('=').map(str::to_string));
    let socks = || part("socks").map(|p| if p.contains("://") { p } else { format!("socks5://{p}") });
    part("https").or_else(socks).or_else(|| (!all.contains('=')).then(|| all.clone()))
}

/// lines like `HTTPSEnable : 1`
fn of_mac(text: &str) -> Option<String> {
    let value = |name: &str| text.lines().filter_map(|l| l.split_once(" : ")).find(|l| l.0.trim() == name).map(|l| l.1.trim());
    let of = |kind: &str, scheme: &str| {
        let on = value(&format!("{kind}Enable")) == Some("1");
        on.then(|| Some(format!("{scheme}://{}:{}", value(&format!("{kind}Proxy"))?, value(&format!("{kind}Port"))?))).flatten()
    };
    of("HTTPS", "http").or_else(|| of("SOCKS", "socks5"))
}

/// An address into a file, or into memory. What is in the file already is not fetched again. Not more than `most` bytes,
/// and only until `stop` is set, then the file stays as it is.
pub fn fetch(url: &str, to: Option<&Path>, most: u64, stop: &AtomicBool) -> Result<Vec<u8>, String> {
    let mut r = once(url, to, most, stop);
    // a slow line breaks now and then, go on where it stopped as long as more comes in
    let size = || to.and_then(|p| std::fs::metadata(p).ok()).map_or(0, |m| m.len());
    let (mut had, mut left) = (size(), if to.is_some() { 5 } else { 2 });
    while r.as_ref().is_err_and(|e| e != STOPPED) && (had > 0 || to.is_none()) && left > 0 {
        std::thread::sleep(std::time::Duration::from_secs(2));
        r = once(url, to, most, stop);
        left = if size() > had { 5 } else { left - 1 };
        had = size();
    }
    r
}

/// curl with the proxy and with an end for what stands still. It takes nothing but https, and not more than `most` bytes.
fn curl(most: u64) -> Command {
    let mut c = tool("curl");
    let typed = PROXY.lock().unwrap().clone();
    let proxy = if typed.is_empty() { system_proxy() } else { typed };
    if !proxy.is_empty() {
        // not as an argument, other programs can read those and it may hold a password
        c.env("https_proxy", &proxy).env("HTTPS_PROXY", &proxy).env_remove("no_proxy").env_remove("NO_PROXY");
    }
    // tests have their files here, and a small server
    let only = if cfg!(debug_assertions) { "=https,http,file" } else { "=https" };
    // slow is fine, standing still is not
    c.args(["-fsS", "-g", "--proto", only, "--connect-timeout", "20", "--speed-limit", "200", "--speed-time", "60"]);
    c.arg("--max-filesize").arg(most.to_string()).args(["-A", "rustcut"]);
    c
}

fn once(url: &str, to: Option<&Path>, most: u64, stop: &AtomicBool) -> Result<Vec<u8>, String> {
    let mut c = curl(most);
    c.args(["-L", "--proto-redir", "=https"]);
    if let Some(p) = to {
        c.args(["-C", "-", "-o"]).arg(p);
    }
    c.arg("--").arg(url);
    if to.is_some() { wait(begin(c)?, stop) } else { run(c) }
}

/// Ask an address once, with a line in the header that is nobody's business: arguments can be read by other programs, so it goes
/// through stdin. It is not sent on when the answer is to look elsewhere.
pub fn ask(url: &str, header: &str, most: u64) -> Result<Vec<u8>, String> {
    if header.contains(['"', '\\']) || header.contains(char::is_control) {
        // stays English, nobody sees it
        return Err("this can not be in a header".into());
    }
    let mut c = curl(most);
    c.args(["-K", "-", "--"]).arg(url).stdin(Stdio::piped());
    tell(c, &format!("header = \"{header}\"\n"))
}

/// Some files in one go, `most` bytes each, only from the addresses that are given. Which ones came one sees on the disk.
pub fn get(files: &[(String, PathBuf)], most: u64) -> Result<(), String> {
    let mut c = curl(most);
    for (url, to) in files {
        c.arg("-o").arg(to).arg("--url").arg(url);
    }
    wait(begin(c)?, &GO_ON).map(|_| ())
}

/// the newest release after `now` that is on this channel and has a file for this system
fn newer(releases: &serde_json::Value, now: Version, channel: Channel) -> Option<Offer> {
    let after = |r: &serde_json::Value| version(r["tag_name"].as_str()?).filter(|v| *v > now && v.1 >= channel && r["draft"] != true);
    let mut all: Vec<_> = releases.as_array()?.iter().filter_map(|r| Some((after(r)?, r))).collect();
    all.sort_by_key(|(v, _)| std::cmp::Reverse(*v));
    let text = |r: &serde_json::Value| r["body"].as_str().unwrap_or("").replace('\r', "");
    let reason = |r| text(r).lines().find_map(|l| Some(l.trim().strip_prefix("Required:")?.trim().to_string()));
    let required = all.iter().find_map(|(_, r)| reason(r));
    all.iter().find_map(|(_, r)| {
        let version = r["tag_name"].as_str()?.trim_start_matches('v').to_string();
        let name = format!("rustcut-{version}-{SYSTEM}.{PACKED}");
        let asset = |name: &str| r["assets"].as_array()?.iter().find(|a| a["name"] == name);
        let url = |name: &str| Some(asset(name)?["browser_download_url"].as_str()?.to_string());
        let notes = text(r).lines().filter(|l| !l.trim().starts_with("Required:")).collect::<Vec<_>>().join("\n");
        let notes = notes.trim().chars().take(1500).collect();
        let (file, signature) = (url(&name)?, url(&format!("{name}.minisig"))?);
        Some(Offer { version, notes, required: required.clone(), file, signature, size: asset(&name)?["size"].as_u64().unwrap_or(0) })
    })
}

fn find(releases: &str, now: &str, channel: Channel) -> Result<Option<Offer>, String> {
    let list = fetch(releases, None, MOST, &GO_ON).map_err(|e| tf!("Could not look for updates: {e}"))?;
    let list = serde_json::from_slice(&list).map_err(|e| tf!("Could not look for updates: {e}"))?;
    Ok(newer(&list, version(now).ok_or(t!("no version"))?, channel))
}

/// The download on its way. One that another rustcut left behind has another name, so it is in nobody's way.
fn part(dir: &Path) -> PathBuf {
    dir.join(FOLDER).join(format!("new-{}.{PACKED}", std::process::id()))
}

/// Bytes that are there and bytes there will be, None when nobody can say. Looks at the file, curl reports to nobody.
pub fn progress(o: &Offer) -> Option<(u64, u64)> {
    here(&home()?, o)
}
fn here(dir: &Path, o: &Offer) -> Option<(u64, u64)> {
    let got = std::fs::metadata(part(dir)).map_or(0, |m| m.len());
    (o.size > 0).then_some((got.min(o.size), o.size))
}

/// Download and check a version into the program's folder.
fn load(dir: &Path, offer: &Offer, key: &str) -> Result<Ready, String> {
    let version = &offer.version;
    let work = dir.join(FOLDER);
    let name = format!("rustcut-{version}-{SYSTEM}");
    let blocked = |e| match dir.to_string_lossy().contains("/AppTranslocation/") {
        // until it is moved by hand, a Mac runs a downloaded program from a place that can not be changed
        true => tf!("Version {version} can not be installed yet. Move rustcut into the Applications folder first, then start it there"),
        false => {
            tf!("Version {version} can not be installed, {} can not be written to: {e}", dir.to_string_lossy().trim_start_matches(r"\\?\"))
        }
    };
    std::fs::create_dir_all(&work).map_err(blocked)?;
    let mine = take(dir).ok_or(t!("Another window of rustcut has the update already. Close that one, then it goes in"))?;
    empty(dir);
    let r = (|| -> Result<(), String> {
        let packed = part(dir);
        fetch(&offer.file, Some(&packed), MOST, &GO_ON)?;
        let sig = String::from_utf8_lossy(&fetch(&offer.signature, None, MOST, &GO_ON)?).into_owned();
        let bytes = std::fs::read(&packed).map_err(|e| e.to_string())?;
        let good = PublicKey::from_base64(key).and_then(|k| k.verify(&bytes, &Signature::decode(&sig)?, false));
        good.map_err(|e| tf!("its signature is wrong, it was not installed ({e})"))?;
        let mut c = tool("tar");
        c.arg("-xf").arg(&packed).arg("-C").arg(&work);
        run(c)?;
        // the name inside is signed too, so an old release can not be handed out as a new one
        std::fs::rename(work.join(&name), work.join("new")).map_err(|_| t!("it is another version than it says").to_string())?;
        flush(&work.join("new")).map_err(|e| plain(&e))?;
        let _ = std::fs::remove_file(packed);
        Ok(())
    })();
    if let Err(e) = r {
        empty(dir);
        return Err(tf!("Version {version} could not be fetched: {e}"));
    }
    Ok(Ready { version: version.clone(), dir: dir.into(), mine: Some(Arc::new(mine)) })
}

/// Everything in this folder really is on the disk: after a power cut a program that was only renamed could be empty.
fn flush(dir: &Path) -> std::io::Result<()> {
    for f in std::fs::read_dir(dir)? {
        let f = f?;
        let kind = f.file_type()?;
        if kind.is_dir() {
            flush(&f.path())?;
        } else if kind.is_file() {
            std::fs::File::options().read(true).write(cfg!(windows)).open(f.path())?.sync_all()?;
        }
    }
    Ok(())
}

/// the folder with everything that is replaced
fn home() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    Some(bundle(&exe).unwrap_or(&exe).parent()?.to_path_buf())
}

/// the rustcut.app around the program on a Mac
pub fn bundle(exe: &Path) -> Option<&Path> {
    let app = exe.ancestors().nth(3)?;
    (exe.parent()?.ends_with("Contents/MacOS") && app.extension()? == "app").then_some(app)
}

/// What is unpacked is called rustcut.app. Somebody may have given theirs another name, and that is the one to replace.
fn rename_new(dir: &Path, app: &Path) -> std::io::Result<()> {
    let new = dir.join(FOLDER).join("new");
    std::fs::rename(new.join("rustcut.app"), new.join(app.file_name().unwrap_or_default()))
}

fn work(update: &Update, job: impl FnOnce() -> State + Send + 'static, done: impl FnOnce() + Send + 'static) {
    let update = update.clone();
    std::thread::spawn(move || {
        let s = job();
        *update.lock().unwrap() = s;
        done();
    });
}

/// Look in the background, `done` is called when `update` has changed. A quiet look, one of those every few
/// minutes, leaves everything as it is when it fails or there is nothing new.
pub fn look(update: &Update, channel: Channel, quiet: bool, done: impl FnOnce() + Send + 'static) {
    let mut s = update.lock().unwrap();
    if matches!(*s, State::Looking | State::Loading(_) | State::Ready(_)) {
        return;
    }
    if !quiet {
        *s = State::Looking;
    }
    drop(s);
    let update = update.clone();
    std::thread::spawn(move || {
        let r = find(&setting("RUSTCUT_RELEASES", RELEASES), env!("CARGO_PKG_VERSION"), channel);
        let mut s = update.lock().unwrap();
        if quiet && matches!(*s, State::Looking | State::Loading(_) | State::Ready(_)) {
            return; // something else was started meanwhile
        }
        *s = match r {
            Ok(Some(o)) => State::Found(o),
            Err(_) if quiet => return,
            Ok(None) => State::Newest,
            Err(e) => State::Failed(e),
        };
        drop(s);
        done();
    });
}

/// the user said yes
pub fn accept(update: &Update, offer: Offer, done: impl FnOnce() + Send + 'static) {
    *update.lock().unwrap() = State::Loading(offer.clone());
    let job = move || match home()
        .ok_or(t!("the program's folder is unknown").into())
        .and_then(|d| load(&d, &offer, &setting("RUSTCUT_KEY", KEY)))
    {
        Ok(r) => match std::env::current_exe().ok().as_deref().and_then(bundle).map(|app| rename_new(&r.dir, app)) {
            Some(Err(e)) => State::Failed(tf!("The update could not be prepared: {e}")),
            _ => State::Ready(r),
        },
        Err(e) => State::Failed(e),
    };
    work(update, job, done);
}

/// Is everything still there that this update needs?
pub fn intact(r: &Ready) -> bool {
    r.dir.join(FOLDER).join("new").read_dir().is_ok_and(|mut d| d.next().is_some())
}

fn take(dir: &Path) -> Option<Mine> {
    std::fs::create_dir_all(dir.join(FOLDER)).ok()?;
    let f = std::fs::File::options().read(true).write(true).create(true).truncate(false).open(dir.join(FOLDER).join(LOCK)).ok()?;
    f.try_lock().is_ok().then_some(Mine(f))
}
const LOCK: &str = "lock";
/// every move of an update that is going in, from and to inside of the program's folder
const JOURNAL: &str = "journal";

/// all but the lock, whoever comes next would lock another file
fn empty(dir: &Path) {
    for f in dir.join(FOLDER).read_dir().into_iter().flatten().flatten().filter(|f| f.file_name() != LOCK) {
        let _ = if f.path().is_dir() { std::fs::remove_dir_all(f.path()) } else { std::fs::remove_file(f.path()) };
    }
}

type Moves = Vec<(PathBuf, PathBuf)>;

/// What `install` has to do: the old away, the new into its place. The program itself comes last, so what is there can always start.
fn plan(dir: &Path) -> std::io::Result<Moves> {
    let (new, old) = (Path::new(FOLDER).join("new"), Path::new(FOLDER).join("old"));
    let names = |d: &Path| -> std::io::Result<Vec<PathBuf>> {
        let mut all = std::fs::read_dir(dir.join(d))?.map(|f| Ok(d.join(f?.file_name()))).collect::<std::io::Result<Vec<_>>>()?;
        all.sort();
        Ok(all)
    };
    let program = |p: &PathBuf| p.file_stem().is_some_and(|n| n == "rustcut");
    let mut all = names(&new)?;
    all.sort_by_key(program);
    let mut moves = vec![];
    for from in all {
        let here = PathBuf::from(from.file_name().unwrap_or_default());
        let away = old.join(&here);
        // Windows does not let go of a folder while a program runs in it, but of what is in it. All of the old goes, a part of
        // another version must not stay among the new ones. The app of a Mac is one thing.
        if dir.join(&from).is_dir() && dir.join(&here).is_dir() && from.extension().is_none_or(|x| x != "app") {
            for x in names(&here)? {
                moves.push((x.clone(), old.join(x)));
            }
            for x in names(&from)? {
                moves.push((x.clone(), here.join(x.file_name().unwrap_or_default())));
            }
            continue;
        }
        if dir.join(&here).exists() {
            moves.push((here.clone(), away));
        }
        moves.push((from, here));
    }
    Ok(moves)
}

/// One move. Where the system can, the old file keeps its place until the new one takes it.
fn step(dir: &Path, (from, to): &(PathBuf, PathBuf)) -> std::io::Result<()> {
    let alone = from.parent() == Some(Path::new(""));
    let (from, to) = (dir.join(from), dir.join(to));
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d)?;
    }
    if cfg!(unix) && alone && from.is_file() && std::fs::hard_link(&from, &to).is_ok() {
        return Ok(());
    }
    std::fs::rename(from, to)
}

/// Everything that was moved goes back, the last one first. Also after half of it, however often.
fn undo(dir: &Path, moves: &Moves) -> bool {
    let mut whole = true;
    for (from, to) in moves.iter().rev().map(|(a, b)| (dir.join(a), dir.join(b))) {
        if !from.exists() && to.exists() {
            whole &= std::fs::rename(to, from).is_ok();
        }
    }
    whole
}

/// Put the new files in place. Running programs can not be overwritten on Windows, but they can be moved away.
/// Either all files are the new ones afterwards or none, also when rustcut is killed in between: `clean` sees to that.
pub fn install(r: &Ready) -> Result<(), String> {
    let dir = &r.dir;
    let journal = dir.join(FOLDER).join(JOURNAL);
    let all = || -> std::io::Result<()> {
        let moves = plan(dir)?;
        if moves.is_empty() {
            return Err(std::io::ErrorKind::NotFound.into());
        }
        replace_file(&journal, &serde_json::to_vec(&moves)?)?;
        let r = moves.iter().try_for_each(|m| step(dir, m));
        if r.is_ok() || undo(dir, &moves) {
            let _ = std::fs::remove_file(&journal);
        }
        r
    };
    all().map_err(|e| tf!("The update could not be installed: {}", plain(&e)))
}

/// At the start: finish or take back an update that was cut off, then throw away what is left of it. Not while another window
/// has an update there.
pub fn clean() {
    if let Some(d) = home() {
        clean_in(&d);
    }
}
fn clean_in(dir: &Path) {
    if !dir.join(FOLDER).exists() {
        return;
    }
    let Some(_mine) = take(dir) else { return };
    let journal = std::fs::read(dir.join(FOLDER).join(JOURNAL)).ok();
    if let Some(moves) = journal.and_then(|j| serde_json::from_slice::<Moves>(&j).ok()) {
        let inside = |p: &Path| p.components().all(|c| matches!(c, std::path::Component::Normal(_)));
        let done = moves.last().is_some_and(|(from, to)| !dir.join(from).exists() && dir.join(to).exists());
        if !done && moves.iter().all(|(a, b)| inside(a) && inside(b)) && !undo(dir, &moves) {
            return;
        }
    }
    empty(dir);
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const EXE: &str = if cfg!(windows) {
        "rustcut.exe"
    } else if cfg!(target_os = "macos") {
        "rustcut.app/Contents/MacOS/rustcut"
    } else {
        "rustcut"
    };

    /// a file here as an address
    pub fn url(p: &Path) -> String {
        format!("file:///{}", p.to_string_lossy().trim_start_matches(r"\\?\").trim_start_matches('/').replace('\\', "/"))
    }
    /// a folder with an old program, and a list of releases on disk with the signed files of tests/update
    fn setup(name: &str, tag: &str, change: impl Fn(&Path)) -> (PathBuf, String, String) {
        let d = crate::media::tests::dir(name).canonicalize().unwrap();
        let from = Path::new("tests/update");
        let app = d.join("app");
        std::fs::create_dir_all(app.join(EXE).parent().unwrap()).unwrap();
        std::fs::write(app.join(EXE), "old program").unwrap();
        std::fs::write(app.join("mine.txt"), "untouched").unwrap();
        let real = format!("rustcut-9.9.9-{SYSTEM}.{PACKED}");
        let assets: Vec<_> = ["", ".minisig"]
            .map(|x| {
                std::fs::copy(from.join(format!("{real}{x}")), d.join(format!("{real}{x}"))).unwrap();
                let name = format!("rustcut-{}-{SYSTEM}.{PACKED}{x}", tag.trim_start_matches('v'));
                let size = std::fs::metadata(d.join(format!("{real}{x}"))).unwrap().len();
                serde_json::json!({ "name": name, "size": size, "browser_download_url": url(&d.join(format!("{real}{x}"))) })
            })
            .into();
        change(&d.join(&real));
        let list = serde_json::json!([{ "tag_name": "ffmpeg-small", "assets": [] }, { "tag_name": tag, "draft": false, "assets": assets }]);
        std::fs::write(d.join("list.json"), list.to_string()).unwrap();
        let key = std::fs::read_to_string(from.join("test.pub")).unwrap().lines().nth(1).unwrap().to_string();
        (app, url(&d.join("list.json")), key)
    }
    fn read(p: PathBuf) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn fetches_checks_and_installs() {
        let (app, list, key) = setup("update", "v9.9.9", |_| {});
        assert_eq!(find(&list, "9.9.9", Channel::Release).unwrap(), None, "nothing to do for the same version");
        let offer = find(&list, "0.1.3", Channel::Release).unwrap().unwrap();
        // half of it is there
        std::fs::create_dir(app.join(FOLDER)).unwrap();
        assert_eq!(here(&app, &offer), Some((0, offer.size)));
        std::fs::write(part(&app), vec![0; offer.size as usize / 2]).unwrap();
        assert_eq!(here(&app, &offer), Some((offer.size / 2, offer.size)));
        let r = load(&app, &offer, &key).unwrap();
        assert_eq!((r.version.as_str(), read(app.join(EXE)).as_str()), ("9.9.9", "old program"), "nothing changes before the end");
        // the program is running while it is replaced
        let running = std::fs::File::open(app.join(EXE)).unwrap();
        install(&r).unwrap();
        drop(running);
        assert_eq!(read(app.join(EXE)), "new program");
        assert_eq!((read(app.join("extra.dll")), read(app.join("mine.txt"))), ("added".into(), "untouched".into()));
        std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
    }

    #[test]
    fn refuses_what_is_not_ours() {
        // one byte more than was signed, an older release under a new number, and a file signed by someone else
        let more = |p: &Path| std::fs::write(p, [std::fs::read(p).unwrap(), vec![0]].concat()).unwrap();
        let (app, list, key) = setup("forged", "v9.9.9", more);
        let get = |app: &Path, list: &str, key: &str| load(app, &find(list, "0.1.3", Channel::Release).unwrap().unwrap(), key).unwrap_err();
        assert!(get(&app, &list, &key).contains("signature"));
        let (old, relabelled, _) = setup("relabelled", "v10.0.0", |_| {});
        assert!(get(&old, &relabelled, &key).contains("another version"));
        assert!(get(&old, &relabelled, KEY).contains("signature"));
        for app in [app, old] {
            let left = std::fs::read_dir(&app).unwrap().chain(std::fs::read_dir(app.join(FOLDER)).unwrap());
            assert_eq!(left.count(), 4, "nothing is left behind but an empty folder with its lock");
            std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn a_failed_swap_puts_everything_back() {
        let (app, list, key) = setup("halfway", "v9.9.9", |_| {});
        let r = load(&app, &find(&list, "0.1.3", Channel::Release).unwrap().unwrap(), &key).unwrap();
        // a folder where the old file should go makes one of the moves fail
        std::fs::create_dir_all(app.join(FOLDER).join("old").join(EXE).join("x")).unwrap();
        assert!(install(&r).is_err());
        assert_eq!(read(app.join(EXE)), "old program");
        assert!(!app.join("extra.dll").exists());
        std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
    }

    #[test]
    fn an_update_that_was_cut_off_is_taken_back() {
        let d = crate::media::tests::dir("cutoff").canonicalize().unwrap();
        let (new, exe) = (d.join(FOLDER).join("new"), if cfg!(windows) { "rustcut.exe" } else { "rustcut" });
        let fill = || {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                _ = std::fs::remove_dir_all(e.path()).or_else(|_| std::fs::remove_file(e.path()));
            }
            std::fs::create_dir_all(d.join("speech")).unwrap();
            std::fs::create_dir_all(new.join("speech")).unwrap();
            for f in [exe, "ffmpeg", "speech/engine", "speech/only old"] {
                std::fs::write(d.join(f), "old").unwrap();
            }
            for f in [exe, "ffmpeg", "speech/engine", "speech/only new", "z"] {
                std::fs::write(new.join(f), "new").unwrap();
            }
        };
        let all = || {
            let of = |d: &Path| std::fs::read_dir(d).unwrap().flatten().map(|f| f.path()).filter(|f| f.is_file()).collect::<Vec<_>>();
            let mut all = [of(&d), of(&d.join("speech"))].concat();
            all.sort();
            all.iter().map(|f| format!("{} {}", f.file_name().unwrap().to_string_lossy(), read(f.clone()))).collect::<Vec<_>>()
        };
        fill();
        let (before, moves) = (all(), plan(&d).unwrap());
        assert_eq!(moves.last().unwrap().1, Path::new(exe), "the program comes last");
        for n in 0..=moves.len() {
            fill();
            replace_file(&d.join(FOLDER).join(JOURNAL), &serde_json::to_vec(&moves).unwrap()).unwrap();
            for m in &moves[..n] {
                step(&d, m).unwrap();
                assert!(cfg!(windows) || d.join(exe).exists(), "it can start at any time");
            }
            clean_in(&d);
            if n < moves.len() {
                assert_eq!(all(), before, "killed after {n} moves");
            } else {
                assert!(all().iter().all(|f| f.ends_with("new")) && all().len() == 5, "{:?}", all());
            }
            assert_eq!(std::fs::read_dir(d.join(FOLDER)).unwrap().count(), 1, "only the lock is left");
        }
        crate::media::tests::clear(&d);
    }

    #[test]
    fn a_second_window_leaves_the_update_alone() {
        let (app, list, key) = setup("second", "v9.9.9", |_| {});
        let offer = find(&list, "0.1.3", Channel::Release).unwrap().unwrap();
        let first = load(&app, &offer, &key).unwrap();
        clean_in(&app);
        assert!(load(&app, &offer, &key).is_err());
        assert!(intact(&first));
        install(&first).unwrap();
        assert_eq!(read(app.join(EXE)), "new program");
        assert!(!intact(&first) && install(&first).is_err());
        assert_eq!(read(app.join(EXE)), "new program", "twice changes nothing");
        drop(first);
        load(&app, &offer, &key).unwrap();
        crate::media::tests::clear(app.parent().unwrap());
    }

    /// The engine for speech lies in a folder and runs from there, for another window perhaps.
    #[test]
    fn a_folder_is_replaced_while_a_program_runs_in_it() {
        let d = crate::media::tests::dir("folder").canonicalize().unwrap();
        let (speech, new) = (d.join("speech"), d.join(FOLDER).join("new"));
        std::fs::create_dir_all(&speech).unwrap();
        std::fs::create_dir_all(new.join("speech")).unwrap();
        let engine = if cfg!(windows) { "engine.exe" } else { "engine" };
        let real = if cfg!(windows) { "C:\\Windows\\System32\\ping.exe" } else { "/bin/sleep" };
        std::fs::copy(real, speech.join(engine)).unwrap();
        std::fs::write(speech.join("old part"), "of the last version").unwrap();
        for (name, text) in [(engine, "new engine"), ("new part", "x")] {
            std::fs::write(new.join("speech").join(name), text).unwrap();
        }
        let mut c = Command::new(speech.join(engine));
        if cfg!(windows) {
            c.args(["-n", "60", "127.0.0.1"])
        } else {
            c.arg("60")
        };
        // as the engine is started
        let mut running = c.current_dir(&speech).stdout(Stdio::null()).spawn().unwrap();
        let r = Ready { version: "9.9.9".into(), dir: d.clone(), mine: None };
        // Either all files are the new ones or none, wherever it stops: at each of the old files in the folder, some have gone before
        // it then, and at one behind the folder, when all of it was new already.
        std::fs::write(speech.join("third part"), "3").unwrap();
        std::fs::write(new.join("z"), "").unwrap();
        std::fs::write(d.join("z"), "").unwrap();
        let all = || {
            let mut all = vec![];
            for dir in [&d, &speech, &new, &new.join("speech")] {
                let files = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).filter(|f| f.is_file());
                all.extend(files.map(|f| (f.clone(), std::fs::read(f).unwrap())));
            }
            all.sort();
            all
        };
        let before = all();
        let old = d.join(FOLDER).join("old");
        for stuck in ["speech/old part", "speech/third part", &format!("speech/{engine}"), "z"] {
            // there is something already where the old file should go
            std::fs::create_dir_all(old.join(stuck).join("x")).unwrap();
            assert!(install(&r).is_err(), "{stuck}");
            assert!(all() == before, "{stuck}: everything is where it was");
            std::fs::remove_dir_all(&old).unwrap();
        }
        let done = install(&r);
        let alive = running.try_wait().unwrap().is_none();
        running.kill().unwrap();
        running.wait().unwrap();
        done.unwrap();
        assert!(alive, "it ran all the time");
        assert_eq!(read(speech.join(engine)), "new engine");
        assert!(speech.join("new part").exists() && !speech.join("old part").exists());
        crate::media::tests::clear(&d);
    }

    /// the whole rustcut.app goes, with what the old version had in it, and the new one gets the name of the old
    #[cfg(target_os = "macos")]
    #[test]
    fn a_running_app_is_replaced() {
        let (dir, list, key) = setup("bundle", "v9.9.9", |_| {});
        let app = dir.join("my cutter.app");
        std::fs::rename(dir.join("rustcut.app"), &app).unwrap();
        // a program that really runs, from inside
        let exe = app.join("Contents/MacOS/rustcut");
        std::fs::copy("/bin/sleep", &exe).unwrap();
        std::fs::write(app.join("Contents/old.txt"), "").unwrap();
        let mut running = Command::new(&exe).arg("60").spawn().unwrap();
        let r = load(&dir, &find(&list, "0.1.3", Channel::Release).unwrap().unwrap(), &key).unwrap();
        rename_new(&dir, bundle(&exe).unwrap()).unwrap();
        install(&r).unwrap();
        assert!(running.try_wait().unwrap().is_none(), "the old one goes on until it ends by itself");
        running.kill().unwrap();
        running.wait().unwrap();
        assert_eq!(read(exe.clone()), "new program");
        // rights and links come through
        let new = std::fs::metadata(&exe).unwrap();
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&new.permissions()) & 0o111, 0o111);
        assert_eq!(std::fs::read_link(app.join("Contents/link")).unwrap(), Path::new("MacOS/rustcut"));
        assert!(!app.join("Contents/old.txt").exists() && !dir.join("rustcut.app").exists());
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_app_around_a_program() {
        let app = |p| bundle(Path::new(p)).map(|p| p.to_str().unwrap());
        assert_eq!(app("/Applications/rustcut.app/Contents/MacOS/rustcut"), Some("/Applications/rustcut.app"));
        assert_eq!([app("/usr/bin/rustcut"), app("/a/Contents/MacOS/rustcut"), app("rustcut")], [None; 3]);
    }

    #[test]
    fn a_skipped_security_fix_still_counts() {
        let release = |tag: &str, body: &str| {
            let name = format!("rustcut-{}-{SYSTEM}.{PACKED}", &tag[1..]);
            let assets = [name.clone(), name + ".minisig"].map(|n| serde_json::json!({ "browser_download_url": n, "name": n }));
            serde_json::json!({ "tag_name": tag, "body": body, "assets": assets })
        };
        let fix = "Fixes\r\nRequired: a broken video could run code\r\n";
        let all = serde_json::json!([release("v0.1.9", "New: wheels"), release("v0.1.10", "New: masks"), release("v0.1.5", fix)]);
        let o = newer(&all, version("0.1.4").unwrap(), Channel::Release).unwrap();
        assert_eq!((o.version.as_str(), o.notes.as_str()), ("0.1.10", "New: masks"));
        assert_eq!(o.required.as_deref(), Some("a broken video could run code"));
        assert_eq!(newer(&all, version("0.1.5").unwrap(), Channel::Release).unwrap().required, None);
        assert_eq!(newer(&all, version("0.1.10").unwrap(), Channel::Release), None);
    }

    #[test]
    fn proxies_are_understood_and_used() {
        for (typed, want) in [
            ("", ""),
            (" 10.0.0.1:3128 ", "http://10.0.0.1:3128"),
            ("socks5://127.0.0.1:1080/", "socks5h://127.0.0.1:1080"),
            ("HTTP://me:secret@proxy.example:8080", "http://me:secret@proxy.example:8080"),
            ("socks5://[::1]:1080", "socks5h://[::1]:1080"),
        ] {
            assert_eq!(proxy(typed).unwrap(), want);
        }
        for bad in ["10.0.0.1", "ftp://a:1", "a b:1", "a:0", "a:99999", ":80", "a:80/x"] {
            assert!(proxy(bad).is_err(), "{bad}");
        }
        // curl knocks there and names the place it wants to go to
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        set_proxy(&door.local_addr().unwrap().to_string()).unwrap();
        let guest = std::thread::spawn(move || {
            let mut said = [0; 64];
            let n = std::io::Read::read(&mut door.accept().unwrap().0, &mut said).unwrap();
            String::from_utf8_lossy(&said[..n]).into_owned()
        });
        assert!(once("https://github.invalid/x", None, MOST, &GO_ON).is_err());
        set_proxy("").unwrap();
        assert!(guest.join().unwrap().starts_with("CONNECT github.invalid:443"));
    }

    #[test]
    fn a_download_goes_on_where_it_stopped() {
        let d = crate::media::tests::dir("resume").canonicalize().unwrap();
        let (from, to) = (d.join("from"), d.join("to"));
        std::fs::write(&from, "first half, second half").unwrap();
        std::fs::write(&to, "FIRST HALF").unwrap();
        once(&url(&from), Some(&to), MOST, &GO_ON).unwrap();
        assert_eq!(read(to), "FIRST HALF, second half");
        crate::media::tests::clear(&d);
    }

    #[test]
    fn versions_compare_as_numbers() {
        let all = ["0.1.9", "0.1.10-alpha.2", "0.1.10-alpha.11", "0.1.10-beta.1", "0.1.10-staging.1", "0.1.10", "v0.2.0-alpha.1"];
        let all = all.map(|v| version(v).unwrap());
        assert!(all.windows(2).all(|w| w[0] < w[1]));
        assert_eq!([version("v0.1.0-test2"), version("1.2"), version("1.2.3.4"), version("ffmpeg-small")], [None; 4]);
        assert!(version(env!("CARGO_PKG_VERSION")).is_some());
    }

    #[test]
    fn a_channel_gets_what_is_at_least_as_finished() {
        let release = |tag: &str| {
            let name = format!("rustcut-{}-{SYSTEM}.{PACKED}", &tag[1..]);
            let assets = [name.clone(), name + ".minisig"].map(|n| serde_json::json!({ "browser_download_url": n, "name": n }));
            serde_json::json!({ "tag_name": tag, "assets": assets })
        };
        let all = serde_json::json!(["v0.2.0-alpha.4", "v0.2.0-beta.1", "v0.1.9-staging.1", "v0.1.8"].map(release));
        let get = |c| newer(&all, version("0.1.7").unwrap(), c).unwrap().version;
        assert_eq!(get(Channel::Release), "0.1.8");
        assert_eq!(get(Channel::Staging), "0.1.9-staging.1");
        assert_eq!(get(Channel::Beta), "0.2.0-beta.1");
        assert_eq!(get(Channel::Alpha), "0.2.0-beta.1", "a beta is further than an alpha of the same version");
        // back from beta to releases: nothing until a release has overtaken it
        assert_eq!(newer(&all, version("0.2.0-beta.1").unwrap(), Channel::Release), None);
    }

    #[test]
    fn the_proxy_of_the_system_is_understood() {
        let win = |on: &str, server: &str| {
            let head = r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
            let text = format!(
                "\r\n{head}\r\n    ProxyEnable    REG_DWORD    {on}\r\n    ProxyServer    REG_SZ    {server}\r\n    User Agent    REG_SZ    x\r\n"
            );
            of_windows(&text).map(|p| proxy(&p).unwrap())
        };
        let some = |p: &str| Some(p.to_string());
        assert_eq!(win("0x1", "127.0.0.1:10809"), some("http://127.0.0.1:10809"));
        assert_eq!(win("0x1", "http://127.0.0.1:10809"), some("http://127.0.0.1:10809"));
        assert_eq!(win("0x1", "http=127.0.0.1:1;https=127.0.0.1:2;socks=127.0.0.1:3"), some("http://127.0.0.1:2"));
        assert_eq!(win("0x1", "socks=127.0.0.1:10808"), some("socks5h://127.0.0.1:10808"));
        // switched off the address stays there
        assert_eq!((win("0x0", "127.0.0.1:10809"), win("0x1", "ftp=127.0.0.1:4"), of_windows("")), (None, None, None));

        let mac = "<dictionary> {\n  HTTPSEnable : 0\n  HTTPSPort : 1\n  HTTPSProxy : 127.0.0.1\n  SOCKSEnable : 1\n  SOCKSPort : 10808\n  SOCKSProxy : 127.0.0.1\n}";
        assert_eq!(of_mac(mac), some("socks5://127.0.0.1:10808"));
        assert_eq!(of_mac(&mac.replace("HTTPSEnable : 0", "HTTPSEnable : 1")), some("http://127.0.0.1:1"));
        assert_eq!(of_mac("<dictionary> {\n}"), None);
    }

    #[test]
    fn a_file_that_somebody_holds_is_in_nobodys_way() {
        let (app, list, key) = setup("held", "v9.9.9", |_| {});
        let offer = find(&list, "0.1.3", Channel::Release).unwrap().unwrap();
        let work = app.join(FOLDER);
        std::fs::create_dir_all(work.join("a")).unwrap();
        std::fs::create_dir_all(work.join("new/old stuff")).unwrap();
        std::fs::write(work.join("a/new-1.zip"), "half").unwrap();
        // as a curl that outlived its rustcut does it
        #[cfg(windows)]
        let held = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::File::options().read(true), 0)
            .open(work.join("a/new-1.zip"))
            .unwrap();
        #[cfg(unix)]
        let rights = |n| std::fs::set_permissions(work.join("a"), std::os::unix::fs::PermissionsExt::from_mode(n)).unwrap();
        #[cfg(unix)]
        rights(0o500);
        let r = load(&app, &offer, &key).unwrap();
        install(&r).unwrap();
        assert_ne!(read(app.join(EXE)), "old program");
        #[cfg(windows)]
        drop(held);
        #[cfg(unix)]
        rights(0o700);
        std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_download_ends_with_rustcut() {
        // something that would go on for a minute
        let mut c = Command::new(if cfg!(windows) { "ping" } else { "sleep" });
        if cfg!(windows) {
            c.args(["-n", "60", "127.0.0.1"])
        } else {
            c.arg("60")
        };
        let id = begin(c).unwrap();
        let start = std::time::Instant::now();
        let job = std::thread::spawn(move || wait(id, &GO_ON));
        end(|c| c.id() == id);
        assert_eq!(job.join().unwrap(), Err(STOPPED.into()));
        assert!(start.elapsed().as_secs() < 20);
    }
}
