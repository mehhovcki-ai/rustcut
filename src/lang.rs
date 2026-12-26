//! The language of the window. The English text in the code is the key, `lang/<code>.po` says what it is in another one:
//! `t!("Split")`, and with something in it `tf!("{n} more tracks above")`, which is written like `format!`.
//! Whoever writes a text writes plain English, `tools/lang.py` puts these around it and says what has no translation yet.
//! Only the window ever chooses a language, so the command line, and what is saved, stay English.
use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::{self, Write};
use std::sync::OnceLock;
#[cfg(not(test))]
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct Lang {
    pub code: &'static str,
    /// as those who speak it call it
    pub name: &'static str,
    /// a .po file, None for the language of the code
    file: Option<&'static str>,
    /// names of emoji from tools/emoji.sh, may be empty
    emoji: &'static str,
    /// which of the forms in `{n|...}` goes with a number
    form: fn(u64) -> usize,
    /// what stands before the decimals
    pub point: &'static str,
    /// how much longer its words are than English ones, columns of names get as much wider
    pub room: f32,
}

/// A new language is a file in lang/ and a line here.
// stays English
pub static ALL: [Lang; 2] = [
    Lang { code: "en", name: "English", file: None, emoji: "", form: two, point: ".", room: 1.0 },
    Lang {
        code: "ru",
        name: "Русский",
        file: Some(include_str!("../lang/ru.po")),
        emoji: include_str!("../lang/ru.emoji.txt"),
        form: slavic,
        point: ",",
        room: 1.4,
    },
];

/// 1 clip, 2 clips
fn two(n: u64) -> usize {
    (n != 1) as usize
}
/// 1 клип, 2 клипа, 5 клипов, 21 клип: Russian, Ukrainian, Belarusian
fn slavic(n: u64) -> usize {
    match (n % 10, n % 100) {
        (_, 11..=14) => 2,
        (1, _) => 0,
        (2..=4, _) => 1,
        _ => 2,
    }
}

/// `t!("Split")`, or a text from a table: `t!(kind.name)`
#[macro_export]
macro_rules! t {
    ($text:expr) => {
        $crate::lang::text($text)
    };
}
/// `format!` in the language of the window
#[macro_export]
macro_rules! tf {
    ($text:literal $($rest:tt)*) => {
        $crate::lang::fill($text, format_args!($text $($rest)*))
    };
}

#[cfg(not(test))]
static NOW: AtomicUsize = AtomicUsize::new(0);
// Tests run side by side, each has its own. RUSTCUT_TEST_RU=1 lets them begin in Russian: whatever fails then compares an English
// word, or is a fault that only others see.
#[cfg(test)]
thread_local!(static NOW: std::cell::Cell<usize> = std::cell::Cell::new(std::env::var_os("RUSTCUT_TEST_RU").is_some() as usize));

/// What went through `t!` and `tf!` in English. In the program there is one language for all, but in a test only its own thread
/// speaks Russian: others that it starts, or that work for the test beside it, speak English, and what they say is seen in its
/// window. That is no missing translation.
#[cfg(test)]
static SAID: crate::lock::Mutex<std::collections::BTreeSet<String>> = crate::lock::Mutex::new(std::collections::BTreeSet::new());
#[cfg(test)]
fn said(text: &str) {
    // of another test only whole sentences count, its words are the same as ours
    let thread = std::thread::current();
    let a_test = thread.name().is_some_and(|n| n == "main" || n.contains("::"));
    if (!a_test || a_sentence(text)) && !SAID.lock().unwrap().contains(text) {
        SAID.lock().unwrap().insert(text.into());
    }
}
#[cfg(test)]
fn a_sentence(text: &str) -> bool {
    text.matches(' ').count() > 2
}
/// this text without what another thread has said in it
#[cfg(test)]
pub fn without_others(text: &str) -> String {
    let all = SAID.lock().unwrap();
    let mut left = if all.contains(text) { String::new() } else { text.to_string() };
    all.iter().filter(|s| a_sentence(s)).for_each(|s| left = left.replace(&**s, ""));
    left
}

pub fn now() -> &'static Lang {
    #[cfg(not(test))]
    return &ALL[NOW.load(Ordering::Relaxed)];
    #[cfg(test)]
    &ALL[NOW.get()]
}

/// Speak this one from now on, `code` as in the settings: empty is that of the system.
pub fn speak(code: &str) {
    let system = if code.is_empty() { best(system()) } else { None };
    let n = system.or_else(|| find(code)).unwrap_or(0);
    #[cfg(not(test))]
    NOW.store(n, Ordering::Relaxed);
    #[cfg(test)]
    NOW.set(n);
}

