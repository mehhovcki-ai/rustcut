//! Sound of the mix: master, ducking, speakers, buses, and the sound of each clip and track.
use super::sound_effect::settings;
use crate::model::*;
use serde::{Deserialize, Serialize};

/// +12 dB, as far as any fader goes
pub const LOUDEST: f32 = 3.981_071_7;

pub fn to_db(v: f32) -> f32 {
    20.0 * v.max(1e-10).log10()
}
pub fn from_db(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// What the whole mix goes through at the end.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Master {
    pub volume: f32,
    pub limiter: bool,
    /// dB no peak gets over while the limiter is on
    pub ceiling: f32,
    /// bring exports to `target` LUFS
    pub match_loudness: bool,
    pub target: f32,
}

impl Default for Master {
    fn default() -> Self {
        Master { volume: 1.0, limiter: true, ceiling: -1.0, match_loudness: false, target: -14.0 }
    }
}

settings!(
    /// Lower a track while others sound, for music under a voice.
    Ducking {
        /// dB, negative
        amount = -12.0, "By", -40.0, 0.0, " dB";
        down = 0.15, "Goes down in", 0.01, 2.0, " s", log;
        up = 0.6, "Comes back in", 0.05, 5.0, " s", log;
    }
);

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Duck {
    /// the tracks to listen to, nothing happens when empty
    pub by: Vec<Id>,
    #[serde(flatten)]
    pub how: Ducking,
}

/// numbers from a file may be anything
pub(super) fn limit(v: &mut f32, min: f32, max: f32) {
    *v = if v.is_nan() { min } else { v.clamp(min, max) };
}

impl Master {
    pub fn limit(&mut self) {
        limit(&mut self.volume, 0.0, LOUDEST);
        limit(&mut self.ceiling, -20.0, 0.0);
        limit(&mut self.target, -40.0, -5.0);
    }
}

/// Where a track sits around the listener, when the project has more than two speakers.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    /// 0 in front, 1 behind
    pub back: f32,
    /// how much of what both sides share comes out of the middle speaker
    pub middle: f32,
    pub low: f32,
}

/// The sound of a strip also goes to a bus, for example to one reverb for all.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Feed {
    pub to: Id,
    /// 1 is as loud as the strip
    pub level: Anim,
    /// before the fader and pan
    #[serde(default)]
    pub pre: bool,
}

/// the speakers a project is made for
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Speakers {
    Mono,
    #[default]
    Stereo,
    Five,
    Seven,
}

impl Speakers {
    pub const ALL: [(Speakers, &'static str); 4] =
        [(Speakers::Mono, "Mono"), (Speakers::Stereo, "Stereo"), (Speakers::Five, "5.1"), (Speakers::Seven, "7.1")];

    pub fn channels(self) -> usize {
        [1, 2, 6, 8][self as usize]
    }
    /// the mix is made in pairs: front, middle and subwoofer, back, sides. Mono becomes that at the very end.
    pub fn pairs(self) -> usize {
        self.channels().div_ceil(2)
    }
    /// in the order of ffmpeg and of the files it writes
    pub fn names(self) -> &'static [&'static str] {
        match self {
            Speakers::Mono => &["Mono"],
            Speakers::Stereo => &["Left", "Right"],
            Speakers::Five => &["Left", "Right", "Middle", "Subwoofer", "Back left", "Back right"],
            Speakers::Seven => &["Left", "Right", "Middle", "Subwoofer", "Back left", "Back right", "Side left", "Side right"],
        }
    }
    /// its name in ffmpeg
    pub fn code(self) -> &'static str {
        ["mono", "stereo", "5.1", "7.1"][self as usize]
    }
    pub fn wide(self) -> bool {
        self.channels() > 2
    }
}

fn limit_effects(list: &mut Vec<Effect>) {
    list.truncate(SOUND_EFFECTS_MOST.most);
    list.iter_mut().for_each(Effect::limit);
}

