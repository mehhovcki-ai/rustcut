//! Captions are ordinary text clips on tracks that are marked for them. Tracks with the same name belong together, also
//! those in compound clips: a film cut in scenes still has one list of captions.
use crate::model::*;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

/// Something that is said, and from when to when in milliseconds. What a caption file holds, whoever made it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Cue {
    pub start: i64,
    pub end: i64,
    pub text: String,
    /// its words with their times when somebody was heard saying them, those of a file are not known
    pub said: Vec<Said>,
}

/// more at the same time nobody can read
const ROWS: usize = 4;
/// how much higher the second one at the same time stands, in canvas heights
const HIGHER: f32 = 0.14;
/// more than a film has, and a nest of compound clips from a stranger can have billions
const MOST: usize = 50_000;

/// where a caption is cut in two
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SplitAt {
    /// before this byte of its text, the time is shared by how much there is to read
    Letter(usize),
    /// at this frame, or in its middle when that is somewhere else. The words are shared by the time
    Frame(i64),
}

/// texts of one track in frames, none over another
type Lane = Vec<(i64, i64, String)>;

impl Clip {
    /// what a text says
    pub fn words(&self) -> Option<&str> {
        if let Kind::Text(s) = &self.kind { Some(&s.text) } else { None }
    }
    pub fn write(&mut self, text: String) {
        if let Kind::Text(s) = &mut self.kind {
            s.text = text;
        }
    }
    /// another text that looks and moves like this one
    fn another(&self, id: Id, start: i64, len: i64, text: String) -> Clip {
        let mut c = Clip {
            id,
            start,
            len,
            kin: 0,
            seed: 0,
            group: None,
            trans: None,
            marks: vec![],
            said: Arc::default(),
            name: String::new(),
            ..self.clone()
        };
        c.write(text);
        c.off = false;
        c
    }
}

/// How many bytes at the start of `text` are `low`, which is in small letters.
fn begins(text: &str, low: &[char]) -> Option<usize> {
    let mut left = low.iter();
    for (i, c) in text.char_indices() {
        if left.len() == 0 {
            return Some(i);
        }
        if !c.to_lowercase().all(|c| left.next() == Some(&c)) {
            return None;
        }
    }
    (left.len() == 0).then_some(text.len())
}

/// `text` with something else in all places where `find` stands, in large or small letters. None when it is nowhere.
pub fn replaced(text: &str, find: &str, with: &str) -> Option<String> {
    let low: Vec<char> = find.chars().flat_map(char::to_lowercase).collect();
    let (mut out, mut at, mut any) = (String::new(), 0, false);
    while let Some(c) = text[at..].chars().next().filter(|_| !low.is_empty()) {
        if let Some(n) = begins(&text[at..], &low) {
            (at, any) = (at + n, true);
            out += with;
        } else {
            out.push(c);
            at += c.len_utf8();
        }
    }
    any.then_some(out)
}

impl Project {
    /// nothing on the timeline but captions, so the first video can still say how large and fast it is
    pub fn only_captions(&self) -> bool {
        self.tracks.iter().all(|t| t.captions || t.clips.is_empty())
    }

    /// There is a main track below the captions, also when it was deleted or somebody moved them down. As the main track
    /// they would be pushed together.
    pub fn keep_a_main(&mut self) {
        if let Some(&t) = self.of_kind(TrackKind::Video).first()
            && self.tracks[t].captions
        {
            self.tracks.insert(t, Track::new(TrackKind::Video, "Video 1".into()));
        }
    }