/// "ru_RU.UTF-8" and "ru-RU" are "ru"
fn find(code: &str) -> Option<usize> {
    let short = code.split(['-', '_', '.', '@']).next()?.to_lowercase();
    ALL.iter().position(|l| l.code == short)
}
/// The first one somebody wants that we have.
fn best(wanted: Vec<String>) -> Option<usize> {
    wanted.iter().find_map(|w| find(w))
}

/// The languages of the system, the best first.
fn system() -> Vec<String> {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetUserPreferredUILanguages(flags: u32, count: *mut u32, names: *mut u16, size: *mut u32) -> i32;
        }
        const NAMES: u32 = 8;
        let (mut count, mut names, mut size) = (0, [0u16; 512], 512);
        let known = unsafe { GetUserPreferredUILanguages(NAMES, &mut count, names.as_mut_ptr(), &mut size) } != 0;
        let names = String::from_utf16_lossy(&names[..if known { (size as usize).min(512) } else { 0 }]);
        names.split('\0').filter(|n| !n.is_empty()).map(Into::into).collect()
    }
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSUserDefaults, ns_string};
        let all = NSUserDefaults::standardUserDefaults().stringArrayForKey(ns_string!("AppleLanguages"));
        all.map(|a| a.iter().map(|s| s.to_string()).collect()).unwrap_or_default()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    from_env(|name| std::env::var(name).ok())
}

/// How gettext reads them: the first of the three that is set counts, and LANGUAGE has a list unless that one is C.
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
fn from_env(var: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let var = |name: &str| var(name).filter(|v| !v.is_empty());
    // stays English
    let one = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(var).unwrap_or_default();
    if one.is_empty() || one == "C" || one.starts_with("C.") || one == "POSIX" {
        return vec![];
    }
    let list = var("LANGUAGE").unwrap_or_default();
    list.split(':').filter(|l| !l.is_empty()).map(Into::into).chain([one]).collect()
}

#[derive(Default)]
struct Texts {
    of: HashMap<&'static str, &'static str>,
    /// what a word of the translation says about itself, see `bent`
    about: About,
}
type About = HashMap<&'static str, &'static str>;

fn texts(lang: &'static Lang) -> &'static Texts {
    static READ: [OnceLock<Texts>; ALL.len()] = [const { OnceLock::new() }; ALL.len()];
    let i = ALL.iter().position(|l| l.code == lang.code).unwrap_or(0);
    READ[i].get_or_init(|| {
        let mut all = Texts::default();
        for (key, text) in read(lang.file.unwrap_or("")).into_iter().filter(|e| !e.1.is_empty()) {
            let (text, about) = apart(text.leak());
            all.of.insert(key.leak(), text);
            about.into_iter().for_each(|a| _ = all.about.insert(text, a));
        }
        for l in lang.emoji.lines() {
            let mut l = l.split('\t');
            if let (Some(english), Some(name), Some(words)) = (l.next(), l.next(), l.next()) {
                all.of.insert(("emoji\u{4}".to_string() + english).leak(), name);
                all.of.insert(("emoji words\u{4}".to_string() + english).leak(), words);
            }
        }
        all
    })
}

/// Every text of a .po file with its translation. One with a context has it in front, with \u{4} between, as gettext does.
fn read(file: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    // context, text and translation of the entry that is being read, and which of them goes on in the next line
    let (mut parts, mut at) = ([const { String::new() }; 3], 0);
    let mut done = |parts: &mut [String; 3]| {
        let [context, id, text] = std::mem::take(parts);
        if !id.is_empty() {
            out.push((if context.is_empty() { id } else { format!("{context}\u{4}{id}") }, text));
        }
    };
    for line in file.lines().map(str::trim) {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let quoted = match word {
            "msgctxt" | "msgid" => {
                // an entry begins with its context, or with its text when it has none
                if at == 2 {
                    done(&mut parts);
                }
                at = (word == "msgid") as usize;
                rest
            }
            "msgstr" => {
                at = 2;
                rest
            }
            _ if line.starts_with('"') => line,
            _ => continue,
        };
        let quoted = quoted.trim().trim_start_matches('"');
        let mut signs = quoted.strip_suffix('"').unwrap_or(quoted).chars();
        while let Some(c) = signs.next() {
            parts[at].push(match c {
                '\\' => match signs.next() {
                    Some('n') => '\n',
                    Some('t') => '\t',
                    Some(c) => c,
                    None => break,
                },
                c => c,
            });
        }
    }
    done(&mut parts);
    out
}

/// This text in the language of the window, or as it is when there is none.
pub fn text(english: &str) -> &str {
    let lang = now();
    if lang.file.is_none() {
        #[cfg(test)]
        said(english);
        return english;
    }
    texts(lang).of.get(english).copied().unwrap_or(english)
}

/// The same for a word that is another one here than elsewhere, like "Cut" for the page and for the command.
pub fn text_in<'a>(context: &str, english: &'a str) -> &'a str {
    let lang = now();
    if lang.file.is_none() {
        #[cfg(test)]
        said(english);
        return english;
    }
    texts(lang).of.get(&*format!("{context}\u{4}{english}")).copied().unwrap_or_else(|| text(english))
}

