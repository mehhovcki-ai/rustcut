//! Layers that stand in space, and the camera and lights around them. Like a material, a camera or a light is an entry in a
//! table of values, so it has sliders, limits and keyframes like any effect. render/space.rs has the geometry.
//!
//! x goes to the right, y down and z away from the viewer. x and y are parts of the canvas as ever, z is counted in canvas
//! heights. Turning goes around the upright axis last, so what stands on the floor stays on it.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// the number of the values of a camera or a light, where the effects of its clip count from 1
pub const STAGE: Id = 1 << 43;

/// What a clip has once it is in space. Its place there are `Param::SPACE`, next to the values every clip has.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Standing {
    pub throws: bool,
    pub takes: Takes,
    /// how much of a light is mirrored, 0 to 1
    pub shine: f32,
    /// for a camera: the family of the clip that is sharp, 0 for whatever it looks at
    pub focus: Id,
}

/// what lights do to a layer
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Takes {
    #[default]
    Light,
    /// it looks the same in any light
    Nothing,
    /// only the shadows on it are seen, so something can stand on filmed ground
    Shadows,
}

impl Default for Standing {
    fn default() -> Standing {
        Standing { throws: true, takes: Takes::Light, shine: 0.0, focus: 0 }
    }
}

const fn kind(key: &'static str, name: &'static str, values: &'static [Value]) -> EffectKind {
    EffectKind { key, name, group: "3D", search: "", values, passes: &[], room: Room::No, shader: "" }
}

const COLOUR: Value = Value::colour("colour", "Colour", [1.0; 4]);
const STRENGTH: Value = Value::share("strength", "Brightness", 1.0).upto(4.0);
const DARK: Value = Value::share("dark", "Shadows", 0.7);
const FILL: Value = Value::share("fill", "Elsewhere", 0.35);
const fn soft(default: f32) -> Value {
    Value::share("soft", "Softness", default)
}

/// the camera first, then the lights
pub static STAGES: [EffectKind; 4] = [
    kind(
        "camera",
        "Camera",
        &[
            Value::number("lens", "Lens", 8.0, 500.0, 50.0).unit(" mm"),
            Value::share("distance", "Distance", 1.0).upto(20.0),
            Value::share("blur", "Blur", 0.0),
            Value { min: -20.0, ..Value::share("focus", "Focus further", 0.0).upto(20.0) },
        ],
    ),
    kind("light_point", "Lamp", &[COLOUR, STRENGTH, Value::share("reach", "Reach", 1.5).upto(20.0), soft(0.25), DARK, FILL]),
    kind("light_sun", "Sun", &[COLOUR, STRENGTH, soft(0.08), DARK, FILL]),
    kind("light_soft", "Soft light", &[COLOUR, STRENGTH, soft(1.0), DARK, FILL]),
];

impl Clip {
    pub fn stage(kind: &'static EffectKind, len: i64) -> Clip {
        let e = VisualEffect::new(STAGE, kind);
        let what = if kind.key == "camera" { Kind::Camera(e) } else { Kind::Light(e) };
        let mut c = Clip { space: Some(Standing::default()), ..Clip::new(0, what, 0, len) };
        if c.light().is_some() {
            // from the upper left, in front of what it shines on
            (c.anim(Param::X).v, c.anim(Param::Y).v, c.anim(Param::Z).v) = (-0.3, -0.7, -0.9);
        }
        c
    }
    pub fn camera(&self) -> Option<&VisualEffect> {
        if let Kind::Camera(e) = &self.kind { Some(e) } else { None }
    }
    pub fn light(&self) -> Option<&VisualEffect> {
        if let Kind::Light(e) = &self.kind { Some(e) } else { None }
    }
    /// a value of its camera or light at frame `t`
    pub fn stage_at(&self, key: &str, part: u8, t: f64) -> f32 {
        let slot = self.effect(STAGE).and_then(|e| e.slot(key, part));
        slot.map_or(0.0, |s| self.get(s, t))
    }
    /// Nobody sees the clip itself, only what it does to others.
    pub fn unseen(&self) -> bool {
        matches!(self.kind, Kind::Controller | Kind::Camera(_) | Kind::Light(_))
    }
    /// Can it stand in space? An adjustment layer has no place, it works on all that is below.
    pub fn can_stand(&self) -> bool {
        self.kind != Kind::Adjust
    }
    /// Into space or back to the canvas. Its numbers stay, so going there and back changes nothing.
    pub fn stand(&mut self, on: bool) {
        let must = self.camera().is_some() || self.light().is_some();
        if must || on && self.can_stand() {
            self.space.get_or_insert_default();
        } else {
            self.space = None;
        }
    }
    pub(super) fn tidy_space(&mut self) {
        if let Kind::Camera(e) | Kind::Light(e) = &mut self.kind {
            e.id = STAGE;
            e.values.values_mut().for_each(|v| v.truncate(16));
        }
        self.stand(self.space.is_some());
        if let Some(s) = &mut self.space {
            s.shine = if s.shine.is_finite() { s.shine.clamp(0.0, 1.0) } else { 0.0 };
        }
    }
}

