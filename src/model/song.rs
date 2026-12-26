//! Another song under a video that was cut to one: every cut stays on its beat, so it goes where that beat is in the new song.
use super::*;

/// a sound this long on a track for sound is a bed under the video and not something that happens at a moment
const BED: f64 = 4.0;

/// Beats as a line one can walk along: which moment belongs to beat 2.5, and back. Before the first and after the last one it
/// goes on as usual.
struct Walk {
    at: Vec<f64>,
    gap: f64,
}

impl Walk {
    fn new(at: Vec<f64>) -> Option<Walk> {
        let gap = Beats { at: at.clone(), ..Default::default() }.bpm().map(|b| 60.0 / b)?;
        (gap > 0.0).then_some(Walk { at, gap })
    }
    fn at(&self, beat: f64) -> f64 {
        let last = self.at.len() - 1;
        if beat <= 0.0 {
            return self.at[0] + beat * self.gap;
        }
        if beat >= last as f64 {
            return self.at[last] + (beat - last as f64) * self.gap;
        }
        let i = beat as usize;
        self.at[i] + (beat - i as f64) * (self.at[i + 1] - self.at[i])
    }
    fn beat(&self, at: f64) -> f64 {
        let last = self.at.len() - 1;
        let i = self.at.partition_point(|a| *a <= at);
        match i {
            0 => (at - self.at[0]) / self.gap,
            i if i > last => last as f64 + (at - self.at[last]) / self.gap,
            i => (i - 1) as f64 + (at - self.at[i - 1]) / (self.at[i] - self.at[i - 1]),
        }
    }
}

impl Beats {
    /// numbers of the beats that start a bar, or of every fourth when nobody knows
    pub fn bars(&self) -> Vec<usize> {
        let (step, first) = if self.bar > 0 { (self.bar as usize, self.first as usize) } else { (4, 0) };
        (first..self.at.len()).step_by(step).collect()
    }
}

impl Project {
    /// the songs of a template that may be exchanged
    pub fn songs(&self) -> Vec<&Clip> {
        let tracks = self.tracks.iter().filter(|t| t.kind == TrackKind::Audio);
        let mut all: Vec<&Clip> = tracks.flat_map(|t| &t.clips).filter(|c| c.opening.is_some() && c.media().is_some()).collect();
        all.sort_by_key(|c| c.start);
        all
    }

    /// Play another song in this clip, or the same one from another bar. What lies on a beat of the old one lies on the same beat
    /// of the new one afterwards, and everything between them goes along. False when one of them has no beats: then only the
    /// song is another one.
    pub fn change_song(&mut self, id: Id, media: Id, bar: usize) -> Result<bool, String> {
        let m = self.media(media).ok_or(t!("this file is not in the project"))?.clone();
        if !m.audio {
            return Err(t!("the new file has no sound").into());
        }
        let (t, i) = self.edit(id).ok_or(t!("this clip is locked"))?;
        let (c, fps) = (self.tracks[t].clips[i].clone(), self.fps);
        let old = self.beat_times(&c, 1);
        let mut beats = m.beats.clone();
        let old_bar = old.iter().position(|b| b.1).unwrap_or(0);
        let old = Walk::new(old.iter().map(|b| c.start as f64 + b.0).collect());
        // twice as fast or half as fast is the same to an ear, and a video that is twice as long is another one
        let far = |b: &Beats, old: &Walk| 60.0 / b.bpm().unwrap_or(120.0) * fps.f64() / old.gap;
        let start = beats.bars().get(bar).map_or(0.0, |i| beats.at[*i]);
        if let Some(old) = &old {
            while far(&beats, old) > 1.42 && beats.at.len() < 100_000 && beats.bpm().is_some() {
                beats.double();
            }
            while far(&beats, old) < 0.7 && beats.at.len() > 8 {
                beats.halve();
            }
        }
        let new = Walk::new(beats.at.clone());
        let mut song = Clip { kind: Kind::Media(media), sound: 0, side: Channel::Both, gain: 0.0, speed: 1.0, ramp: None, ..c.clone() };
        (song.reverse, song.freeze) = (false, false);
        song.params.remove(&Param::Time);
        (song.route, song.repairs, song.said) = (vec![], vec![], Default::default());
        let (Some(old), Some(new)) = (old, new) else {
            song.src_in = 0.0;
            song.len = song.len.min((m.dur * fps.f64() + 0.01) as i64).max(1);
            song.fade_out = song.fade_out.min(song.len);
            self.tracks[t].clips[i] = song;
            return Ok(false);
        };
        let lead = old.beat(c.start as f64) - old_bar as f64;
        let mut first = beats.at.partition_point(|a| *a < start - 0.03);
        let bars = beats.bars();
        while new.at(first as f64 + lead) < 0.0
            && let Some(next) = bars.iter().find(|b| **b > first)
        {
            first = *next;
        }
        song.src_in = new.at(first as f64 + lead).max(0.0);
        let zero = new.at(first as f64 + lead);
        let f = |t: i64| {
            if t <= c.start {
                return t;
            }
            let beat = old.beat(t as f64);
            let near = beat.round();
            let beat = if (old.at(near) - t as f64).abs() <= 0.75 { near } else { beat };
            c.start + ((new.at(beat - old_bar as f64 + first as f64) - zero) * fps.f64()).round() as i64
        };
        song.len = (f(c.end()) - c.start).min(((m.dur - song.src_in) * fps.f64() + 0.01) as i64).max(1);
        song.fade_out = song.fade_out.min(song.len);
        song.fade_in = song.fade_in.min(song.len - song.fade_out);
        self.move_moments(&f, id);
        self.tracks[t].clips[i] = song;
        self.tracks.iter_mut().for_each(Track::make_room);
        Ok(true)
    }