    /// Put these on a track of their own, `at` frames later, each one like `like`. Returns the first of them and how many
    /// found no place.
    pub fn add_captions(&mut self, name: &str, mut cues: Vec<Cue>, at: i64, like: &Clip) -> (Option<Id>, usize) {
        cues.sort_by_key(|c| (c.start, c.end));
        // YouTube keeps every line until the one after the next, so all of them overlap and nobody speaks at the same time
        let over = cues.windows(2).filter(|w| w[0].end > w[1].start && w[0].start < w[1].start).count();
        let rolls = cues.len() >= 10 && over * 2 > cues.len();
        let fps = self.fps;
        let frame = |ms: i64| (ms as f64 * fps.f64() / 1000.0).round() as i64;
        let slack = if rolls { FAR } else { frame(100) };

        let taken = |n: &str| self.tracks.iter().any(|t| t.captions && t.name == n && !t.clips.is_empty());
        let name = [name.to_string()].into_iter().chain((2..).map(|i| format!("{name} {i}"))).find(|n| !taken(n)).unwrap();
        let above = self.tracks.iter().filter(|t| t.captions && !t.hide).count();
        if self.of_kind(TrackKind::Video).is_empty() {
            self.add_track(TrackKind::Video);
        }
        let (base, mut first, mut lost) = (self.tracks.len(), None, 0);
        for cue in cues {
            let (start, end) = (at + frame(cue.start), at + frame(cue.end).max(frame(cue.start) + 1));
            if start < 0 || end >= FAR {
                lost += 1;
                continue;
            }
            let rows = &self.tracks[base..];
            // subtitles with a glow have every line twice
            if rows.iter().filter_map(|t| t.clips.last()).any(|c| (c.start, c.end(), c.words()) == (start, end, Some(&cue.text))) {
                continue;
            }
            let free = |t: &Track| t.clips.last().is_none_or(|c| c.end() <= start || c.start < start && c.end() - start <= slack);
            let row = rows.iter().position(free).unwrap_or(rows.len());
            if row == ROWS {
                lost += 1;
                continue;
            }
            if row == rows.len() {
                self.tracks.push(Track { captions: true, height: 36.0, ..Track::new(TrackKind::Video, name.clone()) });
            }
            let mut c = like.another(self.id(), start, end - start, cue.text);
            let word = |w: Said| {
                let t = at + frame(w.start) - start;
                Word { text: w.text, t, len: (at + frame(w.end) - start - t).max(1), sure: w.sure }
            };
            c.said = cue.said.into_iter().map(word).collect();
            let y = c.anim(Param::Y);
            // away from the edge they stand at
            y.v = (y.v - (row + above) as f32 * HIGHER * if y.v < 0.0 { -1.0 } else { 1.0 }).clamp(-0.44, 0.44);
            first = first.or(Some(c.id));
            let clips = &mut self.tracks[base + row].clips;
            if let Some(before) = clips.last_mut().filter(|c| c.end() > start) {
                before.len = start - before.start;
            }
            clips.push(c);
        }
        (first, lost)
    }

    /// An empty caption at this frame, two seconds long when there is room. Without a track of that name it gets one.
    /// The one that is there already is returned as it is.
    pub fn add_caption(&mut self, name: &str, at: i64, like: &Clip) -> Option<Id> {
        let long = (self.fps.f64() * 2.0).round() as i64;
        let tracks: Vec<usize> = (0..self.tracks.len()).filter(|&t| self.tracks[t].captions && self.tracks[t].name == name).collect();
        if let Some(c) = tracks.iter().find_map(|&t| Some(&self.tracks[t].clips[self.tracks[t].at(at)?])) {
            return Some(c.id);
        }
        let Some(&t) = tracks.iter().find(|&&t| !self.tracks[t].lock) else {
            return if tracks.is_empty() {
                self.add_captions(name, vec![Cue { end: 2000, ..Default::default() }], at, like).0
            } else {
                None
            };
        };
        let i = self.tracks[t].clips.partition_point(|c| c.start <= at);
        let clips = &self.tracks[t].clips;
        let len = clips.get(i).map_or(long, |n| long.min(n.start - at));
        let like = i.checked_sub(1).and_then(|i| clips.get(i)).or(clips.get(i)).filter(|c| c.words().is_some()).unwrap_or(like).clone();
        let c = like.another(self.id(), at, len, String::new());
        self.tracks[t].clips.insert(i, c);
        Some(self.next_id - 1)
    }

