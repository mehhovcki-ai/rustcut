//! Several timelines in one project, and compound clips: a `Media` can have a timeline inside instead of a file.
//!
//! One timeline is open. Its tracks are `Project::tracks`, so everything that works on "the project" works on the one that
//! is open and needs to know nothing of the others. They lie in their `Media`, and opening one changes places with it.
//! While a timeline is open its `Media` holds an empty one, so a circle can not even be drawn before it is refused.
use super::match_frame::EARLY;
use super::*;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{SystemTime, UNIX_EPOCH};

/// how many timelines can lie in each other
pub const NESTING: usize = 10;

/// All of a project that belongs to one timeline and not to the files.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Timeline {
    pub w: u32,
    pub h: u32,
    pub fps: Fps,
    #[serde(default)]
    pub magnetic: bool,
    #[serde(default)]
    pub linked: bool,
    #[serde(default)]
    pub shutter: f32,
    #[serde(default, skip_serializing_if = "super::project::no")]
    pub globe: bool,
    #[serde(default)]
    pub range: Option<(i64, i64)>,
    #[serde(default)]
    pub markers: Vec<Marker>,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub buses: Vec<Track>,
    #[serde(default)]
    pub master: Master,
    #[serde(default)]
    pub speakers: Speakers,
}

impl Timeline {
    /// What the item of the open one holds. Always the same, or a project would be another one by who was open before.
    fn stand_in() -> Timeline {
        Timeline { tracks: vec![], ..Project::default().blank() }
    }
}

/// A timeline that is not open. Copies share it, and the same one is equal without a look inside.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Line(pub Arc<Timeline>);

impl PartialEq for Line {
    fn eq(&self, other: &Line) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

/// a number nobody had before
fn born() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |t| t.as_nanos() as u64);
    let next = |last: u64| Some(now.max(last + 1));
    LAST.try_update(Relaxed, Relaxed, next).map_or(now, |last| now.max(last + 1))
}

/// a name that a track got by itself
fn usual(name: &str) -> bool {
    ["Video ", "Audio "].iter().any(|w| name.strip_prefix(w).is_some_and(|n| n.parse::<u32>().is_ok()))
}

impl Media {
    /// Stands for its file wherever sounds are kept by path. No file is called like that. `sound` stands for all that can be
    /// heard in it, so another sound is another file.
    fn line_path(id: Id, sound: u64) -> PathBuf {
        PathBuf::from(format!("<timeline>/{id}/{sound:016x}"))
    }
    /// has a timeline inside instead of a file
    pub fn is_line(&self) -> bool {
        self.line.is_some()
    }
    /// its name for people: a timeline may have one that rustcut gave it, the name of a file is as it is
    pub fn shown(&self) -> Cow<'_, str> {
        if self.is_line() || self.still { crate::lang::given(&self.name) } else { self.name.as_str().into() }
    }
    fn of_line(id: Id, name: String, line: Timeline) -> Media {
        Media { id, name, path: Media::line_path(id, 0), alpha: true, line: Some(Line(Arc::new(line))), born: born(), ..Default::default() }
    }
}

impl Project {
    /// change places with what is open
    fn swap(&mut self, t: &mut Timeline) {
        use std::mem::swap;
        swap(&mut self.w, &mut t.w);
        swap(&mut self.h, &mut t.h);
        swap(&mut self.fps, &mut t.fps);
        swap(&mut self.magnetic, &mut t.magnetic);
        swap(&mut self.linked, &mut t.linked);
        swap(&mut self.shutter, &mut t.shutter);
        swap(&mut self.globe, &mut t.globe);
        swap(&mut self.range, &mut t.range);
        swap(&mut self.markers, &mut t.markers);
        swap(&mut self.tracks, &mut t.tracks);
        swap(&mut self.buses, &mut t.buses);
        swap(&mut self.master, &mut t.master);
        swap(&mut self.speakers, &mut t.speakers);
    }

    /// an empty one of the same shape
    fn blank(&self) -> Timeline {
        Timeline {
            w: self.w,
            h: self.h,
            fps: self.fps,
            magnetic: true,
            linked: true,
            shutter: 0.0,
            globe: self.globe,
            range: None,
            markers: vec![],
            tracks: Project::default().tracks,
            buses: vec![],
            master: Master::default(),
            speakers: self.speakers,
        }
    }

    /// The one a project began with. It leads to all others and is what gets exported from the command line.
    pub fn main_line(&self) -> Id {
        self.media.iter().find(|m| m.is_line()).map_or(0, |m| m.id)
    }

    /// how long the video is in seconds, also while another timeline is open
    pub fn main_secs(&self) -> f64 {
        let main = self.media(self.main_line()).filter(|m| m.id != self.open).and_then(|m| self.inside(m));
        let main = main.as_ref().unwrap_or(self);
        main.fps.secs(main.duration())
    }

    /// Have an item for the timeline that is open, a project with a single one does without.
    fn name_the_open_one(&mut self) {
        if self.open == 0 {
            let (id, line) = (self.id(), Timeline::stand_in());
            // a rustcut that knows nothing of timelines must not open and save this
            (self.open, self.version) = (id, self.version.max(LINES));
            self.media.push(Media::of_line(id, "Main".into(), line));
            self.count_open();
        }
    }

    /// a new, empty timeline of the same shape
    pub fn new_line(&mut self) -> Id {
        self.name_the_open_one();
        let (id, line, name) = (self.id(), self.blank(), self.free_name("Timeline", 1));
        self.media.push(Media::of_line(id, name, line));
        self.count_line(id);
        id
    }

    fn free_name(&self, word: &str, from: u32) -> String {
        (from..).map(|n| format!("{word} {n}")).find(|name| !self.media.iter().any(|m| m.is_line() && m.name == *name)).unwrap()
    }

    /// Work on another timeline. False when there is no such one or it is open.
    pub fn open_line(&mut self, id: Id) -> bool {
        let Some(line) = self.media(id).and_then(|m| m.line.clone()).filter(|_| id != self.open) else { return false };
        self.settle_lines();
        let mut t = Arc::unwrap_or_clone(line.0);
        let empty = Line(Arc::new(Timeline::stand_in()));
        self.swap(&mut t);
        let was = std::mem::replace(&mut self.open, id);
        self.keep_line(was, Line(Arc::new(t)));
        self.keep_line(id, empty);
        true
    }

    fn keep_line(&mut self, id: Id, line: Line) {
        self.media.iter_mut().filter(|m| m.id == id).for_each(|m| m.line = Some(line.clone()));
    }