impl Project {
    fn stages(&self, frame: i64) -> impl DoubleEndedIterator<Item = &Clip> {
        let on = self.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hide);
        on.filter_map(move |t| t.at(frame).map(|i| &t.clips[i])).filter(|c| !c.off)
    }
    /// The camera that films a frame, the topmost one when there are several. None: straight on, as without 3D.
    pub fn camera_at(&self, frame: i64) -> Option<&Clip> {
        self.stages(frame).rfind(|c| c.camera().is_some())
    }
    pub fn lights_at(&self, frame: i64) -> impl Iterator<Item = &Clip> {
        self.stages(frame).filter(|c| c.light().is_some_and(|l| l.kind().is_some()))
    }
    /// is anything in here that a rustcut without 3D would lose
    pub(super) fn spacious(&self) -> bool {
        let deep = |c: &Clip| c.space.is_some() || c.body.is_some() || Param::SPACE.iter().any(|p| c.params.contains_key(p));
        self.all_tracks().any(|t| t.clips.iter().any(deep))
    }
}

/// what a camera move changes, from the start of its clip to the end
enum Way {
    Clip(Param, f32, f32),
    Stage(&'static str, f32, f32),
}

enum Thing {
    Camera(&'static [Way], Ease, Option<MotionKind>),
    Light(&'static str),
    Floor,
    /// a floor, a light and a camera that goes past, for a title
    Room,
    /// all pictures at once, one behind the other, and the camera flies past them
    Photos,
    /// the clip itself turns round and round
    Turning,
}

/// something ready-made in space, as it is offered
pub struct SpacePreset {
    pub name: &'static str,
    pub hint: &'static str,
    pub search: &'static str,
    thing: Thing,
}

const SOFT: Ease = Ease::Curve(Curve::Sine, Dir::InOut);
const PAST: [Way; 3] = [Way::Clip(Param::X, -0.07, 0.07), Way::Clip(Param::TurnY, 27.0, -27.0), Way::Clip(Param::TurnX, 14.0, 14.0)];

/// up to where it ends when there is nothing further back
const THROUGH: [Way; 1] = [Way::Clip(Param::Z, -1.2, 3.2)];

pub static SPACE_PRESETS: [SpacePreset; 15] = {
    use Way::Clip as C;
    use Way::Stage as S;
    const fn camera(name: &'static str, hint: &'static str, search: &'static str, ways: &'static [Way]) -> SpacePreset {
        SpacePreset { name, hint, search, thing: Thing::Camera(ways, SOFT, None) }
    }
    const fn light(name: &'static str, hint: &'static str, kind: &'static str) -> SpacePreset {
        SpacePreset { name, hint, search: "light lamp brightness shadow studio", thing: Thing::Light(kind) }
    }
    [
        SpacePreset {
            name: "Title in a room",
            hint: "It stands on a floor with its shadow in front of it, and the camera goes past",
            search: "text room floor shadow stage logo intro",
            thing: Thing::Room,
        },
        SpacePreset {
            name: "Photos in space",
            hint: "The selected pictures stand one behind the other, and the camera flies past them",
            search: "pictures slideshow gallery fly depth",
            thing: Thing::Photos,
        },
        SpacePreset {
            name: "Turning",
            hint: "It turns around itself, for a phone, a logo or a cover",
            search: "rotate spin phone product logo",
            thing: Thing::Turning,
        },
        camera("Go past", "From one side to the other, always looking at it", "camera truck slide parallax", &PAST),
        camera(
            "Around",
            "In an arc around the middle",
            "camera orbit arc circle",
            &[C(Param::TurnY, -38.0, 38.0), C(Param::TurnX, 10.0, 10.0)],
        ),
        camera("Closer", "Slowly towards it", "camera dolly push in", &[S("distance", 1.5, 0.9), C(Param::TurnX, 6.0, 0.0)]),
        SpacePreset {
            name: "Fly through",
            hint: "Straight on past everything, up to the last one. A single title is flown through",
            search: "camera tunnel forward",
            thing: Thing::Camera(&THROUGH, Ease::Linear, None),
        },
        camera("From above", "Comes down from above", "camera crane rise jib", &[C(Param::TurnX, 48.0, 8.0), S("distance", 1.3, 1.0)]),
        camera(
            "Dolly zoom",
            "The background grows while the middle stays, as in Vertigo",
            "camera lens film effect",
            &[S("lens", 20.0, 90.0), S("distance", 0.4, 1.8)],
        ),
        SpacePreset {
            name: "Handheld",
            hint: "As if somebody held the camera",
            search: "camera shake hand",
            thing: Thing::Camera(&[], SOFT, Some(MotionKind::Handheld)),
        },
        camera("Camera", "Stands still. Drag in the player to move it", "camera lens focus blur", &[]),
        light("Lamp", "Bright close by and darker further away", "light_point"),
        light("Sun", "From one side, equally bright everywhere", "light_sun"),
        light("Soft light", "A large light with soft shadows", "light_soft"),
        SpacePreset {
            name: "Floor",
            hint: "To stand on, with light so that shadows fall on it",
            search: "ground plane shadow stage",
            thing: Thing::Floor,
        },
    ]
};

impl SpacePreset {
    pub fn found(&self, words: &str) -> bool {
        let all = format!("{} {} 3d space", self.name, self.search).to_lowercase();
        words.to_lowercase().split_whitespace().all(|w| all.contains(w))
    }
    pub fn is_camera(&self) -> bool {
        matches!(self.thing, Thing::Camera(..))
    }
    /// it is about something that moves or stands there, and without that nobody would see what it does
    pub fn wants_a_thing(&self) -> bool {
        match &self.thing {
            Thing::Room | Thing::Floor | Thing::Turning => true,
            Thing::Camera(ways, _, held) => !ways.is_empty() || held.is_some(),
            _ => false,
        }
    }
    /// Let this camera move like that, from the start of its clip to the end.
    pub fn film(&self, c: &mut Clip) {
        let Thing::Camera(ways, ease, held) = &self.thing else { return };
        let slot = |c: &Clip, key| c.effect(STAGE).and_then(|e| e.slot(key, 0));
        let own = [Param::X, Param::Y, Param::Rotation].into_iter().chain(Param::SPACE).map(Slot::Clip);
        let own: Vec<Slot> = own.chain(["lens", "distance"].into_iter().filter_map(|k| slot(c, k))).collect();
        own.into_iter().for_each(|s| c.reset(s));
        c.anim_loop.clear();
        for w in *ways {
            let (s, a, b) = match w {
                Way::Clip(p, a, b) => (Some(Slot::Clip(*p)), a, b),
                Way::Stage(key, a, b) => (slot(c, key), a, b),
            };
            let len = c.len;
            let Some(anim) = s.and_then(|s| c.anim_mut(s)) else { continue };
            anim.v = *a;
            if a != b {
                anim.keys = vec![Key { t: 0, v: *a, ease: *ease }, Key { t: (len - 1).max(1), v: *b, ease: *ease }];
            }
        }
        // a longer clip is a slower move
        c.timing = Timing::Stretch;
        held.iter().for_each(|m| c.add_motion(When::Loop, Motion::new(*m, Fps { num: 30, den: 1 })));
    }
}

const FLOOR: &str = "Floor";

impl Clip {
    /// what a card brings when there is nothing it could be for
    pub fn title(p: &Project) -> Clip {
        // on an upright canvas there is less room beside each other
        let size = (p.w as f32 / p.h as f32 * 150.0).min(230.0);
        let style = TextStyle { text: "Your title".into(), size, ..Default::default() };
        let mut c = Clip::new(0, Kind::Text(style), 0, (p.fps.f64() * 5.0).round() as i64);
        c.stand(true);
        c
    }
    pub fn is_floor(&self) -> bool {
        self.space.is_some() && self.name == FLOOR
    }
    /// a floor at `low`, 0 is the middle of the canvas and 0.5 its lower edge
    fn floor(low: f32, wide: f32, shadows: bool, fps: Fps) -> Clip {
        let mut c = MATERIAL_PRESETS.iter().find(|m| m.kind == "mat_solid").expect("it is in the table").clip(fps, 0);
        let colour = c.picture_slots()[0].parts();
        for (s, v) in colour.into_iter().zip([0.36, 0.38, 0.43, 1.0]) {
            c.anim_mut(s).expect("a colour has four parts").v = v;
        }
        c.name = FLOOR.into();
        c.space = Some(Standing { throws: false, takes: if shadows { Takes::Shadows } else { Takes::Light }, ..Default::default() });
        (c.anim(Param::TurnX).v, c.anim(Param::Y).v, c.anim(Param::Scale).v) = (90.0, low, 5.0);
        // it ends in the dark and not with an edge
        c.add_mask(0, Form::Ellipse, [wide, 1.0]);
        for (key, v) in [("width", 0.6 * wide), ("height", 0.6), ("feather", 0.4)] {
            if let Some(a) = c.masks[0].slot(0, key, 0).and_then(|s| c.anim_mut(s)) {
                a.v = v;
            }
        }
        c
    }
}

impl Project {
    /// The clips a card is for. A title is something with a shape of its own: a video that fills the canvas stays behind it,
    /// also when that is what was chosen.
    pub fn space_for(&self, what: &SpacePreset, chosen: &BTreeSet<Id>, head: i64) -> BTreeSet<Id> {
        let mut ids = self.for_space(chosen, head);
        if matches!(what.thing, Thing::Room | Thing::Floor) {
            ids.retain(|id| self.shaped(*id));
        }
        ids
    }
    /// it has a form of its own and does not fill the canvas
    pub fn shaped(&self, id: Id) -> bool {
        let of = |c: &Clip| {
            let small = c.get(Param::Scale, 0.0) < 0.9 || !c.masks.is_empty();
            small || matches!(c.kind, Kind::Text(_) | Kind::Shape(_)) || self.media_of(c).is_some_and(|m| m.alpha)
        };
        self.clip(id).is_some_and(of)
    }
    /// From when to when something new is there that would like to be `len` long: up to the end of what is seen, or a title in the last
    /// seconds would make the video longer and those would be black. With less than a second left it begins earlier.
    fn span_at(&self, head: i64, len: i64) -> (i64, i64) {
        let tracks = self.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hide);
        let end = tracks.flat_map(|t| &t.clips).filter(|c| !c.off && !c.unseen()).map(|c| c.end()).max().unwrap_or(0);
        if head >= end {
            return (head, head + len);
        }
        let to = (head + len).min(end);
        (head.min(to - (self.fps.f64().round() as i64).min(len)).max(0), to)
    }
    /// Put a title that a card brings over what is there at the playhead.
    pub fn title_at(&mut self, c: Clip, head: i64) -> Id {
        let (id, was) = (self.id(), c.len);
        let (start, end) = self.span_at(head, was);
        let mut c = Clip { id, start, len: end - start, ..c };
        c.fit_keys(was);
        self.place_above(c);
        id
    }
    /// the floor that is there together with a clip
    pub fn floor_of(&self, c: &Clip) -> Option<&Clip> {
        self.tracks.iter().flat_map(|t| &t.clips).find(|f| f.is_floor() && f.start < c.end() && c.start < f.end())
    }

    /// The clips something in space is for: the chosen ones, else those at the playhead that stand there already, else what lies over
    /// the main track, else that one.
    pub fn for_space(&self, chosen: &BTreeSet<Id>, head: i64) -> BTreeSet<Id> {
        let tracks = || self.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.lock && !t.hide);
        let fits = |c: &&Clip| c.can_stand() && !c.unseen();
        let picked: BTreeSet<Id> = tracks().flat_map(|t| &t.clips).filter(fits).filter(|c| chosen.contains(&c.id)).map(|c| c.id).collect();
        if !picked.is_empty() {
            return picked;
        }
        let here: Vec<(bool, &Clip)> =
            tracks().filter_map(|t| t.at(head).map(|i| (t.under, &t.clips[i]))).filter(|c| fits(&c.1) && !c.1.is_floor()).collect();
        let main = self.of_kind(TrackKind::Video).first().copied();
        let on_main = |c: &Clip| self.find(c.id).map(|f| f.0) == main;
        let of =
            |which: &dyn Fn(bool, &Clip) -> bool| -> BTreeSet<Id> { here.iter().filter(|c| which(c.0, c.1)).map(|c| c.1.id).collect() };
        [of(&|_, c| c.space.is_some()), of(&|under, c| !under && !on_main(c)), of(&|_, c| on_main(c))]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or_default()
    }

