//! From a clip to the picture of its file that is shown, and back. The mapping of time itself is in pace.rs.
use super::*;

/// a frame counts one millisecond early, as in the renderer: files round their times
pub(super) const EARLY: f64 = 0.001;

impl Media {
    /// The rate its pictures are counted in when it is looked at by itself. Sound counts in frames of the project.
    pub fn own_rate(&self, project: Fps) -> Fps {
        if let Some(l) = &self.line {
            return l.0.fps;
        }
        if self.video && !self.still { Fps::nearest(self.fps) } else { project }
    }
}

impl Project {
    /// which picture of its file frame `k` of a clip shows
    pub fn picture_at(&self, c: &Clip, k: i64) -> Option<i64> {
        let m = self.media_of(c)?;
        if m.still {
            return Some(0);
        }
        let k = k.clamp(0, c.len - 1);
        Some(((c.source_at(k as f64, self.fps) + EARLY) * m.own_rate(self.fps).f64()).floor().max(0.0) as i64)
    }

    /// The clip whose file is asked for at a frame, and the picture of it: a chosen clip there, a chosen clip
    /// elsewhere with its closest frame, or what one sees on top. Without a picture there it is the sound.
    pub fn match_frame(&self, at: i64, chosen: &std::collections::BTreeSet<Id>) -> Option<(Id, i64)> {
        // top to bottom, then the sound
        let video = self.tracks.iter().rev().filter(|t| t.kind == TrackKind::Video);
        let all: Vec<&Track> = video.chain(self.tracks.iter().filter(|t| t.kind == TrackKind::Audio)).collect();
        let here = || all.iter().filter_map(|t| Some((*t, &t.clips[t.at(at)?]))).filter(|(_, c)| self.media_of(c).is_some());
        let mine = |c: &&Clip| chosen.contains(&c.id) && self.media_of(c).is_some();
        let hidden = |t: &Track| if t.kind == TrackKind::Video { t.hide } else { t.mute };
        let c = here().map(|x| x.1).find(mine);
        let c = c.or_else(|| all.iter().flat_map(|t| &t.clips).find(mine));
        let c = c.or_else(|| here().find(|(t, c)| !hidden(t) && !c.off).map(|x| x.1))?;
        Some((c.id, self.picture_at(c, at - c.start)?))
    }

    /// Where a clip shows picture `n` of its file, in frames of the clip: the first of each time it comes up. When it
    /// plays too fast to show every picture, the one on screen when it would be its turn.
    fn frames_with(&self, c: &Clip, n: i64) -> Vec<i64> {
        let Some(m) = self.media_of(c) else { return vec![] };
        let shows = |k: i64| self.picture_at(c, k) == Some(n);
        if m.still || c.freeze {
            return if shows(0) { vec![0] } else { vec![] };
        }
        let mut out: Vec<i64> = vec![];
        if c.remapped() {
            // it can come up often, or stand still on it
            out.extend((0..c.len).filter(|&k| shows(k) && (k == 0 || !shows(k - 1))));
        }
        if out.is_empty() {
            let middle = (n as f64 + 0.5) / m.own_rate(self.fps).f64();
            for (_, t) in c.when(&[middle], self.fps) {
                // backwards a frame shows the end of its time, so it can be the one before
                let near = [t.floor(), t.ceil(), t.floor() - 1.0].map(|t| Some(t as i64).filter(|k| (0..c.len).contains(k)));
                out.extend(near.into_iter().flatten().find(|k| shows(*k)).or(near[0]));
            }
            // a cut can leave less than half of a picture
            if !out.iter().any(|k| shows(*k)) {
                let ends: Vec<i64> = [0, c.len - 1].into_iter().filter(|k| shows(*k)).collect();
                out = if ends.is_empty() { out } else { ends };
            }
            for k in &mut out {
                while *k > 0 && shows(*k) && shows(*k - 1) {
                    *k -= 1;
                }
            }
            out.dedup();
        }
        out
    }

    /// every place on the timeline where picture `n` of a file is used, in order
    pub fn uses_of(&self, media: Id, n: i64) -> Vec<(i64, Id)> {
        let clips = self.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.kind == Kind::Media(media));
        let mut all: Vec<_> = clips.flat_map(|c| self.frames_with(c, n).into_iter().map(|k| (c.start + k, c.id))).collect();
        all.sort();
        all
    }
}
