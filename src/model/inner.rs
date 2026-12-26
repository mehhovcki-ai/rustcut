//! What in a compound clip still counts outside of it: the beats of its music, its named markers, and who is a voice.
use crate::model::*;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

/// Nobody needs more, and a nest from a stranger can have billions.
const MOST: usize = 50_000;
/// numbers of timelines that are only made to listen to them, no saved one gets there
const ONLY: Id = 1 << 62;

/// moments of a timeline in its seconds, by its number
type Known<T> = HashMap<Id, Rc<Vec<(f64, T)>>>;
/// Moments of a clip in its frames, and whether those of the timeline in it count too. Also gets whether its track is heard.
type Own<'a, T> = &'a dyn Fn(&Clip, Fps, bool) -> (Vec<(f64, T)>, bool);

impl Project {
    fn times<T: Clone + Ord>(&self, c: &Clip, fps: Fps, heard: bool, own: Own<T>, known: &mut Known<T>) -> Vec<(f64, T)> {
        let (mut all, deeper) = own(c, fps, heard);
        if let Some(m) = self.media_of(c).filter(|m| deeper && m.is_line()) {
            let inside = self.line_times(m, own, known);
            let at: Vec<f64> = inside.iter().map(|t| t.0).collect();
            all.extend(c.when(&at, fps).into_iter().map(|(i, k)| (k, inside[i].1.clone())));
        }
        // rounding must not put it on the end, that belongs to the next clip
        all.retain(|t| (0..c.len).contains(&(t.0.round() as i64)));
        all
    }

