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
        // A locked half of a detached recording pins its whole group. It may still be a
        // reference, but alignment, muting and regrouping must leave it untouched.
        let locked = self.tracks.iter().filter(|t| t.lock).flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
        let fixed = self.with_groups(&locked);
        let mut all = vec![];
        let fps = self.fps.f64();
        for f in found {
            if fixed.contains(&f.clip) || f.clip == base {
                continue;
            }
            let Some(old) = self.clip(f.clip).filter(|c| !c.freeze && !c.reverse && !c.remapped()).cloned() else { continue };
            all.push(f.clip);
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
        if all.is_empty() {
            return;
        }
        if !fixed.contains(&base) {
            all.push(base);
        }
        if how.mute {
            let alone = |id: &&Id| self.clip(**id).and_then(|c| self.media_of(c)).is_some_and(|m| !m.video);
            let heard = *all.iter().find(alone).unwrap_or(&base);
            // a detached sound belongs to its camera
            let file = |p: &Project, id: Id| p.clip(id).map(|c| c.kind.clone());
            let keep = file(self, heard);
            for id in self.with_groups(&all.iter().copied().collect()) {
                if file(self, id) != keep
                    && let Some(c) = self.clip_mut(id)
                {
                    c.muted = true;
                }
            }
        }
        if how.group && all.len() > 1 {
            let group = self.id();
            let ids: BTreeSet<Id> = self.with_groups(&all.into_iter().collect());
            ids.into_iter().for_each(|id| self.clip_mut(id).unwrap().group = Some(group));
        }
    }
}

#[test]
fn align_keeps_locked_recordings_and_their_groups_intact() {
    let mut p = Project { magnetic: false, ..Default::default() };
    let other = p.add_track(TrackKind::Video);
    let mut add = |t: usize, start: i64, video: bool| {
        let media = p.id();
        p.media.push(Media { id: media, video, audio: true, dur: 4.0, fps: 30.0, w: 640, h: 360, ..Default::default() });
        let clip = p.id();
        p.tracks[t].clips.push(Clip::new(clip, Kind::Media(media), start, 120));
        clip
    };
    let base = add(0, 0, true);
    let recorder = add(1, 300, false);
    let camera = add(other, 300, true);
    p.detach_audio(camera);
    let detached = p.tracks.len() - 1;
    assert_ne!(detached, other);
    p.tracks[detached].lock = true;
    let how = Together { mute: true, group: true, clock: true };
    let at = |clip| Aligned { clip, offset: 1.0, drift: 0.0 };

    // An unmovable match must not cause the camera sound to disappear or consume a group id.
    p.tracks[1].lock = true;
    let before = p.clone();
    p.align(base, &[at(recorder), at(camera)], how);
    assert_eq!(p, before);

    // Independent recordings still move and group normally.
    p.tracks[1].lock = false;
    let before = p.clone();
    p.align(base, &[at(recorder), at(camera)], how);
    assert_eq!(p.tracks[detached], before.tracks[detached]);
    assert_eq!(p.clip(camera), before.clip(camera));
    assert_eq!(p.clip(recorder).unwrap().start, 30);
    assert!(p.clip(base).unwrap().muted && p.clip(base).unwrap().group.is_some());
    assert_eq!(p.clip(recorder).unwrap().group, p.clip(base).unwrap().group);

    // A locked reference can still supply timing without being muted or regrouped.
    let mut p = before;
    p.tracks[0].lock = true;
    let reference = p.tracks[0].clone();
    p.align(base, &[at(recorder)], how);
    assert_eq!(p.tracks[0], reference);
    assert_eq!(p.clip(recorder).unwrap().start, 30);
    assert_eq!(p.clip(recorder).unwrap().group, None);
}
