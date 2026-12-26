use super::*;

impl Project {
    /// frames of source left before the first and after the last frame of a clip
    pub(super) fn room(&self, c: &Clip) -> (i64, i64) {
        let Some(m) = self.media_of(c) else { return (FAR, FAR) };
        if m.still || c.freeze || c.remapped() {
            return (FAR, FAR);
        }
        let frames = |secs: f64| (secs * self.fps.f64() + 0.01).floor() as i64;
        let (low, high) = (frames(-c.run_to(0.0)), if m.loops { FAR } else { frames(c.run_to(m.dur)) - c.len });
        if c.reverse { (high.max(0), low.max(0)) } else { (low.max(0), high.max(0)) }
    }

    /// how many frames the rest of its file lasts, not a whole number
    fn lasts(&self, c: &Clip) -> f64 {
        let end = self.media_of(c).filter(|m| !m.still && !m.loops && !c.freeze && !c.remapped()).map(|m| c.run_to(m.dur));
        end.map_or(FAR as f64, |s| s * self.fps.f64())
    }
    pub(super) fn longest(&self, c: &Clip) -> i64 {
        self.lasts(c).ceil().max(1.0) as i64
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
        let Some(dur) = self.media_of(c).filter(|m| !m.still && !c.freeze).map(|m| m.dur) else { return };
        let (from, to) = c.part(self.fps);
        let speed = if c.bent() { 1.0 } else { c.speed };
        let room = |secs: f64| ((secs / speed * self.fps.f64() + 0.01).floor() as i64).max(0);
        let d = self.fps.secs(frames.clamp(-room(from), room(dur - to))) * speed;
        let c = &mut self.tracks[t].clips[i];
        let was = c.clone();
        c.move_source(d);
        c.settle_source();
        c.keep_marks(&was, self.fps);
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
        let d = at - left.start;
        // a cut changes nothing one can see, only trims move keys
        let timing = std::mem::take(&mut left.timing).cut(d, left.len);
        let loops = left.anim_loop.clone();
        let mut right = left.clone();
        right.id = new;
        right.kin = left.family();
        right.shift_head(d, fps);
        right.start = at;
        right.trans = None;
        right.fade_in = 0;
        right.anim_in.clear();
        if right.seed == 0 {
            right.seed = id;
        }
        // or a random loop would jump at the cut
        right.anim_loop.iter_mut().filter(|m| m.seed == 0).for_each(|m| m.seed = id);
        left.set_tail(d, fps);
        left.fade_out = 0;
        left.anim_out.clear();
        (left.timing, right.timing) = (timing[0], timing[1]);
        // one that goes over the whole clip goes on over the cut, only a trim fits it anew
        for (i, m) in loops.iter().enumerate().filter(|m| m.1.kind.whole()) {
            left.anim_loop[i] = m.clone();
            right.anim_loop[i] = Motion { done: m.done + d, seed: right.anim_loop[i].seed, ..m.clone() };
        }
        self.tracks[t].clips.insert(i + 1, right);
        Some(new)
    }

    pub fn set_speed(&mut self, id: Id, speed: f64) {
        let Some((t, i)) = self.edit(id) else { return };
        let c = &mut self.tracks[t].clips[i];
        let (low, high) = c.ramp.as_ref().map_or((1.0, 1.0), |r| r.around());
        let speed = speed.clamp(SLOWEST / low, (FASTEST / high).max(SLOWEST / low));
        let len = (c.len as f64 * c.speed / speed).round() as i64;
        c.speed = speed;
        // a clip that was a fraction of a frame long can not have become a whole one, so look at its file too
        let len = len.min(self.longest(&self.tracks[t].clips[i]));
        self.resize(t, i, len);
    }

    /// new length with everything on the clip in proportion, what follows makes room
    fn resize(&mut self, t: usize, i: usize, len: i64) {
        let clips = &mut self.tracks[t].clips;
        clips[i].stretch(len);
        let end = clips[i].end();
        let push = clips.get(i + 1).map_or(0, |n| (end - n.start).max(0));
        clips[i + 1..].iter_mut().for_each(|c| c.start += push);
    }

