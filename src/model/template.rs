//! Templates: an edit whose pictures somebody else replaces with their own. A clip with a `Opening` is a place for one of
//! those, a text or a song with one is meant to be changed. Everything else about such a project is as in any other.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Opening {
    pub stand: Id,
    pub pace: f64,
    pub again: bool,
}

/// How a file fills its place. Slower than half looks broken, then it rather begins again.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fit {
    Whole,
    Slower(f64),
    Again,
}
const SLOWER: f64 = 0.5;

const CROP: [Param; 4] = [Param::CropL, Param::CropT, Param::CropR, Param::CropB];

fn bend(a: &mut Anim, f: impl Fn(f32) -> f32) {
    a.v = f(a.v);
    a.keys.iter_mut().for_each(|k| k.v = f(k.v));
}

impl Opening {
    pub(super) fn tidy(&mut self, files: &BTreeSet<Id>) {
        self.stand = if files.contains(&self.stand) { self.stand } else { 0 };
        self.pace = if self.pace.is_finite() { self.pace.clamp(SLOWEST, FASTEST) } else { 1.0 };
    }
}

impl Clip {
    /// a place in a template that still waits for a picture
    pub fn is_open(&self) -> bool {
        self.opening.is_some_and(|h| h.stand != 0 && self.media() == Some(h.stand))
    }

    pub fn fits(&self) -> Fit {
        match self.opening {
            Some(h) if h.again => Fit::Again,
            Some(h) if self.speed < h.pace * 0.999 && !self.remapped() => Fit::Slower(self.speed / h.pace),
            _ => Fit::Whole,
        }
    }

    /// Another picture in the same place: it covers what was seen of the one before, whatever its shape is, and what is too much
    /// is cropped, by `lean` from 0 to 1 at the left and the top. Sizes at 100 % in canvas heights, `wide` is that of the canvas.
    /// Gives how much larger its size is now, and how far it was stretched and is not any more.
    fn reseat(&mut self, was: [f32; 2], now: [f32; 2], wide: f32, lean: [f32; 2]) -> (f32, [f32; 2]) {
        let moves =
            |p: Param| self.params.get(&p).is_some_and(|a| !a.keys.is_empty()) || self.drives.iter().any(|d| d.what == Address::Clip(p));
        let masked = !self.masks.is_empty() || self.effects.iter().any(|e| !e.masks.is_empty());
        let fold = !masked && !moves(Param::Width) && !moves(Param::Height);
        let ratio = if fold { self.ratio(0.0) } else { [1.0; 2] };
        let base = CROP.map(|p| self.get(p, 0.0));
        let turns = moves(Param::Scale) || moves(Param::Rotation);
        let anchor = [Param::AnchorX, Param::AnchorY].map(|p| self.get(p, 0.0) / 2.0);
        // How large it gets, the middle of what is seen as parts of the old picture, and how much is cropped on both axes.
        let plan = |[l, t, r, b]: [f32; 4]| {
            let part = [(1.0 - l - r).max(0.01), (1.0 - t - b).max(0.01)];
            let seen = [0, 1].map(|i| was[i] * ratio[i] * part[i]);
            let k = (seen[0] / now[0]).max(seen[1] / now[1]);
            (k, [(l - r) / 2.0, (t - b) / 2.0], [0, 1].map(|i| (0.5 - seen[i] / (now[i] * k) / 2.0).clamp(0.0, 0.49)))
        };
        // a point of the old picture on the new one, both from the middle
        let to = |(k, off, more): (f32, [f32; 2], [f32; 2]), i: usize, v: f32| {
            (v - off[i]) * was[i] * ratio[i] / (now[i] * k) + more[i] * (2.0 * lean[i] - 1.0)
        };
        let mut new = plan(base);
        // Of a crop that moves nobody knows which part is meant, and the spot it turns around has to lie on the new picture. Then
        // that covers all of the old one.
        let kept = CROP.into_iter().any(moves) || turns && (0..2).any(|i| to(new, i, anchor[i]).abs() > 0.5);
        if kept {
            new = plan([0.0; 4]);
        }
        let (k, off, more) = new;
        for (n, p) in CROP.into_iter().enumerate() {
            let m = more[n % 2];
            let side = 2.0 * m * if n < 2 { lean[n] } else { 1.0 - lean[n - 2] };
            if kept || m > 1e-5 {
                bend(self.anim(p), |v| if kept { side + (1.0 - 2.0 * m) * v } else { side });
            } else {
                self.params.remove(&p);
            }
        }
        let spot = [0, 1].map(|i| if turns || anchor[i] != 0.0 { to(new, i, anchor[i]).clamp(-0.5, 0.5) } else { 0.0 });
        let own = self.ratio(0.0);
        let scale = self.get(Param::Scale, 0.0);
        let far = [0, 1].map(|i| {
            let middle = more[i] * (2.0 * lean[i] - 1.0);
            ((off[i] - anchor[i]) * was[i] * ratio[i] - (middle - spot[i]) * k * now[i]) * scale * own[i] / ratio[i]
        });
        let (sin, cos) = self.get(Param::Rotation, 0.0).to_radians().sin_cos();
        let far = [cos * far[0] - sin * far[1], sin * far[0] + cos * far[1]];
        for (i, (p, place)) in [(Param::AnchorX, Param::X), (Param::AnchorY, Param::Y)].into_iter().enumerate() {
            if spot[i] != anchor[i] {
                bend(self.anim(p), |v| 2.0 * if v / 2.0 == anchor[i] { spot[i] } else { to(new, i, v / 2.0) });
            }
            let by = (anchor[i] * was[i] - spot[i] * now[i] + far[i]) / [wide, 1.0][i];
            if by.abs() > 1e-6 {
                bend(self.anim(place), |v| v + by);
            }
        }
        if (k - 1.0).abs() > 1e-6 {
            bend(self.anim(Param::Scale), |v| v * k);
        }
        if ratio != [1.0; 2] {
            [Param::Width, Param::Height].into_iter().for_each(|p| _ = self.params.remove(&p));
        }
        self.resize_looks(1.0 / k, |i, v| to(new, i, v));
        (k, ratio)
    }

