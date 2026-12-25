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

/// Lower a track while others sound, for music under a voice.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Duck {
    /// the tracks to listen to, nothing happens when empty
    pub by: Vec<Id>,
    /// dB, negative
    pub amount: f32,
    /// seconds
    pub down: f32,
    pub up: f32,
}

impl Default for Duck {
    fn default() -> Self {
        Duck { by: vec![], amount: -12.0, down: 0.15, up: 0.6 }
    }
}

impl Duck {
    pub fn knobs(&mut self) -> Vec<Knob<'_>> {
        vec![
            knob(&mut self.amount, "By", -40.0, 0.0, " dB", false),
            knob(&mut self.down, "Goes down in", 0.01, 2.0, " s", true),
            knob(&mut self.up, "Comes back in", 0.05, 5.0, " s", true),
        ]
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Effect {
    /// bypassed
    #[serde(default)]
    pub off: bool,
    pub fx: Fx,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Fx {
    Eq(Eq),
    Compressor(Compressor),
    Gate(Gate),
    DeEsser(DeEsser),
    Reverb(Reverb),
    Delay(Delay),
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Band {
    pub on: bool,
    pub freq: f32,
    /// dB, the two cuts do not use it
    pub gain: f32,
    pub q: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    LowCut,
    LowShelf,
    Peak,
    HighShelf,
    HighCut,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Eq {
    pub bands: [Band; 6],
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Compressor {
    pub threshold: f32,
    pub ratio: f32,
    /// milliseconds
    pub attack: f32,
    pub release: f32,
    pub makeup: f32,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Gate {
    pub threshold: f32,
    /// dB while closed
    pub floor: f32,
    /// milliseconds
    pub attack: f32,
    pub hold: f32,
    pub release: f32,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DeEsser {
    pub freq: f32,
    pub threshold: f32,
    /// dB it takes away at most
    pub amount: f32,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Reverb {
    /// seconds until it is 60 dB lower
    pub decay: f32,
    /// milliseconds before it starts
    pub before: f32,
    /// Hz above which it dies away sooner
    pub tone: f32,
    pub mix: f32,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Delay {
    /// milliseconds
    pub time: f32,
    /// how much of every echo comes back
    pub feedback: f32,
    pub tone: f32,
    pub mix: f32,
    /// echoes jump from side to side
    pub sides: bool,
}

const fn band(on: bool, freq: f32, q: f32) -> Band {
    Band { on, freq, gain: 0.0, q }
}

impl Band {
    pub fn knobs(&mut self, shape: Shape) -> Vec<Knob<'_>> {
        let mut v = vec![knob(&mut self.freq, "Frequency", 20.0, 20000.0, " Hz", true)];
        if !matches!(shape, Shape::LowCut | Shape::HighCut) {
            v.push(knob(&mut self.gain, "Gain", -24.0, 24.0, " dB", false));
        }
        v.push(knob(&mut self.q, "Sharpness", 0.1, 10.0, "", true));
        v
    }
}

impl Eq {
    pub const SHAPES: [Shape; 6] = [Shape::LowCut, Shape::LowShelf, Shape::Peak, Shape::Peak, Shape::HighShelf, Shape::HighCut];
    pub const NAMES: [&'static str; 6] = ["Low cut", "Low", "Mid 1", "Mid 2", "High", "High cut"];
}
impl Default for Eq {
    fn default() -> Self {
        let flat = std::f32::consts::FRAC_1_SQRT_2;
        let bands = [
            band(false, 80.0, flat),
            band(true, 150.0, flat),
            band(true, 500.0, 1.0),
            band(true, 3000.0, 1.0),
            band(true, 8000.0, flat),
            band(false, 14000.0, flat),
        ];
        Eq { bands }
    }
}
impl Default for Compressor {
    fn default() -> Self {
        Compressor { threshold: -20.0, ratio: 3.0, attack: 10.0, release: 120.0, makeup: 0.0 }
    }
}
impl Compressor {
    const KNEE: f32 = 6.0;
    /// dB taken off a level that stays at `x` dB
    pub fn cut(&self, x: f32) -> f32 {
        let over = x - self.threshold;
        let slope = 1.0 - 1.0 / self.ratio;
        if over <= -Self::KNEE / 2.0 {
            0.0
        } else if over < Self::KNEE / 2.0 {
            slope * (over + Self::KNEE / 2.0).powi(2) / (2.0 * Self::KNEE)
        } else {
            slope * over
        }
    }
}
impl Default for Gate {
    fn default() -> Self {
        Gate { threshold: -45.0, floor: -60.0, attack: 1.0, hold: 80.0, release: 150.0 }
    }
}
impl Default for DeEsser {
    fn default() -> Self {
        DeEsser { freq: 6000.0, threshold: -30.0, amount: 8.0 }
    }
}
impl Default for Reverb {
    fn default() -> Self {
        Reverb { decay: 1.6, before: 12.0, tone: 6000.0, mix: 0.2 }
    }
}
impl Default for Delay {
    fn default() -> Self {
        Delay { time: 350.0, feedback: 0.35, tone: 5000.0, mix: 0.25, sides: false }
    }
}

/// One number of an effect: how it is shown and how far it goes.
pub struct Knob<'a> {
    pub v: &'a mut f32,
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub unit: &'static str,
    /// steps grow with the value, for frequencies and times
    pub log: bool,
}

fn knob<'a>(v: &'a mut f32, name: &'static str, min: f32, max: f32, unit: &'static str, log: bool) -> Knob<'a> {
    Knob { v, name, min, max, unit, log }
}

impl Fx {
    pub fn all() -> [Fx; 6] {
        [
            Fx::Eq(Eq::default()),
            Fx::Compressor(Compressor::default()),
            Fx::Gate(Gate::default()),
            Fx::DeEsser(DeEsser::default()),
            Fx::Reverb(Reverb::default()),
            Fx::Delay(Delay::default()),
        ]
    }
    pub fn name(&self) -> &'static str {
        match self {
            Fx::Eq(_) => "Equaliser",
            Fx::Compressor(_) => "Compressor",
            Fx::Gate(_) => "Gate",
            Fx::DeEsser(_) => "De-esser",
            Fx::Reverb(_) => "Reverb",
            Fx::Delay(_) => "Delay",
        }
    }
    pub fn hint(&self) -> &'static str {
        match self {
            Fx::Eq(_) => "Makes low, middle or high tones louder or quieter",
            Fx::Compressor(_) => "Evens out loud and quiet",
            Fx::Gate(_) => "Silences the noise between words",
            Fx::DeEsser(_) => "Softens sharp s sounds",
            Fx::Reverb(_) => "Puts the sound into a room",
            Fx::Delay(_) => "Echoes",
        }
    }
    pub fn knobs(&mut self) -> Vec<Knob<'_>> {
        match self {
            Fx::Eq(e) => e.bands.iter_mut().zip(Eq::SHAPES).flat_map(|(b, s)| b.knobs(s)).collect(),
            Fx::Compressor(c) => vec![
                knob(&mut c.threshold, "Threshold", -60.0, 0.0, " dB", false),
                knob(&mut c.ratio, "Ratio", 1.0, 20.0, " : 1", true),
                knob(&mut c.attack, "Attack", 0.1, 200.0, " ms", true),
                knob(&mut c.release, "Release", 5.0, 2000.0, " ms", true),
                knob(&mut c.makeup, "Make-up", 0.0, 24.0, " dB", false),
            ],
            Fx::Gate(g) => vec![
                knob(&mut g.threshold, "Opens at", -80.0, 0.0, " dB", false),
                knob(&mut g.floor, "Closed", -80.0, 0.0, " dB", false),
                knob(&mut g.attack, "Attack", 0.1, 100.0, " ms", true),
                knob(&mut g.hold, "Hold", 1.0, 1000.0, " ms", true),
                knob(&mut g.release, "Release", 5.0, 2000.0, " ms", true),
            ],
            Fx::DeEsser(d) => vec![
                knob(&mut d.freq, "Above", 2000.0, 12000.0, " Hz", true),
                knob(&mut d.threshold, "Threshold", -60.0, 0.0, " dB", false),
                knob(&mut d.amount, "At most", 0.0, 24.0, " dB", false),
            ],
            Fx::Reverb(r) => vec![
                knob(&mut r.decay, "Length", 0.2, 10.0, " s", true),
                knob(&mut r.before, "Starts after", 0.0, 100.0, " ms", false),
                knob(&mut r.tone, "Brightness", 500.0, 16000.0, " Hz", true),
                knob(&mut r.mix, "Mix", 0.0, 1.0, "%", false),
            ],
            Fx::Delay(d) => vec![
                knob(&mut d.time, "Time", 10.0, 2000.0, " ms", true),
                knob(&mut d.feedback, "Repeats", 0.0, 0.95, "%", false),
                knob(&mut d.tone, "Brightness", 500.0, 16000.0, " Hz", true),
                knob(&mut d.mix, "Mix", 0.0, 1.0, "%", false),
            ],
        }
    }
}

pub const PRESETS: [&str; 6] = ["Voice clear", "Voice warm", "Radio", "Phone", "Hall", "Music under voice"];

/// the effects of a preset, none for an unknown name
pub fn preset(name: &str) -> Vec<Effect> {
    let eq = |set: &[(usize, f32, f32)]| {
        let mut e = Eq::default();
        for &(i, freq, gain) in set {
            e.bands[i] = Band { on: true, freq, gain, ..e.bands[i] };
        }
        Fx::Eq(e)
    };
    let comp = |threshold, ratio, makeup| Fx::Compressor(Compressor { threshold, ratio, makeup, ..Default::default() });
    let list = match name {
        "Voice clear" => vec![
            eq(&[(0, 90.0, 0.0), (2, 300.0, -3.0), (3, 3500.0, 3.0), (4, 9000.0, 2.0)]),
            Fx::DeEsser(DeEsser::default()),
            comp(-22.0, 3.0, 5.0),
        ],
        "Voice warm" => vec![
            eq(&[(0, 60.0, 0.0), (1, 180.0, 3.0), (2, 400.0, -2.0), (3, 3000.0, 1.0), (4, 9000.0, -1.5)]),
            Fx::DeEsser(DeEsser::default()),
            comp(-24.0, 2.5, 5.0),
        ],
        "Radio" => vec![eq(&[(0, 100.0, 0.0), (1, 160.0, 4.0), (2, 450.0, -4.0), (3, 4000.0, 4.0)]), comp(-30.0, 6.0, 12.0)],
        "Phone" => {
            vec![eq(&[(0, 400.0, 0.0), (1, 300.0, -18.0), (3, 1700.0, 6.0), (4, 3800.0, -18.0), (5, 3200.0, 0.0)]), comp(-24.0, 5.0, 6.0)]
        }
        "Hall" => vec![Fx::Reverb(Reverb { decay: 2.8, before: 25.0, tone: 5000.0, mix: 0.3 })],
        "Music under voice" => vec![eq(&[(2, 900.0, -2.0), (3, 2500.0, -4.0)])],
        _ => vec![],
    };
    list.into_iter().map(|fx| Effect { off: false, fx }).collect()
}

/// numbers from a file may be anything
fn limit(v: &mut f32, min: f32, max: f32) {
    *v = if v.is_nan() { min } else { v.clamp(min, max) };
}

impl Master {
    pub fn limit(&mut self) {
        limit(&mut self.volume, 0.0, LOUDEST);
        limit(&mut self.ceiling, -20.0, 0.0);
        limit(&mut self.target, -40.0, -5.0);
    }
}

impl Track {
    pub fn limit_sound(&mut self) {
        limit(&mut self.volume, 0.0, LOUDEST);
        limit(&mut self.pan, -1.0, 1.0);
        self.effects.truncate(32);
        let all = self.effects.iter_mut().flat_map(|e| e.fx.knobs()).chain(self.duck.knobs());
        all.for_each(|k| limit(k.v, k.min, k.max));
    }
}

impl Project {
    /// does a clip bring sound of its own
    pub fn sounds(&self, c: &Clip) -> bool {
        !c.muted && !c.freeze && self.media_of(c).is_some_and(|m| m.audio)
    }
    /// neither muted nor silenced by the solo of another track
    pub fn hears(&self, t: &Track) -> bool {
        !t.mute && (t.solo || !self.tracks.iter().any(|t| t.solo))
    }
    /// the number other tracks know this one by
    pub fn track_id(&mut self, i: usize) -> Id {
        if self.tracks[i].id == 0 {
            self.tracks[i].id = self.id();
        }
        self.tracks[i].id
    }
}