    /// The timeline in a compound clip as a project of its own, to draw or mix it. Only for one that lies in the open timeline:
    /// around it the open one is missing, there `open_line` on a copy is the way.
    pub fn inside(&self, m: &Media) -> Option<Project> {
        let mut t = (*m.line.as_ref()?.0).clone();
        let mut p = Project {
            media: self.media.clone(),
            open: m.id,
            tracks: vec![],
            buses: vec![],
            markers: vec![],
            script: String::new(),
            luts: vec![],
            ..*self
        };
        p.swap(&mut t);
        Some(p)
    }

    /// the other way round: this one as the item `m`, with all that is said about it counted anew
    pub(super) fn as_line(&self, m: &Media) -> Media {
        let (mut p, mut t) = (self.clone(), self.blank());
        p.count_open();
        let about = p.media(m.id).cloned().unwrap_or_default();
        p.swap(&mut t);
        Media { line: Some(Line(Arc::new(t))), ..about }
    }

    /// Which picture of its timeline frame `k` of a compound clip shows. Beyond the end the last one stays.
    pub fn frame_inside(&self, c: &Clip, m: &Media, k: i64) -> Option<i64> {
        let fps = m.line.as_ref()?.0.fps;
        let last = (m.dur * fps.f64()).round() as i64 - 1;
        (last >= 0).then(|| (((c.source_at(k as f64, self.fps) + EARLY) * fps.f64()).floor() as i64).clamp(0, last))
    }

    /// Change every timeline, the open one first.
    pub fn in_all_lines(&mut self, mut change: impl FnMut(&mut Project)) {
        change(self);
        for i in 0..self.media.len() {
            let Some(line) = self.media[i].line.clone().filter(|_| self.media[i].id != self.open) else { continue };
            self.with_line(line, |p| change(p)).into_iter().for_each(|new| self.media[i].line = Some(new));
        }
    }

    /// Change one that is not open. Returns it when it is another one now.
    fn with_line(&mut self, line: Line, change: impl FnOnce(&mut Project)) -> Option<Line> {
        let mut t = (*line.0).clone();
        self.swap(&mut t);
        change(self);
        self.swap(&mut t);
        (t != *line.0).then(|| Line(Arc::new(t)))
    }

    /// the tracks of all timelines
    pub fn all_tracks(&self) -> impl Iterator<Item = &Track> {
        let closed = self.media.iter().filter(|m| m.id != self.open).filter_map(|m| m.line.as_ref());
        self.tracks.iter().chain(closed.flat_map(|l| &l.0.tracks))
    }

