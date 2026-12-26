//! What "No background" has to know about clips.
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
}