    /// show a file from its beginning, for as long as the clip is
    fn play_all(&mut self, m: &Media, fps: Fps, h: &mut Opening) {
        if std::mem::take(&mut h.again) {
            self.params.remove(&Param::Time);
        }
        self.speed = h.pace;
        if m.still {
            (self.src_in, self.speed, self.reverse, self.freeze, self.ramp) = (0.0, 1.0, false, false, None);
            self.params.remove(&Param::Time);
            return;
        }
        if self.freeze {
            self.src_in = 0.0;
            return;
        }
        if self.remapped() {
            let ((from, to), at) = (self.part(fps), self.src_in);
            let k = ((m.dur - fps.secs(1)).max(0.0) / (to - from).max(1e-6)).min(1.0);
            bend(self.anim(Param::Time), |v| ((at + v as f64 - from) * k) as f32);
            self.src_in = 0.0;
            return;
        }
        self.move_source(-self.src_in);
        let lasts = self.run_to(m.dur) * fps.f64() + 0.01;
        let k = lasts / self.len as f64;
        if k >= 1.0 || m.loops {
            return;
        }
        if k >= SLOWER && self.speed * k >= SLOWEST {
            self.speed *= k;
            return;
        }
        self.ramp = None;
        let step = self.speed / fps.f64();
        let n = (m.dur / step + 0.01) as i64;
        if n < 2 {
            (self.freeze, self.speed) = (true, 1.0);
            return;
        }
        let ends = if self.reverse { [n - 1, 0] } else { [0, n - 1] };
        let key = |t, k, ease| Key { t, v: (k as f64 * step) as f32, ease };
        let round = |at: i64| [key(at, ends[0], Ease::Linear), key(at + n - 1, ends[1], Ease::Hold)];
        let keys = (0..self.len).step_by(n as usize).flat_map(round).collect();
        self.params.insert(Param::Time, Anim { v: 0.0, keys, after: After::Hold });
        (self.speed, self.reverse, h.again) = (1.0, false, true);
    }
}