    /// Every moment of the timeline goes where `f` says, the clip `but` stays as it is. Pictures get longer or shorter with that,
    /// short sounds only begin at another time.
    fn move_moments(&mut self, f: &dyn Fn(i64) -> i64, but: Id) {
        let fps = self.fps;
        let mut again = vec![];
        for t in 0..self.tracks.len() {
            let sound = self.tracks[t].kind == TrackKind::Audio;
            for i in 0..self.tracks[t].clips.len() {
                let c = &self.tracks[t].clips[i];
                if c.id == but {
                    continue;
                }
                let runs = self.media_of(c).is_some_and(|m| !m.still && !m.loops) && !c.freeze && !c.remapped();
                let next = self.tracks[t].clips.get(i + 1).map(|n| n.start);
                let c = &mut self.tracks[t].clips[i];
                let (start, end, old) = (c.start, c.end(), c.len);
                c.start = f(start);
                if sound && fps.secs(old) < BED {
                    // where two follow each other the first ends earlier when it has to
                    c.len = old.min(next.map_or(old, |n| f(n) - c.start)).max(1);
                    c.fade_out = c.fade_out.min(c.len);
                    continue;
                }
                let (from, len) = (c.start, (f(end) - c.start).max(1));
                let local = |k: i64| f(start + k) - from;
                for a in c.anims_mut() {
                    a.keys.iter_mut().for_each(|k| k.t = local(k.t));
                    a.keys.dedup_by_key(|k| k.t);
                }
                c.marks.iter_mut().for_each(|m| (m.t, m.len) = (local(m.t), local(m.t + m.len) - local(m.t)));
                c.retime(|w| (w.t, w.len) = (local(w.t), (local(w.t + w.len) - local(w.t)).max(1)));
                c.whole_motions().for_each(|m| m.len = (m.len + len - old).max(1));
                c.len = len;
                c.fade_out = c.fade_out.min(len);
                c.fade_in = c.fade_in.min(len - c.fade_out);
                c.timing = c.timing.fit(len);
                if c.opening.is_some() && !c.is_open() && c.media().is_some() {
                    again.push(c.id);
                } else if sound {
                    self.tracks[t].clips[i].len = len.min(self.longest(&self.tracks[t].clips[i]));
                } else if runs {
                    c.speed = (c.speed * old as f64 / len as f64).clamp(SLOWEST, FASTEST);
                }
            }
        }
        again.into_iter().for_each(|id| self.refit_opening(id));
        for a in self.tracks.iter_mut().chain(&mut self.buses).flat_map(|t| t.anims_mut()) {
            a.keys.iter_mut().for_each(|k| k.t = f(k.t));
            a.keys.dedup_by_key(|k| k.t);
        }
        self.markers.iter_mut().for_each(|m| (m.t, m.len) = (f(m.t), f(m.t + m.len) - f(m.t)));
        self.range = self.range.map(|(a, b)| (f(a), f(b))).filter(|(a, b)| a < b);
    }
}
