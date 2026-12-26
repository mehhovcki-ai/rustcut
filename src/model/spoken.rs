//! When each word of a caption is said. The times lie on the clip like its markers, so cuts, trims and moves know nothing about
//! them. The words that were heard stay beside the text: whoever corrects one keeps the times of all.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::sync::Arc;

/// A word that somebody says, in milliseconds from the start of what was listened to.
#[derive(Clone, PartialEq, Debug)]
pub struct Said {
    pub text: String,
    pub start: i64,
    pub end: i64,
    /// how sure the computer was, in percent
    pub sure: u8,
}

/// The same on a clip, in its frames. In a project file it is a list of four, a film has 20 000 of them.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(from = "(String, i64, i64, u8)", into = "(String, i64, i64, u8)")]
pub struct Word {
    pub text: String,
    pub t: i64,
    pub len: i64,
    pub sure: u8,
}
impl From<(String, i64, i64, u8)> for Word {
    fn from((text, t, len, sure): (String, i64, i64, u8)) -> Word {
        Word { text, t, len, sure }
    }
}
impl From<Word> for (String, i64, i64, u8) {
    fn from(w: Word) -> Self {
        (w.text, w.t, w.len, w.sure)
    }
}

/// a word of the text as it is written now
#[derive(Clone, PartialEq, Debug)]
pub struct Spoken {
    /// where it stands, in bytes
    pub at: Range<usize>,
    pub t: i64,
    pub len: i64,
    pub sure: u8,
}

/// Below this a word is worth a look, in percent.
pub const UNCLEAR: u8 = 50;

