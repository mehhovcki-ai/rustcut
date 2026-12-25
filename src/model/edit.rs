use super::*;

impl Project {
    /// frames of source left before the first and after the last frame of a clip
    pub(super) fn room(&self, c: &Clip) -> (i64, i64) {
        let Some(m) = self.media_of(c) else { return (FAR, FAR) };
        if m.still || c.freeze {
            return (FAR, FAR);
        }
        let per = c.speed / self.fps.f64();
        let low = (c.src_in / per + 0.01).floor() as i64;
        let high = ((m.dur - c.src_in) / per + 0.01).floor() as i64 - c.len;
        if c.reverse { (high.max(0), low.max(0)) } else { (low.max(0), high.max(0)) }
    }

    pub fn trim_start(&mut self, id: Id, to: i64, ripple: bool) {
        let Some((t, i)) = self.edit(id) else { return };
        let c = &self.tracks[t].clips[i];
        let mut d = (to - c.start).clamp(-self.room(c).0, c.len - 1);
        if !ripple {
            let wall = if i > 0 { self.tracks[t].clips[i - 1].end() } else { 0 };
            d = d.max(wall - c.start);
        }
        let fps = self.fps;
        let clips = &mut self.tracks[t].clips;
        clips[i].shift_head(d, fps);
        if ripple {
            clips[i + 1..].iter_mut().for_each(|c| c.start -= d);
        } else {
            clips[i].start += d;
        }
    }

    pub fn trim_end(&mut self, id: Id, to: i64, ripple: bool) {
        let Some((t, i)) = self.edit(id) else { return };
        let c = &self.tracks[t].clips[i];
        let mut len = (to - c.start).clamp(1, c.len + self.room(c).1);
        if !ripple && let Some(n) = self.tracks[t].clips.get(i + 1) {
            len = len.min(n.start - c.start);
        }
        let fps = self.fps;
        let clips = &mut self.tracks[t].clips;
        let d = len - clips[i].len;
        clips[i].set_tail(len, fps);
        if ripple {
            clips[i + 1..].iter_mut().for_each(|c| c.start += d);
        }
    }

    /// move the cut between a clip and the one touching its end
    pub fn roll(&mut self, id: Id, to: i64) {
        let Some((t, i)) = self.edit(id) else { return };
        let clips = &self.tracks[t].clips;
        let Some(b) = clips.get(i + 1).filter(|b| b.start == clips[i].end()) else { return };
        let a = &clips[i];
        let d = (to - a.end()).clamp((1 - a.len).max(-self.room(b).0), (b.len - 1).min(self.room(a).1));
        let fps = self.fps;
        let clips = &mut self.tracks[t].clips;
        let len = clips[i].len + d;
        clips[i].set_tail(len, fps);
        clips[i + 1].shift_head(d, fps);
        clips[i + 1].start += d;
    }

    /// change which part of the source shows, without moving the clip
    pub fn slip(&mut self, id: Id, frames: i64) {
        let Some((t, i)) = self.edit(id) else { return };
        let c = &self.tracks[t].clips[i];
        let (head, tail) = self.room(c);
        if head == FAR {
            return;
        }
        let (low, high) = if c.reverse { (tail, head) } else { (head, tail) };
        let d = self.fps.secs(frames.clamp(-low, high)) * c.speed;
        let c = &mut self.tracks[t].clips[i];
        c.src_in = (c.src_in + d).max(0.0);
    }

    /// move a clip between two neighbours that give and take the time
    pub fn slide(&mut self, id: Id, d: i64) {
        let Some((t, i)) = self.edit(id) else { return };
        let clips = &self.tracks[t].clips;
        if i == 0 || i + 1 >= clips.len() || clips[i - 1].end() != clips[i].start || clips[i].end() != clips[i + 1].start {
            return;
        }
        let (a, b) = (&clips[i - 1], &clips[i + 1]);
        let d = d.clamp((1 - a.len).max(-self.room(b).0), (b.len - 1).min(self.room(a).1));
        let fps = self.fps;
        let clips = &mut self.tracks[t].clips;
        let len = clips[i - 1].len + d;
        clips[i - 1].set_tail(len, fps);
        clips[i].start += d;
        clips[i + 1].shift_head(d, fps);
        clips[i + 1].start += d;
    }