impl Clip {
    pub(super) fn limit_sound(&mut self) {
        limit(&mut self.gain, -GAIN, GAIN);
        limit_effects(&mut self.sound_effects);
        self.number_sound_effects();
        self.route.truncate(8);
    }
    /// The gain comes before the effects, so what they learned about levels moves with it.
    pub fn set_gain(&mut self, db: f32) {
        let by = db - self.gain;
        self.gain = db;
        self.sound_effects.iter_mut().for_each(|e| e.fx.louder(by));
    }
    /// every effect gets a number of its own, that is how its lines are found
    pub fn number_sound_effects(&mut self) {
        let mut seen = std::collections::BTreeSet::new();
        for e in &mut self.sound_effects {
            while e.id == 0 || !seen.insert(e.id) {
                e.id = e.id.wrapping_add(1) % (FAR as Id);
            }
        }
    }
    /// the ready-made voice it wears
    pub fn worn_voice(&self) -> Option<&str> {
        self.sound_effects.iter().map(|e| &e.voice[..]).find(|v| !v.is_empty())
    }
    /// Another ready-made voice after everything else, or its own one again. Other effects stay.
    pub fn put_voice(&mut self, name: Option<&str>) {
        self.sound_effects.retain(|e| e.voice.is_empty());
        name.map(preset).unwrap_or_default().into_iter().for_each(|e| _ = self.add_sound_effect(e));
    }
    /// seconds its echoes go on after it
    pub fn tail(&self) -> f64 {
        self.sound_effects.iter().filter(|e| !e.off).map(|e| e.fx.tail()).fold(0.0, f64::max)
    }
    /// put a new effect on its sound, after the others
    pub fn add_sound_effect(&mut self, mut e: Effect) -> Id {
        e.id = self.sound_effects.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        let id = e.id;
        self.sound_effects.push(e);
        id
    }
}

/// clip gain goes this many dB up and down
pub const GAIN: f32 = 40.0;

impl Track {
    pub fn limit_sound(&mut self) {
        limit(&mut self.volume, 0.0, LOUDEST);
        limit(&mut self.pan, -1.0, 1.0);
        for v in [&mut self.place.back, &mut self.place.middle, &mut self.place.low] {
            limit(v, 0.0, 1.0);
        }
        limit_effects(&mut self.effects);
        self.duck.how.knobs().into_iter().for_each(|k| limit(k.v, k.min, k.max));
        self.sends.truncate(SENDS_MOST.most);
        for s in &mut self.sends {
            limit(&mut s.level.v, 0.0, LOUDEST);
        }
        self.anims_mut().for_each(Anim::tidy);
        if self.shown.is_some_and(|l| self.lane(l).is_none()) {
            self.shown = None;
        }
    }
}

