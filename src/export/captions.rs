//! Caption files: SubRip, WebVTT and SubStation Alpha. Read are words and times, how they look is up to our own styles.
//! These files come from everywhere and most have something wrong with them. What can not be read is skipped and named by
//! its line, the rest comes in.
use crate::model::{Cue, TextStyle};
use std::fmt::Write;
use std::io::Read as _;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Srt,
    Vtt,
    Ass,
}
use Kind::*;

/// what one can open
pub const ENDINGS: [&str; 4] = ["srt", "vtt", "ass", "ssa"];
/// the longest film has a tenth of a megabyte
const LARGEST: u64 = 20 << 20;
const MOST: usize = 20_000;
/// nobody reads more at a time, and all of it has to become a picture
const LETTERS: usize = 1000;
const LINES: usize = 20;
/// a hundred hours, in milliseconds
const LATEST: i64 = 360_000_000;

#[derive(Default, Debug)]
pub struct Found {
    pub cues: Vec<Cue>,
    /// lines of the file with something that was left out, and why
    pub skipped: Vec<(usize, &'static str)>,
    /// how it was written, when that had to be guessed
    pub guess: Option<&'static str>,
}

pub fn is_captions(path: &Path) -> bool {
    path.extension().is_some_and(|e| ENDINGS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

pub fn read(path: &Path) -> Result<Found, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut bytes = vec![];
    let file = std::fs::File::open(path).map_err(|e| format!("Could not open {name}: {e}"))?;
    file.take(LARGEST + 1).read_to_end(&mut bytes).map_err(|e| format!("Could not read {name}: {e}"))?;
    if bytes.len() as u64 > LARGEST {
        return Err(format!("{name} is too large for a file with captions"));
    }
    let (text, guess) = letters(&bytes);
    let found = parse(&text);
    match found.skipped.first() {
        Some((line, why)) if found.cues.is_empty() => Err(format!("No captions could be read from {name}. Line {line}: {why}")),
        None if found.cues.is_empty() => Err(format!("There are no captions in {name}")),
        _ => Ok(Found { guess, ..found }),
    }
}

/// The text of a file. Old programs write one byte for a letter and do not say which alphabet it is.
fn letters(bytes: &[u8]) -> (String, Option<&'static str>) {
    let wide = |b: &[u8], little: bool| {
        let units = b.as_chunks::<2>().0.iter().map(|&c| if little { u16::from_le_bytes(c) } else { u16::from_be_bytes(c) });
        char::decode_utf16(units).map(|c| c.unwrap_or('\u{fffd}')).collect::<String>()
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => return (wide(rest, true), None),
        [0xfe, 0xff, rest @ ..] => return (wide(rest, false), None),
        // without its mark, but every file has figures and line ends in it, and half of those is 0
        [_, 0, _, 0, ..] => return (wide(bytes, true), None),
        [0, _, 0, _, ..] => return (wide(bytes, false), None),
        _ => {}
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return (s.trim_start_matches('\u{feff}').into(), None);
    }
    // One wrong byte in a UTF-8 file does not make it something else.
    let loose = String::from_utf8_lossy(bytes);
    let (bad, good) =
        loose.chars().filter(|c| !c.is_ascii()).fold((0, 0), |n, c| if c == '\u{fffd}' { (n.0 + 1, n.1) } else { (n.0, n.1 + 1) });
    if good > bad * 4 {
        return (loose.trim_start_matches('\u{feff}').into(), None);
    }
    // Russian words are made of such letters, in the west they stand alone between others
    let high = |b: &u8| *b >= 0xc0;
    let (alone, beside) = (bytes.iter().filter(|b| high(b)).count(), bytes.windows(2).filter(|w| w.iter().all(high)).count());
    let east = beside * 2 > alone;
    let low = if east { EAST } else { WEST };
    let one = |b: u8| match b {
        0..0x80 => b as char,
        0xc0.. if east => char::from_u32(0x410 + b as u32 - 0xc0).unwrap(),
        // from A0 on the western one is the same as Unicode
        _ => low.chars().nth(b as usize - 0x80).unwrap_or(b as char),
    };
    (bytes.iter().map(|b| one(*b)).collect(), Some(if east { "Windows-1251" } else { "Windows-1252" }))
}

/// Windows-1251 from 80 to BF and Windows-1252 from 80 to 9F
const EAST: &str = "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\u{98}™љ›њќћџ\u{a0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{ad}®Ї°±Ііґµ¶·ё№є»јЅѕї";
const WEST: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";

/// What is in the file decides what it is, the ending is often wrong.
fn parse(text: &str) -> Found {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.lines().collect();
    let has = |word: &str| lines.iter().any(|l| l.trim().eq_ignore_ascii_case(word));
    let mut out = Found::default();
    if has("[events]") {
        events(&lines, &mut out);
    } else {
        blocks(&lines, lines.first().is_some_and(|l| l.starts_with("WEBVTT")), &mut out);
    }
    out
}

impl Found {
    fn add(&mut self, line: usize, start: Option<i64>, end: Option<i64>, text: String) {
        let why = match (start, end) {
            (Some(a), Some(b)) if a >= b => "it ends before it begins",
            (Some(_), Some(_)) if text.is_empty() => "there is no text",
            (Some(_), Some(_)) if self.cues.len() == MOST => "there are too many",
            (Some(start), Some(end)) => return self.cues.push(Cue { start, end, text }),
            _ => "the time can not be read",
        };
        self.skipped.push((line, why));
    }
}

/// "01:02:03,450", "2:03.4" and "0:00:01.50" in milliseconds
fn time(s: &str) -> Option<i64> {
    let (whole, part) = s.trim().split_once([',', '.']).unwrap_or((s.trim(), "0"));
    let number = |x: &str| x.bytes().all(|c| c.is_ascii_digit()).then(|| x.parse::<i64>().ok()).flatten();
    let fields: Vec<i64> = whole.split(':').map(number).collect::<Option<_>>()?;
    let (h, m, s) = match fields[..] {
        [m, s] => (0, m, s),
        [h, m, s] => (h, m, s),
        _ => return None,
    };
    let ms = number(&format!("{part:0<3}").get(..3)?.to_string())?;
    if m > 59 || s > 59 || h > 100 || !part.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((h * 3600 + m * 60 + s) * 1000 + ms).filter(|t| *t <= LATEST)
}

/// The two sides of a line that should be a time. An arrow between words is only text.
fn arrow(line: &str) -> Option<(&str, &str)> {
    let (a, b) = line.split_once("-->")?;
    let clock = |s: &str| s.trim().starts_with(|c: char| c.is_ascii_digit() || c == '-') && s.contains(':');
    (clock(a) && clock(b)).then_some((a, b))
}

fn blocks(lines: &[&str], vtt: bool, out: &mut Found) {
    let times: Vec<usize> = (0..lines.len()).filter(|&i| arrow(lines[i]).is_some()).collect();
    for (n, &i) in times.iter().enumerate() {
        let (a, b) = arrow(lines[i]).unwrap();
        let mut end = times.get(n + 1).copied().unwrap_or(lines.len());
        // the number of the next one
        if end < lines.len() && end > i + 1 && lines[end - 1].trim().bytes().all(|c| c.is_ascii_digit()) {
            end -= 1;
        }
        let mut words = &lines[i + 1..end];
        if vtt {
            // after an empty line there are notes, styles and names
            words = &words[..words.iter().position(|l| l.trim().is_empty()).unwrap_or(words.len())];
        }
        // behind the time there may be a place on the screen
        let b = b.trim().split([' ', '\t']).next().unwrap_or("");
        out.add(i + 1, time(a), time(b), plain(&words.join("\n"), false));
    }
}

fn events(lines: &[&str], out: &mut Found) {
    let (mut inside, mut start, mut end, mut count) = (false, 1, 2, 10);
    for (i, line) in lines.iter().enumerate() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line.eq_ignore_ascii_case("[events]");
        }
        let Some((key, rest)) = line.split_once(':').filter(|_| inside) else { continue };
        if key.eq_ignore_ascii_case("format") {
            let names: Vec<String> = rest.split(',').map(|n| n.trim().to_lowercase()).collect();
            let at = |n: &str| names.iter().position(|x| x == n);
            if let (Some(a), Some(b)) = (at("start"), at("end")) {
                (start, end, count) = (a, b, names.len());
            }
        } else if key.eq_ignore_ascii_case("dialogue") {
            // the text is the last one and has commas of its own
            let v: Vec<&str> = rest.splitn(count, ',').collect();
            let text = v.get(count - 1).copied().unwrap_or("");
            // {\p1} says that numbers for a drawing follow
            let drawn = text.split("\\p").skip(1).any(|s| s.starts_with(|c: char| ('1'..='9').contains(&c)));
            if drawn {
                out.skipped.push((i + 1, "it is a drawing"));
            } else {
                out.add(i + 1, v.get(start).and_then(|s| time(s)), v.get(end).and_then(|s| time(s)), plain(text, true));
            }
        }
    }
}

