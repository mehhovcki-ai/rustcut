//! Talks to rustcut-speech, the program that listens (tools/speech/speech.cpp says what the two say to each other).
use super::{Order, Progress};
use crate::media::gentle;
use crate::model::{Said, words_of};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

pub const CANCELLED: &str = "cancelled";
/// a driver that hangs says nothing any more, a slow processor may need a while for half a minute of speech
const HANGS: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 90 });

/// It lies in a folder of its own beside rustcut, in the package for the Mac right beside it.
pub fn program() -> Option<PathBuf> {
    if cfg!(debug_assertions)
        && let Some(p) = std::env::var_os("RUSTCUT_SPEECH")
    {
        return Some(p.into());
    }
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let name = format!("rustcut-speech{}", std::env::consts::EXE_SUFFIX);
    [dir.join("speech").join(&name), dir.join(&name)].into_iter().find(|p| p.is_file())
}
/// A rustcut that somebody built without tools/speech.sh can not listen.
pub fn ready() -> bool {
    program().is_some()
}

/// the ones that run, they would hold their files when rustcut wants to replace itself
#[derive(Default)]
struct Running {
    all: Vec<Child>,
    /// rustcut is closed, no new one may begin: an update may be replacing their files
    leaving: bool,
}
static RUNNING: Mutex<Running> = Mutex::new(Running { all: vec![], leaving: false });
/// rustcut is closed. When this is over none of ours runs any more.
pub fn stop() {
    RUNNING.lock().unwrap().leave();
}
impl Running {
    fn leave(&mut self) {
        self.leaving = true;
        self.all.drain(..).for_each(end);
    }
    fn begin(&mut self, c: &mut Command) -> Result<Child, String> {
        if self.leaving { Err(t!("rustcut was closed").into()) } else { c.spawn().map_err(|e| e.to_string()) }
    }
}
fn end(mut c: Child) {
    let _ = c.kill();
    let _ = c.wait();
}

/// a card or driver that failed once is left alone until the next start
static NO_CARD: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
pub(super) fn trust_the_card() {
    NO_CARD.store(false, Ordering::Relaxed);
}

/// `sound` gives the sound from a moment on, in blocks. When a graphics card gives up, the processor goes on from there.
pub fn run<S>(program: &Path, sound: impl Fn(i64) -> S, order: &Order, prog: &Progress) -> Result<Vec<Said>, String>
where
    S: Iterator<Item = Vec<f32>> + Send,
{
    let mut out = Listener::default();
    loop {
        let card = order.card && !NO_CARD.load(Ordering::Relaxed);
        let from = out.done;
        out.begin(from);
        match once(program, sound(from), order, prog, card, &mut out) {
            Ok(()) => return Ok(cleaned(out.words)),
            Err(e) if e == CANCELLED => return Err(e),
            // it may have crashed before it could say that it runs there
            Err(_) if card => NO_CARD.store(true, Ordering::Relaxed),
            Err(e) => return Err(tf!("The part of rustcut that listens has stopped: {e}")),
        }
    }
}