    /// Put something ready-made into space, for the clips `ids`, and let them stand there. `low` is where the lowest of them ends, for a
    /// floor: 0 is the middle of the canvas, 0.5 its lower edge. Returns what one wants to change next.
    pub fn put_in_space(&mut self, what: &SpacePreset, ids: &BTreeSet<Id>, head: i64, low: f32) -> Option<Id> {
        let all: Vec<&Clip> = ids.iter().filter_map(|id| self.clip(*id)).collect();
        let five = (self.fps.f64() * 5.0).round() as i64;
        let new = self.span_at(head, five);
        let from = all.iter().map(|c| c.start).min().unwrap_or(new.0);
        let to = all.iter().map(|c| c.end()).max().unwrap_or(new.1);
        let wide = self.w as f32 / self.h as f32;
        let span = (from, to);
        for id in ids {
            self.clip_mut(*id).into_iter().for_each(|c| c.stand(true));
        }
        // something flat behind them would hide a floor, or be hidden by it
        let filmed = (0..self.tracks.len()).any(|t| {
            let t = &self.tracks[t];
            t.kind == TrackKind::Video && t.at(head).is_some_and(|i| t.clips[i].space.is_none() && !t.clips[i].unseen())
        });
        let find = |name: &str| SPACE_PRESETS.iter().find(|p| p.name == name).expect("it is in the table");
        match &what.thing {
            Thing::Camera(ways, ..) => {
                // over a long video nobody would see it move, so it makes its way where one looks
                let long = !ways.is_empty() && to - from > 4 * five;
                let at = if (from..to).contains(&head) { head } else { from };
                let id = self.film(what, if long { (at, (at + five).min(to)) } else { span }, head);
                let last = ids.iter().filter_map(|id| self.clip(*id)).map(|c| c.get(Param::Z, 0.0)).fold(0.0, f32::max);
                // through a single title, but behind a single video everything would be black
                let on = last > 0.3 || !ids.iter().all(|id| self.shaped(*id));
                if on && ways.iter().any(|w| matches!(w, Way::Clip(Param::Z, ..))) {
                    self.clip_mut(id)?.anim(Param::Z).keys.last_mut()?.v = last;
                }
                Some(id)
            }
            Thing::Light(kind) => Some(self.stage(kind, span)),
            Thing::Floor | Thing::Room => {
                let there = self.floor_of(&Clip::new(0, Kind::Controller, from, to - from)).map(|c| c.id);
                let floor = match there.filter(|_| matches!(what.thing, Thing::Room)) {
                    Some(id) => id,
                    None => self.over(Clip::floor(low, wide, filmed, self.fps), span),
                };
                // without light it would only be grey, and on filmed ground not be seen at all
                if self.lights_at(head).next().is_none() {
                    // one from behind for the shadow, and a soft one for the side one looks at
                    for (kind, at, values) in [
                        ("light_sun", [0.35, -0.75, 1.0], [("strength", 1.6), ("dark", 0.9), ("fill", 0.15)]),
                        ("light_soft", [-0.3, -0.5, -1.2], [("strength", 1.25), ("dark", 0.0), ("fill", 0.15)]),
                    ] {
                        let id = self.stage(kind, span);
                        let c = self.clip_mut(id)?;
                        [Param::X, Param::Y, Param::Z].into_iter().zip(at).for_each(|(p, v)| c.anim(p).v = v);
                        for (key, v) in values {
                            let s = c.effect(STAGE).and_then(|e| e.slot(key, 0))?;
                            c.anim_mut(s)?.v = v;
                        }
                    }
                }
                if matches!(what.thing, Thing::Room) {
                    ids.iter().for_each(|id| self.clip_mut(*id).into_iter().for_each(|c| c.calm_down()));
                    return Some(self.film(find("Go past"), span, head));
                }
                if self.camera_at(head).is_none() {
                    // straight on one looks along a floor and not at it
                    let id = self.film(find("Camera"), span, head);
                    self.clip_mut(id)?.anim(Param::TurnX).v = 14.0;
                }
                Some(floor)
            }
            Thing::Turning => {
                let round = (self.fps.f64() * 5.0).round() as i64;
                for id in ids {
                    let Some(c) = self.clip_mut(*id) else { continue };
                    let a = c.anim(Param::TurnY);
                    (a.v, a.after) = (0.0, After::Loop);
                    a.keys = [(0, 0.0), (round, 360.0)].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into();
                }
                ids.first().copied()
            }
            Thing::Photos => {
                let mut order: Vec<(i64, usize, Id)> =
                    ids.iter().filter_map(|id| Some((self.clip(*id)?.start, self.find(*id)?.0, *id))).collect();
                order.sort();
                let len = (order.len() as i64 * five / 3).max(five);
                let mut clips: Vec<Clip> = order.iter().filter_map(|o| self.clip(o.2).cloned()).collect();
                // they are seen together from now on, so each needs a track of its own
                self.delete(ids, false);
                self.pack_main();
                let last = clips.len().saturating_sub(1);
                let first = clips.first().map(|c| c.start)?;
                for (i, c) in clips.iter_mut().enumerate() {
                    // a short piece of a long file shows more of it, or it would be gone before the camera is there
                    let long = self.longest(c).min(len).max(1);
                    let side = if i % 2 == 0 { -1.0 } else { 1.0 };
                    let end = i == last;
                    (c.start, c.trans) = (first, None);
                    c.set_tail(long, self.fps);
                    c.stand(true);
                    c.anim(Param::X).v = if end { 0.0 } else { [-0.34, 0.36, -0.1, 0.18][i % 4] };
                    c.anim(Param::Y).v = if end { 0.0 } else { [-0.1, 0.12, 0.22, -0.2][i % 4] };
                    c.anim(Param::Z).v = i as f32 * 1.1;
                    c.anim(Param::TurnY).v = if end { 0.0 } else { side * 14.0 };
                    c.anim(Param::Scale).v = if end { 0.8 } else { 0.5 };
                    self.place_on_top(c.clone());
                }
                let id = self.film(find("Camera"), (first, first + len), first);
                let far = last as f32 * 1.1;
                let c = self.clip_mut(id)?;
                // what is about to go past gets soft
                let blur = c.effect(STAGE).and_then(|e| e.slot("blur", 0))?;
                c.anim_mut(blur)?.v = 0.4;
                c.anim(Param::Z).keys = [(0, -1.2), (len - 1, far)].map(|(t, v)| Key { t, v, ease: SOFT }).into();
                Some(id)
            }
        }
    }

