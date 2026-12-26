//! Effects on the picture of a clip. What exists is described once, in the tables in `effects/`: project files, keyframes,
//! panels and shaders all read them, so a new effect is one entry there and one file in render/effects/.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// An effect on a clip. Its kind may be unknown, from a newer version or a plugin that is missing: then it does nothing,
/// but stays in the project.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct VisualEffect {
    /// different from the others on the same clip, halves of a split clip share it
    #[serde(default)]
    pub id: Id,
    /// `EffectKind::key`
    pub kind: String,
    #[serde(default)]
    pub off: bool,
    /// By `Value::key`, one `Anim` for every part of the value. What was never changed is not in here.
    #[serde(default)]
    pub values: BTreeMap<String, Vec<Anim>>,
    /// `Look::key` when it came with a look, the next look takes its place. Empty: somebody added it by hand.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub look: String,
    /// where the effect is seen
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<Mask>,
    /// the table of a LUT
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lut: Option<Lut>,
}

/// one entry of the tables
pub struct EffectKind {
    /// saved in projects, never changes
    pub key: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    /// what else people call it
    pub search: &'static str,
    pub values: &'static [Value],
    /// Run one after the other, each gets the picture the one before made.
    pub passes: &'static [Pass],
    pub room: Room,
    /// wgsl, see render/effects/header.wgsl for what it can use
    pub shader: &'static str,
}

/// One thing to set on an effect, keyframes come for free. Made with the functions below.
pub struct Value {
    /// saved in projects and the name in the shader, never changes
    pub key: &'static str,
    pub name: &'static str,
    pub kind: ValueKind,
    pub min: f32,
    pub max: f32,
    pub default: [f32; 4],
    pub unit: &'static str,
    /// stored value * show = value on screen
    pub show: f32,
    pub scale: Scale,
    /// for the few who need it, folded away in the details
    pub more: bool,
}

/// how a slider or a line on screen is divided
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scale {
    Even,
    /// steps grow with the value, for frequencies and times
    Log,
    /// a gain, shown in dB like on a mixer
    Fader,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ValueKind {
    Number,
    Angle,
    /// r g b a, 0 to 1
    Colour,
    /// Like the position of a clip: 0 is the middle of the picture, 0.5 its right or lower edge.
    Point,
    Switch,
    /// saved as the place in this list, so new ones go to the end
    Choice(&'static [&'static str]),
    /// the points of a mask, all of them together
    Path,
}

pub struct Pass {
    /// Name of the function in the shader, `fn name(uv: vec2f) -> vec4f`
    pub run: &'static str,
    pub size: PassSize,
}

/// How big the picture is that a pass makes. The last pass of an effect always makes a full one.
pub enum PassSize {
    Full,
    Half,
    /// Halved until this length is 16 pixels or less, so a big blur costs as much as a small one.
    By(&'static str),
}

/// Space around the picture that an effect draws on: the sum of these lengths, each times its number.
pub enum Room {
    No,
    /// Only transparent pictures, such as text, spread. A full video keeps its edges.
    Soft(&'static [(&'static str, f32)]),
    /// Every picture spreads, and is not a full rectangle any more afterwards.
    Open(&'static [(&'static str, f32)]),
}

/// how much of the effect is seen, every kind has it
pub static MIX: Value = Value::share("mix", "Mix", 1.0);

impl Value {
    const fn new(key: &'static str, name: &'static str, kind: ValueKind, min: f32, max: f32, default: f32) -> Value {
        Value { key, name, kind, min, max, default: [default; 4], unit: "", show: 1.0, scale: Scale::Even, more: false }
    }
    pub const fn number(key: &'static str, name: &'static str, min: f32, max: f32, default: f32) -> Value {
        Value::new(key, name, ValueKind::Number, min, max, default)
    }
    pub(super) const fn percent(self, max: f32) -> Value {
        Value { unit: "%", show: 100.0, max, ..self }
    }
    /// 0 to 100 %
    pub const fn share(key: &'static str, name: &'static str, default: f32) -> Value {
        Value::number(key, name, 0.0, 1.0, default).percent(1.0)
    }
    pub const fn more(self) -> Value {
        Value { more: true, ..self }
    }
    /// typed numbers and sliders go up to `max`
    pub const fn upto(self, max: f32) -> Value {
        Value { max, ..self }
    }
    /// -100 to 100 %
    pub const fn both_ways(key: &'static str, name: &'static str, default: f32) -> Value {
        Value::number(key, name, -1.0, 1.0, default).percent(1.0)
    }
    /// a distance as a part of the canvas height, `px()` in the shader. 1080 lines or 360 look the same then.
    pub const fn length(key: &'static str, name: &'static str, max: f32, default: f32) -> Value {
        Value::number(key, name, 0.0, max, default).percent(max)
    }
    /// degrees, clockwise from the right
    pub const fn angle(key: &'static str, name: &'static str, default: f32) -> Value {
        Value { unit: "°", ..Value::new(key, name, ValueKind::Angle, -3600.0, 3600.0, default) }
    }
    pub const fn colour(key: &'static str, name: &'static str, default: [f32; 4]) -> Value {
        Value { default, ..Value::new(key, name, ValueKind::Colour, 0.0, 1.0, 0.0) }
    }
    pub const fn point(key: &'static str, name: &'static str) -> Value {
        let v = Value::new(key, name, ValueKind::Point, -2.0, 2.0, 0.0);
        Value { min: -2.0, ..v.percent(2.0) }
    }
    pub const fn unit(self, unit: &'static str) -> Value {
        Value { unit, ..self }
    }
    /// where a point is when nobody moved it
    pub const fn at(self, x: f32, y: f32) -> Value {
        Value { default: [x, y, 0.0, 0.0], ..self }
    }
    pub const fn switch(key: &'static str, name: &'static str, on: bool) -> Value {
        Value::new(key, name, ValueKind::Switch, 0.0, 1.0, on as u8 as f32)
    }
    pub const fn choice(key: &'static str, name: &'static str, of: &'static [&'static str]) -> Value {
        Value::new(key, name, ValueKind::Choice(of), 0.0, of.len() as f32 - 1.0, 0.0)
    }
    /// how many numbers it is made of
    pub fn parts(&self) -> u8 {
        match self.kind {
            ValueKind::Colour => 4,
            ValueKind::Point => 2,
            _ => 1,
        }
    }
}