    /// Track and place of all captions with this name in the open timeline, in the order they are seen.
    pub fn caption_rows(&self, name: &str) -> Vec<(usize, usize)> {
        let tracks = self.tracks.iter().enumerate().filter(|(_, t)| t.captions && t.name == name);
        let mut out: Vec<_> =
            tracks.flat_map(|(n, t)| (0..t.clips.len()).filter(|&i| t.clips[i].words().is_some()).map(move |i| (n, i))).collect();
        out.sort_by_key(|&(t, i)| self.tracks[t].clips[i].start);
        out
    }

    /// Returns the second half.
    pub fn split_caption(&mut self, id: Id, how: SplitAt) -> Result<Id, &'static str> {
        let (t, i) = self.edit(id).ok_or("The track is locked")?;
        let old = self.tracks[t].clips[i].clone();
        let text = old.words().ok_or("This is no caption")?;
        let count = |s: &str| s.chars().count() as f64;
        let all = count(text).max(1.0);
        let heard = if old.said.is_empty() { vec![] } else { old.spoken() };
        let (at, byte) = match how {
            // where the first word after it begins
            SplitAt::Letter(b) if heard.iter().any(|w| w.at.start < b) && heard.iter().any(|w| w.at.start >= b) => {
                (old.start + heard.iter().find(|w| w.at.start >= b).unwrap().t, b)
            }
            SplitAt::Frame(f) if heard.len() > 1 && old.start < f && f < old.end() => {
                // a word goes where most of it is
                let i = heard.iter().position(|w| 2 * w.t + w.len > 2 * (f - old.start)).unwrap_or(heard.len());
                (f, heard[i.clamp(1, heard.len() - 1)].at.start)
            }
            SplitAt::Letter(b) => {
                let left = text.get(..b).ok_or("There is nothing to split off")?;
                (old.start + (old.len as f64 * count(left) / all).round() as i64, b)
            }
            SplitAt::Frame(f) => {
                let f = if old.start < f && f < old.end() { f } else { old.start + old.len / 2 };
                let want = (f - old.start) as f64 / old.len as f64 * all;
                let gaps =
                    text.trim_end().char_indices().enumerate().filter(|(_, (b, c))| c.is_whitespace() && !text[..*b].trim().is_empty());
                let near = gaps.min_by(|a, b| (a.0 as f64 - want).abs().total_cmp(&(b.0 as f64 - want).abs()));
                (f, near.ok_or("One word can not be split. Put the cursor between two letters and press Enter")?.1.0)
            }
        };
        let (a, b) = (text[..byte].trim().to_string(), text[byte..].trim().to_string());
        if a.is_empty() || b.is_empty() {
            return Err("There is nothing to split off");
        }
        if old.len < 2 {
            return Err("It is too short to split");
        }
        let new = self.cut(id, at.clamp(old.start + 1, old.end() - 1)).ok_or("It can not be split")?;
        // a cut film goes on without a sign of the cut, but each caption comes and goes by itself
        let clips = &mut self.tracks[t].clips;
        if !heard.is_empty() {
            // each half keeps its own, written as they are now
            let mine = |c: &Clip, first: bool| {
                let some = heard.iter().filter(|w| (w.at.start < byte) == first);
                let by = if first { 0 } else { c.start - old.start };
                some.map(|w| Word { text: text[w.at.clone()].into(), t: w.t - by, len: w.len, sure: w.sure }).collect()
            };
            clips[i].said = mine(&clips[i], true);
            clips[i + 1].said = mine(&clips[i + 1], false);
        }
        clips[i].write(a);
        (clips[i].anim_out, clips[i].fade_out) = (old.anim_out, old.fade_out.min(clips[i].len));
        clips[i + 1].write(b);
        (clips[i + 1].anim_in, clips[i + 1].fade_in) = (old.anim_in, old.fade_in.min(clips[i + 1].len));
        Ok(new)
    }

    /// Make one of several that follow each other, it looks like the first.
    pub fn join_captions(&mut self, ids: &BTreeSet<Id>) -> Result<Id, &'static str> {
        const APART: &str = "Only captions that follow each other can become one";
        let (t, _) = ids.first().and_then(|id| self.find(*id)).ok_or(APART)?;
        if self.tracks[t].lock {
            return Err("The track is locked");
        }
        let clips = &mut self.tracks[t].clips;
        let mine = |c: &Clip| ids.contains(&c.id);
        let (Some(a), Some(b)) = (clips.iter().position(mine), clips.iter().rposition(mine)) else { return Err(APART) };
        if a == b || b - a + 1 != ids.len() || !clips[a..=b].iter().all(|c| mine(c) && c.words().is_some()) {
            return Err(APART);
        }
        // Japanese and Chinese have no spaces
        let tight = |c: char| ('\u{3000}'..='\u{9fff}').contains(&c) || ('\u{ff00}'..='\u{ffef}').contains(&c);
        let first = clips[a].start;
        let said: Arc<[Word]> = if clips[a..=b].iter().all(|c| c.said.is_empty()) {
            Arc::default()
        } else {
            let each = clips[a..=b].iter().flat_map(|c| {
                let word = move |w: Spoken| {
                    let text = c.words().unwrap_or("")[w.at].to_string();
                    Word { text, t: w.t + c.start - first, len: w.len, sure: w.sure }
                };
                c.spoken().into_iter().map(word)
            });
            each.collect()
        };
        let mut text = String::new();
        for part in clips[a..=b].iter().filter_map(|c| c.words()).map(str::trim).filter(|s| !s.is_empty()) {
            if text.chars().next_back().is_some_and(|c| !tight(c)) {
                text.push(' ');
            }
            text += part;
        }
        let last = clips.drain(a + 1..=b).next_back().unwrap();
        let id = clips[a].id;
        self.trim_end(id, last.end(), false);
        let c = &mut self.tracks[t].clips[a];
        c.said = said;
        c.write(text);
        (c.anim_out, c.fade_out) = (last.anim_out, last.fade_out);
        Ok(id)
    }

    /// Move captions in time, as far as those that stay leave room. What comes before the start of the video is gone.
    /// Returns how far they went and how many were lost.
    pub fn shift_captions(&mut self, ids: &BTreeSet<Id>, by: i64) -> Result<(i64, usize), &'static str> {
        let mut by = by.clamp(-FAR, FAR);
        for t in &self.tracks {
            for (i, c) in t.clips.iter().enumerate().filter(|(_, c)| ids.contains(&c.id)) {
                if t.lock {
                    return Err("The track is locked");
                }
                let stays = |c: &&Clip| !ids.contains(&c.id);
                if let Some(a) = i.checked_sub(1).map(|i| &t.clips[i]).filter(stays) {
                    by = by.max(a.end() - c.start);
                }
                by = by.min(t.clips.get(i + 1).filter(stays).map_or(FAR - 1, |b| b.start) - c.end());
            }
        }
        let (fps, mut lost) = (self.fps, 0);
        for t in &mut self.tracks {
            t.clips.retain_mut(|c| {
                if !ids.contains(&c.id) {
                    return true;
                }
                if c.end() + by <= 0 {
                    lost += 1;
                    return false;
                }
                c.start += by;
                if c.start < 0 {
                    c.shift_head(-c.start, fps);
                    c.start = 0;
                }
                true
            });
        }
        Ok((by, lost))
    }

    /// The names of the caption tracks one can see from the open timeline, how many captions each has, and whether all of
    /// its tracks are hidden.
    pub fn caption_names(&self) -> Vec<(String, usize, bool)> {
        let mut out: Vec<(String, usize, bool)> = vec![];
        let (mut seen, mut todo) = (BTreeSet::new(), vec![&self.tracks]);
        while let Some(tracks) = todo.pop() {
            for t in tracks {
                let n = t.clips.iter().filter(|c| !c.off && c.words().is_some()).count();
                if t.captions && n > 0 {
                    match out.iter_mut().find(|o| o.0 == t.name) {
                        Some(o) => (o.1, o.2) = (o.1 + n, o.2 && t.hide),
                        None => out.push((t.name.clone(), n, t.hide)),
                    }
                }
                for m in t.clips.iter().filter(|c| !c.off && !t.hide).filter_map(|c| self.media_of(c)) {
                    if let Some(line) = m.line.as_ref().filter(|_| seen.insert(m.id)) {
                        todo.push(&line.0.tracks);
                    }
                }
            }
        }
        out
    }

    /// All captions with this name as one sees them in the open timeline, also those in compound clips, at the speed and with the
    /// trims of those. Hidden tracks count, somebody asked for them by name.
    pub fn captions(&self, name: &str) -> Vec<Cue> {
        let ms = |f: i64| (self.fps.secs(f) * 1000.0).round() as i64;
        let all = self.lanes(name, &mut HashMap::new()).into_iter().flatten();
        let mut out: Vec<Cue> = all.map(|(a, b, text)| Cue { start: ms(a), end: ms(b).max(ms(a) + 1), text, said: vec![] }).collect();
        out.sort_by_key(|c| c.start);
        out
    }

    fn lanes(&self, name: &str, known: &mut HashMap<Id, Rc<Vec<Lane>>>) -> Vec<Lane> {
        let mut out: Vec<Lane> = vec![];
        for t in &self.tracks {
            if t.captions && t.name == name {
                let said = |c: &&Clip| !c.off && c.words().is_some_and(|w| !w.trim().is_empty());
                out.push(t.clips.iter().filter(said).map(|c| (c.start, c.end(), c.words().unwrap().to_string())).collect());
            }
            for c in t.clips.iter().filter(|c| !c.off && !t.hide) {
                let Some(m) = self.media_of(c).filter(|m| m.is_line()) else { continue };
                if !known.contains_key(&m.id) {
                    known.insert(m.id, Rc::default());
                    let inside = self.inside(m).map_or(vec![], |p| p.lanes(name, known));
                    known.insert(m.id, Rc::new(inside));
                }
                for lane in known[&m.id].clone().iter().filter(|l| !l.is_empty()) {
                    if out.iter().map(|l| l.len()).sum::<usize>() < MOST {
                        out.push(self.through(c, m, lane));
                    }
                }
            }
        }
        out
    }

    /// When the captions of a timeline are seen through its compound clip. Asks for every frame what the renderer shows, so
    /// it is right at any speed, backwards and with keyframes on the time.
    fn through(&self, c: &Clip, m: &Media, lane: &Lane) -> Lane {
        let mut out: Lane = vec![];
        let mut last = None;
        for k in 0..c.len.min(LONGEST_LOOK) {
            let now = self.frame_inside(c, m, k).and_then(|f| {
                let i = lane.partition_point(|l| l.0 <= f).checked_sub(1)?;
                (f < lane[i].1).then_some(i)
            });
            match now {
                Some(_) if now == last => out.last_mut().unwrap().1 = c.start + k + 1,
                Some(i) => out.push((c.start + k, c.start + k + 1, lane[i].2.clone())),
                None => {}
            }
            last = now;
        }
        out
    }

    /// Nobody sees them in the picture any more, wherever they are.
    pub fn hide_captions(&mut self, names: &[String]) {
        if !names.is_empty() {
            self.in_all_lines(|p| p.tracks.iter_mut().filter(|t| t.captions && names.contains(&t.name)).for_each(|t| t.hide = true));
        }
    }
}