    /// Cut a clip in two, with everything grouped to it. The right halves become a group of their own.
    pub fn split(&mut self, id: Id, at: i64) -> Option<Id> {
        let new = self.cut(id, at)?;
        if self.clip(id)?.group.is_some() {
            let others = self.with_groups(&[id].into());
            let rest: Vec<Id> = others.into_iter().filter(|x| *x != id && *x != new).filter_map(|x| self.cut(x, at)).collect();
            let group = self.id();
            for x in rest.into_iter().chain([new]) {
                self.clip_mut(x)?.group = Some(group);
            }
        }
        Some(new)
    }

    pub(super) fn cut(&mut self, id: Id, at: i64) -> Option<Id> {
        let (t, i) = self.edit(id)?;
        let c = &self.tracks[t].clips[i];
        if at <= c.start || at >= c.end() {
            return None;
        }
        let fps = self.fps;
        let new = self.id();
        let left = &mut self.tracks[t].clips[i];
        let mut right = left.clone();
        let d = at - left.start;
        right.id = new;
        right.shift_head(d, fps);
        right.start = at;
        right.trans = None;
        right.fade_in = 0;
        right.anim_in = None;
        if right.seed == 0 {
            right.seed = id;
        }
        if let Some(m) = right.anim_loop.as_mut().filter(|m| m.seed == 0) {
            m.seed = id; // or a random loop would jump at the cut
        }
        left.set_tail(d, fps);
        left.fade_out = 0;
        left.anim_out = None;
        self.tracks[t].clips.insert(i + 1, right);
        Some(new)
    }

    pub fn set_speed(&mut self, id: Id, speed: f64) {
        let Some((t, i)) = self.edit(id) else { return };
        let speed = speed.clamp(0.1, 100.0);
        // a clip that was a fraction of a frame long can not have become a whole one, so look at its file too
        let most = self.left(&self.tracks[t].clips[i]).map_or(f64::MAX, |s| (s / speed * self.fps.f64()).ceil());
        let clips = &mut self.tracks[t].clips;
        let len = (clips[i].len as f64 * clips[i].speed / speed).round().min(most) as i64;
        clips[i].stretch(len);
        clips[i].speed = speed;
        let end = clips[i].end();
        let push = clips.get(i + 1).map_or(0, |n| (end - n.start).max(0));
        clips[i + 1..].iter_mut().for_each(|c| c.start += push);
    }

    /// move an edge and play the same part of the source faster or slower, so it still fills the clip
    pub fn stretch(&mut self, id: Id, start: bool, to: i64, ripple: bool) {
        let Some((t, i)) = self.edit(id) else { return };
        let clips = &self.tracks[t].clips;
        let c = &clips[i];
        // text, pictures and frozen frames have no speed, only their keyframes move
        let timed = !c.freeze && self.media_of(c).is_some_and(|m| !m.still);
        // frames of the file that are there, a clip of one very fast frame claims more
        let left = self.left(c).map_or(FAR as f64, |s| s * self.fps.f64());
        let used = (c.len as f64 * c.speed).min(left);
        let (low, high) = if timed { (used / 100.0, used / 0.1) } else { (1.0, FAR as f64) };
        let mut len = if start { c.end() - to } else { to - c.start }.clamp((low.ceil() as i64).max(1), (high as i64).max(1));
        if !ripple {
            let room = if start {
                c.end() - i.checked_sub(1).map_or(0, |p| clips[p].end())
            } else {
                clips.get(i + 1).map_or(FAR, |n| n.start - c.start)
            };
            len = len.min(room);
        }
        let clips = &mut self.tracks[t].clips;
        let c = &mut clips[i];
        let old = c.len;
        if timed {
            c.speed = (used / len as f64).clamp(0.1, 100.0);
        }
        c.stretch(len);
        if ripple {
            clips[i + 1..].iter_mut().for_each(|c| c.start += len - old);
        } else if start {
            c.start += old - len;
        }
    }

