//! Thickness: a layer in space that is a thing and not a sheet. What is solid of it is its own shape, whatever has one: letters, shapes,
//! emoji, logos, a photo. Like a camera it is an entry in a table of values, so it has sliders, limits and keyframes like any
//! effect. render/renderer/solid.rs draws it.
use crate::model::*;

/// the number of these values, where the effects of the clip count from 1
pub const BODY: Id = 1 << 44;

pub const STUFFS: [&str; 6] = ["Matte", "Plastic", "Metal", "Glass", "Neon", "Chocolate"];

pub static SOLID: EffectKind = EffectKind {
    key: "solid",
    name: "Thickness",
    group: "3D",
    search: "",
    values: &[
        Value::length("thick", "Thickness", 3.0, 0.12),
        Value::length("edge", "Edge", 0.3, 0.012),
        Value::choice("cut", "Edge shape", &["Round", "Straight"]),
        Value::choice("stuff", "Material", &STUFFS),
        Value::share("polish", "Polish", 0.5),
        Value::choice("front", "Front", &["As it is", "Colour"]),
        Value::colour("front_colour", "Front colour", [1.0; 4]),
        Value::choice("side", "Sides", &["As the front", "Colour"]),
        Value::colour("side_colour", "Side colour", [0.5, 0.5, 0.5, 1.0]),
        Value::share("glow", "Glow", 0.0),
    ],
    passes: &[],
    room: Room::No,
    shader: "",
};

/// what gets smaller with the letters
const LENGTHS: [&str; 2] = ["thick", "edge"];
/// letters of this size have the lengths of the table
const LARGE: f32 = 230.0;

impl Clip {
    /// the values of its thickness at frame `t`, None for a flat one
    pub fn body_at(&self, t: f64) -> Option<EffectNow> {
        let e = self.body.as_ref().filter(|e| !e.off && e.kind == SOLID.key && self.space.is_some() && !self.unseen())?;
        let now = e.now(e.kind()?, 1.0, |s| self.get(s, t));
        (now.get("thick") > 0.0).then_some(now)
    }
    pub fn is_solid(&self) -> bool {
        self.space.is_some() && self.body.as_ref().is_some_and(|b| !b.off)
    }
    /// the ready-made look its values are, whatever has keys is no longer one
    pub fn solid_name(&self) -> Option<&'static str> {
        let body = self.body.as_ref()?;
        let same = |p: &&SolidPreset| {
            // a kind without a size, so its lengths are those of the table
            let mut c = Clip::new(0, Kind::Media(0), 0, 1);
            p.put(&mut c);
            let mut all = SOLID.values.iter().flat_map(|v| (0..v.parts()).map(move |i| Slot::Effect(BODY, v, i)));
            let own = |c: &Clip, key: &str| c.effect(BODY).and_then(|e| e.slot(key, 0)).map_or(0.0, |s| c.get(s, 0.0));
            // small letters have the same look, only smaller
            let k = own(self, "thick") / own(&c, "thick");
            let k = if k < 1.0 { k } else { 1.0 };
            let scaled = |s: Slot| if matches!(s, Slot::Effect(_, v, _) if LENGTHS.contains(&v.key)) { k } else { 1.0 };
            all.all(|s| (c.get(s, 0.0) * scaled(s) - self.get(s, 0.0)).abs() < 1e-4)
                && body.values.values().flatten().all(|a| a.keys.is_empty())
        };
        SOLID_PRESETS.iter().find(same).map(|p| p.name)
    }
    /// Thick or flat. Its values stay, so going there and back changes nothing.
    pub fn thicken(&mut self, on: bool) {
        if on && self.can_stand() && !self.unseen() {
            self.stand(true);
            let new = self.body.is_none();
            self.body.get_or_insert_with(|| VisualEffect::new(BODY, &SOLID)).off = false;
            if new {
                self.slim();
            }
        } else if let Some(b) = &mut self.body {
            b.off = true;
        }
    }
    /// An edge as wide as that of a title would eat up the letters of a caption, so small ones are thinner.
    fn slim(&mut self) {
        let (Kind::Text(s), Some(body)) = (&self.kind, &mut self.body) else { return };
        let k = (s.size / LARGE).clamp(0.02, 1.0);
        for v in SOLID.values.iter().filter(|v| k < 1.0 && LENGTHS.contains(&v.key)) {
            body.anim(v, 0).into_iter().for_each(|a| a.v *= k);
        }
    }
    pub(super) fn tidy_body(&mut self) {
        if self.unseen() || !self.can_stand() {
            self.body = None;
        }
        if let Some(b) = &mut self.body {
            (b.id, b.masks) = (BODY, vec![]);
            b.values.values_mut().for_each(|v| v.truncate(16));
        }
    }
}