// two values of the same effect differ in their key
impl PartialEq for Value {
    fn eq(&self, o: &Value) -> bool {
        self.key == o.key
    }
}
impl std::cmp::Eq for Value {}
impl PartialOrd for Value {
    fn partial_cmp(&self, o: &Value) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Value {
    fn cmp(&self, o: &Value) -> std::cmp::Ordering {
        self.key.cmp(o.key)
    }
}
impl std::hash::Hash for Value {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.key.hash(h)
    }
}
impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.key)
    }
}

impl EffectKind {
    /// It draws light or shadow around the picture and leaves the shape of it alone.
    pub fn goes_around(&self) -> bool {
        ["glow", "bloom", "shadow", "long_shadow", "rays", "blur", "reflection"].contains(&self.key)
    }
    pub fn find(key: &str) -> Option<&'static EffectKind> {
        EffectKind::all().chain(&MATERIALS).chain(&SHAPES).chain(&STAGES).chain([&SOLID, &VIEW]).find(|k| k.key == key)
    }
    /// every word has to be somewhere in the name, the group or what else people call it
    pub fn found(&self, words: &str) -> bool {
        let all = format!("{} {} {}", self.name, self.group, self.search).to_lowercase();
        words.to_lowercase().split_whitespace().all(|w| all.contains(w))
    }
    /// its own values and the mix
    pub fn values(&self) -> impl Iterator<Item = &'static Value> + use<> {
        self.values.iter().chain([&MIX])
    }
}

/// What is in this group only looks at one pixel at a time, so all of it fits into a LUT. Untouched it leaves the picture
/// exactly as it is, see `EffectNow::idle`.
pub const COLOUR: &str = "Colour";
/// This one is not drawn on its clip but as a layer of its own below it, that covers the canvas.
pub const BACKDROP: &str = "backdrop";

/// What an effect is at one moment, ready to be drawn.
#[derive(Clone)]
pub struct EffectNow {
    pub id: Id,
    pub kind: &'static EffectKind,
    /// in the order of `EffectKind::values`
    pub values: Vec<[f32; 4]>,
    pub mix: f32,
    pub masks: Vec<MaskNow>,
    /// What is known about the footage at this moment, for the few that need it. See render/steady.rs
    pub turn: [f32; 4],
    pub lut: Option<Arc<Cube>>,
}

impl EffectNow {
    /// one that was never touched
    pub fn plain(kind: &'static EffectKind) -> EffectNow {
        let values = kind.values.iter().map(|v| v.default).collect();
        EffectNow { id: 0, kind, values, mix: 1.0, masks: vec![], turn: [1.0; 4], lut: None }
    }
    /// It leaves the picture as it is, so it is not drawn at all: there and back again through a shader is not the same to the bit.
    fn idle(&self) -> bool {
        match self.kind.key {
            LUT => self.lut.is_none(),
            _ => self.kind.group == COLOUR && self.kind.values.iter().zip(&self.values).all(|(v, now)| v.default == *now),
        }
    }
    pub fn get(&self, key: &str) -> f32 {
        self.kind.values.iter().position(|v| v.key == key).map_or(0.0, |i| self.values[i][0])
    }
    fn lengths(&self, of: &[(&str, f32)]) -> f32 {
        of.iter().map(|(key, k)| self.get(key).abs() * k).sum()
    }
    /// how far it draws over the edge, in canvas heights. `solid`: the picture is a full rectangle.
    pub fn room(&self, solid: bool) -> f32 {
        match self.kind.room {
            Room::Soft(of) if !solid => self.lengths(of),
            Room::Open(of) => self.lengths(of),
            _ => 0.0,
        }
    }
}

