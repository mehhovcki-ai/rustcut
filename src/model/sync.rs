use crate::model::*;
use std::collections::BTreeSet;

/// Where a recording belongs next to another one, found by its sound.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Aligned {
    pub clip: Id,
    /// its second 0 is this second of the other file
    pub offset: f64,
    /// parts per million its clock is off
    pub drift: f64,
}

/// what else happens to recordings that are put next to each other
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Together {
    /// only the first separate sound recording is heard, not the cameras
    pub mute: bool,
    pub group: bool,
    /// play the ones with another clock a tiny bit faster or slower
    pub clock: bool,
}

impl Project {
    /// Put recordings of the same moment next to `base`, to the sample and not only to the frame. `base` stays.
    pub fn align(&mut self, base: Id, found: &[Aligned], how: Together) {
        // keyframes of the time can not be carried over to another file
        let Some(a) = self.clip(base).filter(|c| !c.remapped()).cloned() else { return };
        // what lies on a locked track does not come, so it can not be the one that is heard either
        let found: Vec<&Aligned> = found.iter().filter(|f| self.edit(f.clip).is_some()).collect();
        if found.is_empty() {
            return;
        }
        let fps = self.fps.f64();
        for f in &found {
            let Some(old) = self.clip(f.clip).cloned() else { continue };
            // its detached sound or picture goes along
            for id in self.with_groups(&[f.clip].into()) {
                let Some((t, i)) = self.edit(id) else { continue };
                let c = &self.tracks[t].clips[i];
                if c.kind != old.kind || c.reverse || c.freeze || c.remapped() || id == base {
                    continue;
                }
                let mut c = self.tracks[t].clips.remove(i);
                let last = c.part(self.fps).1;
                let rate = 1.0 + f.drift * 1e-6;
                // without the correction it is right in the middle and off by the same at both ends
                let mid = (c.src_in + last) / 2.0;
                let (rate, offset) = if how.clock { (rate, f.offset) } else { (1.0, f.offset + mid / rate - mid) };
                c.speed = a.speed * rate;
                // both play every moment at the same time, so a curve is the same one in the seconds of this file
                c.ramp = a.ramp.clone();
                c.ramp.iter_mut().flat_map(|r| &mut r.points).for_each(|p| p.at = (p.at - offset) * rate);
                // which second of it is heard at a frame of the timeline
                let at = |frame: i64| rate * (a.moment((frame - a.start) as f64, self.fps) - offset);
                let mut start = a.start + a.frame_at(c.src_in / rate + offset, self.fps).unwrap_or(0.0).round() as i64;
                start = start.max(0);
                while at(start) < 0.0 {
                    start += 1;
                }
                (c.start, c.src_in) = (start, at(start));
                c.len = ((c.run_to(last) * fps + 0.01).floor() as i64).max(1);
                let kind = self.tracks[t].kind;
                let main = self.magnetic && self.of_kind(TrackKind::Video).first() == Some(&t);
                if !main && self.tracks[t].free(c.start, c.end()) {
                    self.tracks[t].clips.push(c);
                    self.tracks[t].sort();
                } else if kind == TrackKind::Video {
                    self.place_above(c);
                } else {
                    self.place(kind, c);
                }
            }
        }
        let all: Vec<Id> = found.iter().map(|f| f.clip).chain([base]).collect();
        if how.mute {
            let alone = |id: &&Id| self.clip(**id).and_then(|c| self.media_of(c)).is_some_and(|m| !m.video);
            let heard = *all.iter().find(alone).unwrap_or(&base);
            // a detached sound belongs to its camera
            let file = |p: &Project, id: Id| p.clip(id).map(|c| c.kind.clone());
            let keep = file(self, heard);
            for id in self.with_groups(&all.iter().copied().collect()) {
                if file(self, id) != keep
                    && let Some((t, i)) = self.edit(id)
                {
                    self.tracks[t].clips[i].muted = true;
                }
            }
        }
        if how.group {
            let group = self.id();
            let ids: BTreeSet<Id> = self.with_groups(&all.into_iter().collect());
            let free: Vec<_> = ids.into_iter().filter_map(|id| self.edit(id)).collect();
            free.into_iter().for_each(|(t, i)| self.tracks[t].clips[i].group = Some(group));
        }
    }
}
