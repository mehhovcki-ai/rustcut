//! What "No background" has to know about clips, and titles that stand behind somebody.
use super::*;

/// Where people are in a small picture of a file, as a line for each place: how opaque a pixel there is by how bright it is,
/// 0 to 1. What it grows by and where it begins, as half floats. So the matte of a picture has the edges and the hairs of that
/// picture, however large it is.
pub struct People {
    pub w: u32,
    pub h: u32,
    pub at: Vec<[u16; 2]>,
}

impl Clip {
    /// also while that is switched off
    pub fn hides_background(&self) -> bool {
        self.effects.iter().any(|e| e.kind().is_some_and(|k| k.finds_people()))
    }
}

impl Track {
    /// The part of its file clip `i` shows in seconds, with a little more at both ends where transitions are.
    pub fn part_shown(&self, i: usize, m: &Media, fps: Fps) -> (f64, f64) {
        let c = &self.clips[i];
        if m.still {
            return (0.0, 0.0);
        }
        if m.loops && m.dur > 0.0 {
            return (0.0, m.dur);
        }
        let (from, to) = c.part(fps);
        // the last picture is up until the end, so the moment of the end itself is not seen
        let to = if c.freeze { to } else { (to - 1.0 / fps.f64().max(m.fps)).max(from) };
        let ends = [-self.lead(i), c.len - 1 + self.tail(i)].map(|k| c.source_at(k as f64, fps));
        (from.min(ends[0]).min(ends[1]), to.max(ends[0]).max(ends[1]))
    }
}

impl Project {
    /// The file of a clip somebody can be found in: a video or a photo, but not a timeline, and nothing one looks around in.
    pub fn film_of(&self, c: &Clip) -> Option<&Media> {
        self.media_of(c).filter(|m| m.video && !m.is_line() && !c.is_globe())
    }