/// Words without the marks for how they look. Everything else that stands in brackets is text.
fn plain(text: &str, ass: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(['<', '{', '\\']) {
        out += &rest[..i];
        let (sign, after) = (rest.as_bytes()[i], &rest[i + 1..]);
        let next = after.chars().next();
        let tag = |close: char| after.split_once(close);
        rest = match sign {
            b'\\' if ass && matches!(next, Some('N' | 'n' | 'h' | '{' | '}')) => {
                out.push(match next {
                    Some('N' | 'n') => '\n',
                    Some('h') => ' ',
                    c => c.unwrap(),
                });
                &after[1..]
            }
            // so that it is no mark, see `write`
            b'\\' if ass && next == Some(APART) => {
                out.push('\\');
                &after[APART.len_utf8()..]
            }
            b'{' if (ass || next == Some('\\')) && after.contains('}') => tag('}').unwrap().1,
            b'<' if !ass && tag('>').is_some_and(|t| mark(t.0)) => tag('>').unwrap().1,
            c => {
                out.push(c as char);
                after
            }
        };
    }
    out += rest;
    if !ass {
        for (code, sign) in
            [("&lt;", "<"), ("&gt;", ">"), ("&nbsp;", " "), ("&quot;", "\""), ("&#39;", "'"), ("&lrm;", ""), ("&rlm;", ""), ("&amp;", "&")]
        {
            out = out.replace(code, sign);
        }
    }
    let lines = out.lines().map(|l| l.chars().map(|c| if c == '\t' { ' ' } else { c }).filter(|c| !c.is_control()).collect::<String>());
    let lines: Vec<String> = lines.map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).take(LINES).collect();
    lines.join("\n").chars().take(LETTERS).collect::<String>().trim_end().into()
}

