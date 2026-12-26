//! Everything that moves a clip, taken off it to be used on others. It is kept in a small project of its own with a
//! single clip in it: limits, other frame rates and files of older versions are then no news.
use crate::model::*;

/// numbers that are somewhere else on every clip: they move as far, or grow by as much, from where they are
const FROM_HERE: [Param; 9] =
    [Param::X, Param::Y, Param::Z, Param::Rotation, Param::TurnX, Param::TurnY, Param::Scale, Param::Width, Param::Height];

fn travels(p: Param) -> bool {
    Param::PICTURE.contains(&p) || Param::SPACE.contains(&p)
}

/// of use on any clip in any project: not a link to another clip
fn moves_along(d: &Drive) -> bool {
    let all = |h: &Hear| *h == Hear::Mix;
    matches!(&d.what, Address::Clip(p) if travels(*p))
        && match &d.by {
            // markers are somewhere else in every project
            Source::Value(..) | Source::Marks { .. } => false,
            Source::Sound { hear, .. } | Source::Beat { hear, .. } => all(hear),
            Source::Formula(_) => true,
        }
}

fn keyed(a: &Anim) -> bool {
    !a.keys.is_empty()
}

impl Clip {
    /// has something `moves` would take
    pub fn animated(&self) -> bool {
        When::ALL.iter().any(|w| !self.moves(*w).is_empty())
            || self.drives.iter().any(moves_along)
            || self.params.iter().any(|(p, a)| travels(*p) && keyed(a))
            || self.effects.iter().chain(&self.body).any(|e| e.values.values().flatten().any(keyed))
    }

    /// a frame between the way in and the way out
    pub(super) fn calm(&self) -> f64 {
        let Timing::Ends { intro, outro } = self.ends() else { return 0.0 };
        (intro + self.len - outro) as f64 / 2.0
    }

    /// Take over the animations and keys of `from`. What belongs to its start and end comes to the ones of this clip.
    fn take_moves(&mut self, from: &Clip) {
        let mut from = from.clone();
        let (calm, timing) = (from.calm(), from.timing);
        let rest = FROM_HERE.map(|p| from.get(p, calm));
        if timing == Timing::Picture {
            from.timing = from.ends();
        }
        let old = std::mem::replace(&mut from.len, self.len);
        from.fit_keys(old);
        self.timing = if timing == Timing::Picture { timing } else { from.timing };

        self.orient |= from.orient;
        if from.space.is_some() {
            self.stand(true);
        }
        if from.body.is_some() {
            self.body = from.body.take();
        }
        for d in from.drives.iter().filter(|d| moves_along(d)) {
            self.drives.retain(|x| x.what != d.what);
            self.drives.push(d.clone());
        }
        let calm = self.calm();
        let here = FROM_HERE.map(|p| self.get(p, calm));
        for (p, a) in from.params.iter().filter(|(p, a)| travels(**p) && keyed(a)) {
            let mut a = a.clone();
            if let Some(i) = FROM_HERE.iter().position(|x| x == p) {
                let (rest, here) = (rest[i], here[i]);
                a.keys.iter_mut().for_each(|k| k.v = if p.grows() { k.v / rest.max(1e-3) * here } else { k.v - rest + here });
            }
            self.params.insert(*p, a);
        }
        // letters only move in text
        let text = matches!(self.kind, Kind::Text(_));
        for w in When::ALL.into_iter().filter(|w| !from.moves(*w).is_empty()) {
            self.moves_mut(w).clear();
            from.moves(w).iter().filter(|m| text || !m.kind.info().letters).for_each(|m| self.add_motion(w, m.clone()));
        }
        for e in from.effects {
            let id = self.effects.iter().map(|e| e.id).max().unwrap_or(0) + 1;
            self.effects.push(VisualEffect { id, ..e });
        }
    }
}

impl Project {
    /// The animation of a clip by itself. None when it has none.
    pub fn moves_of(&self, id: Id) -> Option<Project> {
        let c = self.clip(id).filter(|c| c.animated())?;
        let mut new =
            Clip { timing: c.timing, orient: c.orient, space: c.space, ..Clip::new(1, Kind::Text(TextStyle::default()), 0, c.len) };
        (new.anim_in, new.anim_out, new.anim_loop) = (c.anim_in.clone(), c.anim_out.clone(), c.anim_loop.clone());
        // tracks and clips are others where it goes, markers can have the same name
        new.hears_mut().for_each(|h| *h = Hear::Mix);
        // a place without keys tells how far the keys next to it go, so it comes along too
        new.params = c.params.iter().filter(|(p, _)| travels(**p)).map(|(p, a)| (*p, a.clone())).collect();
        new.drives = c.drives.iter().filter(|d| moves_along(d)).cloned().collect();
        new.body = c.body.clone().filter(|e| e.values.values().flatten().any(keyed));
        new.effects = c.effects.iter().filter(|e| e.values.values().flatten().any(keyed)).cloned().collect();
        let mut p = Project { w: self.w, h: self.h, fps: self.fps, next_id: 2, ..Default::default() };
        p.tracks[0].clips.push(new);
        Some(p)
    }

    /// the clip that carries a saved animation
    pub fn moving_clip(&self) -> Option<&Clip> {
        self.tracks.iter().flat_map(|t| &t.clips).find(|c| c.animated())
    }

    /// Give clip `id` the animation out of `from`.
    pub fn put_moves(&mut self, id: Id, from: &Project) {
        let mut from = from.clone();
        if from.fps != self.fps {
            from.set_fps(self.fps);
        }
        if let (Some(c), Some(from)) = (self.clip_mut(id), from.moving_clip()) {
            c.take_moves(from);
        }
    }
}
