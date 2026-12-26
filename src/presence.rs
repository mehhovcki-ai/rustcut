//! "rustcut" in the Discord profile of whoever switches that on. It talks to the Discord that runs on this computer, over the
//! pipe it has for that, and to nobody else. How long the video is, that is all it says about it: no names and no pictures.
//! It is English in every language of the window, because others read it.
use crate::lock::Mutex;
use crate::ui::clock;
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::sync::OnceLock;
use std::thread::{self, Thread};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// What Discord calls this program. The number is public, everybody who sees the profile can read it
const APP: &str = "1586382524001812654";
/// Said again this often: that is how one hears that Discord was closed, and how it hears of us when it was opened later
const AGAIN: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Doing {
    Cutting,
    Animating,
    Sound,
    Colour,
    /// so many percent
    Exporting(u8),
}
/// All that is ever told. `video` is how many seconds it is long.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Now {
    pub doing: Doing,
    pub video: f64,
}

impl Now {
    /// what Discord shows. The pictures were given to it under these names, on the page of the program there
    fn shown(self, began: u64) -> Value {
        let (text, picture) = match self.doing {
            Doing::Cutting => ("Cutting".to_string(), "cutting"),
            Doing::Animating => ("Animating".into(), "animating"),
            Doing::Sound => ("Working on the sound".into(), "sound"),
            Doing::Colour => ("Working on the colours".into(), "colour"),
            Doing::Exporting(n) => (format!("Exporting, {n}%"), "exporting"),
        };
        let video = if self.video > 0.0 { format!("Editing a {} video", clock(self.video)) } else { "Starting something new".into() };
        json!({
            "name": "rustcut",
            "details": video,
            "state": text,
            "timestamps": { "start": began },
            "assets": {
                "large_image": picture,
                "large_text": text,
                "small_image": "rustcut",
                "small_text": concat!("rustcut ", env!("CARGO_PKG_VERSION")),
            },
            "buttons": [
                { "label": "Get rustcut", "url": "https://github.com/rustcut/rustcut" },
                { "label": "Join the Discord", "url": "https://discord.gg/5M2BxscqTw" },
            ],
        })
    }
}

static NOW: Mutex<Option<Now>> = Mutex::new(None);

/// None when it is switched off. May be called all the time.
pub fn set(new: Option<Now>) {
    static TALKS: OnceLock<Thread> = OnceLock::new();
    let old = std::mem::replace(&mut *NOW.lock().unwrap(), new);
    // what one does is told the next time, Discord does not want to hear it more often
    if old.is_some() != new.is_some() {
        TALKS.get_or_init(|| thread::spawn(run).thread().clone()).unpark();
    }
}

fn now() -> Option<Now> {
    *NOW.lock().unwrap()
}

fn run() {
    let began = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    loop {
        let Some(first) = now() else {
            thread::park();
            continue;
        };
        // it is not open, or was closed: try again later
        if let Some(mut pipe) = open() {
            let _ = show(&mut pipe, began, first, || {
                thread::park_timeout(AGAIN);
                now()
            });
        }
        if now().is_some() {
            thread::park_timeout(AGAIN);
        }
    }
}

#[cfg(windows)]
fn open() -> Option<std::fs::File> {
    (0..10).find_map(|i| std::fs::File::options().read(true).write(true).open(format!(r"\\?\pipe\discord-ipc-{i}")).ok())
}
#[cfg(unix)]
fn open() -> Option<std::os::unix::net::UnixStream> {
    let places = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].into_iter().filter_map(std::env::var_os).chain(["/tmp".into()]);
    // the last two are those of Flatpak and Snap
    let places = places.flat_map(|p| ["", "app/com.discordapp.Discord", "snap.discord"].map(|s| std::path::Path::new(&p).join(s)));
    let pipe = places
        .flat_map(|p| (0..10).map(move |i| p.join(format!("discord-ipc-{i}"))))
        .find_map(|p| std::os::unix::net::UnixStream::connect(p).ok())?;
    pipe.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    pipe.set_write_timeout(Some(Duration::from_secs(10))).ok()?;
    Some(pipe)
}