    fn line_times<T: Clone + Ord>(&self, m: &Media, own: Own<T>, known: &mut Known<T>) -> Rc<Vec<(f64, T)>> {
        if let Some(t) = known.get(&m.id) {
            return t.clone();
        }
        known.insert(m.id, Rc::default());
        let line = &m.line.as_ref().expect("it is a timeline").0;
        // who is silenced by a solo is a longer question
        let solo = line.tracks.iter().chain(&line.buses).any(|t| t.solo);
        let whole = solo.then(|| self.inside(m)).flatten();
        let mut all = vec![];
        for (i, t) in line.tracks.iter().enumerate() {
            let heard = whole.as_ref().map_or(!t.mute, |q| q.hears(&q.tracks[i]));
            for c in &t.clips {
                if all.len() > 4 * MOST {
                    break;
                }
                let times = self.times(c, line.fps, heard, own, known);
                all.extend(times.into_iter().map(|(k, x)| ((c.start as f64 + k) / line.fps.f64(), x)));
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
        all.dedup_by(|b, a| b.0 - a.0 < 1e-6);
        all.truncate(MOST);
        let all = Rc::new(all);
        known.insert(m.id, all.clone());
        all
    }

    /// Every `n`th beat of the music in a clip, also deep in a compound clip: frames of the clip, and whether a bar starts there.
    pub(super) fn beat_times(&self, c: &Clip, n: usize) -> Vec<(f64, bool)> {
        let own = |o: &Clip, fps: Fps, heard: bool| {
            let Some(m) = self.media_of(o).filter(|_| o.id == c.id || heard && self.sounds(o)) else { return (vec![], false) };
            let b = &m.beats;
            // those found in the mix of a timeline are there instead of the ones in it
            (o.when(&b.at, fps).into_iter().filter(|t| b.nth(t.0, n)).map(|(i, k)| (k, b.down(i))).collect(), b.at.is_empty())
        };
        self.times(c, self.fps, true, &own, &mut HashMap::new())
    }

    /// The markers with a name on clips in compound clips, where they are seen on this timeline.
    pub fn marks_inside(&self) -> Vec<(i64, String)> {
        let own = |c: &Clip, _: Fps, _: bool| {
            let named = c.marks.iter().filter(|m| !c.off && !m.found && !m.name.trim().is_empty());
            (named.map(|m| (m.t as f64, m.name.clone())).collect(), !c.off)
        };
        let (mut known, mut all) = (HashMap::new(), vec![]);
        for c in self.tracks.iter().flat_map(|t| &t.clips).filter(|c| !c.off) {
            let only_inside = Clip { marks: vec![], ..c.clone() };
            all.extend(
                self.times(&only_inside, self.fps, true, &own, &mut known).into_iter().map(|(k, n)| (c.start + k.round() as i64, n)),
            );
        }
        all.sort();
        all
    }

    /// Is this strip one of those that others are lowered under, or does it go into one?
    fn counts(t: &Track, by: &[Id]) -> bool {
        t.id != 0 && by.contains(&t.id) || t.goes().any(|to| to != 0 && by.contains(&to))
    }

    /// The timeline of a compound clip with nothing to be heard but the tracks `by`, and a project to mix it in. A track keeps
    /// its number when its clips go into a compound clip. None when none of them is in there.
    pub fn voices(&self, m: &Media, by: &[Id]) -> Option<(Project, Media)> {
        let mut made = HashMap::new();
        let voices = self.only(m, by, &mut made)?;
        let mut p = self.inside(m)?;
        p.media.extend(made.into_values().flatten());
        Some((p, voices))
    }

    fn only(&self, m: &Media, by: &[Id], made: &mut HashMap<Id, Option<Media>>) -> Option<Media> {
        if let Some(known) = made.get(&m.id) {
            return known.clone();
        }
        made.insert(m.id, None);
        let mut q = self.inside(m)?;
        let (mut any, mut deeper) = (false, vec![]);
        for t in &mut q.tracks {
            if Project::counts(t, by) {
                any |= t.clips.iter().any(|c| self.sounds(c));
                continue;
            }
            for c in &mut t.clips {
                match self.media_of(c).filter(|m| m.is_line()).and_then(|m| self.only(m, by, made)) {
                    Some(m) => {
                        c.kind = Kind::Media(m.id);
                        deeper.push(m);
                        any = true;
                    }
                    None => c.muted = true,
                }
            }
        }
        if !any {
            return None;
        }
        q.media.extend(deeper);
        let mut h = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(&(m.id, by), &mut h);
        let id = ONLY | std::hash::Hasher::finish(&h) >> 2;
        let new = Media { id, ..q.as_line(m) };
        made.insert(m.id, Some(new.clone()));
        Some(new)
    }

    /// Does something sound between these frames that this track is lowered under? Clips in `not` do not count.
    pub(super) fn under_voice(&self, t: &Track, (from, to): (i64, i64), not: &BTreeSet<Id>) -> bool {
        !t.duck.by.is_empty()
            && self.tracks.iter().filter(|o| self.hears(o) && !std::ptr::eq(*o, t)).any(|o| {
                let there = o.clips.iter().filter(|c| c.start < to && c.end() > from && self.sounds(c) && !not.contains(&c.id));
                there.into_iter().any(|c| {
                    let inside = self.media_of(c).filter(|m| m.is_line()).is_some_and(|m| self.voices(m, &t.duck.by).is_some());
                    inside || Project::counts(o, &t.duck.by)
                })
            })
    }

    /// The clips a clip listens to: those with beats, or all that sound with it.
    fn heard_by(&self, c: &Clip) -> BTreeSet<Id> {
        let (mut beats, mut sounds) = (vec![], vec![]);
        beats.extend(c.anim_loop.iter().filter(|m| m.beat > 0 && m.listen.is_none()).map(|_| Hear::Mix));
        sounds.extend(c.anim_loop.iter().filter_map(|m| m.listen.as_ref()).filter(|l| l.marks.is_none()).map(|l| l.hear));
        if let Kind::Visual(v) = &c.kind {
            sounds.push(v.hear);
        }
        for d in &c.drives {
            match &d.by {
                Source::Beat { hear, .. } => beats.push(*hear),
                Source::Sound { hear, .. } => sounds.push(*hear),
                Source::Formula(text) => {
                    let has = |w: &str| text.split(|c: char| !c.is_alphanumeric()).any(|t| t == w);
                    beats.extend(has("beat").then_some(Hear::Mix));
                    sounds.extend(["sound", "bass", "voice", "treble"].iter().any(|w| has(w)).then_some(Hear::Mix));
                }
                Source::Value(..) | Source::Marks { .. } => {}
            }
        }
        let mut out = BTreeSet::new();
        for (hear, beat) in beats.into_iter().map(|h| (h, true)).chain(sounds.into_iter().map(|h| (h, false))) {
            for t in &self.tracks {
                let fits = |o: &&Clip| match hear {
                    Hear::Mix => self.hears(t) && self.sounds(o),
                    Hear::Track(id) => id != 0 && t.id == id,
                    Hear::Clip(id) => o.id == id || o.family() == id,
                };
                let there = t.clips.iter().filter(|o| o.start < c.end() && o.end() > c.start && self.media_of(o).is_some_and(|m| m.audio));
                out.extend(there.filter(fits).filter(|o| !beat || !self.beat_times(o, 1).is_empty()).map(|o| o.id));
            }
        }
        out
    }

    /// What is another video now that these clips are the compound clip `id` of `after`, in words for whoever made it.
    pub fn changed_by_compound(&self, after: &Project, id: Id) -> Vec<&'static str> {
        let Some((home, _)) = after.find(id) else { return vec![] };
        let c = after.clip(id).unwrap();
        let Some(q) = after.media_of(c).and_then(|m| after.inside(m)) else { return vec![] };
        let inner: BTreeSet<Id> = q.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
        let (mut deaf, mut louder, mut lower) = (false, false, false);
        for t in &q.tracks {
            for i in &t.clips {
                let Some((n, _)) = self.find(i.id) else { continue };
                let old = self.clip(i.id).unwrap();
                deaf |= self.heard_by(old).iter().any(|h| !inner.contains(h));
                if !self.hears(&self.tracks[n]) || !self.sounds(old) {
                    continue;
                }
                let none = BTreeSet::new();
                let was = self.under_voice(&self.tracks[n], (old.start, old.end()), &none);
                let now = after.under_voice(&after.tracks[home], (old.start, old.end()), &[id].into())
                    || q.under_voice(t, (i.start, i.end()), &none);
                (louder, lower) = (louder | (was && !now), lower | (now && !was));
            }
        }
        let mut out = vec![];
        // no track came along for it, so it lies on one that was there
        if after.tracks.len() == self.tracks.len() && self.strip_for_others(home, &inner) {
            out.push("All of its sound goes through the volume and the effects of this track now, also what lay on others");
        }
        if deaf {
            out.push("Something in it moves with a sound that stayed outside. It does not hear that any more, put both in together");
        }
        if louder {
            out.push("Its sound was lowered under a voice that stayed outside. That is over, lower it by hand or put the voice in too");
        }
        if lower {
            out.push("All of its sound is lowered under the voice now, before it was only a part");
        }
        out
    }
}