    /// Give a clip another speed curve, or normal speed with None. It goes on showing the same part of its source
    /// and gets as long as that takes, unless the curve says it should keep its length.
    pub fn set_ramp(&mut self, id: Id, ramp: Option<Ramp>) {
        let Some((t, i)) = self.edit(id) else { return };
        let fps = self.fps;
        let Some(dur) = self.media_of(&self.tracks[t].clips[i]).filter(|m| !m.still).map(|m| m.dur) else { return };
        let c = &mut self.tracks[t].clips[i];
        let was = c.clone();
        let (from, to) = c.part(fps);
        let (from, to) = (from.clamp(0.0, dur), to.clamp(0.0, dur));
        c.params.remove(&Param::Time);
        (c.src_in, c.speed, c.ramp) = (from, 1.0, ramp);
        c.ramp.iter_mut().for_each(|r| r.tidy());
        if !c.ramp.as_ref().is_some_and(|r| r.keep) {
            let len = (c.run_to(to) * fps.f64()).round() as i64;
            self.resize(t, i, len);
        }
        self.tracks[t].clips[i].keep_marks(&was, fps);
    }

    /// a curve to bend, which plays as the clip does now
    pub fn start_ramp(&mut self, id: Id) {
        let fps = self.fps;
        let Some(c) = self.clip(id).filter(|c| c.ramp.is_none() && !c.freeze) else { return };
        // out of keyframes nothing is left but where they begin and end
        let v = if c.remapped() { 1.0 } else { c.speed.clamp(SLOWEST, FASTEST) };
        let ramp = Ramp::new(&vec![(0.0, v, Ease::InOut), (1.0, v, Ease::InOut)], c.part(fps), false);
        self.set_ramp(id, Some(ramp));
    }

    /// Play a clip by keyframes of the source moment, starting with what it does now.
    pub fn remap(&mut self, id: Id) {
        let Some((t, i)) = self.edit(id) else { return };
        let fps = self.fps;
        let c = &self.tracks[t].clips[i];
        if c.remapped() || !self.media_of(c).is_some_and(|m| !m.still) {
            return;
        }
        let c = &mut self.tracks[t].clips[i];
        let keys = c.time_keys(fps);
        c.params.insert(Param::Time, keys);
        (c.freeze, c.reverse, c.ramp, c.speed) = (false, false, None, 1.0);
    }

    /// move an edge and play the same part of the source faster or slower, so it still fills the clip
    pub fn stretch(&mut self, id: Id, start: bool, to: i64, ripple: bool) {
        let Some((t, i)) = self.edit(id) else { return };
        let clips = &self.tracks[t].clips;
        let c = &clips[i];
        // text, pictures and frozen frames have no speed, only their keyframes move
        let timed = !c.freeze && !c.remapped() && self.media_of(c).is_some_and(|m| !m.still);
        let (slow, fast) = c.ramp.as_ref().map_or((1.0, 1.0), |r| r.around());
        // frames of the file that are there, a clip of one very fast frame claims more
        let all = (c.len as f64).min(self.lasts(c)) * c.speed;
        let (low, high) = if timed { (all * fast / FASTEST, all * slow / SLOWEST) } else { (1.0, FAR as f64) };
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
            c.speed = (all / len as f64).clamp(SLOWEST, FASTEST);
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
        (a.follow, a.kin, a.opening) = (None, 0, None);
        a.drives.retain(|d| matches!(&d.what, Address::Clip(p) if Param::SOUND.contains(p)));
        a.muted = false;
        let mut parts = parts;
        if self.tracks[t].kind == TrackKind::Video {
            self.tracks[t].clips[i].muted = true;
            a.trans = None;
            (a.anim_in, a.anim_out, a.anim_loop) = (vec![], vec![], vec![]);
            a.params.retain(|p, _| Param::SOUND.contains(p) || *p == Param::Time);
            (a.effects, a.masks, a.matte, a.blend) = (vec![], vec![], None, Blend::Normal);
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
        c.src_in = c.source_at(k as f64, self.fps).max(0.0);
        c.params.remove(&Param::Time);
        c.ramp = None;
        let still = c.clone();
        for p in c.params.values_mut() {
            *p = Anim { v: p.at(k as f64), ..Default::default() };
        }
        for s in c.picture_slots().into_iter().flat_map(|s| s.parts()) {
            if still.anim_at(s).is_some()
                && let Some(a) = c.anim_mut(s)
            {
                *a = Anim { v: still.get(s, k as f64), ..Default::default() };
            }
        }
        c.done += k;
        c.seed = if c.seed == 0 { c.id } else { c.seed };
        (c.freeze, c.start, c.len, c.trans, c.fade_in, c.fade_out) = (true, at, len, None, 0, 0);
        (c.anim_in, c.anim_out) = (vec![], vec![]);
        c.marks.clear();
        for m in &mut c.anim_loop {
            m.done += k;
            m.seed = if m.seed == 0 { c.id } else { m.seed };
        }
        c.kin = c.family();
        c.id = self.id();
        let id = c.id;
        self.insert(t, c);
        Some(id)
    }
}
