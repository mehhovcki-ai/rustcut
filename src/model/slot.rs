use crate::model::*;

/// The address of one number of a clip. Everything that can have keyframes has one, so code that works on slots
/// (keyframes panel, rows of the details panel, copy and paste) works for every value there will ever be.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Slot {
    Clip(Param),
    /// id of the effect on its clip, which value, which part of it: x y of a point, r g b a of a colour
    Effect(Id, &'static Value, u8),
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
            Slot::Effect(_, v, _) => v.kind,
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
        }
    }
    /// The same to change it, made when it is not there. None when the clip does not have this effect.
    pub fn anim_mut(&mut self, s: impl Into<Slot>) -> Option<&mut Anim> {
        match s.into() {
            Slot::Clip(p) => Some(self.anim(p)),
            Slot::Effect(id, v, part) => self.effects.iter_mut().find(|e| e.id == id)?.anim(v, part),
        }
    }
    pub fn anim(&mut self, p: Param) -> &mut Anim {
        let v = self.default(p);
        self.params.entry(p).or_insert_with(|| Anim { v, ..Default::default() })
    }
    /// what an untouched value is
    pub fn default(&self, s: impl Into<Slot>) -> f32 {
        match (s.into(), &self.kind) {
            (Slot::Clip(p), Kind::Text(t)) => t.get(p).unwrap_or(p.info().default),
            (s, _) => s.info().default,
        }
    }
    /// everything with keys, for changes in time
    pub fn anims(&self) -> impl Iterator<Item = &Anim> {
        self.params.values().chain(self.effects.iter().flat_map(|e| e.values.values().flatten()))
    }
    pub fn anims_mut(&mut self) -> impl Iterator<Item = &mut Anim> {
        self.params.values_mut().chain(self.effects.iter_mut().flat_map(|e| e.values.values_mut().flatten()))
    }
    pub fn effect(&self, id: Id) -> Option<&VisualEffect> {
        self.effects.iter().find(|e| e.id == id)
    }
    /// The same text on two clips when the two slots mean the same: "X", or "blur 0 radius 0" for the first blur.
    pub fn address(&self, s: Slot) -> String {
        match s {
            Slot::Clip(p) => format!("{p:?}"),
            Slot::Effect(id, v, part) => {
                let i = self.effects.iter().position(|e| e.id == id).unwrap_or(0);
                let kind = self.effects.get(i).map_or("", |e| &e.kind);
                let nth = self.effects[..i].iter().filter(|e| e.kind == kind).count();
                format!("{kind} {nth} {} {part}", v.key)
            }
        }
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
