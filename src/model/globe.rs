//! 360° video: a picture of everything around the camera, twice as wide as it is high. A clip shows the part of it that one looks at, as
//! any other camera would have filmed it, or a small planet. In a timeline that is 360° itself it stays whole. Like a camera it is
//! an entry in a table of values, so direction and lens have sliders, limits and keyframes like any effect.
use crate::model::*;

/// the number of these values, where the effects of the clip count from 1
pub const GLOBE: Id = 1 << 45;

/// what `view` is when all of it is seen
pub const WHOLE: f32 = 3.0;

pub static VIEW: EffectKind = EffectKind {
    key: "globe",
    name: "360°",
    group: "360°",
    search: "",
    values: &[
        Value::choice("view", "Shows", &["As a camera", "A small planet", "A tunnel", "All around"]),
        Value::angle("turn", "Direction", 0.0),
        Value { min: -90.0, max: 90.0, ..Value::angle("tilt", "Up, down", 0.0) },
        Value::angle("roll", "Level", 0.0),
        Value::number("angle", "Lens", 15.0, 150.0, 90.0).unit("°"),
        Value { min: 0.1, ..Value::share("size", "Size", 1.0).upto(5.0) },
    ],
    passes: &[],
    room: Room::No,
    shader: "",
};

impl Media {
    /// Twice as wide as high and large enough: nothing says that it is a 360° video, but it may well be one.
    pub fn may_be_globe(&self) -> bool {
        self.video && !self.is_line() && self.w == 2 * self.h && self.w >= 1920
    }
}

impl Clip {
    /// what is seen of a 360° picture at frame `t`, None when it is an ordinary one
    pub fn globe_at(&self, t: f64) -> Option<EffectNow> {
        let e = self.globe.as_ref().filter(|e| !e.off && e.kind == VIEW.key && matches!(self.kind, Kind::Media(_)))?;
        Some(e.now(e.kind()?, 1.0, |s| self.get(s, t)))
    }
    pub fn is_globe(&self) -> bool {
        matches!(self.kind, Kind::Media(_)) && self.globe.as_ref().is_some_and(|e| !e.off)
    }
    /// Look around in it or show the file as it is. Its values stay.
    pub fn look_around(&mut self, on: bool) {
        if on && matches!(self.kind, Kind::Media(_)) {
            self.globe.get_or_insert_with(|| VisualEffect::new(GLOBE, &VIEW)).off = false;
        } else if let Some(e) = &mut self.globe {
            e.off = true;
        }
    }
    fn view(&mut self, v: f32) {
        if let Some(a) = self.globe.as_mut().and_then(|g| g.anim(&VIEW.values[0], 0)) {
            (a.v, a.keys) = (v, vec![]);
        }
    }
    pub(super) fn tidy_globe(&mut self) {
        if !matches!(self.kind, Kind::Media(_)) {
            self.globe = None;
        }
        if let Some(e) = &mut self.globe {
            (e.id, e.masks) = (GLOBE, vec![]);
            e.values.values_mut().for_each(|v| v.truncate(16));
        }
    }
    /// The narrowest lens it ever has in degrees, for how sharp its picture has to be. A small planet shows all of it at once.
    pub fn narrowest(&self) -> f32 {
        let Some(g) = self.globe.as_ref() else { return 360.0 };
        let lowest = |key: &str, default: f32| {
            let all = g.values.get(key).and_then(|v| v.first());
            all.map_or(default, |a| if a.keys.is_empty() { a.v } else { a.keys.iter().map(|k| k.v).fold(f32::MAX, f32::min) })
        };
        let driven = self.drives.iter().any(|d| matches!(&d.what, Address::Effect(id, ..) if *id == GLOBE));
        if driven { 15.0 } else { lowest("angle", 90.0).clamp(15.0, 150.0) }
    }
}