/// a ready-made look for something thick
pub struct SolidPreset {
    pub name: &'static str,
    pub search: &'static str,
    /// what differs from the defaults
    values: &'static [(&'static str, [f32; 4])],
}

const fn n(v: f32) -> [f32; 4] {
    [v, 0.0, 0.0, 0.0]
}
const ONE: [f32; 4] = n(1.0);
const fn rgb(r: f32, g: f32, b: f32) -> [f32; 4] {
    [r, g, b, 1.0]
}

pub static SOLID_PRESETS: [SolidPreset; 14] = {
    const fn p(name: &'static str, search: &'static str, values: &'static [(&'static str, [f32; 4])]) -> SolidPreset {
        SolidPreset { name, search, values }
    }
    [
        p(
            "Gold",
            "metal shiny award luxury",
            &[("stuff", n(2.0)), ("front", ONE), ("front_colour", rgb(1.0, 0.76, 0.30)), ("edge", n(0.016)), ("polish", n(0.75))],
        ),
        p(
            "Chrome",
            "metal silver steel shiny car",
            &[("stuff", n(2.0)), ("front", ONE), ("front_colour", rgb(0.93, 0.95, 1.0)), ("edge", n(0.02)), ("polish", n(1.0))],
        ),
        p(
            "Copper",
            "metal rose gold bronze",
            &[
                ("stuff", n(2.0)),
                ("front", ONE),
                ("front_colour", rgb(0.96, 0.58, 0.44)),
                ("edge", n(0.012)),
                ("cut", ONE),
                ("polish", n(0.5)),
            ],
        ),
        p(
            "Paper",
            "matte white clean plain simple",
            &[("thick", n(0.2)), ("edge", n(0.0)), ("front", ONE), ("front_colour", rgb(0.97, 0.96, 0.93))],
        ),
        p(
            "Block",
            "comic game retro bold yellow red",
            &[
                ("thick", n(0.26)),
                ("edge", n(0.0)),
                ("front", ONE),
                ("front_colour", rgb(1.0, 0.85, 0.2)),
                ("side", ONE),
                ("side_colour", rgb(0.86, 0.2, 0.16)),
            ],
        ),
        p(
            "Toy",
            "plastic brick kids play blue",
            &[("stuff", ONE), ("front", ONE), ("front_colour", rgb(0.16, 0.5, 0.95)), ("edge", n(0.02)), ("polish", n(0.7))],
        ),
        p(
            "Balloon",
            "round party birthday soft puffy pink",
            &[
                ("stuff", ONE),
                ("front", ONE),
                ("front_colour", rgb(1.0, 0.36, 0.55)),
                ("thick", n(0.16)),
                ("edge", n(0.08)),
                ("polish", n(0.9)),
            ],
        ),
        p(
            "Black gloss",
            "piano dark luxury product",
            &[("stuff", ONE), ("front", ONE), ("front_colour", rgb(0.06, 0.06, 0.07)), ("edge", n(0.014)), ("polish", n(1.0))],
        ),
        p(
            "Glass",
            "clear transparent window see through",
            &[("stuff", n(3.0)), ("front", ONE), ("front_colour", rgb(0.93, 0.98, 1.0)), ("edge", n(0.025)), ("polish", n(1.0))],
        ),
        p(
            "Ice",
            "frozen cold blue winter",
            &[
                ("stuff", n(3.0)),
                ("front", ONE),
                ("front_colour", rgb(0.55, 0.85, 1.0)),
                ("edge", n(0.02)),
                ("cut", ONE),
                ("polish", n(0.6)),
                ("thick", n(0.18)),
            ],
        ),
        p(
            "Neon pink",
            "light glow sign night tube",
            &[
                ("stuff", n(4.0)),
                ("front", ONE),
                ("front_colour", rgb(1.0, 0.18, 0.62)),
                ("thick", n(0.05)),
                ("edge", n(0.025)),
                ("glow", n(0.8)),
            ],
        ),
        p(
            "Neon blue",
            "light glow sign night tube cyan",
            &[
                ("stuff", n(4.0)),
                ("front", ONE),
                ("front_colour", rgb(0.1, 0.72, 1.0)),
                ("thick", n(0.05)),
                ("edge", n(0.025)),
                ("glow", n(0.8)),
            ],
        ),
        p(
            "Chocolate",
            "sweet brown food dessert",
            &[("stuff", n(5.0)), ("front", ONE), ("front_colour", rgb(0.36, 0.19, 0.11)), ("edge", n(0.03)), ("polish", n(0.55))],
        ),
        p("Own colours", "thick photo emoji logo picture phone", &[("stuff", ONE), ("polish", n(0.4))]),
    ]
};

