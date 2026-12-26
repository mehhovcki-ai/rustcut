use crate::model::*;

/// The address of one number of a clip. Everything that can have keyframes has one, so code that works on slots
/// (keyframes panel, rows of the details panel, copy and paste) works for every value there will ever be.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Slot {
    Clip(Param),
    /// id of the effect on its clip, or `MATERIAL`, which value, which part of it: x y of a point, r g b a of a colour
    Effect(Id, &'static Value, u8),
    /// id of the effect on its sound, and which value
    Sound(Id, &'static Value),
    /// a value of a mask, like one of an effect
    Mask(MaskAt, &'static Value, u8),
    /// The shape of a mask with a path: how many points it has, and which of their numbers, six for each point. Only used
    /// with all its `parts`.
    Path(MaskAt, u16, u16),
}

impl From<Param> for Slot {
    fn from(p: Param) -> Slot {
        Slot::Clip(p)
    }
}

impl Slot {
    pub fn info(self) -> ParamInfo {
        match self {
            Slot::Clip(p) => p.info(),
            Slot::Sound(_, v) => ParamInfo { name: v.name, min: v.min, max: v.max, default: v.default[0], unit: v.unit, show: v.show },
            Slot::Path(..) => ParamInfo { name: "Shape", min: -100.0, max: 100.0, default: 0.0, unit: "", show: 1.0 },
            Slot::Effect(_, v, part) | Slot::Mask(_, v, part) => {
                ParamInfo { name: v.name, min: v.min, max: v.max, default: v.first(part), unit: v.unit, show: v.show }
            }
        }
    }
    /// what kind of thing it is, decides how it is shown
    pub fn kind(self) -> ValueKind {
        match self {
            Slot::Clip(p) if Param::COLOURS.iter().any(|c| c.contains(&p)) => ValueKind::Colour,
            Slot::Clip(_) => ValueKind::Number,
            Slot::Effect(_, v, _) | Slot::Sound(_, v) | Slot::Mask(_, v, _) => v.kind,
            Slot::Path(..) => ValueKind::Path,
        }
    }
    /// "Centre X" for a part of a point
    pub fn name(self) -> String {
        match self {
            Slot::Effect(_, v, part) | Slot::Mask(_, v, part) if v.kind == ValueKind::Point => {
                format!("{} {}", t!(v.name), ["X", "Y"][part as usize & 1])
            }
            s => t!(s.info().name).into(),
        }
    }
    /// Has no numbers in between: such a value waits for the next key and then jumps.
    pub fn steps(self) -> bool {
        matches!(self.kind(), ValueKind::Switch | ValueKind::Choice(_))
    }
    /// The slots that always get their keys together with this one, itself included. A colour is four numbers but one
    /// thing to a person: lists show only its first slot and change all of them.
    pub fn parts(self) -> Vec<Slot> {
        match self {
            Slot::Effect(id, v, 0) if v.kind.whole() => (0..v.parts()).map(|i| Slot::Effect(id, v, i)).collect(),
            Slot::Path(at, n, _) => (0..n * 6).map(|i| Slot::Path(at, n, i)).collect(),
            Slot::Clip(p) => match Param::COLOURS.iter().find(|c| c[0] == p) {
                Some(c) => c.map(Slot::Clip).into(),
                None => vec![self],
            },
            _ => vec![self],
        }
    }
    /// forced into the range of the value, curves may overshoot
    pub(super) fn limit(self, v: f32) -> f32 {
        let i = self.info();
        match self {
            Slot::Clip(Param::X | Param::Y | Param::Z | Param::Time | Param::Scale | Param::Rotation) => v,
            // curves that overshoot must not turn a sound around or crop less than nothing
            _ if v.is_nan() => i.default,
            _ => v.clamp(i.min, i.max),
        }
    }
}

/// `id` is the second glow of `from`: the second glow of `to`
fn nth(from: &[(Id, &str)], to: &[(Id, &str)], id: Id) -> Option<Id> {
    let i = from.iter().position(|e| e.0 == id)?;
    let before = from[..i].iter().filter(|e| e.1 == from[i].1).count();
    to.iter().filter(|e| e.1 == from[i].1).nth(before).map(|e| e.0)
}

impl Clip {
    /// a value at frame `t` of the clip, keyframes included
    pub fn get(&self, s: impl Into<Slot>, t: f64) -> f32 {
        let s = s.into();
        s.limit(self.anim_at(s).map_or_else(|| self.default(s), |a| if s.steps() { a.step(t) } else { a.at(t) }))
    }
    /// how large it is across and down, counted from 100 %
    pub fn scales(&self, t: f64) -> [f32; 2] {
        [Param::Width, Param::Height].map(|p| self.get(Param::Scale, t) * self.get(p, t))
    }
    /// how much wider and higher than its size says
    pub fn ratio(&self, t: f64) -> [f32; 2] {
        [Param::Width, Param::Height].map(|p| self.get(p, t))
    }
    /// Is there anything in it that only a rustcut with `Param::Width` can read or work out? The width of a text came with it.
    pub(super) fn stretches(&self) -> bool {
        let is = |a: &Address| matches!(a, Address::Clip(Param::Width | Param::Height));
        let asks = |by: &Source| match by {
            Source::Value(_, a) => is(a),
            Source::Formula(text) => text.contains("width") || text.contains("height"),
            _ => false,
        };
        let has = matches!(&self.kind, Kind::Text(s) if s.wide.is_some())
            || self.params.contains_key(&Param::Width)
            || self.params.contains_key(&Param::Height);
        has || self.drives.iter().any(|d| is(&d.what) || asks(&d.by))
    }
    /// None while the value has never been touched, then `default` is what counts
    pub fn anim_at(&self, s: impl Into<Slot>) -> Option<&Anim> {
        match s.into() {
            Slot::Clip(p) => self.params.get(&p),
            Slot::Effect(id, v, part) => self.effect(id)?.values.get(v.key)?.get(part as usize),
            Slot::Sound(id, v) => self.sound_effect(id)?.lines.get(v.key),
            Slot::Mask(at, v, part) => self.mask(at)?.values.get(v.key)?.get(part as usize),
            Slot::Path(at, _, i) => self.mask(at)?.path.get(i as usize / 6).map(|p| &p[i as usize % 6]),
        }
    }
    /// The same to change it, made when it is not there. None when the clip does not have this effect.
    pub fn anim_mut(&mut self, s: impl Into<Slot>) -> Option<&mut Anim> {
        match s.into() {
            Slot::Clip(p) => Some(self.anim(p)),
            Slot::Effect(id, v, part) => self.effect_mut(id)?.anim(v, part),
            Slot::Sound(id, v) => self.sound_effects.iter_mut().find(|e| e.id == id)?.line(v.key),
            Slot::Mask(at, v, part) => self.mask_mut(at)?.anim(v, part),
            Slot::Path(at, _, i) => self.mask_mut(at)?.path.get_mut(i as usize / 6).map(|p| &mut p[i as usize % 6]),
        }
    }
    pub fn anim(&mut self, p: Param) -> &mut Anim {
        let v = self.default(p);
        self.params.entry(p).or_insert_with(|| Anim { v, ..Default::default() })
    }
    /// what an untouched value is
    pub fn default(&self, s: impl Into<Slot>) -> f32 {
        match (s.into(), &self.kind) {
            (Slot::Sound(id, v), _) => self.sound_effect(id).and_then(|e| e.plain(v.key)).unwrap_or(v.default[0]),
            (Slot::Clip(p), Kind::Text(t)) => t.get(p).unwrap_or(p.info().default),
            (s, _) => s.info().default,
        }
    }
    /// every number, whether it has keys or not
    pub fn anims(&self) -> impl Iterator<Item = &Anim> {
        let sound = self.sound_effects.iter().flat_map(|e| e.lines.values());
        let masks = self.masks.iter().flat_map(|m| m.anims());
        let effects = self.own_look().into_iter().chain(&self.globe).chain(&self.body).chain(&self.effects);
        let effects = effects.flat_map(|e| e.values.values().flatten().chain(e.masks.iter().flat_map(|m| m.anims())));
        self.params.values().chain(effects).chain(masks).chain(sound)
    }
    pub fn anims_mut(&mut self) -> impl Iterator<Item = &mut Anim> {
        let sound = self.sound_effects.iter_mut().flat_map(|e| e.lines.values_mut());
        let masks = self.masks.iter_mut().flat_map(|m| m.anims_mut());
        let own = match &mut self.kind {
            Kind::Material(m) | Kind::Shape(Figure { look: m, .. }) | Kind::Camera(m) | Kind::Light(m) => Some(m),
            _ => None,
        };
        let effects = own.into_iter().chain(&mut self.globe).chain(&mut self.body).chain(&mut self.effects);
        let effects = effects.flat_map(|e| e.values.values_mut().flatten().chain(e.masks.iter_mut().flat_map(|m| m.anims_mut())));
        self.params.values_mut().chain(effects).chain(masks).chain(sound)
    }
    /// what a clip without a file is made of
    fn own_look(&self) -> Option<&VisualEffect> {
        self.material().or(self.shape().map(|s| &s.look)).or(self.camera()).or(self.light())
    }
    /// everything of its material or shape, masks and effects that can have keys, for lists
    pub fn picture_slots(&self) -> Vec<Slot> {
        let outline = self.shape().and_then(|s| s.outline()).into_iter().flat_map(|m| m.slots(SHAPE));
        let own = self
            .own_look()
            .into_iter()
            .chain(&self.globe)
            .chain(&self.body)
            .flat_map(|m| m.slots())
            .chain(outline)
            .chain(self.masks.iter().flat_map(|m| m.slots(0)));
        own.chain(self.effects.iter().flat_map(|e| e.slots().into_iter().chain(e.masks.iter().flat_map(|m| m.slots(e.id))))).collect()
    }
    pub fn sound_effect(&self, id: Id) -> Option<&Effect> {
        self.sound_effects.iter().find(|e| e.id == id)
    }
    pub fn effect(&self, id: Id) -> Option<&VisualEffect> {
        match id {
            MATERIAL => self.material(),
            SHAPE => self.shape().map(|s| &s.look),
            STAGE => self.camera().or(self.light()),
            BODY => self.body.as_ref(),
            GLOBE => self.globe.as_ref(),
            TRANS => self.trans.as_ref().map(|t| &t.look),
            _ => self.effects.iter().find(|e| e.id == id),
        }
    }
    fn effect_mut(&mut self, id: Id) -> Option<&mut VisualEffect> {
        match &mut self.kind {
            _ if id == TRANS => self.trans.as_mut().map(|t| &mut t.look),
            _ if id == BODY => self.body.as_mut(),
            _ if id == GLOBE => self.globe.as_mut(),
            Kind::Material(m) if id == MATERIAL => Some(m),
            Kind::Shape(s) if id == SHAPE => Some(&mut s.look),
            Kind::Camera(e) | Kind::Light(e) if id == STAGE => Some(e),
            _ => self.effects.iter_mut().find(|e| e.id == id),
        }
    }
    /// The slot that means here what `s` means on `from`: the same value of the first blur for one of the first blur.
    pub fn like(&self, from: &Clip, s: Slot) -> Option<Slot> {
        if self.id == from.id {
            return Some(s);
        }
        match s {
            Slot::Clip(_) => Some(s),
            Slot::Effect(id, v, part) => Some(Slot::Effect(self.twin(from, id)?, v, part)),
            Slot::Sound(id, v) => {
                let all = |c: &Clip| -> Vec<(Id, &str)> { c.sound_effects.iter().map(|e| (e.id, e.fx.name())).collect() };
                Some(Slot::Sound(nth(&all(from), &all(self), id)?, v))
            }
            Slot::Mask(at, v, part) => Some(Slot::Mask(self.twin_mask(from, at)?, v, part)),
            // a path with another number of points is another shape
            Slot::Path(at, n, i) => {
                let at = self.twin_mask(from, at)?;
                (self.mask(at)?.path.len() == n as usize).then_some(Slot::Path(at, n, i))
            }
        }
    }
    /// the effect that is here what `id` is on `from`: the second glow for its second glow
    pub fn twin(&self, from: &Clip, id: Id) -> Option<Id> {
        fn all(c: &Clip) -> Vec<(Id, &str)> {
            c.effects.iter().map(|e| (e.id, e.kind.as_str())).collect()
        }
        if [MATERIAL, SHAPE, STAGE, BODY, GLOBE, TRANS].contains(&id) {
            let kind = |c: &Clip| c.effect(id).map(|e| e.kind.clone());
            return (kind(self) == kind(from)).then_some(id);
        }
        if self.id == from.id { Some(id) } else { nth(&all(from), &all(self), id) }
    }
    /// the same for a mask: the second circle for the second circle
    pub fn twin_mask(&self, from: &Clip, (effect, id): MaskAt) -> Option<MaskAt> {
        if self.id == from.id {
            return Some((effect, id));
        }
        let of = if effect == 0 { 0 } else { self.twin(from, effect)? };
        let all = |c: &Clip, of: Id| -> Vec<(Id, &str)> { c.masks_of(of).iter().map(|m| (m.id, m.shape.name())).collect() };
        Some((of, nth(&all(from, effect), &all(self, of), id)?))
    }
    /// back to how it is on a new clip
    pub fn reset(&mut self, s: Slot) {
        for s in s.parts() {
            match s {
                Slot::Clip(p) => {
                    self.params.remove(&p);
                    if let Kind::Text(t) = &mut self.kind {
                        t.set(p, p.info().default);
                    }
                }
                Slot::Sound(id, v) => {
                    self.sound_effects.iter_mut().filter(|e| e.id == id).for_each(|e| e.set_plain(v.key, v.default[0]));
                }
                Slot::Effect(TRANS, v, _) => {
                    self.trans.iter_mut().for_each(|t| _ = t.look.values.remove(v.key));
                }
                Slot::Mask(at, v, _) => _ = self.mask_mut(at).map(|m| m.values.remove(v.key)),
                // there is no shape to go back to, only its keys can go
                Slot::Path(..) => _ = self.anim_mut(s).map(|a| a.keys.clear()),
                Slot::Effect(id, v, _) => {
                    self.effect_mut(id).into_iter().for_each(|e| _ = e.values.remove(v.key));
                }
            }
        }
    }
    /// A look of a text that has no keys belongs into its style, where everything else expects it.
    pub fn tidy_text(&mut self) {
        let Kind::Text(style) = &mut self.kind else { return };
        self.params.retain(|p, a| {
            let still = Param::TEXT.contains(p) && a.keys.is_empty();
            if still {
                style.set(*p, a.v);
            }
            !still
        });
    }
    /// the text as it looks at frame `t`
    pub fn style(&self, t: f64) -> Option<std::borrow::Cow<'_, TextStyle>> {
        let Kind::Text(s) = &self.kind else { return None };
        let mut s = std::borrow::Cow::Borrowed(s);
        for p in self.params.keys().filter(|p| Param::TEXT.contains(p)) {
            s.to_mut().set(*p, self.get(*p, t));
        }
        if s.say.is_some() {
            s.to_mut().lit = self.lit(t);
        }
        // A thick letter is a thing: a soft shadow has no shape, and what has a colour of its own hides that of an outline or a box, which
        // would only make a lump of it. They stay in the text for when it is flat again.
        if let Some(body) = self.body_at(t)
            && (s.shadow > 0.0 || s.outline > 0.0 || s.back.is_some())
        {
            let s = s.to_mut();
            s.shadow = 0.0;
            if body.get("front") >= 1.0 {
                (s.outline, s.back) = (0.0, None);
            }
        }
        Some(s)
    }
}