/// Be seen until `next` has nothing to tell any more.
fn show(pipe: &mut (impl Read + Write), began: u64, mut now: Now, mut next: impl FnMut() -> Option<Now>) -> io::Result<()> {
    say(pipe, 0, json!({ "v": 1, "client_id": APP }))?;
    let set = |n: u64, what: Value| json!({ "cmd": "SET_ACTIVITY", "nonce": n.to_string(), "args": { "pid": std::process::id(), "activity": what } });
    let mut n = 0;
    loop {
        n += 1;
        say(pipe, 1, set(n, now.shown(began)))?;
        match next() {
            Some(n) => now = n,
            None => return say(pipe, 1, set(n + 1, Value::Null)),
        }
    }
}

/// Send one message and wait for its answer. In front of each stand what it is and how long, both in four bytes.
fn say(pipe: &mut (impl Read + Write), kind: u32, what: Value) -> io::Result<()> {
    let send = |pipe: &mut dyn Write, kind: u32, text: &[u8]| {
        pipe.write_all(&[&kind.to_le_bytes(), &(text.len() as u32).to_le_bytes(), text].concat())?;
        pipe.flush()
    };
    send(pipe, kind, what.to_string().as_bytes())?;
    loop {
        let mut head = [0; 8];
        pipe.read_exact(&mut head)?;
        let [kind, long] = [0, 4].map(|i| u32::from_le_bytes(head[i..i + 4].try_into().unwrap()));
        if long > 1 << 20 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut text = vec![0; long as usize];
        pipe.read_exact(&mut text)?;
        match kind {
            1 => return Ok(()),
            // it asks whether we are there
            3 => send(pipe, 4, &text)?,
            _ => return Err(io::ErrorKind::ConnectionAborted.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a Discord that has its answers ready, and what it was told
    struct Fake(io::Cursor<Vec<u8>>, Vec<u8>);
    impl Read for Fake {
        fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
            self.0.read(to)
        }
    }
    impl Write for Fake {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.1.write(b)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    fn talk(answers: &[u32], times: usize) -> (io::Result<()>, Vec<(u32, Value)>) {
        let answers = answers.iter().flat_map(|k| [&k.to_le_bytes()[..], &2u32.to_le_bytes(), b"{}"].concat()).collect();
        let (mut f, mut left) = (Fake(io::Cursor::new(answers), vec![]), times);
        let r = show(&mut f, 1000, Now { doing: Doing::Cutting, video: 204.0 }, || {
            left -= 1;
            (left > 0).then_some(Now { doing: Doing::Exporting(43), video: 0.0 })
        });
        let (mut said, mut b) = (vec![], &f.1[..]);
        while !b.is_empty() {
            let long = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
            said.push((u32::from_le_bytes(b[..4].try_into().unwrap()), serde_json::from_slice(&b[8..8 + long]).unwrap()));
            b = &b[8 + long..];
        }
        (r, said)
    }

    #[test]
    fn discord_hears_of_it_until_it_is_switched_off() {
        // between two answers it asks whether we are there
        let (r, said) = talk(&[1, 1, 3, 1, 1], 2);
        r.unwrap();
        assert_eq!(said.iter().map(|s| s.0).collect::<Vec<_>>(), [0, 1, 1, 4, 1]);
        assert_eq!(said[0].1["client_id"], APP);
        let shown = &said[1].1["args"]["activity"];
        assert_eq!((&shown["details"], &shown["timestamps"]["start"]), (&json!("Editing a 3:24 video"), &json!(1000)));
        assert_eq!([1, 2].map(|i| said[i].1["args"]["activity"]["state"].clone()), ["Cutting", "Exporting, 43%"]);
        assert!(said[4].1["args"]["activity"].is_null(), "and then it is gone");
        // closed, by saying so or without a word
        assert!(talk(&[1, 2], 5).0.is_err() && talk(&[1], 5).0.is_err());
    }
}