impl Project {
    /// the places for pictures, in the order they are seen
    pub fn openings(&self) -> Vec<&Clip> {
        let tracks = self.tracks.iter().filter(|t| t.kind == TrackKind::Video);
        let mut all: Vec<&Clip> = tracks.flat_map(|t| &t.clips).filter(|c| c.opening.is_some() && c.media().is_some()).collect();
        all.sort_by_key(|c| c.start);
        all
    }
    /// the texts that are meant to be changed
    pub fn blanks(&self) -> Vec<&Clip> {
        let mut all: Vec<&Clip> =
            self.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.opening.is_some() && c.words().is_some()).collect();
        all.sort_by_key(|c| c.start);
        all
    }
    /// is it only there as long as a place in a template is empty
    pub fn stands_in(&self, media: Id) -> bool {
        self.all_tracks().flat_map(|t| &t.clips).any(|c| c.opening.is_some_and(|h| h.stand == media))
    }

    fn natural(&self, c: &Clip) -> [f32; 2] {
        if c.is_globe() { [self.w as f32 / self.h as f32, 1.0] } else { self.picture_size(c) }
    }

    /// Put a file into a place of a template. Length, place, effects, animations and transitions stay, and there is always a
    /// picture: see `Fit` for a file that is too short.
    pub fn fill(&mut self, id: Id, media: Id) -> Result<(), String> {
        let m = self.media(media).ok_or(t!("this file is not in the project"))?.clone();
        if let Some(why) = self.refuses(media) {
            return Err(t!(why).to_lowercase());
        }
        let (t, i) = self.edit(id).ok_or(t!("this clip is locked"))?;
        if !m.video {
            return Err(t!("a sound can not take the place of a picture").into());
        }
        let mut c = self.tracks[t].clips[i].clone();
        let picture = self.tracks[t].kind == TrackKind::Video && c.media().is_some();
        let Some(mut h) = c.opening.filter(|_| picture) else { return Ok(()) };
        let (group, old) = (c.group, c.kind.clone());
        let (was, globe) = (self.natural(&c), self.globe_of(media));
        c.kind = Kind::Media(media);
        if c.globe.is_some() != globe.is_some() {
            c.globe = globe;
        }
        c.forget_file();
        let (k, ratio) = c.reseat(was, self.natural(&c), self.w as f32 / self.h as f32, [0.5; 2]);
        c.play_all(&m, self.fps, &mut h);
        c.opening = Some(h);
        let family = c.family();
        for t in self.tracks.iter_mut().filter(|t| t.kind == TrackKind::Audio && group.is_some()) {
            let own = |o: &Clip| o.group == group && o.kind == old;
            t.clips.retain(|o| m.audio || !own(o));
            for o in t.clips.iter_mut().filter(|o| own(o)) {
                (o.kind, o.src_in, o.speed, o.ramp) = (c.kind.clone(), c.src_in, c.speed, c.ramp.clone());
                (o.reverse, o.freeze) = (c.reverse, c.freeze);
                o.params.remove(&Param::Time);
                o.params.extend(c.params.get(&Param::Time).map(|a| (Param::Time, a.clone())));
                o.forget_file();
            }
        }
        self.tracks[t].clips[i] = c;
        let behind = self.tracks.iter().flat_map(|t| &t.clips).filter(|o| o.follow.is_some_and(|f| f.to == family && f.trace.is_none()));
        let behind: Vec<Id> = behind.filter(|o| self.lead(family, o.start as f64).is_some_and(|l| l.id == id)).map(|o| o.id).collect();
        for f in behind {
            if let Some(f) = self.clip_mut(f).and_then(|o| o.follow.as_mut()) {
                f.rest[2] *= k;
                f.wide = [0, 1].map(|i| f.wide[i] / ratio[i].max(1e-4));
            }
        }
        Ok(())
    }

    /// Which part of a picture is seen that does not have the shape of its place: `lean` goes from its left and upper edge, 0, to
    /// the other, 1. The place stays where it is.
    pub fn lean(&mut self, id: Id, lean: [f32; 2]) {
        let Some((t, i)) = self.edit(id) else { return };
        let (size, wide) = (self.natural(&self.tracks[t].clips[i]), self.w as f32 / self.h as f32);
        self.tracks[t].clips[i].reseat(size, size, wide, lean.map(|l| l.clamp(0.0, 1.0)));
    }

    /// The place of a file got another length: the file fills that one now, from where it began.
    pub(super) fn refit_opening(&mut self, id: Id) {
        let Some((t, i)) = self.find(id) else { return };
        let Some(m) = self.media_of(&self.tracks[t].clips[i]).cloned() else { return };
        let (fps, c) = (self.fps, &mut self.tracks[t].clips[i]);
        let Some(mut h) = c.opening else { return };
        if m.still || c.remapped() && !h.again {
            return;
        }
        let from = c.src_in;
        c.play_all(&m, fps, &mut h);
        c.opening = Some(h);
        let speed = c.speed;
        self.slip(id, (from / speed * fps.f64()).round() as i64);
    }

    /// Files into the empty places, one after the other. Returns how many found one.
    pub fn fill_in(&mut self, files: &[Id]) -> usize {
        let open: Vec<Id> = self.openings().into_iter().filter(|c| c.is_open()).map(|c| c.id).collect();
        let mut files = files.iter();
        let mut done = 0;
        for id in open {
            done += files.any(|m| self.fill(id, *m).is_ok()) as usize;
        }
        done
    }

    /// The pictures of two places change places, each keeps the part that is seen as far as it is long enough.
    pub fn swap_openings(&mut self, a: Id, b: Id) -> Result<(), String> {
        // an empty one leaves the other empty, with the number of that one
        let of = |id, other| {
            let (c, o) = (self.clip(id)?, self.clip(other)?);
            Some((if c.is_open() { o.opening?.stand } else { c.media()? }, c.src_in))
        };
        let (Some(x), Some(y)) = (of(a, b), of(b, a)) else { return Ok(()) };
        for (id, (media, from)) in [(a, y), (b, x)] {
            self.fill(id, media)?;
            let speed = self.clip(id).map_or(1.0, |c| c.speed);
            self.slip(id, (from / speed * self.fps.f64()).round() as i64);
        }
        Ok(())
    }

    /// This project as a template: `chosen` clips are places for pictures, texts and songs that can be changed. What the maker
    /// showed there is gone from it, and so is everything that no one can see in the video. The pictures that stand there
    /// instead come back with their number, they have no file yet.
    pub fn as_template(&self, chosen: &BTreeSet<Id>) -> (Project, Vec<Id>) {
        let mut p = self.clone();
        p.open_line(p.main_line());
        p.script.clear();
        p.range = None;
        p.in_all_lines(|p| {
            for c in p.tracks.iter_mut().flat_map(|t| &mut t.clips) {
                (c.opening, c.takes) = (None, vec![]);
            }
        });
        let picture = |c: &Clip| chosen.contains(&c.id) && self.media_of(c).is_some_and(|m| m.video);
        let mut all: Vec<Clip> = vec![];
        for t in p.tracks.iter().filter(|t| t.kind == TrackKind::Video) {
            all.extend(t.clips.iter().filter(|c| picture(c)).cloned());
        }
        all.sort_by_key(|c| c.start);
        let mut stands = vec![];
        for (n, c) in all.iter().enumerate() {
            let m = p.media_of(c).unwrap();
            let k = (640.0 / m.w.max(m.h) as f64).min(1.0);
            let [w, h] = [m.w, m.h].map(|x| ((x as f64 * k) as u32).max(2));
            // stays English
            let stand = Media { id: p.id(), name: format!("Slot {}", n + 1), w, h, video: true, still: true, ..Default::default() };
            let stand = Media { matrix: "bt601".into(), vcodec: "png".into(), ..stand };
            let (group, kind) = (c.group, c.kind.clone());
            let mut apart = false;
            for t in p.tracks.iter_mut().filter(|t| t.kind == TrackKind::Audio) {
                t.clips.retain(|o| {
                    let own = group.is_some() && o.group == group && o.kind == kind;
                    apart |= own && !o.muted;
                    !own
                });
            }
            let c = p.clip_mut(c.id).unwrap();
            c.muted &= !apart;
            (c.kind, c.group, c.kin) = (Kind::Media(stand.id), None, 0);
            c.name.clear();
            c.forget_file();
            c.globe = None;
            c.opening = Some(Opening { stand: stand.id, pace: c.speed, again: false });
            stands.push(stand.id);
            p.media.push(stand);
        }
        for c in p.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| chosen.contains(&c.id) && c.opening.is_none()) {
            c.opening = Some(Opening { pace: c.speed, ..Default::default() });
        }
        let lines = p.main_line();
        while let Some(id) = p.media.iter().find(|m| m.is_line() && m.id != lines && p.uses(m.id) == 0).map(|m| m.id) {
            p.remove_media(id);
        }
        let needed: BTreeSet<Id> = p.needs().iter().map(|m| m.id).collect();
        p.media.retain(|m| m.is_line() || needed.contains(&m.id));
        let traces: BTreeSet<Id> = p.media.iter().flat_map(|m| &m.traces).map(|t| t.id).collect();
        for c in p.tracks.iter_mut().flat_map(|t| &mut t.clips) {
            c.follow = c.follow.filter(|f| f.trace.is_none_or(|t| traces.contains(&t)));
        }
        (p, stands)
    }
}

impl Clip {
    /// what is only true for the file it shows
    fn forget_file(&mut self) {
        (self.sound, self.side, self.gain) = (0, Channel::Both, 0.0);
        self.route.clear();
        self.repairs.clear();
        self.said = Default::default();
        self.aim = None;
        self.sticks_mut().for_each(|s| *s = None);
    }
}