/// Tracks and buses are both strips: the tracks first, then the buses.
impl Project {
    pub fn strips(&self) -> impl Iterator<Item = &Track> {
        self.tracks.iter().chain(&self.buses)
    }
    pub fn strip(&self, i: usize) -> Option<&Track> {
        self.tracks.get(i).or_else(|| self.buses.get(i.checked_sub(self.tracks.len())?))
    }
    pub fn strip_mut(&mut self, i: usize) -> Option<&mut Track> {
        let n = self.tracks.len();
        if i < n { self.tracks.get_mut(i) } else { self.buses.get_mut(i - n) }
    }
    pub fn bus(&self, id: Id) -> Option<usize> {
        self.buses.iter().position(|b| id != 0 && b.id == id)
    }
    pub fn add_bus(&mut self, name: &str) -> Id {
        let id = self.id();
        let n = self.buses.iter().filter(|b| b.name.starts_with(name)).count();
        let name = if n == 0 { name.into() } else { format!("{name} {}", n + 1) };
        self.buses.push(Track { id, ..Track::new(TrackKind::Audio, name) });
        id
    }
    /// what went into it goes to the main mix again
    pub fn remove_bus(&mut self, i: usize) {
        let id = self.buses.remove(i).id;
        for t in self.tracks.iter_mut().chain(&mut self.buses) {
            t.out = if t.out == id { 0 } else { t.out };
            t.sends.retain(|s| s.to != id);
            t.duck.by.retain(|d| *d != id);
        }
    }
    /// can sound get from bus `a` into bus `b`, a bus reaches itself
    pub fn reaches(&self, a: Id, b: Id) -> bool {
        a == b || self.bus(a).is_some_and(|i| self.buses[i].goes().any(|to| self.reaches(to, b)))
    }
    /// the buses strip `i` may feed without sound going round in a circle
    pub fn may_feed(&self, i: usize) -> Vec<Id> {
        let me = self.strip(i).filter(|_| i >= self.tracks.len()).map(|t| t.id);
        self.buses.iter().map(|b| b.id).filter(|b| me.is_none_or(|me| !self.reaches(*b, me))).collect()
    }
    /// buses in an order in which each one comes after all that feed it
    pub fn bus_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = vec![];
        while order.len() < self.buses.len() {
            let ready = |i: &usize| {
                !order.contains(i)
                    && self.buses.iter().enumerate().all(|(k, b)| order.contains(&k) || b.goes().all(|to| to != self.buses[*i].id))
            };
            let Some(next) = (0..self.buses.len()).find(ready) else { break };
            order.push(next);
        }
        order
    }
    /// drop ways that lead nowhere or in a circle
    pub(super) fn limit_buses(&mut self) {
        self.buses.truncate(BUSES_MOST.most);
        for b in &mut self.buses {
            b.clips.clear();
        }
        let ids: Vec<Id> = self.buses.iter().map(|b| b.id).collect();
        // put every way back only when it closes no circle
        for i in 0..self.tracks.len() + ids.len() {
            let t = self.strip_mut(i).unwrap();
            let (out, sends) = (std::mem::take(&mut t.out), std::mem::take(&mut t.sends));
            t.limit_sound();
            for s in sends {
                if self.may_feed(i).contains(&s.to) && !self.strip(i).unwrap().sends.iter().any(|x| x.to == s.to) {
                    self.strip_mut(i).unwrap().sends.push(s);
                }
            }
            if self.may_feed(i).contains(&out) {
                self.strip_mut(i).unwrap().out = out;
            }
            self.strip_mut(i).unwrap().limit_sound();
        }
    }
    /// does the way from this strip to bus `to`, or 0 for the main mix, carry sound while some strips are solo
    pub fn passes(&self, t: &Track, to: Id) -> bool {
        !self.strips().any(|t| t.solo) || self.carries(t) || self.needed(to)
    }
    /// solo itself, or fed by something that is
    fn carries(&self, t: &Track) -> bool {
        t.solo || (t.id != 0 && self.bus(t.id).is_some() && self.strips().any(|s| s.goes().any(|to| to == t.id) && self.carries(s)))
    }
    /// a solo bus wants all that comes in
    fn needed(&self, bus: Id) -> bool {
        self.bus(bus).is_some_and(|i| self.buses[i].solo || self.buses[i].goes().any(|to| self.needed(to)))
    }
}

impl Track {
    /// does it do anything to the sound of its clips
    pub(super) fn treats(&self) -> bool {
        let own =
            |t: &Track| (t.volume, t.pan, t.effects.clone(), t.out, t.sends.clone(), t.place, t.auto.clone(), t.mute, t.duck.by.clone());
        own(self) != own(&Track::new(self.kind, String::new()))
    }
    /// where its sound goes: its bus or 0 for the main mix, and its sends
    pub fn goes(&self) -> impl Iterator<Item = Id> {
        [self.out].into_iter().chain(self.sends.iter().map(|s| s.to))
    }
}

impl Project {
    /// does a clip bring sound of its own
    pub fn sounds(&self, c: &Clip) -> bool {
        !c.off && !c.muted && !c.freeze && self.media_of(c).is_some_and(|m| m.audio)
    }
    /// neither muted nor silenced by the solo of another track
    pub fn hears(&self, t: &Track) -> bool {
        !t.mute && t.goes().any(|to| self.passes(t, to))
    }
    /// the number others know this strip by
    pub fn track_id(&mut self, i: usize) -> Id {
        let new = self.id();
        let Some(t) = self.strip_mut(i) else { return 0 };
        if t.id == 0 {
            t.id = new;
        }
        t.id
    }
}