    /// The camera at the playhead moves like that, there is a new one when there is none.
    fn film(&mut self, what: &SpacePreset, span: (i64, i64), head: i64) -> Id {
        let id = match self.camera_at(head).map(|c| c.id) {
            Some(id) => id,
            None => self.stage("camera", span),
        };
        self.clip_mut(id).into_iter().for_each(|c| what.film(c));
        id
    }
    fn stage(&mut self, kind: &str, span: (i64, i64)) -> Id {
        self.over(Clip::stage(EffectKind::find(kind).expect("it is in the table"), 1), span)
    }
    fn over(&mut self, c: Clip, (from, to): (i64, i64)) -> Id {
        let id = self.id();
        self.place_on_top(Clip { id, start: from, len: (to - from).max(1), ..c });
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fuzz::sound;

    fn photos() -> Project {
        let mut p = Project::default();
        for i in 0..4 {
            let id = p.id();
            p.media.push(Media { id, w: 640, h: 360, video: true, still: true, dur: 5.0, ..Default::default() });
            let clip = p.id();
            let trans = (i > 0).then(|| Trans::dissolve(10));
            p.tracks[0].clips.push(Clip { trans, ..Clip::new(clip, Kind::Media(id), i * 60, 60) });
        }
        let id = p.id();
        p.place_above(Clip::new(id, Kind::Text(TextStyle::default()), 30, 90));
        p
    }

    #[test]
    fn everything_ready_made_leaves_a_sound_project() {
        for what in &SPACE_PRESETS {
            for magnetic in [true, false] {
                let mut p = Project { magnetic, ..photos() };
                let ids: BTreeSet<Id> = p.tracks[0].clips[..3].iter().map(|c| c.id).collect();
                assert_eq!(p.for_space(&ids, 0), ids);
                let before = p.clone();
                let id = p.put_in_space(what, &ids, 10, 0.2).unwrap_or_else(|| panic!("{} did nothing", what.name));
                assert!(p != before && p.clip(id).is_some(), "{}", what.name);
                sound(&p).unwrap_or_else(|e| panic!("{}: {e}", what.name));
                assert!(ids.iter().all(|id| p.clip(*id).unwrap().space.is_some()), "{}: they stand", what.name);
                // nothing in it is beyond the limits of a file
                let mut q = p.clone();
                q.check().unwrap();
                assert_eq!(q, p, "{}", what.name);
                for c in p.tracks.iter().flat_map(|t| &t.clips) {
                    for (v, a) in &c.params {
                        let i = v.info();
                        assert!(a.keys.iter().map(|k| k.v).chain([a.v]).all(|x| (i.min..=i.max).contains(&x)), "{} {v:?}", what.name);
                    }
                }
            }
        }
    }

    #[test]
    fn a_title_brings_itself_and_leaves_the_video_alone() {
        let mut p = photos();
        let by = |name: &str| SPACE_PRESETS.iter().find(|w| w.name == name).unwrap();
        let (room, video) = (by("Title in a room"), p.tracks[0].clips[0].id);
        let text = p.tracks[2].clips[0].id;
        // over a video, chosen or not, there is nothing that could be a title. Where there is a text it is that
        assert!(p.space_for(room, &BTreeSet::new(), 10).is_empty());
        assert!(p.space_for(room, &[video].into(), 40).is_empty());
        assert_eq!(p.space_for(room, &BTreeSet::new(), 40), [text].into());
        assert_eq!(p.space_for(room, &[video, text].into(), 0), [text].into());
        assert_eq!(p.space_for(by("Around"), &[video].into(), 40), [video].into());
        let id = p.id();
        let was = p.tracks[0].clone();
        p.place_above(Clip { id, start: 0, ..Clip::title(&p) });
        p.put_in_space(room, &[id].into(), 0, 0.1).unwrap();
        assert_eq!(p.tracks[0], was);
        let floor = p.floor_of(p.clip(id).unwrap()).unwrap();
        assert_eq!(floor.space.unwrap().takes, Takes::Shadows, "it falls on the video");
        assert_eq!((floor.start, floor.len), (0, 150));
        // whatever comes next is for the title and not for its floor
        assert_eq!(p.space_for(by("Turning"), &BTreeSet::new(), 0), [id].into());
        // on an upright canvas it is not wider than that
        let tall = Project { w: 1080, h: 1920, ..Default::default() };
        let Kind::Text(s) = Clip::title(&tall).kind else { unreachable!() };
        assert!((80.0..90.0).contains(&s.size));
    }

    #[test]
    fn what_a_card_brings_ends_with_the_video() {
        let by = |name: &str| SPACE_PRESETS.iter().find(|w| w.name == name).unwrap();
        // four photos of two seconds, 240 frames
        for (head, want) in [(60, (60, 210)), (180, (180, 240)), (230, (210, 240)), (239, (210, 240)), (240, (240, 390)), (400, (400, 550))]
        {
            for new in [Clip::title(&photos()), SOLID_PRESETS[0].title(&photos())] {
                let mut p = photos();
                p.tracks[2].clips.clear();
                let id = p.title_at(new, head);
                p.put_in_space(by("Title in a room"), &[id].into(), head, 0.1).unwrap();
                let c = p.clip(id).unwrap();
                assert_eq!((c.start, c.end()), want, "at {head}");
                let keys = c.anims().flat_map(|a| &a.keys).map(|k| k.t).max();
                assert!(keys.is_none_or(|t| (c.len - 1..=c.len).contains(&t)), "it still turns all the way");
                assert_eq!(p.end(), want.1.max(240), "the video is as long as before");
                // a light by itself too
                let mut p = photos();
                p.tracks[2].clips.clear();
                let id = p.put_in_space(by("Sun"), &BTreeSet::new(), head, 0.0).unwrap();
                assert_eq!((p.clip(id).unwrap().start, p.clip(id).unwrap().end()), want);
            }
        }
        // a sound that goes on longer does not count, nobody sees it
        let mut p = photos();
        p.tracks[2].clips.clear();
        let mut song = p.tracks[0].clips[0].clone();
        (song.id, song.len) = (p.id(), 900);
        p.tracks[1].clips.push(song);
        let id = p.title_at(Clip::title(&p), 180);
        assert_eq!(p.clip(id).unwrap().end(), 240);
    }

    #[test]
    fn a_move_over_a_long_video_is_seen_where_one_looks() {
        let by = |name: &str| SPACE_PRESETS.iter().find(|w| w.name == name).unwrap();
        for (name, head, want) in [("Around", 4000, (4000, 4150)), ("Around", 8950, (8950, 9000)), ("Handheld", 4000, (0, 9000))] {
            let mut p = photos();
            p.tracks[0].clips.truncate(1);
            p.tracks[0].clips[0].len = 9000;
            let ids = [p.tracks[0].clips[0].id].into();
            let id = p.put_in_space(by(name), &ids, head, 0.0).unwrap();
            let c = p.clip(id).unwrap();
            assert_eq!((c.start, c.end()), want, "{name}");
        }
    }

    #[test]
    fn photos_stand_one_behind_the_other() {
        let mut p = photos();
        let ids: BTreeSet<Id> = p.tracks[0].clips.iter().map(|c| c.id).collect();
        let what = SPACE_PRESETS.iter().find(|w| w.name == "Photos in space").unwrap();
        let cam = p.put_in_space(what, &ids, 100, 0.0).unwrap();
        let at: Vec<&Clip> = ids.iter().map(|id| p.clip(*id).unwrap()).collect();
        assert!(at.iter().all(|c| (c.start, c.len) == (0, at[0].len)), "all at once");
        assert!(at.windows(2).all(|w| w[0].get(Param::Z, 0.0) < w[1].get(Param::Z, 0.0)));
        assert!(at.iter().all(|c| c.trans.is_none()), "nothing comes before them");
        // the camera ends in front of the last one, which stands in the middle
        let (c, last) = (p.clip(cam).unwrap(), at[3]);
        assert_eq!(c.end(), last.end());
        assert_eq!([Param::X, Param::Y, Param::TurnY].map(|v| last.get(v, 0.0)), [0.0; 3]);
        assert!((c.get(Param::Z, (c.len - 1) as f64) - last.get(Param::Z, 0.0)).abs() < 1e-6);
    }

    #[test]
    fn flying_through_ends_at_the_last_one() {
        let what = SPACE_PRESETS.iter().find(|w| w.name == "Fly through").unwrap();
        for (t, depth, end) in [(2, 0.0, 3.2), (2, 1.4, 1.4), (0, 0.0, 0.0), (0, 1.4, 1.4)] {
            let mut p = photos();
            let ids: BTreeSet<Id> = [p.tracks[t].clips[0].id].into();
            p.tracks[t].clips[0].anim(Param::Z).v = depth;
            let id = p.put_in_space(what, &ids, 0, 0.0).unwrap();
            assert_eq!(p.clip(id).unwrap().params[&Param::Z].keys.last().unwrap().v, end);
        }
    }

    #[test]
    fn a_camera_that_is_there_only_moves_differently() {
        let mut p = photos();
        let by = |name: &str| SPACE_PRESETS.iter().find(|w| w.name == name).unwrap();
        let ids = p.for_space(&BTreeSet::new(), 40);
        assert_eq!(ids.len(), 1, "the text over the main track");
        let id = p.put_in_space(by("Around"), &ids, 40, 0.0).unwrap();
        assert_eq!(p.clip(id).unwrap().get(Param::TurnY, 0.0), -38.0);
        let clips = p.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
        assert_eq!(p.put_in_space(by("Dolly zoom"), &ids, 40, 0.0), Some(id));
        assert_eq!(p.tracks.iter().map(|t| t.clips.len()).sum::<usize>(), clips);
        let c = p.clip(id).unwrap();
        assert_eq!((c.get(Param::TurnY, 0.0), c.stage_at("lens", 0, 0.0)), (0.0, 20.0));
        // the middle stays as large all the way: as much further away as the lens is longer
        for t in [0.0, 30.0, 60.0, 89.0] {
            let k = c.stage_at("distance", 0, t) * 50.0 / c.stage_at("lens", 0, t);
            assert!((k - 1.0).abs() < 0.03, "{k} at {t}");
        }
        // it is made longer: the same way, slower
        let was = c.get(Param::Z, 0.0);
        p.trim_end(id, 220, false);
        let c = p.clip(id).unwrap();
        assert_eq!((c.stage_at("lens", 0, c.len as f64 - 1.0).round(), c.get(Param::Z, 0.0)), (90.0, was));
    }

    #[test]
    fn a_file_says_that_it_needs_a_newer_rustcut() {
        let d = crate::media::tests::dir("space_file");
        let f = d.join("p.rustcut");
        let version = |p: &Project| {
            p.save(&f).unwrap();
            serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&f).unwrap()).unwrap()["version"].as_u64().unwrap()
        };
        let mut p = photos();
        assert_eq!(version(&p), 1);
        p.tracks[0].clips[0].stand(true);
        p.tracks[0].clips[0].anim(Param::Z).v = 0.4;
        assert_eq!(version(&p), 3);
        assert_eq!(Project::load(&f).unwrap(), p);
        // laid flat again every rustcut can open it, once the numbers it does not know are gone too
        p.tracks[0].clips[0].stand(false);
        assert_eq!(version(&p), 3);
        p.tracks[0].clips[0].params.clear();
        assert_eq!(version(&p), 1);
        // shapes need a newer one than the first, but not the one with 3D
        let mut c = ShapePreset::find("Rectangle").unwrap().clip(p.fps);
        c.id = p.id();
        p.place_on_top(c);
        assert_eq!(version(&p), 2);
        crate::media::tests::clear(&d);
    }
}