    /// Have clip `id` stand behind the people of the video below it: that video lies over it once more, as long as the two meet and
    /// without its background. Once more after the title was moved puts that right. Gives the clips, none when there is no video below.
    pub fn put_behind_people(&mut self, id: Id) -> Vec<Id> {
        let Some((n, c)) = self.tracks.iter().enumerate().find_map(|(n, t)| Some((n, t.clips.iter().find(|c| c.id == id)?.clone()))) else {
            return vec![];
        };
        let (from, to) = (c.start, c.end());
        // The one people see: the closest track below that has a video in this time
        let video = |c: &&Clip| !c.off && c.start < to && c.end() > from && self.film_of(c).is_some();
        let below = self.tracks[..n].iter().rev().filter(|t| t.kind == TrackKind::Video && !t.hide);
        let films: Vec<Clip> =
            below.map(|t| t.clips.iter().filter(video).cloned().collect()).find(|f: &Vec<_>| !f.is_empty()).unwrap_or_default();
        if films.is_empty() {
            return vec![];
        }
        // those of the last time go, but what somebody has set for them stays
        let again = |c: &Clip| {
            c.group.is_some()
                && c.hides_background()
                && c.start < to
                && c.end() > from
                && films.iter().any(|f| (f.group, &f.kind) == (c.group, &c.kind))
        };
        let old: Vec<Clip> = self.tracks[n + 1..].iter().flat_map(|t| &t.clips).filter(|c| again(c)).cloned().collect();
        self.tracks[n + 1..].iter_mut().for_each(|t| t.clips.retain(|c| old.iter().all(|o| o.id != c.id)));
        let free = |t: &Track| t.kind == TrackKind::Video && !t.lock && !t.captions && !t.hide && t.free(from, to);
        let over = (n + 1..self.tracks.len()).find(|t| free(&self.tracks[*t])).unwrap_or_else(|| self.add_track(TrackKind::Video));
        let mut out = vec![];
        for film in films {
            let group = film.group.unwrap_or_else(|| self.id());
            if let Some(c) = self.clip_mut(film.id) {
                c.group = Some(group); // the two have to stay together
            }
            // between two that are both there the transition is there too
            let trans = film.trans.clone().filter(|_| film.start > from);
            let mut copy = Clip { id: self.id(), trans, muted: true, group: Some(group), ..film };
            match old.iter().find(|o| (o.group, &o.kind) == (copy.group, &copy.kind)) {
                Some(o) => copy.effects = o.effects.clone(),
                None => _ = copy.add_effect(EffectKind::find("people").unwrap()),
            }
            let (mut id, start, end) = (copy.id, copy.start, copy.end());
            // On a track of its own while it is cut, it is longer than the room it goes to. A cut changes nothing one can see
            let mut own = Track::new(TrackKind::Video, String::new());
            own.clips.push(copy);
            self.tracks.push(own);
            let last = self.tracks.len() - 1;
            if start < from {
                id = self.cut(id, from).unwrap_or(id);
            }
            if end > to {
                self.cut(id, to);
            }
            let own = self.tracks.remove(last);
            self.tracks[over].clips.extend(own.clips.into_iter().filter(|c| c.id == id));
            out.push(id);
        }
        self.tracks[over].sort();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_clip_shows_of_its_file() {
        let fps = Fps { num: 30, den: 1 };
        let m = Media { id: 9, path: "a.mp4".into(), dur: 60.0, w: 64, h: 36, fps: 30.0, video: true, ..Default::default() };
        let mut t = Track::new(TrackKind::Video, String::new());
        t.clips.push(Clip { src_in: 5.0, ..Clip::new(1, Kind::Media(9), 0, 100) });
        // not the picture after the last
        let (from, to) = t.part_shown(0, &m, fps);
        assert!((from - 5.0).abs() < 1e-9 && (to - (5.0 + 99.0 / 30.0)).abs() < 1e-9);
        assert_eq!(t.part_shown(0, &Media { still: true, ..m }, fps), (0.0, 0.0));
    }

    #[test]
    fn a_title_gets_behind_the_people() {
        let mut p = Project { fps: Fps { num: 30, den: 1 }, ..Default::default() };
        p.media.push(Media {
            id: 9,
            path: "a.mp4".into(),
            dur: 60.0,
            w: 64,
            h: 36,
            fps: 30.0,
            video: true,
            audio: true,
            ..Default::default()
        });
        while p.of_kind(TrackKind::Video).len() < 3 {
            p.add_track(TrackKind::Video);
        }
        let video = p.of_kind(TrackKind::Video);
        let mut film = |start: i64, len: i64, src: f64| {
            let mut c = Clip::new(p.id(), Kind::Media(9), start, len);
            (c.src_in, c.flip_h) = (src, true);
            p.tracks[video[0]].clips.push(c);
            p.tracks[video[0]].clips.last().unwrap().id
        };
        let (a, b) = (film(0, 100, 5.0), film(100, 200, 20.0));
        let title = p.id();
        p.tracks[video[1]].clips.push(Clip::new(title, Kind::Text(TextStyle::default()), 60, 70));
        // the track above is taken in this time
        let other = p.id();
        p.tracks[video[2]].clips.push(Clip::new(other, Kind::Text(TextStyle::default()), 100, 10));
        let before = p.clone();
        let new = p.put_behind_people(title);
        assert_eq!(new.len(), 2);
        let at = |id: Id| p.tracks.iter().position(|t| t.clips.iter().any(|c| c.id == id)).unwrap();
        assert!(new.iter().all(|id| at(*id) == at(new[0])) && at(new[0]) > at(title) && at(new[0]) != at(other));
        let of = |id: Id| p.clip(id).unwrap();
        // they show what the video shows at the same frame, without its sound
        for (id, film, from, to) in [(new[0], a, 60, 100), (new[1], b, 100, 130)] {
            let (c, film) = (of(id), of(film));
            assert_eq!((c.start, c.end(), c.muted, c.flip_h, c.trans.is_none()), (from, to, true, true, true));
            assert_eq!(p.picture_at(c, 7), p.picture_at(film, from - film.start + 7));
            assert!(c.effects.len() == 1 && c.effects[0].kind == "people" && film.effects.is_empty());
            assert!(c.group.is_some() && c.group == film.group);
        }
        assert_eq!(p.tracks.iter().flat_map(|t| &t.clips).count(), before.tracks.iter().flat_map(|t| &t.clips).count() + 2);
        // the title moves, and once more puts it right without a third one
        let set = p.clip(new[0]).unwrap().effects[0].slot("soft", 0).unwrap();
        p.clip_mut(new[0]).unwrap().anim_mut(set).unwrap().v = 0.01;
        p.clip_mut(title).unwrap().start = 20;
        let new = p.put_behind_people(title);
        let c = p.clip(new[0]).unwrap();
        assert_eq!((new.len(), c.start, c.end(), c.get(set, 0.0)), (1, 20, 90, 0.01));
        assert_eq!(p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.hides_background() && c.start < 90).count(), 1);
        // with nothing below it there is nobody to stand behind
        let mut p = before.clone();
        assert!(p.put_behind_people(a).is_empty() && p == before);
    }
}