/// A number that is shown and not typed, with the point of this language. `{x:.1}` in `tf!` gets it by itself.
pub fn point(n: impl fmt::Display) -> String {
    n.to_string().replace('.', now().point)
}

/// for comparing: small letters, and ё is typed as е
pub fn low(text: &str) -> String {
    text.to_lowercase().replace('ё', "е")
}

/// What something of the program is found by, in small letters: how it is called here, and in English.
pub fn both(english: &str) -> String {
    let here = text(english);
    if here == english { low(english) } else { low(here) + " " + &low(english) }
}

/// Is every word of `typed` somewhere in these texts of the program, here or in English?
pub fn fits(typed: &str, texts: &[&str]) -> bool {
    let all = texts.iter().map(|t| both(t)).collect::<Vec<_>>().join(" ");
    low(typed).split_whitespace().all(|w| all.contains(w))
}

/// Names rustcut gives by itself. They are saved in English, and a number may stand behind them.
const GIVEN: [&str; 20] = [
    "Video", "Audio", "Main", "Timeline", "Compound", "Group", "Shared", "Reverb", "Voice", "Captions", "Sound", "Track", "Part",
    "My page", "Thing", "Surface", "Screen", "Webcam", "Computer", "Slot",
];

/// A name out of a project as it is shown: "Video 2" is one that rustcut gave, all others were typed by somebody.
pub fn given(name: &str) -> Cow<'_, str> {
    let word = name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
    if now().file.is_none() || !GIVEN.contains(&word) {
        return name.into();
    }
    (text_in("name", word).to_string() + &name[word.len()..]).into()
}

/// Words that rustcut writes into a video for somebody to type over them, in their language. From then on they are theirs: they
/// stay as they are in a window of another language, and nothing may look for them.
pub fn sample(english: &str) -> String {
    text_in("in the video", english).into()
}

/// a part of a pattern like "{n} of {all}"
#[derive(PartialEq, Debug)]
enum Part<'a> {
    Words(String),
    /// its name, and what follows after a colon or a line
    Value(&'a str, &'a str),
}

fn parts(pattern: &str) -> Vec<Part<'_>> {
    let mut out: Vec<Part> = vec![];
    let mut words = String::new();
    let mut rest = pattern;
    while let Some(at) = rest.find(['{', '}']) {
        words += &rest[..at];
        let (sign, after) = rest[at..].split_at(1);
        if after.starts_with(sign) {
            words += sign;
            rest = &after[1..];
            continue;
        }
        let inside = after.split('}').next().unwrap_or("");
        rest = after.get(inside.len() + 1..).unwrap_or("");
        if !words.is_empty() {
            out.push(Part::Words(std::mem::take(&mut words)));
        }
        let cut = inside.find([':', '|']).unwrap_or(inside.len());
        out.push(Part::Value(inside[..cut].trim(), &inside[cut..]));
    }
    words += rest;
    if !words.is_empty() {
        out.push(Part::Words(words));
    }
    out
}

/// `format!` writes the words between two values in one go, that tells the values apart
struct Pieces(Vec<String>);
impl Write for Pieces {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if !s.is_empty() {
            self.0.push(s.into());
        }
        Ok(())
    }
}

/// The same out of the finished text: the compiler writes what it knows beforehand together with the words around it.
fn found(pattern: &[Part], whole: &str) -> Option<Vec<String>> {
    let (mut rest, mut out) = (whole, vec![]);
    for (i, part) in pattern.iter().enumerate() {
        match (part, pattern.get(i + 1)) {
            (Part::Words(w), _) => rest = rest.strip_prefix(&**w)?,
            (_, Some(Part::Words(w))) => {
                let (value, behind) = rest.split_at(rest.find(&**w)?);
                out.push(value);
                rest = behind;
            }
            (_, Some(_)) => return None,
            (_, None) => out.push(std::mem::take(&mut rest)),
        }
    }
    rest.is_empty().then(|| out.into_iter().map(Into::into).collect())
}