fn once(
    program: &Path,
    sound: impl Iterator<Item = Vec<f32>> + Send,
    order: &Order,
    prog: &Progress,
    card: bool,
    out: &mut Listener,
) -> Result<(), String> {
    let mut c = Command::new(program);
    // Half of what the system counts are the real cores, and more than eight make it slower again
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    c.arg(&order.model).arg(&order.language).arg((cores / 2).clamp(1, 8).to_string());
    if !card {
        c.arg("no-gpu");
    }
    let mut c = gentle(c);
    // it looks for its libraries there too
    if let Some(dir) = program.parent().filter(|d| d.is_dir()) {
        c.current_dir(dir);
    }
    // held until it is in the list, or one could slip through while rustcut is closed
    let mut running = RUNNING.lock().unwrap();
    let mut child = running.begin(c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()))?;
    let (mut input, output, mut errors) = (child.stdin.take().unwrap(), child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let id = child.id();
    running.all.push(child);
    drop(running);
    let kill = || {
        let all = &mut RUNNING.lock().unwrap().all;
        all.iter().position(|c| c.id() == id).map(|i| all.swap_remove(i)).into_iter().for_each(end);
    };
    std::thread::scope(|s| {
        s.spawn(move || {
            for block in sound {
                // it ended, whoever reads knows why
                if input.write_all(bytemuck::cast_slice(&block)).is_err() {
                    return;
                }
            }
        });
        let words = s.spawn(move || {
            let mut text = vec![];
            let _ = errors.read_to_end(&mut text);
            String::from_utf8_lossy(&text).trim().lines().last().unwrap_or_default().to_string()
        });
        let (tx, lines) = channel();
        s.spawn(move || {
            let mut output = BufReader::new(output);
            loop {
                let mut line = vec![];
                match output.read_until(b'\n', &mut line) {
                    Ok(n) if n > 0 && tx.send(line).is_ok() => {}
                    _ => return,
                }
            }
        });
        let (mut last, mut began) = (Instant::now(), false);
        let r = loop {
            if prog.stop.load(Ordering::Relaxed) {
                break Err(CANCELLED);
            }
            match lines.recv_timeout(Duration::from_millis(100)) {
                Ok(line) => {
                    (last, began) = (Instant::now(), true);
                    if out.line(line.strip_suffix(b"\n").unwrap_or(&line)) {
                        break Ok(());
                    }
                    prog.done.store(out.done, Ordering::Relaxed);
                    let first = &mut *prog.first.lock().unwrap();
                    if out.done > 0 && first.is_none() {
                        *first = Some((Instant::now(), out.done));
                    }
                    if out.language.is_some() {
                        prog.language.lock().unwrap().clone_from(&out.language);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break Err(""),
                // before its first word it reads the model from the disk
                Err(RecvTimeoutError::Timeout)
                    if last.elapsed() > if began { HANGS } else { HANGS * 3 } && (out.card || card && !began) =>
                {
                    break Err(t!("the graphics card does not answer"));
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        };
        kill();
        let said = words.join().unwrap_or_default();
        r.map_err(|e| if e.is_empty() { said } else { e.to_string() })
    })
}

/// Puts words together from what the engine says.
#[derive(Default)]
pub struct Listener {
    pub words: Vec<Said>,
    /// everything before this is finished, in milliseconds
    pub done: i64,
    pub language: Option<String>,
    /// it runs on a graphics card
    pub card: bool,
    /// where the sound of this run begins
    base: i64,
    /// Bytes, from, to and chance of the parts of the word that is being written. A letter can be cut in two.
    parts: Vec<(Vec<u8>, i64, i64, f32)>,
    /// the first word of the last piece, and how likely it is that nobody speaks there
    piece: (usize, f32),
}

impl Listener {
    fn begin(&mut self, base: i64) {
        // it comes once more
        self.words.retain(|w| w.start < base);
        (self.base, self.card, self.piece) = (base, false, (self.words.len(), 0.0));
        self.parts.clear();
    }

    /// True when that was the last one.
    pub fn line(&mut self, line: &[u8]) -> bool {
        let mut it = line.splitn(2, |b| *b == b' ');
        let (what, rest) = (it.next().unwrap_or_default(), it.next().unwrap_or_default());
        let field = |i: usize| rest.split(|b| *b == b' ').nth(i).and_then(|f| std::str::from_utf8(f).ok());
        let time = |i: usize| field(i).and_then(|f| f.parse::<i64>().ok()).unwrap_or(0) + self.base;
        let share = |i: usize| field(i).and_then(|f| f.parse::<f32>().ok()).unwrap_or(0.0);
        match what {
            b"on" => self.card = rest != b"CPU",
            b"language" => self.language = field(0).map(str::to_string),
            b"piece" => {
                let silent = share(2);
                self.finish();
                self.piece = (self.words.len(), silent);
            }
            b"token" => {
                let (from, to, p) = (time(0), time(1), share(2));
                let text = rest.splitn(4, |b| *b == b' ').nth(3).unwrap_or_default();
                if text.starts_with(b" ") {
                    self.word();
                }
                self.parts.push((text.to_vec(), from, to, p));
            }
            b"at" => {
                let at = time(0);
                self.finish();
                self.piece = (self.words.len(), 0.0);
                self.done = self.done.max(at);
            }
            b"end" => {
                self.finish();
                return true;
            }
            _ => {}
        }
        false
    }

    /// the word that was being written is whole
    fn word(&mut self) {
        let parts = std::mem::take(&mut self.parts);
        let bytes: Vec<u8> = parts.iter().flat_map(|p| p.0.iter().copied()).collect();
        let text = String::from_utf8_lossy(&bytes).replace('\u{fffd}', "");
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let at = words_of(text);
        if at.is_empty() {
            // a dash or a full stop that stands alone belongs to the word before it
            if let Some(w) = self.words.last_mut().filter(|_| !text.contains('♪')) {
                w.text = format!("{} {text}", w.text);
            }
            return;
        }
        // Chinese comes as one long word. Which part has the letter at this byte?
        let lead = bytes.iter().take_while(|b| b.is_ascii_whitespace()).count();
        let mut ends = vec![];
        parts.iter().fold(0, |n, p| {
            ends.push(n + p.0.len());
            n + p.0.len()
        });
        let part = |byte: usize| ends.partition_point(|e| *e <= byte + lead).min(parts.len() - 1);
        for r in at {
            let letters = text[r.clone()].trim_end_matches(|c: char| !c.is_alphanumeric()).len().max(1);
            let (a, b) = (part(r.start), part(r.start + letters - 1));
            let before = self.words.last().map_or(self.base, |w| w.start);
            let start = parts[a].1.max(before);
            // the least sure part of it counts
            let sure = parts[a..=b].iter().map(|p| p.3).fold(1.0, f32::min);
            let end = parts[b].2.max(start + 60);
            if let Some(w) = self.words.last_mut() {
                w.end = w.end.min(start).max(w.start + 1);
            }
            self.words.push(Said { text: text[r].to_string(), start, end, sure: (sure * 100.0).round() as u8 });
        }
    }

    /// The piece is whole. What was made up out of nothing goes: the engine doubts that somebody speaks, and is not sure of the words.
    fn finish(&mut self) {
        self.word();
        let (from, silent) = std::mem::replace(&mut self.piece, (self.words.len(), 0.0));
        let new = &self.words[from.min(self.words.len())..];
        let sure = new.iter().map(|w| w.sure as f32).sum::<f32>() / new.len().max(1) as f32;
        let text: Vec<&str> = new.iter().map(|w| &w.text[..]).collect();
        if silent > 0.6 && sure < 50.0 || signed(&text.join(" ")) {
            self.words.truncate(from);
        }
    }
}

/// Whisper has learned from subtitles, and in noise it remembers who made them. Nobody says these.
// stays English
fn signed(text: &str) -> bool {
    [
        "DimaTorzok",
        "Amara.org",
        "Субтитры сделал",
        "Субтитры создавал",
        "Субтитры подогнал",
        "Редактор субтитров",
        "Subtitles by",
        "Untertitel von",
    ]
    .iter()
    .any(|s| text.contains(s))
}

/// Models get stuck now and then and write the same words over and over. Somebody who says "no no no" is left alone.
fn cleaned(mut words: Vec<Said>) -> Vec<Said> {
    let bare = |w: &Said| w.text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let text: Vec<String> = words.iter().map(bare).collect();
    let mut keep = vec![true; words.len()];
    let mut i = 0;
    while i < text.len() {
        let round = |n: &usize| {
            let same = |k: usize| text.get(i + k * n..i + (k + 1) * n).is_some_and(|w| *w == text[i..i + n]);
            let times = (1..).take_while(|k| same(*k)).count() + 1;
            // the more words the less likely that somebody says them again and again
            (times >= if *n < 3 { 8 } else { 4 }).then_some((*n, times))
        };
        match (1..=12).find_map(|n| round(&n)) {
            Some((n, times)) => {
                // "yeah" ten times over is what they hear in a melody, a sentence was said once at least
                keep[if n < 3 { i } else { i + n }..i + n * times].fill(false);
                i += n * times;
            }
            None => i += 1,
        }
    }
    let mut keep = keep.into_iter();
    words.retain(|_| keep.next().unwrap());
    words
}

#[test]
fn words_that_go_round_and_round() {
    let words = |t: &str| t.split(' ').map(|w| Said { text: w.into(), start: 0, end: 0, sure: 90 }).collect::<Vec<_>>();
    let text = |t: &str| cleaned(words(t)).iter().map(|w| w.text.clone()).collect::<Vec<_>>().join(" ");
    assert_eq!(text("No no no, I said"), "No no no, I said");
    assert_eq!(text(&format!("Well{} and on", " it goes on.".repeat(20))), "Well it goes on. and on");
    assert_eq!(text(&format!("Listen {}", ["yeah,"; 10].join(" "))), "Listen");
    assert_eq!(text(""), "");
}

#[test]
fn none_begins_once_rustcut_is_closed() {
    let sleep = || {
        let mut c = Command::new(if cfg!(windows) { "ping" } else { "sleep" });
        if cfg!(windows) {
            c.args(["-n", "60", "127.0.0.1"])
        } else {
            c.arg("60")
        };
        c.stdout(Stdio::null());
        c
    };
    let mut r = Running::default();
    let c = r.begin(&mut sleep()).unwrap();
    r.all.push(c);
    let start = Instant::now();
    r.leave(); // waits until it is gone, its files are free then
    assert!(r.all.is_empty() && start.elapsed().as_secs() < 20);
    assert!(r.begin(&mut sleep()).is_err());
}