    pub fn detach_audio(&mut self, id: Id) {
        let Some((t, i)) = self.edit(id) else { return };
        if self.tracks[t].kind == TrackKind::Video {
            let c = &self.tracks[t].clips[i];
            self.separate(id, &[(c.sound, c.side)]);
        }
    }

    /// Every sound track of the file on a track of its own.
    pub fn separate_sounds(&mut self, id: Id) {
        let n = self.clip(id).and_then(|c| self.media_of(c)).map_or(0, |m| m.sounds.len().min(64));
        if n > 1 {
            self.separate(id, &(0..n as u8).map(|s| (s, Channel::Both)).collect::<Vec<_>>());
        }
    }

    pub fn separate_sides(&mut self, id: Id) {
        if let Some(s) = self.clip(id).map(|c| c.sound) {
            self.separate(id, &[(s, Channel::Left), (s, Channel::Right)]);
        }
    }

    /// Put each of these parts of a clip's sound on a sound track. They stay grouped with the picture.
    fn separate(&mut self, id: Id, parts: &[(u8, Channel)]) {
        let Some((t, i)) = self.edit(id) else { return };
        if !self.media_of(&self.tracks[t].clips[i]).is_some_and(|m| m.audio) {
            return;
        }
        let new = self.id();
        let c = &mut self.tracks[t].clips[i];
        let group = *c.group.get_or_insert(new);
        let mut a = c.clone();
        a.marks.clear();
        a.group = Some(group);
        a.muted = false;
        let mut parts = parts;
        if self.tracks[t].kind == TrackKind::Video {
            self.tracks[t].clips[i].muted = true;
            a.trans = None;
            (a.anim_in, a.anim_out, a.anim_loop) = (None, None, None);
            a.params.retain(|p, _| Param::SOUND.contains(p));
            (a.effects, a.blend) = (vec![], Blend::Normal);
        } else if let [(sound, side), rest @ ..] = parts {
            // the clip itself becomes the first part
            let c = &mut self.tracks[t].clips[i];
            (c.sound, c.side) = (*sound, *side);
            parts = rest;
        }
        for &(sound, side) in parts {
            let id = self.id();
            self.place(TrackKind::Audio, Clip { id, sound, side, ..a.clone() });
        }
    }

    /// hold one frame for `len` frames, pushing the rest of the track right
    pub fn freeze(&mut self, id: Id, at: i64, len: i64) -> Option<Id> {
        let (t, i) = self.edit(id)?;
        let mut c = self.tracks[t].clips[i].clone();
        if !(c.start..c.end()).contains(&at) || !matches!(c.kind, Kind::Media(_)) || c.freeze {
            return None;
        }
        let k = at - c.start;
        c.src_in += self.fps.secs(if c.reverse { c.len - 1 - k } else { k }) * c.speed;
        let still = c.clone();
        for p in c.params.values_mut() {
            *p = Anim { v: p.at(k as f64), ..Default::default() };
        }
        for s in c.effects.iter().flat_map(|e| e.slots()).flat_map(|s| s.parts()).collect::<Vec<_>>() {
            if still.anim_at(s).is_some()
                && let Some(a) = c.anim_mut(s)
            {
                *a = Anim { v: still.get(s, k as f64), ..Default::default() };
            }
        }
        c.done += k;
        c.seed = if c.seed == 0 { c.id } else { c.seed };
        (c.freeze, c.start, c.len, c.trans, c.fade_in, c.fade_out) = (true, at, len, None, 0, 0);
        (c.anim_in, c.anim_out) = (None, None);
        c.marks.clear();
        if let Some(m) = &mut c.anim_loop {
            m.done += k;
            m.seed = if m.seed == 0 { c.id } else { m.seed };
        }
        c.id = self.id();
        let id = c.id;
        self.insert(t, c);
        Some(id)
    }
}