/// how a new title leans and turns, from the one side to the other
const SWING: (f32, f32) = (8.0, 32.0);

impl Clip {
    /// Without the movement a new thick title has, when it still is that one. In a room the camera moves.
    pub(super) fn calm_down(&mut self) {
        let swings = |a: &Anim| a.keys.iter().map(|k| k.v).eq([-SWING.1, SWING.1]);
        if self.is_solid() && self.params.get(&Param::TurnY).is_some_and(swings) && self.get(Param::TurnX, 0.0) == SWING.0 {
            self.params.remove(&Param::TurnX);
            self.params.remove(&Param::TurnY);
        }
    }
}

impl SolidPreset {
    pub fn found(&self, words: &str) -> bool {
        let all = format!("{} {} 3d solid thick title text material", self.name, self.search).to_lowercase();
        words.to_lowercase().split_whitespace().all(|w| all.contains(w))
    }
    pub fn put(&self, c: &mut Clip) {
        c.thicken(true);
        let Some(body) = &mut c.body else { return };
        body.values.clear();
        for (key, v) in self.values {
            let value = SOLID.values.iter().find(|x| x.key == *key).expect("it is in the table");
            for part in 0..value.parts() {
                body.anim(value, part).expect("it has this part").v = v[part as usize];
            }
        }
        c.slim();
    }
    /// a new title that looks like this and turns a little, or nobody would see how thick it is
    pub fn title(&self, p: &Project) -> Clip {
        let mut c = Clip::title(p);
        self.put(&mut c);
        let ease = Ease::Curve(Curve::Sine, Dir::InOut);
        let keys = [(0, -SWING.1), (c.len - 1, SWING.1)].map(|(t, v)| Key { t, v, ease });
        c.anim(Param::TurnX).v = SWING.0;
        let a = c.anim(Param::TurnY);
        (a.v, a.keys) = (-SWING.1, keys.into());
        c.timing = Timing::Stretch;
        c
    }
}

