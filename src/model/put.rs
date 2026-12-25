use super::*;

/// ways to add a marked part of a file to the timeline
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Put {
    /// later clips make room
    Insert,
    /// what is there gets covered
    Overwrite,
    /// behind the last clip
    End,
}

/// what to use of a file that has both
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Take {
    Both,
    Picture,
    Sound,
}

impl Project {
    /// A clip that shows `from..to` seconds of a file, and the kind of track it belongs on.
    pub fn clip_of_part(&mut self, media: Id, from: f64, to: f64, take: Take, start: i64) -> Option<(TrackKind, Clip)> {
        let m = self.media(media)?;
        let (dur, still, audio) = (m.dur, m.still, m.audio);
        let kind = if m.video && (take != Take::Sound || !audio) { TrackKind::Video } else { TrackKind::Audio };
        let (_, mut c) = self.clip_from(media, start)?;
        let fps = self.fps.f64();
        if still {
            c.len = (((to - from) * fps).round() as i64).clamp(1, FAR - 1);
        } else {
            c.src_in = from.min(dur - 1.0 / fps).max(0.0);
            let most = ((dur - c.src_in) * fps + 0.01).floor() as i64;
            c.len = (((to.min(dur) - c.src_in) * fps).round() as i64).clamp(1, most.max(1));
        }
        c.muted = audio && kind == TrackKind::Video && take == Take::Picture;
        Some((kind, c))
    }

    /// Put a marked part on the timeline. Three points are enough: with a range on the timeline the part
    /// fills it from its in point, or backwards from its out point when only that is set. Without a range
    /// it starts at `head`. Returns the new clip.
    pub fn put(&mut self, media: Id, marks: (Option<f64>, Option<f64>), take: Take, how: Put, head: i64) -> Option<Id> {
        let m = self.media(media)?;
        let (still, end) = (m.still, if m.still { 5.0 } else { m.dur });
        let range = self.range.filter(|r| how != Put::End && 0 <= r.0 && r.0 < r.1 && r.1 < FAR);
        let (mut from, mut to) = (marks.0.unwrap_or(0.0), marks.1.unwrap_or(end));
        let backwards = !still && marks.0.is_none() && marks.1.is_some();
        if let Some((a, b)) = range {
            let len = self.fps.secs(b - a);
            if backwards {
                from = (to.min(end) - len).max(0.0);
            } else {
                to = from + len;
            }
        }
        let (kind, mut c) = self.clip_of_part(media, from, to, take, range.map_or(head, |r| r.0))?;
        if let Some((_, b)) = range.filter(|_| backwards) {
            c.start = b - c.len;
        }
        let t = self.of_kind(kind).into_iter().find(|&t| !self.tracks[t].lock).unwrap_or_else(|| self.add_track(kind));
        if how == Put::End {
            c.start = self.tracks[t].clips.last().map_or(0, |c| c.end());
        }
        let id = c.id;
        if how == Put::Overwrite {
            self.overwrite(t, c);
        } else {
            // cut first, so what sits on the second half has a clip to follow
            if let Some(i) = self.tracks[t].at(c.start) {
                self.split(self.tracks[t].clips[i].id, c.start);
            }
            let before = self.clone();
            self.insert(t, c);
            self.pack_main();
            self.follow_main(&before);
        }
        self.pack_main();
        if range.is_some() {
            self.range = None; // it is filled, the next part goes behind it
        }
        Some(id)
    }
}