fn mark(tag: &str) -> bool {
    let name = tag.trim_start_matches('/').split([' ', '.']).next().unwrap_or("").to_ascii_lowercase();
    matches!(&name[..], "b" | "i" | "u" | "s" | "font" | "c" | "v" | "lang" | "ruby" | "rt") || time(tag).is_some()
}

/// invisible, and takes the meaning from a backslash before a letter
const APART: char = '\u{2060}';

/// The part between two moments, which starts at 0.
pub fn part(cues: Vec<Cue>, from: i64, to: i64) -> Vec<Cue> {
    let seen = cues.into_iter().filter(|c| c.end > from && c.start < to);
    seen.map(|c| Cue { start: c.start.max(from) - from, end: c.end.min(to) - from, ..c }).collect()
}

/// `look` is that of the first one, for the format that can say so: its style, how far below the middle it stands in
/// canvas heights, and the shape of the video.
pub fn write(kind: Kind, cues: &[Cue], look: (&TextStyle, f32, f32)) -> String {
    let mut out = match kind {
        Srt => String::new(),
        Vtt => "WEBVTT\n\n".into(),
        Ass => head(look),
    };
    let clock = |ms: i64| {
        let (h, m, s) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
        match kind {
            Srt => format!("{h:02}:{m:02}:{s:02},{:03}", ms % 1000),
            Vtt => format!("{h:02}:{m:02}:{s:02}.{:03}", ms % 1000),
            Ass => format!("{h}:{m:02}:{s:02}.{:02}", ms % 1000 / 10),
        }
    };
    // an empty line would end the caption
    let lines = |c: &Cue| c.text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect::<Vec<_>>();
    for (n, (c, lines)) in cues.iter().map(|c| (c, lines(c))).filter(|c| !c.1.is_empty()).enumerate() {
        // hundredths are rounded before they are cut off, or a caption moves by a frame
        let (a, b) = if kind == Ass { ((c.start + 5) / 10 * 10, (c.end + 5) / 10 * 10) } else { (c.start, c.end) };
        let (a, b) = (clock(a), clock(b.max(a + if kind == Ass { 10 } else { 1 })));
        let _ = match kind {
            Srt => write!(out, "{}\n{a} --> {b}\n{}\n\n", n + 1, lines.join("\n")),
            Vtt => write!(out, "{a} --> {b}\n{}\n\n", lines.join("\n").replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")),
            Ass => {
                let safe = |l: &String| {
                    let l =
                        ["\\N", "\\n", "\\h", "\\{", "\\}"].iter().fold(l.clone(), |l, m| l.replace(m, &format!("\\{APART}{}", &m[1..])));
                    l.replace('{', "\\{").replace('}', "\\}")
                };
                writeln!(out, "Dialogue: 0,{a},{b},Default,,0,0,0,,{}", lines.iter().map(safe).collect::<Vec<_>>().join("\\N"))
            }
        };
    }
    out
}

fn head((s, y, shape): (&TextStyle, f32, f32)) -> String {
    // blue, green, red, and 0 is solid
    let ink = |[r, g, b, a]: [u8; 4]| format!("&H{:02X}{b:02X}{g:02X}{r:02X}", 255 - a);
    let on = |b: bool| if b { -1 } else { 0 };
    let font = if s.font.is_empty() { "Arial" } else { &s.font }.replace([',', '\n'], " ");
    // a box is as thick as its outline
    let (edge, border, line) = match s.back {
        Some(back) => (ink(back), 3, s.size * 0.3),
        None => (ink(s.outline_color), 1, s.outline),
    };
    let below = ((0.5 - y) * 1080.0 - s.size * 0.6).max(0.0);
    format!(
        "[Script Info]\nScriptType: v4.00+\nWrapStyle: 0\nScaledBorderAndShadow: yes\nPlayResX: {}\nPlayResY: 1080\n\n[V4+ Styles]\n\
        Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, \
        ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
        Style: Default,{font},{:.0},{},{},{edge},{edge},{},{},0,0,100,100,0,0,{border},{line:.1},{:.1},2,60,60,{below:.0},1\n\n[Events]\n\
        Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        (1080.0 * shape).round(),
        s.size * 1.2,
        ink(s.color),
        ink(s.color),
        on(s.bold),
        on(s.italic),
        s.shadow * 0.7,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Bank;
    use crate::export::{self, Format, Progress, Settings, tests::put};
    use crate::media::{
        self,
        tests::{clear, dir, make},
    };
    use crate::model::{Clip, Fps, Kind as Content, Marker, Project};
    use crate::render::Gpu;
    use std::process::Stdio;

    fn cue(start: i64, end: i64, text: &str) -> Cue {
        Cue { start, end, text: text.into() }
    }
    fn seen(text: &str) -> Vec<(i64, i64, String)> {
        parse(text).cues.into_iter().map(|c| (c.start, c.end, c.text)).collect()
    }
    fn is(text: &str, want: &[(i64, i64, &str)]) {
        assert_eq!(seen(text), want.iter().map(|w| (w.0, w.1, w.2.to_string())).collect::<Vec<_>>(), "{text}");
    }

    #[test]
    fn good_files_of_all_three_kinds() {
        let want = [(1000, 2500, "Zażółć gęślą"), (3661040, 3662000, "A, B\nC & <3")];
        is(
            "1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>Zażółć</i> gęślą\r\n\r\n2\r\n01:01:01,040 --> 01:01:02,000\r\n{\\an8}A, B\r\nC & <3\r\n",
            &want,
        );
        is(
            "WEBVTT - film\nKind: captions\n\nNOTE this is\nnothing\n\nSTYLE\n::cue{color:red}\n\nname\n00:01.000 --> 00:02.500 align:start line:0\n\
             <v Joe>Zażółć <c.blue>gęślą</c>\n\nNOTE again\n\n01:01:01.040 --> 01:01:02.000\nA, <00:01.500>B\nC &amp; &lt;3\n",
            &want,
        );
        is(
            "[Script Info]\nTitle: x\n\n[V4+ Styles]\nFormat: Name, Start\nStyle: a,b\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, \
             MarginR, MarginV, Effect, Text\nComment: 0,0:00:00.00,0:00:09.00,D,,0,0,0,,no\nDialogue: 0,0:00:01.00,0:00:02.50,D,,0,0,0,,{\\b1}Zażółć{\\b0} \
             gęślą\nDialogue: 0,1:01:01.04,1:01:02.00,D,,0,0,0,,A, B\\NC & <3\n",
            &want,
        );
        // fields in another order, only some of them
        is("[Events]\nFormat: End,Start,Text\nDialogue: 0:00:02.00,0:00:01.00,a, b", &[(1000, 2000, "a, b")]);
    }

    #[test]
    fn broken_files_lose_only_what_is_broken() {
        let file = "1\n00:00:01,000 --> 00:00:02,000\nfirst\n\n2\n00:00:02,000 --> 00:00:03,000\n\n3\n00:00:0x,000 --> 00:00:04,000\nwrong time\n\n\
            4\n00:00:05,000 --> 00:00:04,000\nbackwards\n\n5\n00:00:06,000 --> 00:00:07,000\nleft --> right\n\nafter an empty line\n\n\
            6\n00:00:08.5 --> 00:00:09\n42\n7\n00:61:00,000 --> 00:62:00,000\nno such minute\n8\n0:00:10,000-->0:00:11,000\nno empty line before";
        is(
            file,
            &[
                (1000, 2000, "first"),
                (6000, 7000, "left --> right\nafter an empty line"),
                (8500, 9000, "42"),
                (10000, 11000, "no empty line before"),
            ],
        );
        let why: Vec<_> = parse(file).skipped;
        let (no, time) = ("there is no text", "the time can not be read");
        assert_eq!(why, [(6, no), (9, time), (13, "it ends before it begins"), (26, time)]);
        assert_eq!(
            parse("[Events]\nDialogue: bad\nDialogue: 0,0:00:01.00,0:00:02.00,D,,0,0,0,,{\\p1}m 0 0 l 9 9\n").skipped,
            [(2, time), (3, "it is a drawing")]
        );
        for none in [
            "",
            "nothing",
            "-->",
            "WEBVTT",
            "[Events]",
            "999999999999999999999:00:00,0 --> 1:00:00,0\na",
            "\u{feff}",
            "<\\{",
            "00:00:01,0 --> 00:00:02,é\na",
        ] {
            assert!(parse(none).cues.is_empty(), "{none}");
        }
        // the limits: letters, lines, and signs that can not be seen
        let long = format!("00:00:01,000 --> 00:00:02,000\n{}", "é".repeat(5000));
        assert_eq!(seen(&long)[0].2.chars().count(), LETTERS);
        let high = format!("00:00:01,000 --> 00:00:02,000\n{}", "a\n".repeat(500));
        assert_eq!(seen(&high)[0].2.lines().count(), LINES);
        assert_eq!(seen("00:01,000 --> 00:02,000\na\tb\u{7}\u{0}c")[0].2, "a bc");
        let many = "00:00:01,000 --> 00:00:02,000\na\n\n".repeat(MOST + 2);
        assert_eq!((parse(&many).cues.len(), parse(&many).skipped.len()), (MOST, 2));
    }

    /// Cut off anywhere, or with any byte changed: something comes out, and nothing falls over.
    #[test]
    fn no_file_stops_the_program() {
        let cues = [cue(1000, 2000, "Zażółć {x} \\N <b>"), cue(2000, 3000, "б")];
        for kind in [Srt, Vtt, Ass] {
            let good = write(kind, &cues, (&TextStyle::default(), 0.3, 1.0)).into_bytes();
            for i in 0..good.len() {
                for change in [0, 0xff, b'<', b'{', b'\\', b'\n', b':'] {
                    let mut bad = good.clone();
                    bad[i] = change;
                    parse(&letters(&bad).0);
                }
                parse(&letters(&good[..i]).0);
            }
        }
    }

    #[test]
    fn old_alphabets_are_read() {
        let text = "1\r\n00:00:01,000 --> 00:00:02,000\r\nПривет, как дела? Ёлка №5\r\n";
        let utf16 = |f: fn(u16) -> [u8; 2], mark: bool| {
            mark.then_some(0xfeff).into_iter().chain(text.encode_utf16()).flat_map(f).collect::<Vec<u8>>()
        };
        for bytes in
            [utf16(u16::to_le_bytes, true), utf16(u16::to_be_bytes, true), utf16(u16::to_le_bytes, false), utf16(u16::to_be_bytes, false)]
        {
            assert_eq!(letters(&bytes).0.trim_start_matches('\u{feff}'), text);
        }
        let in_table = |c: char, table: &str| table.chars().position(|x| x == c).map(|i| i as u8 + 0x80);
        let old = |s: &str, east: bool| -> Vec<u8> {
            let one = |c: char| match c as u32 {
                0..0x80 => c as u8,
                0x410..0x450 if east => (c as u32 - 0x410 + 0xc0) as u8,
                _ if east => in_table(c, EAST).unwrap(),
                n => in_table(c, WEST).unwrap_or(n as u8),
            };
            s.chars().map(one).collect()
        };
        assert_eq!(letters(&old(text, true)), (text.into(), Some("Windows-1251")));
        for west in ["Où est la forêt ? Ça va, garçon…", "Die Bären müssen größer sein, „ja“", "El niño – ¿qué?", "€5"]
        {
            assert_eq!(letters(&old(west, false)), (west.into(), Some("Windows-1252")));
        }
        assert_eq!((EAST.chars().count(), WEST.chars().count()), (64, 32));
        // a wrong byte between good ones does not turn all letters into others
        let mut one = "Zażółć gęślą jaźń".as_bytes().to_vec();
        one.push(0xe9);
        assert_eq!(letters(&one), ("Zażółć gęślą jaźń\u{fffd}".into(), None));
        assert_eq!(letters(b"\xef\xbb\xbfab"), ("ab".into(), None));
    }

    #[test]
    fn what_is_written_comes_back() {
        let d = dir("caption-files");
        let odd = "a \\N b {c} \\{ <i>x</i>?";
        for fps in [Fps { num: 24000, den: 1001 }, Fps { num: 25, den: 1 }, Fps { num: 60, den: 1 }] {
            // through frames and back, also hours later
            let mut p = Project { fps, ..Default::default() };
            let like = Clip::new(0, Content::Text(TextStyle::default()), 0, 1);
            let frames = [(1, 31), (31, 32), (60, 92), (250_000, 250_100)];
            let ms = |f| (fps.secs(f) * 1000.0).round() as i64;
            let cues: Vec<Cue> = frames.iter().map(|f| cue(ms(f.0), ms(f.1), "First\nsecond & last")).collect();
            p.add_captions("a", cues, 0, &like);
            for (kind, ext, codec) in [(Srt, "srt", "subrip"), (Vtt, "vtt", "webvtt"), (Ass, "ass", "ass")] {
                let text = write(kind, &p.captions("a"), (&TextStyle::default(), 0.38, 16.0 / 9.0));
                let mut q = Project { fps, ..Default::default() };
                q.add_captions("a", parse(&text).cues, 0, &like);
                let back: Vec<_> = q.tracks[2].clips.iter().map(|c| (c.start, c.end())).collect();
                assert_eq!(back, frames, "{ext} at {}", fps.f64());
                assert_eq!(q.tracks[2].clips[0].words(), Some("First\nsecond & last"));

                let f = d.join(format!("a.{ext}"));
                std::fs::write(&f, &text).unwrap();
                assert_eq!(read(&f).unwrap().cues.len(), 4);
                let info = streams(&f);
                assert_eq!((&info[0]["codec_name"], info[0]["nb_read_packets"].as_str()), (&serde_json::json!(codec), Some("4")));
            }
        }
        // signs that mean something in the format
        for kind in [Vtt, Ass] {
            assert_eq!(parse(&write(kind, &[cue(0, 1000, odd)], (&TextStyle::default(), 0.0, 1.0))).cues, [cue(0, 1000, odd)]);
        }
        // one without words is left out, and an empty line does not cut the next one off
        let text = write(Srt, &[cue(0, 1000, " \n"), cue(1000, 2000, "a\n\nb")], (&TextStyle::default(), 0.0, 1.0));
        assert_eq!(text, "1\n00:00:01,000 --> 00:00:02,000\na\nb\n\n");
        // not every ending is known, and a video is no text
        assert!(is_captions(Path::new("a.SRT")) && !is_captions(Path::new("a.txt")));
        std::fs::write(d.join("b.srt"), "hello").unwrap();
        assert!(read(&d.join("b.srt")).unwrap_err().starts_with("There are no captions"));
        std::fs::write(d.join("b.srt"), "0:00:03,0 --> 0:00:02,0\nx").unwrap();
        assert!(read(&d.join("b.srt")).unwrap_err().contains("Line 1: it ends before"));
        std::fs::write(d.join("b.srt"), vec![b'a'; LARGEST as usize + 1]).unwrap();
        assert!(read(&d.join("b.srt")).unwrap_err().contains("too large"));
        clear(&d);
    }

    fn streams(file: &Path) -> Vec<serde_json::Value> {
        let mut c = media::tool("ffprobe");
        c.args(["-v", "error", "-count_packets", "-show_streams", "-show_chapters", "-of", "json"]);
        media::open(&mut c, file);
        let out = c.stdout(Stdio::piped()).output().unwrap();
        let info: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        info["streams"].as_array().unwrap().iter().chain(info["chapters"].as_array().unwrap()).cloned().collect()
    }

    #[test]
    fn captions_become_a_track_of_the_video() {
        let gpu = Gpu::headless().unwrap();
        let d = dir("caption-tracks");
        let wav = d.join("a.wav");
        make(&["-f", "lavfi", "-i", "sine=440:r=48000:d=4"], &wav);
        let mut p = Project { w: 320, h: 180, fps: Fps { num: 24000, den: 1001 }, ..Default::default() };
        put(&mut p, 1, &wav, 0, 72, 0);
        let mut like = Clip::new(0, Content::Text(TextStyle { size: 200.0, ..Default::default() }), 0, 1);
        like.anim(crate::model::Param::Y).v = 0.2;
        for (name, word) in [("Polski", "Zażółć"), ("English", "Hello"), ("Late", "never")] {
            let from = if name == "Late" { 60_000 } else { 0 };
            p.add_captions(
                name,
                vec![cue(from, from + 1000, word), cue(from + 1000, from + 2000, "two"), cue(from + 2500, from + 9000, "end")],
                0,
                &like,
            );
        }
        p.tracks[3].hide = true;
        p.markers.push(Marker { t: 30, name: "Middle".into(), ..Default::default() });
        let bright = |out: &Path| {
            let mut c = media::ffmpeg();
            media::open(&mut c, out);
            let c = c.args(["-frames:v", "1", "-pix_fmt", "gray", "-f", "rawvideo", "-"]).stdout(Stdio::piped());
            c.output().unwrap().stdout.iter().filter(|&&v| v > 180).count()
        };
        let go = |out: &Path, names: &[&str], range| {
            let set = Settings {
                replace: true,
                path: out.into(),
                format: Format::H264,
                w: 320,
                h: 180,
                fps: p.fps,
                encoder: "libx264".into(),
                quality: 70,
                bitrate: None,
                sound_bitrate: 128,
                stereo: false,
                range,
                chapters: true,
                captions: names.iter().map(|n| n.to_string()).collect(),
            };
            let progress = Progress::default();
            export::run(&p, &set, gpu.clone(), &Bank::default(), &progress);
            progress.end.lock().unwrap().take().unwrap().unwrap();
            progress.note.lock().unwrap().clone()
        };
        let burnt = d.join("burnt.mp4");
        assert_eq!(go(&burnt, &[], None), None);
        assert!(bright(&burnt) > 100, "without a word they are in the picture");
        assert!(streams(&burnt).iter().all(|s| s["codec_type"] != "subtitle"));

        for ext in ["mp4", "mkv"] {
            let out = d.join(format!("a.{ext}"));
            assert_eq!(go(&out, &["Polski", "English"], None), None);
            let all = streams(&out);
            let kinds: Vec<_> = all.iter().filter_map(|s| s["codec_type"].as_str()).filter(|k| *k != "data").collect();
            assert_eq!(kinds, ["video", "audio", "subtitle", "subtitle"], "{ext}");
            assert_eq!(all[2]["codec_name"], if ext == "mkv" { "subrip" } else { "mov_text" });
            assert!(all[2]["tags"].to_string().contains("Polski") && all[3]["tags"].to_string().contains("English"), "{all:?}");
            assert_eq!(
                all.iter().find(|s| s["tags"]["title"] == "Middle").map(|s| s["start_time"].as_str().unwrap().starts_with("1.25")),
                Some(true)
            );
            assert_eq!(bright(&out), 0, "they are not in the picture as well");
            // the video ends after three seconds, and what comes later is not there
            for (n, word) in [(0, "Zażółć"), (1, "Hello")] {
                let srt = d.join(format!("{ext}{n}.srt"));
                make(&["-i", out.to_str().unwrap(), "-map", &format!("0:s:{n}")], &srt);
                let got: Vec<_> =
                    read(&srt).unwrap().cues.iter().map(|c| ((c.start + 20) / 50, (c.end + 20) / 50, c.text.clone())).collect();
                assert_eq!(got, [(0, 20, word.to_string()), (20, 40, "two".into()), (50, 60, "end".into())], "{ext}");
            }
        }
        // a part of it counts from its own start, and one language has nothing to say there
        let out = d.join("part.mkv");
        assert!(go(&out, &["Polski", "Late"], Some((12, 48))).is_some());
        let srt = d.join("part.srt");
        make(&["-i", out.to_str().unwrap(), "-map", "0:s"], &srt);
        let got: Vec<_> = read(&srt).unwrap().cues.iter().map(|c| ((c.start + 20) / 50, (c.end + 20) / 50)).collect();
        assert_eq!(got, [(0, 10), (10, 30)]);
        assert!(
            std::fs::read_dir(&d).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().contains(".part.")),
            "nothing is left behind"
        );
        clear(&d);
    }
}
