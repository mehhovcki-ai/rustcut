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
            Slot::Effect(_, v, part) => {
                ParamInfo { name: v.name, min: v.min, max: v.max, default: v.default[part as usize], unit: v.unit, show: v.show }
            }
        }
    }
    /// what kind of thing it is, decides how it is shown
    pub fn kind(self) -> ValueKind {
        match self {
            Slot::Clip(p) if Param::COLOURS.iter().any(|c| c.contains(&p)) => ValueKind::Colour,
            Slot::Clip(_) => ValueKind::Number,
            Slot::Effect(_, v, _) | Slot::Sound(_, v) => v.kind,
        }
    }
    /// "Centre X" for a part of a point
    pub fn name(self) -> String {
        match self {
            Slot::Effect(_, v, part) if v.kind == ValueKind::Point => format!("{} {}", v.name, ["X", "Y"][part as usize & 1]),
            s => s.info().name.into(),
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
            Slot::Effect(id, v, 0) if v.kind == ValueKind::Colour => (0..4).map(|i| Slot::Effect(id, v, i)).collect(),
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
            Slot::Clip(Param::X | Param::Y | Param::Time | Param::Scale | Param::Rotation) => v,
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
    /// None while the value has never been touched, then `default` is what counts
    pub fn anim_at(&self, s: impl Into<Slot>) -> Option<&Anim> {
        match s.into() {
            Slot::Clip(p) => self.params.get(&p),
            Slot::Effect(id, v, part) => self.effect(id)?.values.get(v.key)?.get(part as usize),
            Slot::Sound(id, v) => self.sound_effect(id)?.lines.get(v.key),
        }
    }
    /// The same to change it, made when it is not there. None when the clip does not have this effect.
    pub fn anim_mut(&mut self, s: impl Into<Slot>) -> Option<&mut Anim> {
        match s.into() {
            Slot::Clip(p) => Some(self.anim(p)),
            Slot::Effect(id, v, part) => self.effect_mut(id)?.anim(v, part),
            Slot::Sound(id, v) => self.sound_effects.iter_mut().find(|e| e.id == id)?.line(v.key),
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
        self.params.values().chain(self.material().into_iter().chain(&self.effects).flat_map(|e| e.values.values().flatten())).chain(sound)
    }
    pub fn anims_mut(&mut self) -> impl Iterator<Item = &mut Anim> {
        let sound = self.sound_effects.iter_mut().flat_map(|e| e.lines.values_mut());
        let own = if let Kind::Material(m) = &mut self.kind { Some(m) } else { None };
        self.params.values_mut().chain(own.into_iter().chain(&mut self.effects).flat_map(|e| e.values.values_mut().flatten())).chain(sound)
    }
    pub fn sound_effect(&self, id: Id) -> Option<&Effect> {
        self.sound_effects.iter().find(|e| e.id == id)
    }
    pub fn effect(&self, id: Id) -> Option<&VisualEffect> {
        if id == MATERIAL { self.material() } else { self.effects.iter().find(|e| e.id == id) }
    }
    fn effect_mut(&mut self, id: Id) -> Option<&mut VisualEffect> {
        match &mut self.kind {
            Kind::Material(m) if id == MATERIAL => Some(m),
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
        }
    }
    /// the effect that is here what `id` is on `from`: the second glow for its second glow
    pub fn twin(&self, from: &Clip, id: Id) -> Option<Id> {
        fn all(c: &Clip) -> Vec<(Id, &str)> {
            c.effects.iter().map(|e| (e.id, e.kind.as_str())).collect()
        }
        if id == MATERIAL {
            let kind = |c: &Clip| c.material().map(|m| m.kind.clone());
            return (kind(self) == kind(from)).then_some(id);
        }
        if self.id == from.id { Some(id) } else { nth(&all(from), &all(self), id) }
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
        Some(s)
    }
}