impl VisualEffect {
    pub fn new(id: Id, kind: &EffectKind) -> VisualEffect {
        VisualEffect { id, kind: kind.key.into(), off: false, values: BTreeMap::new(), look: String::new(), masks: vec![], lut: None }
    }
    pub fn kind(&self) -> Option<&'static EffectKind> {
        if self.id == TRANS { TransKind::find(&self.kind).map(|k| &k.look) } else { EffectKind::find(&self.kind) }
    }
    /// the address of a value, None for a key the kind does not have
    pub fn slot(&self, key: &str, part: u8) -> Option<Slot> {
        let v = self.kind()?.values().find(|v| v.key == key)?;
        (part < v.parts()).then_some(Slot::Effect(self.id, v, part))
    }
    /// Every value for a list: a colour once, a point as x and y.
    pub fn slots(&self) -> Vec<Slot> {
        let shown = |v: &Value| if v.kind == ValueKind::Colour { 1 } else { v.parts() };
        // a material has nothing to be mixed with, its clip has an opacity
        let values = self
            .kind()
            .into_iter()
            .flat_map(|k| k.values())
            .filter(|v| !matches!(self.id, MATERIAL | SHAPE | STAGE | BODY | GLOBE) || v.key != MIX.key);
        values.flat_map(|v| (0..shown(v)).map(move |i| Slot::Effect(self.id, v, i))).collect()
    }
    /// what it is at a moment, `get` knows the values
    pub(super) fn now(&self, kind: &'static EffectKind, mix: f32, get: impl Fn(Slot) -> f32) -> EffectNow {
        let part = |v, i: usize| if i < Value::parts(v) as usize { get(Slot::Effect(self.id, v, i as u8)) } else { 0.0 };
        EffectNow {
            id: self.id,
            values: kind.values.iter().map(|v| std::array::from_fn(|i| part(v, i))).collect(),
            mix,
            lut: self.lut.as_ref().and_then(|l| l.table.clone()),
            ..EffectNow::plain(kind)
        }
    }
    pub(super) fn anim(&mut self, v: &'static Value, part: u8) -> Option<&mut Anim> {
        self.slot(v.key, part)?;
        own_anim(&mut self.values, v, part)
    }
}

/// a value out of such a map, made when it is not there
pub(super) fn own_anim<'a>(values: &'a mut BTreeMap<String, Vec<Anim>>, v: &'static Value, part: u8) -> Option<&'a mut Anim> {
    let all = values.entry(v.key.into()).or_default();
    for i in all.len()..v.parts() as usize {
        all.push(Anim { v: v.default[i], ..Default::default() });
    }
    all.get_mut(part as usize)
}

/// Effects come from projects and presets of strangers. Repairs what can be repaired.
pub fn tidy_effects(all: &mut Vec<VisualEffect>) {
    const TOP: Id = 1 << 40;
    // a clip needs far fewer, more would only be there to hang the graphics card
    all.truncate(64);
    let mut seen = std::collections::BTreeSet::new();
    let mut free = all.iter().map(|e| e.id).filter(|id| *id < TOP).max().unwrap_or(0);
    for e in all {
        if e.id == 0 || e.id >= TOP || !seen.insert(e.id) {
            free += 1;
            e.id = free;
        }
        e.values.values_mut().for_each(|v| v.truncate(16));
        e.values.values_mut().flatten().for_each(Anim::tidy);
        tidy_masks(&mut e.masks);
        e.masks.iter_mut().flat_map(|m| m.anims_mut()).for_each(Anim::tidy);
    }
}

impl Clip {
    /// Put a new effect at the end of the stack.
    pub fn add_effect(&mut self, kind: &EffectKind) -> Id {
        let id = self.effects.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        self.effects.push(VisualEffect::new(id, kind));
        id
    }
    /// what has to be drawn at frame `t`, in this order. Empty means the plain fast way.
    pub fn effects_at(&self, t: f64) -> Vec<EffectNow> {
        let mut out = vec![];
        for e in self.effects.iter().filter(|e| !e.off) {
            let Some(kind) = e.kind() else { continue };
            let mix = self.get(Slot::Effect(e.id, &MIX, 0), t);
            if mix > 0.0 {
                let now = e.now(kind, mix, |s| self.get(s, t));
                if !now.idle() {
                    out.push(EffectNow { masks: masks_now(&e.masks, t), ..now });
                }
            }
        }
        out
    }
    /// what the transition into this clip has to know
    pub fn trans_now(&self) -> Option<EffectNow> {
        let t = self.trans.as_ref()?;
        Some(t.look.now(&t.kind().look, 1.0, |s| self.get(s, 0.0)))
    }
}