/// A small scene that needs everything there is in space: something thick and something flat on a floor, light, shadows and a camera
/// that is out of focus. For making the shaders before somebody waits for them.
pub fn everything_in_space() -> Project {
    let mut p = Project { magnetic: false, ..Default::default() };
    let id = p.title_at(SOLID_PRESETS[0].title(&p), 0);
    let room = SPACE_PRESETS.iter().find(|s| s.name == "Title in a room").expect("it is in the table");
    let camera = p.put_in_space(room, &[id].into(), 0, 0.1);
    let flat = Clip { id: p.id(), ..Clip::title(&p) };
    p.place_on_top(flat);
    if let Some(c) = camera.and_then(|id| p.clip_mut(id))
        && let Some(blur) = c.effect(STAGE).and_then(|e| e.slot("blur", 0))
    {
        c.anim_mut(blur).into_iter().for_each(|a| a.v = 1.0);
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thickness_has_keys_and_goes_along_with_cuts() {
        let mut p = Project::default();
        let id = p.id();
        p.place_above(Clip { id, ..SOLID_PRESETS[0].title(&p) });
        let c = p.clip_mut(id).unwrap();
        let slot = c.effect(BODY).unwrap().slot("thick", 0).unwrap();
        assert!(c.picture_slots().contains(&slot));
        c.anim_mut(slot).unwrap().keys = [(0, 0.0), (100, 1.0)].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into();
        assert_eq!(c.body_at(50.0).unwrap().get("thick"), 0.5);
        assert!(c.body_at(0.0).is_none(), "nothing thick is flat");
        let new = p.split(id, 60).unwrap();
        for (id, t) in [(id, 30.0), (new, 0.0)] {
            let v = p.clip(id).unwrap().body_at(t).unwrap().get("thick");
            assert!((v - if t == 0.0 { 0.6 } else { 0.3 }).abs() < 0.011, "{v}");
        }
        let c = p.clip_mut(id).unwrap();
        // flat and back again
        let was = c.clone();
        c.thicken(false);
        assert!(c.body_at(30.0).is_none());
        c.thicken(true);
        assert_eq!(*c, was);
        c.stand(false);
        assert!(c.body_at(30.0).is_none(), "on the canvas everything is flat");
    }

    #[test]
    fn every_look_is_inside_of_its_limits() {
        let p = Project::default();
        for s in &SOLID_PRESETS {
            let mut q = p.clone();
            let id = q.id();
            q.place_above(Clip { id, ..s.title(&p) });
            let was = q.clone();
            q.check().unwrap();
            assert_eq!(q, was, "{}", s.name);
            for (key, v) in s.values {
                let x = SOLID.values.iter().find(|x| x.key == *key).unwrap();
                assert!(v[..x.parts() as usize].iter().all(|v| (x.min..=x.max).contains(v)), "{} {key}", s.name);
            }
        }
        assert!(SOLID_PRESETS.iter().filter(|s| s.found("metal")).count() >= 3);
    }

    #[test]
    fn gold_letters_have_no_outline_until_they_are_flat_again() {
        let mut c = SOLID_PRESETS[0].title(&Project::default());
        let own = TextStyle { outline: 7.0, shadow: 9.0, back: Some([1, 2, 3, 255]), ..Default::default() };
        c.kind = Kind::Text(own.clone());
        let around = |c: &Clip| c.style(0.0).map(|s| (s.outline, s.shadow, s.back)).unwrap();
        assert_eq!(around(&c), (0.0, 0.0, None));
        // in the colours of the text an outline and a box are seen, and are thick too
        SOLID_PRESETS.iter().find(|s| s.name == "Own colours").unwrap().put(&mut c);
        assert_eq!(around(&c), (7.0, 0.0, own.back));
        c.stand(false);
        assert_eq!(*c.style(0.0).unwrap(), own);
    }

    #[test]
    fn small_letters_are_thinner_and_have_the_same_look() {
        for s in &SOLID_PRESETS {
            let mut c = s.title(&Project::default());
            let edge = |c: &Clip, key: &str| c.body_at(0.0).unwrap().get(key);
            let large = ["thick", "edge"].map(|k| edge(&c, k));
            if let Kind::Text(t) = &mut c.kind {
                t.size = 46.0;
            }
            s.put(&mut c);
            for (now, was) in ["thick", "edge"].map(|k| edge(&c, k)).into_iter().zip(large) {
                assert!((now - was * 0.2).abs() < 1e-5, "{}: {now} and {was}", s.name);
            }
            assert_eq!(c.solid_name(), Some(s.name));
        }
    }

    #[test]
    fn a_look_changes_nothing_but_what_it_is_made_of() {
        let mut own = SOLID_PRESETS[0].title(&Project::default());
        own.kind = Kind::Text(TextStyle { text: "Mine".into(), font: "Some font".into(), size: 77.0, outline: 3.0, ..Default::default() });
        own.anim(Param::X).v = 0.2;
        own.add_motion(When::In, Motion::new(MotionKind::Handheld, Fps { num: 30, den: 1 }));
        for s in &SOLID_PRESETS {
            let mut c = own.clone();
            s.put(&mut c);
            assert_eq!(c.solid_name(), Some(s.name));
            c.body = own.body.clone();
            assert_eq!(c, own, "{}", s.name);
            c.stand(false);
            c.stand(true);
            assert_eq!(Clip { space: own.space, ..c }, own, "to the canvas and back");
        }
    }

    #[test]
    fn in_a_room_only_the_camera_moves() {
        let room = SPACE_PRESETS.iter().find(|w| w.name == "Title in a room").unwrap();
        let mut p = Project::default();
        let id = p.title_at(SOLID_PRESETS[0].title(&p), 0);
        let mut own = p.clone();
        own.clip_mut(id).unwrap().anim(Param::TurnY).keys[1].v = 40.0;
        for (p, calm) in [(&mut p, true), (&mut own, false)] {
            p.put_in_space(room, &[id].into(), 0, 0.1).unwrap();
            assert_eq!(p.clip(id).unwrap().params.contains_key(&Param::TurnY), !calm, "what somebody made stays");
        }
    }

    #[test]
    fn a_strange_file_gets_no_body_where_none_can_be() {
        let mut c = Clip::stage(&STAGES[0], 90);
        c.body = Some(VisualEffect::new(7, &SOLID));
        c.tidy_body();
        assert!(c.body.is_none(), "a camera");
        let mut c = Clip::title(&Project::default());
        c.body = Some(VisualEffect::new(7, EffectKind::find("blur").unwrap()));
        c.tidy_body();
        assert!(c.body_at(0.0).is_none(), "a blur is no body, nor is what a newer version may know");
        c.body = Some(VisualEffect::new(7, &SOLID));
        c.tidy_body();
        assert_eq!(c.body.unwrap().id, BODY);
    }
}