/// how the word that is said looks different from the others
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum How {
    Colour,
    /// a box behind it
    Box,
    /// larger, and in its colour
    Pop,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Say {
    pub how: How,
    pub color: [u8; 4],
}

/// The word that is said at a moment, `Clip::style` finds it.
#[derive(Clone, PartialEq, Debug)]
pub struct Lit {
    pub at: Range<usize>,
    /// how far a word that pops has grown, in quarters
    pub grown: u8,
}

/// Japanese and Chinese have no spaces, there every sign is a word
pub fn tight(c: char) -> bool {
    ('\u{3040}'..='\u{9fff}').contains(&c) || ('\u{f900}'..='\u{faff}').contains(&c)
}
/// what is compared of a word: nobody corrects its time with a comma
fn bare(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Where the words of a text are. Signs that stand alone, like a dash, belong to the word before them.
pub fn words_of(text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = vec![];
    let mut lead = None; // signs before the first word
    let mut add = |at: Range<usize>| {
        if text[at.clone()].chars().any(char::is_alphanumeric) {
            out.push(lead.take().unwrap_or(at.start)..at.end);
        } else if let Some(last) = out.last_mut() {
            last.end = at.end;
        } else {
            lead.get_or_insert(at.start);
        }
    };
    let mut from = None;
    let mut after = false; // right behind such a sign
    for (i, c) in text.char_indices() {
        let sign = std::mem::replace(&mut after, tight(c)) && !c.is_alphanumeric();
        if sign && !c.is_whitespace() {
            add(i..i + c.len_utf8());
            after = true;
        } else if c.is_whitespace() || tight(c) {
            if let Some(a) = from.take() {
                add(a..i);
            }
            if tight(c) {
                add(i..i + c.len_utf8());
            }
        } else {
            from.get_or_insert(i);
        }
    }
    if let Some(a) = from {
        add(a..text.len());
    }
    out
}

/// `n` pieces of the time from `from` to `to`, each as long as there is to read in it
fn spread(text: &str, at: &[Range<usize>], from: i64, to: i64) -> Vec<Spoken> {
    let long = |r: &Range<usize>| text[r.clone()].chars().count() as f64 + 1.0;
    let all: f64 = at.iter().map(long).sum();
    let mut done = 0.0;
    let place = |x: f64| from + ((to - from) as f64 * x / all).round() as i64;
    let each = at.iter().map(|r| {
        let t = place(done);
        done += long(r);
        Spoken { at: r.clone(), t, len: (place(done) - t).max(0), sure: 100 }
    });
    each.collect()
}

impl Clip {
    /// The words of its text and when each is said. The ones that were heard are found again in what is written now, words
    /// that somebody wrote anew share the time of those they stand for. Where nothing was heard the time is shared by all.
    /// ponytail: with changes at two places the words between them count as new when their number differs, a real diff
    /// would keep them
    pub fn spoken(&self) -> Vec<Spoken> {
        let Some(text) = self.words() else { return vec![] };
        let at = words_of(text);
        let heard = &self.said;
        if heard.is_empty() || at.is_empty() {
            return spread(text, &at, 0, self.len);
        }
        let new: Vec<String> = at.iter().map(|r| bare(&text[r.clone()])).collect();
        let old: Vec<String> = heard.iter().map(|w| bare(&w.text)).collect();
        let same = |a: usize, b: usize| new[a] == old[b];
        let least = new.len().min(old.len());
        let front = (0..least).take_while(|&i| same(i, i)).count();
        let back = (0..least - front).take_while(|&i| same(new.len() - 1 - i, old.len() - 1 - i)).count();
        let (a, b) = (new.len() - back, old.len() - back);
        let known = |i: usize, k: usize| {
            let w = &heard[k];
            Spoken { at: at[i].clone(), t: w.t, len: w.len, sure: if same(i, k) { w.sure } else { 100 } }
        };
        let mut out: Vec<Spoken> = (0..front).map(|i| known(i, i)).collect();
        if a == b {
            out.extend((front..a).map(|i| known(i, i)));
        } else {
            let end = |w: &Word| w.t + w.len;
            let from = if front < b { heard[front].t } else { front.checked_sub(1).map_or(0, |i| end(&heard[i])) };
            let to = if front < b { end(&heard[b - 1]) } else { heard.get(b).map_or(self.len, |w| w.t) };
            out.extend(spread(text, &at[front..a], from, to.max(from)));
        }
        out.extend((a..new.len()).map(|i| known(i, i + b - a)));
        out
    }

    /// The word that is said at frame `t`. Between two words the first one stays, but not over a pause.
    pub(super) fn lit(&self, t: f64) -> Option<Lit> {
        let all = self.spoken();
        let i = all.partition_point(|w| w.t as f64 <= t).checked_sub(1)?;
        let w = &all[i];
        let (after, pause) = (t - (w.t + w.len) as f64, w.len.max(6) as f64);
        let next = all.get(i + 1).map_or(self.len, |n| n.t);
        if after >= 0.0 && (next - w.t - w.len) as f64 > pause && after > pause / 2.0 {
            return None;
        }
        Some(Lit { at: w.at.clone(), grown: ((t - w.t as f64) as u8).saturating_add(1).min(4) })
    }

    /// change the times of its words
    pub(super) fn retime(&mut self, f: impl Fn(&mut Word)) {
        if !self.said.is_empty() {
            Arc::make_mut(&mut self.said).iter_mut().for_each(f);
        }
    }
    pub(super) fn tidy_said(&mut self) {
        if self.said.len() > 2000 || self.said.iter().any(|w| w.text.len() > 400) {
            self.said = Arc::default();
        }
        self.retime(|w| (w.t, w.len, w.sure) = (w.t.clamp(-FAR, FAR), w.len.clamp(0, FAR), w.sure.min(100)));
    }

    /// Somebody has looked at these words, none is in doubt any more.
    pub fn trust(&mut self) {
        self.retime(|w| w.sure = 100);
    }
}

// from speech to captions

/// how much a caption shows at once
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Amount {
    /// one or two lines, as on television
    #[default]
    Lines,
    /// a few words
    Few,
    One,
}

/// letters in a line that one can read without moving the head
const WIDE: usize = 42;
/// letters in a second that everybody can read
const READ: f64 = 17.0;
/// the shortest and the longest a caption stands, in milliseconds
const SHORT: i64 = 1000;
const LONG: i64 = 7000;
/// A pause that always begins a new caption, and one that is no pause
const PAUSE: i64 = 1200;
const BREATH: i64 = 300;

fn count(s: &str) -> usize {
    s.chars().count()
}
/// words as one text, without spaces where the script has none
fn joined(words: &[Said]) -> String {
    let mut out = String::new();
    for w in words {
        let both = out.chars().next_back().is_some_and(tight) || w.text.chars().next().is_some_and(tight);
        if !out.is_empty() && !both {
            out.push(' ');
        }
        out += &w.text;
    }
    out
}
fn ends_with(w: &str, signs: &str) -> bool {
    w.trim_end_matches(['"', '»', '”', ')', '\'']).ends_with(|c| signs.contains(c))
}
const STOPS: &str = ".!?…。！？";
const COMMAS: &str = ",;:—–、，";

/// Two lines about equally long, better after a sign than within a phrase.
fn folded(words: &[Said], most: usize) -> String {
    let all = joined(words);
    if count(&all) <= most {
        return all;
    }
    let cost = |i: &usize| {
        let (a, b) = (count(&joined(&words[..*i])), count(&joined(&words[*i..])));
        let over = a.max(b).saturating_sub(most) * 20;
        let sign = match &words[i - 1].text {
            w if ends_with(w, COMMAS) || ends_with(w, STOPS) => 0,
            // "in", "the", "в", "и" go with what comes
            w if count(w) <= 3 => 16,
            _ => 8,
        };
        over + a.abs_diff(b) + sign
    };
    match (1..words.len()).min_by_key(cost) {
        Some(i) => format!("{}\n{}", joined(&words[..i]), joined(&words[i..])),
        None => all,
    }
}

/// Cut what was said into captions that people like to read: at the ends of sentences, at pauses and commas, no longer than fits
/// and not faster than one reads. `shape` is the width of the picture by its height, a phone has room for less.
pub fn captions_of(words: &[Said], amount: Amount, shape: f32) -> Vec<Cue> {
    let line = if shape < 1.0 { 24 } else { WIDE };
    let most = match amount {
        Amount::Lines => line * 2,
        Amount::Few => line * 3 / 5,
        Amount::One => 0,
    };
    let gap = |i: usize| words.get(i + 1).map_or(i64::MAX, |n| n.start - words[i].end);
    // what it costs to end a caption after word i
    let end = |i: usize| match () {
        _ if gap(i) >= PAUSE || ends_with(&words[i].text, STOPS) => 0.0,
        _ if ends_with(&words[i].text, COMMAS) => 1.0,
        _ if gap(i) >= BREATH => 1.5,
        // "and", "the", "и", "в": these belong to what comes
        _ if count(&words[i].text) <= 3 => 5.0,
        _ => 3.0,
    };
    // the cheapest way to cut the first i words, and where its last caption begins
    let mut best = vec![(0.0f64, 0usize)];
    for i in 1..=words.len() {
        let mut new = (f64::MAX, i - 1);
        let (mut long, mut inside) = (0, 0.0);
        for from in (0..i).rev() {
            long += count(&words[from].text) + 1;
            let alone = from + 1 == i;
            if !alone && (long - 1 > most || words[i - 1].end - words[from].start > LONG || gap(from) >= PAUSE) {
                break;
            }
            if !alone && ends_with(&words[from].text, STOPS) {
                inside += 2.0;
            }
            // one word alone on the screen looks lost, unless it is a sentence
            let empty = if most > 0 { 1.0 - ((long - 1) as f64 / most as f64).min(1.0) } else { 0.0 };
            let cost = best[from].0 + 1.0 + end(i - 1) + inside + empty * empty * 2.0;
            if cost < new.0 {
                new = (cost, from);
            }
        }
        best.push(new);
    }
    let mut cuts = vec![];
    let mut i = words.len();
    while i > 0 {
        cuts.push(best[i].1..i);
        i = best[i].1;
    }
    cuts.reverse();

    let mut out: Vec<Cue> = vec![];
    for (n, r) in cuts.iter().enumerate() {
        let said = &words[r.clone()];
        let text = if amount == Amount::Lines { folded(said, line) } else { joined(said) };
        let (start, last) = (said[0].start, said[said.len() - 1].end);
        let next = cuts.get(n + 1).map_or(i64::MAX, |r| words[r.start].start);
        // as long as one needs for it, if there is room
        let wish = (start + ((count(&text) as f64 / READ * 1000.0) as i64).clamp(SHORT, LONG)).max(last + 200);
        let mut stop = if amount == Amount::One { last } else { wish }.min(next);
        // a hole of a few pictures flickers
        if next - stop < BREATH + 100 {
            stop = next;
        }
        out.push(Cue { start, end: stop.max(start + 1), text, said: said.to_vec() });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// words of 300 ms each with 100 ms between them, "|" is a pause of two seconds
    fn talk(text: &str) -> Vec<Said> {
        let mut at = 0;
        let mut out = vec![];
        for w in text.split_whitespace() {
            if w == "|" {
                at += 2000;
                continue;
            }
            out.push(Said { text: w.into(), start: at, end: at + 300, sure: 90 });
            at += 400;
        }
        out
    }
    fn texts(words: &[Said], amount: Amount, shape: f32) -> Vec<String> {
        captions_of(words, amount, shape).into_iter().map(|c| c.text).collect()
    }
    /// one caption with these words, at 30 pictures a second
    fn clip(text: &str) -> (Project, Id) {
        let mut p = Project { fps: Fps { num: 30, den: 1 }, ..Default::default() };
        let like = Clip::new(0, Kind::Text(TextStyle::default()), 0, 1);
        let cue = Cue {
            start: 1000,
            end: 5000,
            text: text.into(),
            said: talk(text).into_iter().map(|w| Said { start: w.start + 1000, end: w.end + 1000, ..w }).collect(),
        };
        let id = p.add_captions("Captions", vec![cue], 0, &like).0.unwrap();
        (p, id)
    }
    fn seen(c: &Clip) -> Vec<(&str, i64, u8)> {
        c.spoken().into_iter().map(|w| (&c.words().unwrap()[w.at], w.t, w.sure)).collect()
    }

    #[test]
    fn words_in_every_script() {
        let words = |t: &'static str| words_of(t).into_iter().map(|r| &t[r]).collect::<Vec<_>>();
        assert_eq!(words("— Нет, — сказал\nон ."), ["— Нет, —", "сказал", "он ."]);
        assert_eq!(words("今日は、rust 2"), ["今", "日", "は、", "rust", "2"]);
        assert_eq!((words(""), words(" ... ")), (vec![], vec![]));
    }

    #[test]
    fn captions_end_where_sentences_do() {
        let t = talk(
            "This is the first sentence of the film. And here is another one, which goes on for quite a while until it can not fit into two lines any more and has to be cut.",
        );
        let all = texts(&t, Amount::Lines, 1.8);
        assert_eq!(all[0], "This is the first sentence of the film.");
        assert!(all.iter().all(|c| c.lines().count() <= 2 && c.lines().all(|l| l.chars().count() <= 46)), "{all:#?}");
        assert!(all[1..].iter().all(|c| c.split_whitespace().count() > 3), "no word is left alone: {all:#?}");
        // everything is there, in order
        assert_eq!(all.join(" ").split_whitespace().collect::<Vec<_>>(), t.iter().map(|w| &w.text[..]).collect::<Vec<_>>());
        // small words go with what they belong to
        assert_eq!(
            folded(&talk("Later he was brought to the hospital of that town"), 30),
            "Later he was brought to\nthe hospital of that town".replace(" to\nthe", "\nto the")
        );
        // on a phone less fits
        assert!(texts(&t, Amount::Lines, 0.56).iter().all(|c| c.lines().all(|l| l.chars().count() <= 27)));
        assert!(texts(&t, Amount::Few, 1.8).iter().all(|c| c.chars().count() <= 25 && !c.contains('\n')));
        assert_eq!(texts(&t, Amount::One, 1.8).len(), t.len());
    }

    #[test]
    fn a_pause_begins_a_new_caption() {
        let t = talk("wait for | it now");
        let all = captions_of(&t, Amount::Lines, 1.8);
        assert_eq!(all.iter().map(|c| (&c.text[..], c.start)).collect::<Vec<_>>(), [("wait for", 0), ("it now", 2800)]);
        // it stands long enough to be read, and never into the next one
        assert_eq!((all[0].end, all[1].end), (1000, 3800));
        let fast = captions_of(&talk("one. two. three."), Amount::One, 1.8);
        assert_eq!(fast.iter().map(|c| (c.start, c.end)).collect::<Vec<_>>(), [(0, 400), (400, 800), (800, 1100)]);
        assert!(captions_of(&[], Amount::Lines, 1.8).is_empty());
    }

    #[test]
    fn long_speech_without_any_signs() {
        // some languages and some models write none, and two hours of it must not take long
        let t = talk(&"слово за словом без остановки ".repeat(4000));
        let start = std::time::Instant::now();
        let all = captions_of(&t, Amount::Lines, 1.8);
        assert!(start.elapsed().as_secs() < 5);
        assert_eq!(all.iter().map(|c| c.said.len()).sum::<usize>(), 20_000);
        assert!(all.windows(2).all(|w| w[0].end <= w[1].start && w[0].start < w[0].end));
        assert!(all.iter().all(|c| c.end - c.start <= LONG + 400), "nothing stands forever");
    }

    #[test]
    fn a_corrected_word_keeps_its_time() {
        let (mut p, id) = clip("we met in salts burg last year");
        let c = p.clip(id).unwrap();
        assert_eq!(seen(c)[..3], [("we", 0, 90), ("met", 12, 90), ("in", 24, 90)]);
        let c = p.clip_mut(id).unwrap();
        c.write("We met, in Salzburg last year!".into());
        let now = seen(c);
        assert_eq!(now[1], ("met,", 12, 90), "a comma changes nothing");
        assert_eq!(now[3], ("Salzburg", 36, 100), "one word for two, from the start of the first");
        assert_eq!(now[4..], [("last", 60, 90), ("year!", 72, 90)]);
        c.write("We met in sweet old Salzburg town last year".into());
        let now = seen(c);
        assert_eq!((now[3].1, now[7].1), (36, 60));
        assert!(now.windows(2).all(|w| w[0].1 <= w[1].1), "{now:?}");
        // back as it was heard, nothing was lost
        c.write("we met in salts burg last year".into());
        assert_eq!(seen(c)[4], ("burg", 48, 90));
    }

    #[test]
    fn words_go_along_with_every_edit() {
        let (mut p, id) = clip("one two three four five");
        let on = |p: &Project| {
            let clips = p.tracks.iter().filter(|t| t.captions).flat_map(|t| &t.clips);
            clips.flat_map(|c| seen(c).into_iter().map(|(w, t, _)| (w.to_string(), c.start + t)).collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        let before = on(&p);
        assert_eq!(before[3], ("four".to_string(), 66));
        // Enter before "three": the second one begins when that is said, not at a share of the letters
        let new = p.split_caption(id, SplitAt::Letter(8)).unwrap();
        assert_eq!((p.clip(new).unwrap().start, p.clip(new).unwrap().said.len()), (54, 3));
        assert_eq!(on(&p), before);
        p.join_captions(&[id, new].into()).unwrap();
        assert_eq!(on(&p), before);
        // at the playhead, in the middle of a word
        let new = p.split_caption(id, SplitAt::Frame(56)).unwrap();
        assert_eq!((p.clip(id).unwrap().words(), p.clip(new).unwrap().words()), (Some("one two"), Some("three four five")));
        p.join_captions(&[id, new].into()).unwrap();
        // cut off and pulled out again
        p.trim_start(id, 50, false);
        assert_eq!(on(&p), before);
        p.trim_start(id, 30, false);
        assert_eq!(on(&p), before);
        p.set_fps(Fps { num: 60, den: 1 });
        assert_eq!(on(&p)[3].1, 132);
    }

    #[test]
    fn the_word_that_is_said_is_lit() {
        let (mut p, id) = clip("one two three");
        let c = p.clip_mut(id).unwrap();
        assert_eq!(c.style(0.0).unwrap().lit, None, "only where somebody wants it");
        let Kind::Text(s) = &mut c.kind else { unreachable!() };
        s.say = Some(Say { how: How::Pop, color: [255, 222, 60, 255] });
        let lit = |t: f64| c.style(t).unwrap().lit.clone().map(|l| (&"one two three"[l.at], l.grown));
        assert_eq!([lit(0.0), lit(1.0), lit(8.0)], [Some(("one", 1)), Some(("one", 2)), Some(("one", 4))]);
        assert_eq!(lit(10.0), Some(("one", 4)), "no flicker between two words");
        assert_eq!(lit(12.0), Some(("two", 1)));
        assert_eq!([lit(30.0), lit(110.0)], [Some(("three", 4)), None], "when all is said nothing is lit");
        // one from a file: the time is shared
        c.said = Arc::default();
        let at: Vec<i64> = c.spoken().iter().map(|w| w.t).collect();
        assert_eq!((at.len(), at[0]), (3, 0));
        assert!(at[1] < at[2] && at[2] < c.len);
    }

    #[test]
    fn words_are_saved() {
        let (mut p, _) = clip("one two");
        let d = crate::media::tests::dir("words");
        let f = d.join("a.rustcut");
        p.save(&f).unwrap();
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(text.contains(r#""said":[["one",0,9,90],["two",12,9,90]]"#), "{text}");
        assert!(text.contains(r#""version":6"#));
        let again = Project::load(&f).unwrap();
        assert_eq!(again.tracks, p.tracks);
        // a stranger's numbers
        p.tracks
            .iter_mut()
            .flat_map(|t| &mut t.clips)
            .for_each(|c| c.said = vec![Word { text: "x".into(), t: i64::MIN, len: i64::MAX, sure: 255 }].into());
        p.check().unwrap();
        let c = p.tracks.iter().flat_map(|t| &t.clips).next().unwrap();
        assert_eq!((c.said[0].t, c.said[0].sure), (-FAR, 100));
        c.spoken();
        std::fs::remove_dir_all(d).unwrap();
    }
}