impl Project {
    /// The open timeline becomes a 360° one of 2:1, or an ordinary one again. Its 360° clips show all of theirs then.
    pub fn go_around(&mut self, on: bool, size: (u32, u32)) {
        self.globe = on;
        (self.w, self.h) = size;
        let globes = self.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| c.is_globe());
        for c in globes {
            let now = c.globe_at(0.0).map_or(0.0, |g| g.get("view"));
            // a small planet is made on purpose, it stays one
            if on && now == 0.0 {
                c.view(WHOLE);
            } else if !on && now == WHOLE {
                c.view(0.0);
            }
        }
    }
    /// Is a clip looked around in, or a timeline 360° itself? That a file says so is no loss, it says so again.
    pub(super) fn around(&self) -> bool {
        let lines = self.media.iter().any(|m| m.line.as_ref().is_some_and(|l| l.0.globe));
        self.globe || lines || self.all_tracks().any(|t| t.clips.iter().any(|c| c.globe.is_some()))
    }
    /// a new clip of a file: everything around is seen where the timeline is like that, else what is in front
    pub(super) fn globe_of(&self, media: Id) -> Option<VisualEffect> {
        self.media(media).filter(|m| m.globe && m.video)?;
        let mut c = Clip::new(0, Kind::Media(media), 0, 1);
        c.look_around(true);
        if self.globe {
            c.view(WHOLE);
        }
        c.globe
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(globe: bool) -> (Project, Id) {
        let mut p = Project::default();
        let id = p.id();
        p.media.push(Media { id, w: 3840, h: 1920, video: true, dur: 5.0, globe, ..Default::default() });
        (p, id)
    }

    #[test]
    fn a_file_that_says_so_is_looked_around_in() {
        let (mut p, m) = with(true);
        let c = p.clip_from(m, 0).unwrap().1;
        assert_eq!(c.globe_at(0.0).unwrap().get("view"), 0.0);
        let id = c.id;
        p.tracks[0].clips.push(c);
        p.go_around(true, (3840, 1920));
        assert_eq!(p.clip(id).unwrap().globe_at(0.0).unwrap().get("view"), WHOLE);
        assert_eq!(p.clip_from(m, 0).unwrap().1.globe_at(0.0).unwrap().get("view"), WHOLE);
        p.go_around(false, (1920, 1080));
        assert_eq!(p.clip(id).unwrap().globe_at(0.0).unwrap().get("view"), 0.0);
        // one that only has the shape gets a hint, and a photo of 100 x 50 not even that
        let (mut p, m) = with(false);
        assert!(p.clip_from(m, 0).unwrap().1.globe.is_none() && p.media[0].may_be_globe());
        assert!(!Media { w: 100, h: 50, ..p.media[0].clone() }.may_be_globe());
        assert!(!Media { h: 2160, ..p.media[0].clone() }.may_be_globe());
    }

    #[test]
    fn a_file_with_it_needs_a_newer_rustcut() {
        let d = crate::media::tests::dir("globe_file");
        let f = d.join("p.rustcut");
        let version = |p: &Project| {
            p.save(&f).unwrap();
            serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&f).unwrap()).unwrap()["version"].as_u64().unwrap()
        };
        let (mut p, m) = with(true);
        assert_eq!(version(&p), 1, "the file alone changes nothing");
        let mut around = p.clone();
        around.go_around(true, (3840, 1920));
        assert_eq!(version(&around), VERSION as u64);
        let c = p.clip_from(m, 0).unwrap().1;
        p.tracks[0].clips.push(c);
        assert_eq!(version(&p), VERSION as u64);
        let back = Project::load(&f).unwrap();
        assert_eq!(back.tracks, p.tracks);
        crate::media::tests::clear(&d);
    }

    #[test]
    fn it_has_keys_that_go_along_with_a_cut_and_a_file() {
        let (mut p, m) = with(true);
        let c = p.clip_from(m, 0).unwrap().1;
        let id = c.id;
        p.tracks[0].clips.push(c);
        let slot = p.clip(id).unwrap().effect(GLOBE).unwrap().slot("turn", 0).unwrap();
        let line = [(0, 0.0), (100, 200.0)].map(|(t, v)| Key { t, v, ease: Ease::Linear });
        p.clip_mut(id).unwrap().anim_mut(slot).unwrap().keys = line.into();
        let new = p.split(id, 60).unwrap();
        assert!((p.clip(new).unwrap().globe_at(0.0).unwrap().get("turn") - 120.0).abs() < 0.01);
        p.go_around(true, (3840, 1920));
        let was = p.clone();
        p.check().unwrap();
        assert_eq!(p, was);
        let back: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back, p);
        // other timelines have a shape of their own
        assert!(p.globe);
        let line = p.new_line();
        p.open_line(line);
        assert_eq!(p.globe, was.globe, "a new one is like the one before");
        p.go_around(false, (1920, 1080));
        p.open_line(p.main_line());
        assert!(p.globe && (p.w, p.h) == (3840, 1920));
    }
}