    /// The timeline of a compound clip and all that lie in it, to see whether anything has changed. None when the open one is among
    /// them: that one changes all the time.
    pub fn lines_of(&self, m: &Media) -> Option<Vec<Line>> {
        let (mut seen, mut out) = (BTreeSet::from([m.id]), vec![]);
        let mut todo: Vec<&Media> = vec![m];
        while let Some(line) = todo.pop().and_then(|m| m.line.as_ref()) {
            out.push(line.clone());
            let shown = line.0.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| c.media()).filter(|m| seen.insert(*m));
            todo.extend(shown.filter_map(|m| self.media(m)).filter(|m| m.is_line()));
        }
        (!seen.contains(&self.open)).then_some(out)
    }

    /// the files that are seen or heard in the open timeline, also deep inside of its compound clips
    pub fn needs(&self) -> Vec<&Media> {
        let (mut seen, mut todo) = (BTreeSet::new(), vec![&self.tracks]);
        while let Some(tracks) = todo.pop() {
            let clips = || tracks.iter().flat_map(|t| &t.clips);
            // these lie on no track
            let guides = clips().filter_map(|c| c.trans.as_ref().filter(|t| t.kind().picture)?.picture);
            for m in clips().filter_map(|c| c.media()).chain(guides) {
                if seen.insert(m) {
                    todo.extend(self.media(m).and_then(|m| m.line.as_ref()).map(|l| &l.0.tracks));
                }
            }
        }
        self.media.iter().filter(|m| !m.is_line() && seen.contains(&m.id)).collect()
    }

    /// Which timelines lie directly in which.
    fn lines_in(&self) -> HashMap<Id, BTreeSet<Id>> {
        let lines: BTreeSet<Id> = self.media.iter().filter(|m| m.is_line()).map(|m| m.id).collect();
        let used = |tracks: &[Track]| {
            let shown = tracks.iter().flat_map(|t| &t.clips).filter_map(|c| c.media());
            shown.filter(|m| lines.contains(m)).collect()
        };
        let all = self.media.iter().filter_map(|m| Some((m.id, m.line.as_ref()?)));
        all.map(|(id, l)| (id, used(if id == self.open { &self.tracks } else { &l.0.tracks }))).collect()
    }

    /// All timelines, those that lie in others before them, and how deep each goes: 1 when there is none in it.
    /// None when they go in a circle.
    fn depths(&self) -> Option<Vec<(Id, usize)>> {
        let inside = self.lines_in();
        let mut done: BTreeMap<Id, usize> = BTreeMap::new();
        let mut out = vec![];
        while out.len() < inside.len() {
            let ready = |id: &Id| inside[id].iter().map(|i| done.get(i).copied()).try_fold(1, |a, d| Some(a.max(d? + 1)));
            let next: Vec<(Id, usize)> =
                inside.keys().filter(|id| !done.contains_key(id)).filter_map(|id| Some((*id, ready(id)?))).collect();
            if next.is_empty() {
                return None;
            }
            done.extend(next.iter().copied());
            out.extend(next);
        }
        Some(out)
    }

    /// Why this can not become a clip of the open timeline, None when it can. Files always can.
    pub fn refuses(&self, media: Id) -> Option<&'static str> {
        let m = self.media(media).filter(|m| m.is_line())?;
        if media != self.open && m.dur <= 0.0 {
            return Some("This timeline is still empty");
        }
        // as if it was in there already
        let mut inside = self.lines_in();
        inside.get_mut(&self.open)?.insert(media);
        fn deep(at: Id, inside: &HashMap<Id, BTreeSet<Id>>, known: &mut HashMap<Id, usize>, left: usize) -> Option<usize> {
            if let Some(d) = known.get(&at) {
                return Some(*d);
            }
            let left = left.checked_sub(1)?;
            let d = inside.get(&at)?.iter().try_fold(1, |a, i| Some(a.max(deep(*i, inside, known, left)? + 1)))?;
            known.insert(at, d);
            Some(d)
        }
        let mut around = BTreeSet::from([media]);
        while let Some(more) = around.iter().flat_map(|a| &inside[a]).find(|i| !around.contains(i)).copied() {
            around.insert(more);
        }
        if around.contains(&self.open) {
            return Some("A timeline can not lie in itself");
        }
        // too deep somewhere, also when it is a timeline around this one
        let mut known = HashMap::new();
        let fits = inside.keys().all(|id| deep(*id, &inside, &mut known, 1000).is_some_and(|d| d <= NESTING));
        (!fits).then_some("Timelines can lie ten deep in each other, not more")
    }

    /// what the item of the open timeline says about it
    fn count_open(&mut self) {
        let (dur, id) = (self.fps.secs(self.length()), self.open);
        let clips = || self.tracks.iter().flat_map(|t| t.clips.iter().map(move |c| (t, c))).filter(|(_, c)| !c.off);
        let video = clips().any(|(t, _)| t.kind == TrackKind::Video);
        let audio = clips().any(|(t, c)| self.hears(t) && self.sounds(c));
        let path = Media::line_path(id, self.sound_key());
        let (w, h, fps, channels) = (self.w, self.h, self.fps.f64(), self.speakers.channels() as u8);
        if let Some(m) = self.media.iter_mut().find(|m| m.id == id) {
            // a file from a stranger could say this
            (m.still, m.loops, m.hdr) = (false, false, false);
            let sounds = if audio { vec![Sound { name: String::new(), channels }] } else { vec![] };
            (m.w, m.h, m.fps, m.dur, m.video, m.audio, m.sounds, m.alpha, m.path) = (w, h, fps, dur, video, audio, sounds, true, path);
        }
    }

    /// The same number for all timelines that sound the same. What one can only see does not count, or every new colour
    /// would make a new mix.
    fn sound_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut used = BTreeSet::new();
        let track = |t: &Track| {
            let clips = t.clips.iter().map(|c| {
                // one that is not heard still is the neighbour of others
                let kind = if self.sounds(c) { c.kind.clone() } else { Kind::Adjust };
                let trans = c.trans.as_ref().map(|t| Trans { len: t.len, sits: t.sits, ..Trans::dissolve(1) });
                let bare = Clip { trans, off: c.off, ..Clip::new(0, kind.clone(), c.start, c.len) };
                if kind == Kind::Adjust {
                    return bare;
                }
                let heard = |p: &Param| matches!(p, Param::Volume | Param::Pan | Param::Time);
                Clip {
                    src_in: c.src_in,
                    speed: c.speed,
                    reverse: c.reverse,
                    fade_in: c.fade_in,
                    fade_out: c.fade_out,
                    params: c.params.iter().filter(|p| heard(p.0)).map(|(p, a)| (*p, a.clone())).collect(),
                    tape: c.tape,
                    ramp: c.ramp.clone(),
                    sound: c.sound,
                    side: c.side,
                    gain: c.gain,
                    sound_effects: c.sound_effects.clone(),
                    route: c.route.clone(),
                    repairs: c.repairs.clone(),
                    ..bare
                }
            });
            Track { name: String::new(), height: 0.0, hide: false, lock: false, shown: None, clips: clips.collect(), ..t.clone() }
        };
        used.extend(self.tracks.iter().flat_map(|t| &t.clips).filter(|c| self.sounds(c)).filter_map(|c| Some(&self.media_of(c)?.path)));
        // a volume that something else moves can depend on anything
        let moved = |d: &Drive| matches!(d.what, Address::Clip(Param::Volume | Param::Pan));
        let driven = self.tracks.iter().flat_map(|t| &t.clips).any(|c| c.drives.iter().any(moved));
        let tracks: Vec<Track> = if driven { self.tracks.clone() } else { self.tracks.iter().map(track).collect() };
        let mut h = std::hash::DefaultHasher::new();
        serde_json::to_string(&(self.fps, &tracks, &self.buses, &self.master, self.speakers)).unwrap_or_default().hash(&mut h);
        used.hash(&mut h);
        h.finish()
    }

    /// After a change of the open timeline: compound clips that show it to its end stay that long, and what comes after
    /// them moves along, also in the timelines those lie in. Without a compound clip there is nothing to do.
    pub fn settle_lines(&mut self) {
        if self.open == 0 {
            return;
        }
        let (was, old) = self.about(self.open);
        self.count_open();
        let (now, new) = self.about(self.open);
        if was != now || old != new {
            self.settle_around(HashMap::from([(self.open, (was, now))]), false);
        }
    }

    /// the length of a timeline and what stands for its sound
    fn about(&self, id: Id) -> (f64, PathBuf) {
        self.media(id).map_or(Default::default(), |m| (m.dur, m.path.clone()))
    }

    /// `changed` has how long timelines were and are now. With `all` something was done in any of them.
    fn settle_around(&mut self, mut changed: HashMap<Id, (f64, f64)>, all: bool) {
        for (id, _) in self.depths().unwrap_or_default() {
            let Some(line) = self.media(id).and_then(|m| m.line.clone()).filter(|_| !changed.contains_key(&id)) else { continue };
            let (was, old) = self.about(id);
            if id == self.open {
                self.fit_to_lines(&changed);
                self.count_open();
            } else {
                let uses = |c: &Clip| matches!(c.kind, Kind::Media(m) if changed.contains_key(&m));
                if !all && !line.0.tracks.iter().flat_map(|t| &t.clips).any(uses) {
                    continue;
                }
                let open = std::mem::replace(&mut self.open, id);
                let new = self.with_line(line, |p| {
                    p.fit_to_lines(&changed);
                    p.count_open();
                });
                self.open = open;
                new.into_iter().for_each(|l| self.keep_line(id, l));
            }
            let (now, new) = self.about(id);
            if now != was || old != new {
                changed.insert(id, (was, now));
            }
        }
    }

    /// `changed` has how long timelines were and are now
    fn fit_to_lines(&mut self, changed: &HashMap<Id, (f64, f64)>) {
        let (before, fps) = (self.clone(), self.fps);
        let main = self.of_kind(TrackKind::Video).first().copied().filter(|_| self.magnetic);
        for (n, t) in self.tracks.iter_mut().enumerate() {
            let pushes = main == Some(n) && !t.lock;
            for i in 0..t.clips.len() {
                let wall = t.clips.get(i + 1).map_or(FAR, |n| n.start);
                let c = &mut t.clips[i];
                let Kind::Media(m) = c.kind else { continue };
                let Some(&(was, now)) = changed.get(&m) else { continue };
                let frame = fps.secs(1);
                if (was - now).abs() < frame * 0.5 || was == 0.0 || now == 0.0 {
                    continue;
                }
                let (from, to) = c.part(fps);
                let whole = (to - was).abs() < 0.6 * frame.max(c.speed * frame) || to > now;
                if c.freeze || c.bent() || !whole || from > now - frame {
                    continue;
                }
                let mut len = ((c.run_to(now) * fps.f64() + 0.01).floor() as i64).max(1);
                if !pushes {
                    len = len.min(wall - c.start);
                }
                // backwards the end of the timeline is at its front
                if c.reverse {
                    c.shift_head(c.len - len, fps)
                } else {
                    c.set_tail(len, fps)
                }
                (c.fade_in, c.fade_out) = (c.fade_in.min(len), c.fade_out.min(len));
            }
        }
        self.pack_main();
        self.follow_main(&before);
    }

    /// Put the settings of these clips, their tracks and sounds into one clip that takes their place. Returns that clip and
    /// whether something that reached past the clips of the main track had to stay outside.
    pub fn make_compound(&mut self, ids: &BTreeSet<Id>) -> Result<(Id, bool), &'static str> {
        let mut p = self.clone();
        let done = p.compound(ids)?;
        *self = p;
        Ok(done)
    }

    fn compound(&mut self, ids: &BTreeSet<Id>) -> Result<(Id, bool), &'static str> {
        let free = |p: &Project, id: &Id| p.find(*id).is_some_and(|(t, _)| !p.tracks[t].lock);
        let mut ids: BTreeSet<Id> = ids.iter().filter(|id| free(self, id)).copied().collect();
        loop {
            let (mut more, families) = (BTreeSet::new(), self.families(&ids));
            // what cuts one of them is not seen itself, without it the picture would be another one
            for (n, i) in ids.iter().filter_map(|id| self.find(*id)) {
                let c = &self.tracks[n].clips[i];
                let Some(by) = c.matte.and_then(|m| self.tracks.iter().find(|t| t.id != 0 && t.id == m.track)) else { continue };
                more.extend(by.clips.iter().filter(|o| o.start < c.end() && o.end() > c.start).map(|o| o.id));
            }
            // What follows one of them would lose it. The main track is not torn apart for that.
            let main = self.of_kind(TrackKind::Video).first().copied().filter(|_| self.magnetic);
            for (_, t) in self.tracks.iter().enumerate().filter(|(n, t)| Some(*n) != main && !t.lock) {
                more.extend(t.clips.iter().filter(|c| c.leaders().any(|l| families.contains(&l))).map(|c| c.id));
            }
            let before = ids.len();
            ids.extend(more);
            if ids.len() == before {
                break;
            }
        }
        let mine = |t: &Track, ids: &BTreeSet<Id>| t.clips.iter().any(|c| ids.contains(&c.id));
        let rows: Vec<usize> = (0..self.tracks.len()).filter(|&t| mine(&self.tracks[t], &ids)).collect();
        let video = rows.iter().copied().filter(|&t| self.tracks[t].kind == TrackKind::Video);
        let (under, over): (Vec<_>, Vec<_>) = video.partition(|&t| self.tracks[t].under);
        let Some(&home) = over.first().or(under.first()).or(rows.first()) else { return Err("Select the clips first") };
        let kind = self.tracks[home].kind;
        let magnetic = self.magnetic && self.of_kind(TrackKind::Video).first() == Some(&home);

        // the main track has no room for anything longer than its own clips
        let mut left_out = false;
        if magnetic {
            let clips = &self.tracks[home].clips;
            let at = |c: &Clip| ids.contains(&c.id);
            let (first, last) = (clips.iter().position(at).unwrap(), clips.iter().rposition(at).unwrap());
            if !clips[first..=last].iter().all(at) {
                return Err("Select clips of the main track that follow each other");
            }
            // behind the last one there is room
            let after = if last + 1 < clips.len() { clips[last].end() } else { FAR };
            let (from, to) = (clips[first].start, after);
            for id in ids.clone() {
                let Some((n, _)) = self.find(id).filter(|f| f.0 != home) else { continue };
                let c = self.clip(id).unwrap();
                let (start, end) = (c.start, c.end());
                if end <= from || start >= to {
                    ids.remove(&id);
                    left_out = true;
                    continue;
                }
                if end > to {
                    self.cut(id, to);
                    left_out = true;
                }
                if start < from {
                    ids.remove(&id);
                    ids.extend(self.cut(id, from));
                    left_out = true;
                }
                self.tracks[n].sort();
            }
        }
        let ids = ids;
        let (follow, families) = (self.led_from_outside(&ids).0, self.families(&ids));
        let clips = || self.tracks.iter().flat_map(|t| &t.clips).filter(|c| ids.contains(&c.id));
        let (from, to) = (clips().map(|c| c.start).min().unwrap(), clips().map(|c| c.end()).max().unwrap());
        self.name_the_open_one();

        // the tracks as they are, only those with something to put in
        let mut t = Timeline { shutter: self.shutter, linked: self.linked, tracks: vec![], ..self.blank() };
        t.master.limiter = false;
        let mut lead = None;
        let voices: Vec<Id> = self.tracks.iter().filter(|t| mine(t, &ids)).map(|t| t.id).filter(|id| *id != 0).collect();
        // what all of its sound is lowered under stays outside
        let low = self.lowered(&ids);
        // The clip would go through the fader and the effects of its track, and so would sounds that came from others.
        // Then these go in with it, and the clip gets a track without any. The main track has to do.
        let apart = !magnetic && self.strip_for_others(home, &ids);
        for (n, track) in self.tracks.iter_mut().enumerate() {
            let (inner, stay) = std::mem::take(&mut track.clips).into_iter().partition(|c| ids.contains(&c.id));
            track.clips = stay;
            let mut inner: Vec<Clip> = inner;
            if inner.is_empty() {
                continue;
            }
            if n == home && track.clips.iter().any(|c| c.end() == inner[0].start) {
                lead = inner[0].trans.take();
            }
            for c in &mut inner {
                c.start -= from;
                // what all of them follow the compound clip does for them
                c.follow = c.follow.filter(|f| follow.is_none() || families.contains(&f.to));
            }
            let mut new = Track { solo: false, ..track.clone() };
            new.clips = inner;
            new.anims_mut().flat_map(|a| &mut a.keys).for_each(|k| k.t -= from);
            if n == home && !apart {
                // the compound clip goes through the fader and the effects of this track itself
                let mut bare = Track::new(track.kind, track.name.clone());
                // except for what it is lowered under in there
                bare.duck = Some(track.duck.clone()).filter(|d| d.by.iter().any(|b| voices.contains(b))).unwrap_or_default();
                new = Track { id: new.id, under: new.under, captions: new.captions, height: new.height, clips: new.clips, ..bare };
            }
            t.tracks.push(new);
        }
        if t.tracks.iter().any(|t| t.goes().any(|to| to != 0)) {
            t.buses = self.buses.clone();
        }
        for kind in [TrackKind::Video, TrackKind::Audio] {
            if !t.tracks.iter().any(|t| t.kind == kind && !t.under && !t.captions) {
                let at = if kind == TrackKind::Video { 0 } else { t.tracks.len() };
                t.tracks.insert(at, Track::new(kind, String::new()));
            }
            let word = if kind == TrackKind::Video { "Video" } else { "Audio" };
            for (i, t) in t.tracks.iter_mut().filter(|t| t.kind == kind && !t.under).enumerate() {
                // "Video 3" would be odd as the only one
                if t.name.is_empty() || usual(&t.name) {
                    t.name = format!("{word} {}", i + 1);
                }
            }
        }
        let first = t.tracks.iter().find(|t| t.kind == TrackKind::Video && !t.under).unwrap();
        let whole = first.clips.iter().try_fold(0, |at, c| (c.start == at).then_some(c.end()));
        t.magnetic = self.magnetic && whole.is_some_and(|end| end > 0);

        let (id, clip, name) = (self.id(), self.id(), self.free_name("Compound", 1));
        self.media.push(Media::of_line(id, name, t));
        let line = self.media(id).and_then(|m| m.line.clone()).unwrap();
        self.with_line(line, |p| p.let_go(|_| true)).into_iter().for_each(|l| self.keep_line(id, l));
        self.count_line(id);
        // who listened to one of these listens to all of them now
        let gone: Vec<Id> = self.tracks.iter().filter(|t| t.clips.is_empty()).map(|t| t.id).filter(|id| voices.contains(id)).collect();
        let here: BTreeSet<Id> = self.tracks.iter().flat_map(|t| &t.clips).map(|c| c.family()).collect();
        self.listeners(|hear| match hear {
            Hear::Clip(id) if families.contains(id) && !here.contains(id) => *hear = Hear::Clip(clip),
            Hear::Track(id) if gone.contains(id) => *hear = Hear::Clip(clip),
            _ => {}
        });
        self.let_go(|c| c.follow.is_none() && c.leaders().any(|l| families.contains(&l) && l != clip));
        let new = Clip { trans: lead, follow, ..Clip::new(clip, Kind::Media(id), from, to - from) };
        let at = if !apart && self.tracks[home].free(from, to) {
            home
        } else {
            let good = |t: &Track| !t.lock && t.free(from, to) && !(apart && t.treats());
            let above = self.of_kind(kind).into_iter().find(|&t| t > home && good(&self.tracks[t]));
            above.unwrap_or_else(|| self.track_above(kind, home))
        };
        let silent = !self.tracks[at].clips.iter().any(|c| self.sounds(c));
        let track = &mut self.tracks[at];
        if let Some(d) = low.filter(|d| silent && track.duck.by.is_empty() && !d.by.contains(&track.id)) {
            track.duck = d;
        }
        track.clips.push(new);
        track.sort();
        if self.depths().is_none_or(|d| d.iter().any(|d| d.1 > NESTING)) {
            return Err("Timelines can lie ten deep in each other, not more");
        }
        Ok((clip, left_out))
    }

    /// Does this track change its sound, and are there sounds of other tracks among these clips?
    pub(super) fn strip_for_others(&self, home: usize, ids: &BTreeSet<Id>) -> bool {
        let sounds = |t: &Track| self.hears(t) && t.clips.iter().any(|c| ids.contains(&c.id) && self.sounds(c));
        self.tracks[home].treats() && self.tracks.iter().enumerate().any(|(n, t)| n != home && sounds(t))
    }

    /// what every sound among these clips is lowered under, when that is the same for all and stays outside
    fn lowered(&self, ids: &BTreeSet<Id>) -> Option<Duck> {
        let tracks = self.tracks.iter().filter(|t| self.hears(t));
        let all = tracks.flat_map(|t| t.clips.iter().filter(|c| ids.contains(&c.id) && self.sounds(c)).map(move |c| (t, c)));
        let mut ducks = all.map(|(t, c)| Some(&t.duck).filter(|_| self.under_voice(t, (c.start, c.end()), ids)));
        let first = ducks.next()??;
        ducks.all(|d| d == Some(first)).then(|| first.clone())
    }

    /// everything that says what it listens to
    fn listeners(&mut self, mut change: impl FnMut(&mut Hear)) {
        for c in self.tracks.iter_mut().flat_map(|t| &mut t.clips) {
            c.hears_mut().for_each(&mut change);
            if let Kind::Visual(v) = &mut c.kind {
                change(&mut v.hear);
            }
        }
    }

    fn families(&self, ids: &BTreeSet<Id>) -> BTreeSet<Id> {
        self.tracks.iter().flat_map(|t| &t.clips).filter(|c| ids.contains(&c.id)).map(|c| c.family()).collect()
    }

    /// What a compound clip of these can follow in their place, that is when all of them follow the same, and otherwise those
    /// that would lose the clip they follow.
    pub fn led_from_outside(&self, ids: &BTreeSet<Id>) -> (Option<Follow>, Vec<Id>) {
        let families = self.families(ids);
        let seen = self.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.clips).filter(|c| ids.contains(&c.id));
        let own: Vec<&Clip> = seen.filter(|c| c.follow.is_none_or(|f| !families.contains(&f.to))).collect();
        let first = own.first().and_then(|c| c.follow);
        // one that only takes over size or turn does so around its own middle
        let shared = first.filter(|f| f.place && own.iter().all(|c| c.follow == first));
        let loose = own.iter().filter(|c| shared.is_none() && c.follow.is_some()).map(|c| c.id).collect();
        (shared, loose)
    }

    /// Take from these clips whatever leads to clips and tracks that are not in this timeline.
    fn let_go(&mut self, of: impl Fn(&Clip) -> bool) {
        let families: BTreeSet<Id> = self.tracks.iter().flat_map(|t| &t.clips).map(|c| c.family()).collect();
        let tracks: BTreeSet<Id> = self.tracks.iter().map(|t| t.id).filter(|id| *id != 0).collect();
        // what is not there can not be heard, the mix of this timeline can
        let tidy = |hear: &mut Hear| match hear {
            Hear::Clip(id) if !families.contains(id) => *hear = Hear::Mix,
            Hear::Track(id) if !tracks.contains(id) => *hear = Hear::Mix,
            _ => {}
        };
        for c in self.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| of(c)) {
            c.follow = c.follow.filter(|f| families.contains(&f.to));
            c.matte = c.matte.filter(|m| m.track == 0 || tracks.contains(&m.track));
            c.drives.retain(|d| !matches!(d.by, Source::Value(of, _) if !families.contains(&of)));
            c.hears_mut().for_each(tidy);
            if let Kind::Visual(v) = &mut c.kind {
                tidy(&mut v.hear);
            }
        }
    }

    /// Bring a clip over from another project, or from this one as it was, with its files and its timeline. None when that is
    /// not possible. `known` has what came already. It keeps its id, and what it follows is looked at when all are there.
    pub fn bring(&mut self, from: &Project, c: &Clip, known: &mut HashMap<Id, Id>) -> Option<Clip> {
        let mut c = c.clone();
        if let Kind::Media(m) = c.kind {
            c.kind = Kind::Media(self.bring_media(from, m, known)?);
        }
        c.takes.retain_mut(|t| self.bring_media(from, t.media, known).is_some_and(|m| (t.media = m) == ()));
        if let Some(t) = &mut c.trans {
            t.picture = t.picture.and_then(|m| self.bring_media(from, m, known));
        }
        if let Some(h) = c.opening.as_mut().filter(|h| h.stand != 0) {
            h.stand = self.bring_media(from, h.stand, known).unwrap_or(0);
        }
        // what it goes with has the number it has here
        if let Some(id) = c.follow.and_then(|f| f.trace)
            && let Some((m, _)) = from.trace(id)
        {
            self.bring_media(from, m.id, known);
        }
        let now = |id: &mut Id| *id = known.get(id).copied().unwrap_or(*id);
        c.follow.iter_mut().filter_map(|f| f.trace.as_mut()).for_each(now);
        c.sticks_mut().flatten().for_each(|s| now(&mut s.to));
        c.aim.iter_mut().for_each(|a| now(&mut a.to));
        Some(c)
    }

    fn bring_media(&mut self, from: &Project, id: Id, known: &mut HashMap<Id, Id>) -> Option<Id> {
        if let Some(id) = known.get(&id) {
            return Some(*id);
        }
        let m = from.media(id)?;
        let same = |o: &&Media| if m.is_line() { o.is_line() && o.born == m.born } else { !o.is_line() && o.path == m.path };
        let here = self.media.iter().find(same).map(|m| m.id);
        let new = here.unwrap_or_else(|| self.id());
        known.insert(id, new);
        let mut traces = m.traces.clone();
        if let Some(old) = here.and_then(|id| self.media(id)).map(|m| m.traces.clone()) {
            // copied within a project it is the same one, also when it was put right since then
            let same =
                |t: &Trace| old.iter().any(|o| o.id == t.id && o.name == t.name && (o.trail == t.trail || !o.hand.is_disjoint(&t.hand)));
            traces.retain(|t| !same(t));
        }
        for t in &mut traces {
            let id = self.id();
            known.insert(std::mem::replace(&mut t.id, id), id);
        }
        if here.is_some() {
            self.media.iter_mut().filter(|m| m.id == new).for_each(|m| m.traces.append(&mut traces));
            return Some(new);
        }
        let mut m = Media { id: new, traces, ..m.clone() };
        if let Some(line) = &mut m.line {
            self.name_the_open_one();
            let mut t = (*line.0).clone();
            // Tracks here could have the same numbers by chance. `known` has files too, no two things share one.
            let ids: Vec<Id> = t.tracks.iter().map(|t| t.id).filter(|id| *id != 0).collect();
            ids.into_iter().for_each(|id| _ = known.entry(id).or_insert_with(|| self.id()));
            for t in &mut t.tracks {
                t.id = known.get(&t.id).copied().unwrap_or(t.id);
                t.clips = t.clips.iter().filter_map(|c| self.bring(from, c, known)).collect();
            }
            *line = Line(Arc::new(t));
            // new numbers can be the old ones by chance, then nothing changes
            let new = self.with_line(line.clone(), |p| {
                p.fresh_ids();
                let buses: Vec<Id> = p.buses.iter().map(|b| b.id).collect();
                let now = |id: &Id| known.get(id).copied();
                for t in &mut p.tracks {
                    t.duck.by = t.duck.by.iter().filter_map(|b| now(b).or(Some(*b).filter(|b| buses.contains(b)))).collect();
                    t.clips.iter_mut().filter_map(|c| c.matte.as_mut()).for_each(|m| m.track = now(&m.track).unwrap_or(m.track));
                }
                p.listeners(|h| {
                    if let Hear::Track(id) = h {
                        *id = now(id).unwrap_or(*id);
                    }
                });
            });
            new.into_iter().for_each(|new| *line = new);
        }
        self.media.push(m);
        self.count_line(new);
        Some(new)
    }

    /// Clips that were copied here from another timeline can not follow what stayed there.
    pub fn settle_copies(&mut self, copies: &[(Id, Id)]) {
        self.rewire(copies);
        self.let_go(|c| copies.iter().any(|x| x.1 == c.id));
    }

    /// a new track right over another one
    fn track_above(&mut self, kind: TrackKind, below: usize) -> usize {
        let last = self.add_track(kind);
        let new = self.tracks.pop().unwrap();
        let at = (below + 1).min(last);
        self.tracks.insert(at, new);
        at
    }

    /// what the item of a closed timeline says about it
    fn count_line(&mut self, id: Id) {
        let Some(line) = self.media(id).and_then(|m| m.line.clone()) else { return };
        let open = std::mem::replace(&mut self.open, id);
        self.with_line(line, |p| p.count_open());
        self.open = open;
    }

    /// Put back what is in these compound clips, as much of it as they show. What was done to the clips themselves goes
    /// with them, and a timeline nobody needs any more too. Returns the clips that are there now.
    pub fn take_apart(&mut self, ids: &BTreeSet<Id>) -> BTreeSet<Id> {
        let mut out = BTreeSet::new();
        for id in ids {
            let Some((t, i)) = self.edit(*id) else { continue };
            let c = self.tracks[t].clips[i].clone();
            let Some(m) = self.media_of(&c).cloned() else { continue };
            let Some(mut q) = self.inside(&m) else { continue };
            q.next_id = self.next_id;
            q.set_fps(self.fps);
            let (from, to) = c.part(self.fps);
            let (from, to) = ((from * self.fps.f64()).round() as i64, (to * self.fps.f64()).round() as i64);
            let last = self.uses(m.id) == 1;
            let all = q.tracks.iter().flat_map(|t| &t.clips).all(|c| c.start >= from && c.end() <= to.max(from + 1));
            let locked: Vec<bool> = q.tracks.iter_mut().map(|t| std::mem::take(&mut t.lock)).collect();
            if !(last && all) {
                q.fresh_ids();
            }
            for at in [from, to].into_iter().filter(|_| !all) {
                let over: Vec<Id> = q.tracks.iter().filter_map(|t| Some(t.clips[t.at(at)?].id)).collect();
                over.into_iter().for_each(|id| _ = q.cut(id, at));
            }
            q.tracks.iter_mut().for_each(|t| t.clips.retain(|c| all || c.start >= from && c.start < to));
            self.next_id = q.next_id;
            self.tracks[t].clips.remove(i);
            for b in q.buses.drain(..) {
                if self.bus(b.id).is_none() {
                    self.buses.push(b);
                }
            }
            out.extend(self.spread(t, i, &c, q.tracks, c.start - from, locked));
            if last && all {
                self.media.retain(|x| x.id != m.id);
                self.forget_the_last_line();
            }
        }
        out
    }

    /// The clips of these tracks go `by` later, on tracks around `home`. `was` is what lay there at place `i`.
    fn spread(&mut self, home: usize, i: usize, was: &Clip, from: Vec<Track>, by: i64, locked: Vec<bool>) -> BTreeSet<Id> {
        let main = self.of_kind(TrackKind::Video).first() == Some(&home) && self.magnetic;
        let mut out = BTreeSet::new();
        let mut same: HashMap<Id, usize> = HashMap::new();
        // the first picture track takes the place of the compound clip, the others go over it in their order
        let mut low = [
            Some(home).filter(|&h| self.tracks[h].kind == TrackKind::Video),
            Some(home).filter(|&h| self.tracks[h].kind == TrackKind::Audio),
        ];
        let mut fresh = [true; 2];
        let mut landed = vec![];
        for (n, mut t) in from.into_iter().enumerate() {
            let k = t.kind as usize;
            let first = !t.under && std::mem::replace(&mut fresh[k], false);
            if t.clips.is_empty() {
                continue;
            }
            for c in &mut t.clips {
                c.start += by;
                if c.follow.is_none() && t.kind == TrackKind::Video {
                    c.follow = was.follow;
                }
            }
            t.anims_mut().flat_map(|a| &mut a.keys).for_each(|k| k.t += by);
            out.extend(t.clips.iter().map(|c| c.id));
            let bare = |t: &Track| {
                let plain = Track::new(t.kind, t.name.clone());
                let strip =
                    |t: &Track| (t.volume, t.pan, t.effects.clone(), t.out, t.sends.clone(), t.place, t.auto.clone(), t.mute, t.hide);
                (strip(t) == strip(&plain), strip(t))
            };
            let at = if first && low[k] == Some(home) {
                if main {
                    // the others make room, or close up
                    let len: i64 = t.clips.iter().map(|c| c.len).sum();
                    self.tracks[home].clips.iter_mut().skip(i).for_each(|c| c.start += len - was.len);
                }
                if t.clips[0].start == was.start {
                    t.clips[0].trans = t.clips[0].trans.take().or(was.trans.clone());
                }
                Some(home).filter(|&h| main || t.clips.iter().all(|c| self.tracks[h].free(c.start, c.end())))
            } else {
                None
            };
            let fits = |p: &Project, x: usize| {
                let o = &p.tracks[x];
                o.kind == t.kind
                    && !o.lock
                    && o.under == t.under
                    && o.captions == t.captions
                    && bare(o).1 == bare(&t).1
                    && t.clips.iter().all(|c| o.free(c.start, c.end()))
            };
            let start = low[k].filter(|_| !t.under).map_or(0, |l| l + 1);
            let at = at.or_else(|| (start..self.tracks.len()).find(|&x| fits(self, x)));
            let at = at.unwrap_or_else(|| {
                let below = low[k].unwrap_or(self.tracks.len() - 1);
                let new = if t.under { self.add_under() } else { self.track_above(t.kind, below) };
                for x in low.iter_mut().flatten().chain(same.values_mut()).chain(landed.iter_mut()) {
                    *x += (*x >= new) as usize;
                }
                let name = if usual(&t.name) { std::mem::take(&mut self.tracks[new].name) } else { t.name.clone() };
                self.tracks[new] = Track { id: 0, name, clips: vec![], lock: locked[n], ..t.clone() };
                new
            });
            if !t.under {
                low[k] = Some(at);
            }
            if t.id != 0 {
                same.insert(t.id, at);
            }
            landed.push(at);
            self.tracks[at].clips.append(&mut t.clips);
            self.tracks[at].sort();
        }
        // what names a track by its number has to name the one it is now
        let ids: HashMap<Id, Id> = same.into_iter().map(|(old, at)| (old, self.track_id(at))).collect();
        for c in self.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| out.contains(&c.id)) {
            c.matte.iter_mut().for_each(|m| m.track = ids.get(&m.track).copied().unwrap_or(m.track));
        }
        for at in landed {
            self.tracks[at].duck.by.iter_mut().for_each(|b| *b = ids.get(b).copied().unwrap_or(*b));
        }
        // who was lowered under a voice in it goes on to be
        for by in self.tracks.iter_mut().chain(&mut self.buses).map(|t| &mut t.duck.by) {
            let new: Vec<Id> = by.iter().filter_map(|b| ids.get(b)).filter(|n| !by.contains(n)).copied().collect();
            by.extend(new);
        }
        self.listeners(|h| {
            if *h == Hear::Clip(was.id) {
                *h = Hear::Mix;
            }
        });
        out
    }

    /// a single timeline that nothing can lie in needs no item
    fn forget_the_last_line(&mut self) {
        if self.media.iter().filter(|m| m.is_line()).count() == 1 {
            self.media.retain(|m| m.id != self.open);
            self.open = 0;
        }
    }

    /// Clips and groups with new numbers, for a copy. What is random about them stays.
    fn fresh_ids(&mut self) {
        let (mut groups, mut copies) = (HashMap::new(), vec![]);
        for (t, i) in (0..self.tracks.len()).flat_map(|t| (0..self.tracks[t].clips.len()).map(move |i| (t, i))).collect::<Vec<_>>() {
            let id = self.id();
            let group = self.tracks[t].clips[i].group.map(|g| *groups.entry(g).or_insert_with(|| self.id()));
            let c = &mut self.tracks[t].clips[i];
            copies.push((c.id, id));
            (c.seed, c.id, c.group) = (if c.seed == 0 { c.id } else { c.seed }, id, group);
        }
        self.rewire(&copies);
    }

    /// Another timeline with the same clips, that can be changed without this one.
    pub fn copy_line(&mut self, id: Id) -> Option<Id> {
        let m = self.media(id).filter(|m| m.is_line())?.clone();
        let line = if id == self.open {
            let mut t = self.blank();
            let mut p = self.clone();
            p.swap(&mut t);
            Line(Arc::new(t))
        } else {
            m.line.clone()?
        };
        let line = self.with_line(line.clone(), |p| p.fresh_ids()).unwrap_or(line);
        let (id, name) = (self.id(), self.free_name(m.name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end(), 2));
        self.media.push(Media { id, name, line: Some(line), born: born(), ..m });
        self.count_line(id);
        Some(id)
    }

    /// Give each of these compound clips a timeline of its own. True when there was one that shared it.
    pub fn make_independent(&mut self, ids: &BTreeSet<Id>) -> bool {
        let mut any = false;
        for id in ids {
            let Some(m) = self.edit(*id).and_then(|(t, i)| self.media_of(&self.tracks[t].clips[i])).map(|m| m.id) else { continue };
            if self.uses(m) > 1
                && let Some(new) = self.copy_line(m)
                && let Some(c) = self.clip_mut(*id)
            {
                (c.kind, any) = (Kind::Media(new), true);
            }
        }
        any
    }

    /// how many clips of all timelines show this
    pub fn uses(&self, media: Id) -> usize {
        let takes = |c: &Clip| c.takes.iter().any(|t| t.media == media);
        self.all_tracks().flat_map(|t| &t.clips).filter(|c| c.kind == Kind::Media(media) || takes(c)).count()
    }

    /// Take a file or a timeline out of the project with all clips that show it, also from locked tracks: a clip without its
    /// file would make the project unreadable. The timeline that is open stays.
    pub fn remove_media(&mut self, media: Id) {
        if media == self.open {
            return;
        }
        self.in_all_lines(|p| {
            let before = p.clone();
            p.tracks.iter_mut().for_each(|t| t.clips.retain(|c| c.kind != Kind::Media(media)));
            p.pack_main();
            p.follow_main(&before);
        });
        self.media.retain(|m| m.id != media);
        self.settle_around(HashMap::new(), true);
        self.forget_the_last_line();
    }

    /// Show another file in all clips of all timelines that show this one, see `replace`. Returns how many became shorter.
    pub fn replace_everywhere(&mut self, old: Id, new: Id) -> Result<usize, String> {
        let mut out = Err(t!("no clip shows this file").to_string());
        self.in_all_lines(|p| {
            let (ids, before) = (p.users(old), p.clone());
            if ids.is_empty() {
                return;
            }
            match p.replace(&ids, new, true) {
                Ok(short) => out = Ok(out.clone().unwrap_or(0) + short.len()),
                Err(e) => out = out.clone().or(Err(e)),
            }
            p.pack_main();
            p.follow_main(&before);
        });
        self.settle_around(HashMap::new(), true);
        out
    }

    /// For a file from a stranger: every timeline has to be in order, none may lie in itself, and not too deep. `check` looks
    /// at the one that is open.
    pub(super) fn check_lines(&mut self, check: impl Fn(&mut Project) -> Result<(), String>) -> Result<(), String> {
        let lines: Vec<Id> = self.media.iter().filter(|m| m.is_line()).map(|m| m.id).collect();
        if lines.contains(&self.open) != (self.open != 0) || lines.is_empty() != (self.open == 0) {
            return Err(t!("is damaged").into());
        }
        let open = self.open;
        for id in lines.into_iter().filter(|id| *id != open) {
            let line = self.media(id).and_then(|m| m.line.clone()).unwrap();
            let mut good = Ok(());
            let new = self.with_line(line, |p| good = check(p));
            good?;
            new.into_iter().for_each(|l| self.keep_line(id, l));
        }
        match self.depths() {
            None => Err(t!("is damaged: a timeline lies in itself").into()),
            Some(d) if d.iter().any(|d| d.1 > NESTING) => Err(t!("is damaged: its timelines lie too deep in each other").into()),
            Some(d) => {
                // these numbers follow from the clips, and a wrong length would show nothing
                for (id, _) in d {
                    if id == self.open { self.count_open() } else { self.count_line(id) }
                }
                Ok(())
            }
        }
    }

    /// The way from the main timeline to the open one, for the line that leads back.
    pub fn way_in(&self) -> Vec<Id> {
        let inside = self.lines_in();
        let mut way = vec![self.open];
        while let Some(up) =
            way.last().and_then(|at| self.media.iter().map(|m| m.id).find(|id| inside.get(id).is_some_and(|i| i.contains(at))))
        {
            way.push(up);
        }
        if *way.last().unwrap() != self.main_line() {
            way.push(self.main_line());
        }
        way.reverse();
        way
    }
}

/// Timelines of compound clips as projects of their own, kept for as long as nothing in them changes. The same one is the
/// same `Arc`.
#[derive(Default)]
pub struct Insides(HashMap<Id, (Line, Arc<Project>)>);

impl Insides {
    pub fn of(&mut self, p: &Project, m: &Media) -> Option<Arc<Project>> {
        let line = m.line.as_ref()?;
        if let Some((_, q)) = self.0.get(&m.id).filter(|(l, q)| Arc::ptr_eq(&l.0, &line.0) && q.media == p.media) {
            return Some(q.clone());
        }
        let q = Arc::new(p.inside(m)?);
        self.0.insert(m.id, (line.clone(), q.clone()));
        Some(q)
    }
}