/// What `format!` put in for each value of the pattern. None when that can not be said.
fn values(pattern: &[Part], args: fmt::Arguments) -> Option<Vec<String>> {
    let mut all = Pieces(vec![]);
    all.write_fmt(args).ok()?;
    let (mut pieces, mut out) = (all.0.into_iter(), vec![]);
    for (i, part) in pattern.iter().enumerate() {
        match (part, pattern.get(i + 1)) {
            // behind a value they were taken with it
            (Part::Words(w), _) if i == 0 => pieces.next().filter(|p| p == w).map(|_| ())?,
            (Part::Words(_), _) => {}
            // nobody knows where one ends and the other begins
            (Part::Value(..), Some(Part::Value(..))) => return None,
            (Part::Value(..), Some(Part::Words(w))) => {
                let mut value = String::new();
                loop {
                    let p = pieces.next()?;
                    if p == *w {
                        break;
                    }
                    value += &p;
                }
                out.push(value);
            }
            (Part::Value(..), None) => out.push(pieces.by_ref().collect()),
        }
    }
    pieces.next().is_none().then_some(out)
}

/// What `tf!` does. In the translation a value has the name it has in the pattern, or its number when it has none there:
/// "{} of {}" is "{1} of {2}", and "{}" is the next one of these. `{n|clip|clips}` is the word that goes with the number `n`.
pub fn fill(pattern: &'static str, args: fmt::Arguments) -> String {
    let lang = now();
    if lang.file.is_none() {
        let text = args.to_string();
        #[cfg(test)]
        said(&text);
        return text;
    }
    let all = texts(lang);
    put_together(lang, &all.about, all.of.get(pattern).copied().unwrap_or(pattern), pattern, args)
}

/// Many languages bend words. A word tells behind its translation of which kind it is, and how it is after a question:
/// "громкость{=ж|чего:громкости}". A sentence can ask for that, `{what:чего}`, and go by the kind of the word:
/// `{what|ж:Изменена|м:Изменён|Изменено}`, the last one is for all others. The signs are up to who translates, this only compares
/// them. What somebody typed says nothing about itself and is put in as it is.
fn apart(text: &str) -> (&str, Option<&str>) {
    match text.split_once("{=") {
        Some((word, about)) => (word, about.strip_suffix('}')),
        None => (text, None),
    }
}

/// how this word is after that question, or its kind when there is none
fn bent<'a>(about: &'a About, word: &str, asked: Option<&str>) -> Option<&'a str> {
    let mut all = about.get(word)?.split('|').map(|p| p.split_once(':').map_or((None, p), |(q, w)| (Some(q.trim()), w)));
    all.find(|p| p.0 == asked).map(|p| p.1.trim())
}

fn put_together(lang: &Lang, about: &About, translation: &str, pattern: &str, args: fmt::Arguments) -> String {
    let had = parts(pattern);
    let Some(mut values) = values(&had, args).or_else(|| found(&had, &args.to_string())) else { return args.to_string() };
    let names: Vec<(&str, &str)> = had.iter().filter_map(|p| if let Part::Value(n, how) = p { Some((*n, *how)) } else { None }).collect();
    for (v, (_, how)) in values.iter_mut().zip(&names) {
        // {x:.1} is a number, whoever writes {name} may have a point in it
        if how.contains('.') {
            *v = v.replace('.', lang.point);
        }
    }
    // those without a name are counted by themselves, as `format!` does
    let bare: Vec<&String> = names.iter().zip(&values).filter(|(n, _)| n.0.is_empty()).map(|(_, v)| v).collect();
    let value = |name: &str| match name.parse::<usize>() {
        Ok(n) => bare.get(n.checked_sub(1)?).copied(),
        Err(_) => names.iter().position(|n| n.0 == name).and_then(|i| values.get(i)),
    };
    let mut free = 0;
    let mut out = String::new();
    for part in parts(translation) {
        match part {
            Part::Words(w) => out += &w,
            Part::Value(name, how) => {
                let v = if name.is_empty() {
                    free += 1;
                    bare.get(free - 1).copied()
                } else {
                    value(name)
                };
                let Some(v) = v else { return args.to_string() };
                match how.strip_prefix('|') {
                    Some(kinds) if kinds.contains(':') => {
                        let kind = bent(about, v, None).unwrap_or("");
                        let (all, others) = kinds.rsplit_once('|').unwrap_or(("", kinds));
                        let mut all = all.split('|').filter_map(|k| k.split_once(':'));
                        out += all.find(|k| k.0.trim() == kind).map_or(others, |k| k.1.trim_start());
                    }
                    Some(forms) => {
                        let forms: Vec<&str> = forms.split('|').collect();
                        // what is no whole number is told like a few of them: 1,5 клипа
                        let n = v.parse::<u64>().map_or(1, lang.form);
                        out += forms.get(n).or(forms.last()).unwrap_or(&"");
                    }
                    None => out += how.strip_prefix(':').and_then(|q| bent(about, v, Some(q.trim()))).unwrap_or(v),
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
