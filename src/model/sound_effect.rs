//! What an effect on a track, a bus or a clip can be set to. How it sounds is in `audio/`.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// An effect on sound. The settings are plain numbers in `fx`, with a line in `lines` for those that change over time.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Effect {
    /// different from the others on the same clip
    #[serde(default)]
    pub id: Id,
    /// bypassed
    #[serde(default)]
    pub off: bool,
    pub fx: Fx,
    /// by `Value::key`, counts instead of the number in `fx`
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lines: BTreeMap<String, Anim>,
    /// belongs to this ready-made voice, and goes when another one is chosen
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub voice: String,
}

impl Effect {
    pub fn new(fx: Fx) -> Effect {
        Effect { id: 0, off: false, fx, lines: BTreeMap::new(), voice: String::new() }
    }
    /// the settings at a moment, in frames
    pub fn at(&self, t: f64) -> Fx {
        let mut fx = self.fx;
        if !self.lines.is_empty() {
            for k in fx.knobs() {
                if let Some(a) = self.lines.get(k.key) {
                    *k.v = a.at(t).clamp(k.min, k.max);
                }
            }
        }
        fx
    }
    /// the plain number of a setting
    pub fn plain(&self, key: &str) -> Option<f32> {
        self.fx.clone().knobs().into_iter().find(|k| k.key == key).map(|k| *k.v)
    }
    /// a plain number again, without a line
    pub fn set_plain(&mut self, key: &str, v: f32) {
        self.lines.remove(key);
        self.fx.knobs().into_iter().filter(|k| k.key == key).for_each(|k| *k.v = v);
    }
    /// every setting of an effect on a clip, for lists
    pub fn slots(&self) -> Vec<Slot> {
        self.fx.clone().knobs().iter().map(|k| Slot::Sound(self.id, k.of)).collect()
    }
    /// the line of a setting, made when it is not there
    pub fn line(&mut self, key: &str) -> Option<&mut Anim> {
        let v = self.plain(key)?;
        Some(self.lines.entry(key.into()).or_insert_with(|| Anim { v, ..Default::default() }))
    }
    /// take over what was changed in settings that showed frame `t`: numbers with a line get a key there
    pub fn take(&mut self, mut new: Fx, t: i64) {
        let mut old = self.at(t as f64);
        let was: Vec<f32> = old.knobs().iter().map(|k| *k.v).collect();
        let mut plain = self.fx;
        for ((k, was), plain) in new.knobs().into_iter().zip(was).zip(plain.knobs()) {
            if let Some(a) = self.lines.get_mut(k.key) {
                if *k.v != was {
                    a.set(t, *k.v);
                }
                *k.v = *plain.v;
            }
        }
        self.fx = new;
    }
    pub(super) fn limit(&mut self) {
        // a line without keys is only a number
        for k in self.fx.knobs() {
            if let Some(a) = self.lines.get(k.key).filter(|a| a.keys.is_empty()) {
                *k.v = a.v;
            }
            limit(k.v, k.min, k.max);
        }
        let known: Vec<&str> = self.fx.clone().knobs().iter().map(|k| k.key).collect();
        self.lines.retain(|k, a| known.contains(&&**k) && !a.keys.is_empty());
        self.lines.values_mut().for_each(Anim::tidy);
        if let Fx::Noise(Noise { profile, .. }) | Fx::Enhance(Enhance { profile, .. }) = &mut self.fx {
            profile.0.iter_mut().flatten().for_each(|v| limit(v, Profile::NONE, 0.0));
        }
        if let Fx::Enhance(e) = &mut self.fx {
            limit(&mut e.hum, 0.0, 70.0);
            limit(&mut e.voice, -80.0, 0.0);
        }
        if let Fx::Declip(Declip { cut, .. }) | Fx::Enhance(Enhance { cut, .. }) = &mut self.fx {
            limit(&mut cut.up, 0.0, 200.0);
            limit(&mut cut.down, 0.0, 200.0);
            limit(&mut cut.soft, 0.0, 1.0);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Fx {
    Eq(Eq),
    Compressor(Compressor),
    Gate(Gate),
    DeEsser(DeEsser),
    Reverb(Reverb),
    Delay(Delay),
    Expander(Expander),
    Transients(Transients),
    Exciter(Exciter),
    Width(Width),
    Chorus(Chorus),
    Flanger(Flanger),
    Phaser(Phaser),
    Tremolo(Tremolo),
    Distortion(Distortion),
    Voice(Voice),
    Noise(Noise),
    Hum(Hum),
    Clicks(Clicks),
    Mouth(Mouth),
    Echo(Echo),
    Wind(Wind),
    Enhance(Enhance),
    Declip(Declip),
    Isolate(Isolate),
    Aged(Aged),
}

/// One number of an effect and what it is.
pub struct Knob<'a> {
    pub v: &'a mut f32,
    pub of: &'static Value,
}

impl std::ops::Deref for Knob<'_> {
    type Target = Value;
    fn deref(&self) -> &Value {
        self.of
    }
}

impl Value {
    /// a number of a sound effect. `unit` "%" shows a share of 1.
    pub(super) const fn sound(
        key: &'static str,
        name: &'static str,
        min: f32,
        max: f32,
        default: f32,
        unit: &'static str,
        scale: Scale,
    ) -> Value {
        let show = if let [b'%'] = unit.as_bytes() { 100.0 } else { 1.0 };
        Value { unit, show, scale, ..Value::number(key, name, min, max, default) }
    }
}

/// The numbers of an effect in one table: field, start value, name, from, to, unit, and `log` when steps grow with the
/// value. Behind `and` stands what is not a number.
macro_rules! settings {
    ($(#[$doc:meta])* $name:ident { $($(#[$d:meta])* $f:ident = $v:expr, $label:literal, $min:expr, $max:expr, $unit:literal $(, $log:ident)?;)* } $(and { $($(#[$xd:meta])* $x:ident: $t:ty = $xv:expr),* $(,)? })?) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
        #[serde(default)]
        pub struct $name {
            $($(#[$d])* pub $f: f32,)*
            $($($(#[$xd])* pub $x: $t,)*)?
        }
        impl Default for $name {
            fn default() -> Self {
                $name { $($f: $v,)* $($($x: $xv,)*)? }
            }
        }
        impl $name {
            pub fn knobs(&mut self) -> Vec<Knob<'_>> {
                static VALUES: &[Value] =
                    &[$(Value::sound(stringify!($f), $label, $min, $max, $v, $unit, settings!(@ $($log)?))),*];
                [$(&mut self.$f),*].into_iter().zip(VALUES).map(|(v, of)| Knob { v, of }).collect()
            }
        }
    };
    (@ log) => { Scale::Log };
    (@) => { Scale::Even };
}
pub(super) use settings;

/// sorts an effect can be of, with their names
macro_rules! sorts {
    ($(#[$doc:meta])* $name:ident { $($v:ident = $label:literal),* }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
        pub enum $name {
            #[default]
            $($v),*
        }
        impl $name {
            const ALL: &[$name] = &[$($name::$v),*];
            const NAMES: &[&str] = &[$($label),*];
        }
    };
}

// equaliser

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

const fn band(on: bool, freq: f32, q: f32) -> Band {
    Band { on, freq, gain: 0.0, q }
}

/// frequency, gain and sharpness of one band
macro_rules! bands {
    ($($key:literal $name:literal $freq:literal $q:expr;)*) => {
        [$([
            Value::sound(concat!($key, "_freq"), concat!($name, " frequency"), 20.0, 20000.0, $freq, " Hz", Scale::Log),
            Value::sound(concat!($key, "_gain"), concat!($name, " gain"), -24.0, 24.0, 0.0, " dB", Scale::Even),
            Value::sound(concat!($key, "_q"), concat!($name, " sharpness"), 0.1, 10.0, $q, "", Scale::Log),
        ]),*]
    };
}
const FLAT: f32 = std::f32::consts::FRAC_1_SQRT_2;
static BANDS: [[Value; 3]; 6] = bands! {
    "lowcut" "Low cut" 80.0 FLAT;
    "low" "Low" 150.0 FLAT;
    "mid1" "Mid 1" 500.0 1.0;
    "mid2" "Mid 2" 3000.0 1.0;
    "high" "High" 8000.0 FLAT;
    "highcut" "High cut" 14000.0 FLAT;
};

impl Eq {
    pub const SHAPES: [Shape; 6] = [Shape::LowCut, Shape::LowShelf, Shape::Peak, Shape::Peak, Shape::HighShelf, Shape::HighCut];
    pub const NAMES: [&'static str; 6] = ["Low cut", "Low", "Mid 1", "Mid 2", "High", "High cut"];

    /// the numbers of one band
    pub fn band_knobs(&mut self, i: usize) -> Vec<Knob<'_>> {
        self.knobs().into_iter().filter(|k| BANDS[i].contains(k.of)).collect()
    }
    fn knobs(&mut self) -> Vec<Knob<'_>> {
        let mut all = vec![];
        for (i, b) in self.bands.iter_mut().enumerate() {
            let cut = matches!(Eq::SHAPES[i], Shape::LowCut | Shape::HighCut);
            let of = &BANDS[i];
            all.push(Knob { v: &mut b.freq, of: &of[0] });
            if !cut {
                all.push(Knob { v: &mut b.gain, of: &of[1] });
            }
            all.push(Knob { v: &mut b.q, of: &of[2] });
        }
        all
    }

    /// flat but for these bands: number, frequency, gain
    pub fn with(set: &[(usize, f32, f32)]) -> Eq {
        let mut e = Eq::default();
        for &(i, freq, gain) in set {
            e.bands[i] = Band { on: true, freq, gain, ..e.bands[i] };
        }
        e
    }
}

impl Default for Eq {
    fn default() -> Self {
        let bands = [
            band(false, 80.0, FLAT),
            band(true, 150.0, FLAT),
            band(true, 500.0, 1.0),
            band(true, 3000.0, 1.0),
            band(true, 8000.0, FLAT),
            band(false, 14000.0, FLAT),
        ];
        Eq { bands }
    }
}

// levels

settings!(Compressor {
    threshold = -20.0, "Threshold", -60.0, 0.0, " dB";
    ratio = 3.0, "Ratio", 1.0, 20.0, " : 1", log;
    /// milliseconds
    attack = 10.0, "Attack", 0.1, 200.0, " ms", log;
    release = 120.0, "Release", 5.0, 2000.0, " ms", log;
    makeup = 0.0, "Make-up", 0.0, 24.0, " dB";
});

/// half of the bend is below the threshold, half above
const KNEE: f32 = 6.0;

fn bend(over: f32, slope: f32) -> f32 {
    if over <= -KNEE / 2.0 {
        0.0
    } else if over < KNEE / 2.0 {
        slope * (over + KNEE / 2.0).powi(2) / (2.0 * KNEE)
    } else {
        slope * over
    }
}

impl Compressor {
    /// dB taken off a level that stays at `x` dB
    pub fn cut(&self, x: f32) -> f32 {
        bend(x - self.threshold, 1.0 - 1.0 / self.ratio)
    }
}

settings!(Gate {
    threshold = -45.0, "Opens at", -80.0, 0.0, " dB";
    /// dB while closed
    floor = -60.0, "Closed", -80.0, 0.0, " dB";
    /// milliseconds
    attack = 1.0, "Attack", 0.1, 100.0, " ms", log;
    hold = 80.0, "Hold", 1.0, 1000.0, " ms", log;
    release = 150.0, "Release", 5.0, 2000.0, " ms", log;
});

settings!(
    /// a gentle gate: the further below the threshold, the more it takes off
    Expander {
        threshold = -40.0, "Below", -80.0, 0.0, " dB";
        ratio = 2.0, "Ratio", 1.0, 10.0, " : 1", log;
        attack = 3.0, "Attack", 0.1, 100.0, " ms", log;
        release = 150.0, "Release", 5.0, 2000.0, " ms", log;
        most = 24.0, "At most", 0.0, 60.0, " dB";
    }
);

impl Expander {
    /// dB taken off a level that stays at `x` dB
    pub fn cut(&self, x: f32) -> f32 {
        bend(self.threshold - x, self.ratio - 1.0).min(self.most)
    }
}

settings!(DeEsser {
    freq = 6000.0, "Above", 2000.0, 12000.0, " Hz", log;
    threshold = -30.0, "Threshold", -60.0, 0.0, " dB";
    /// dB it takes away at most
    amount = 8.0, "At most", 0.0, 24.0, " dB";
});

settings!(Transients {
    attack = 6.0, "Hits", -15.0, 15.0, " dB";
    sustain = 0.0, "What rings on", -15.0, 15.0, " dB";
});

// tone

sorts!(Dirt { Soft = "Soft", Hard = "Hard", Tube = "Tube", Crush = "Bit crusher" });
settings!(Distortion {
    drive = 18.0, "Drive", 0.0, 48.0, " dB";
    tone = 8000.0, "Brightness", 500.0, 20000.0, " Hz", log;
    level = -6.0, "Loudness", -30.0, 12.0, " dB";
    mix = 1.0, "Mix", 0.0, 1.0, "%";
    /// only the bit crusher uses the last two
    bits = 6.0, "Bits", 2.0, 16.0, "";
    rate = 12000.0, "Sample rate", 1000.0, 48000.0, " Hz", log;
} and { kind: Dirt = Dirt::Soft });

settings!(
    /// a worn cassette or an old record
    Aged {
        /// all the others are what there is of them at full age
        age = 0.6, "How old", 0.0, 1.0, "%";
        slow = 0.35, "Slow wobble", 0.0, 1.0, "%";
        fast = 0.35, "Fast wobble", 0.0, 1.0, "%";
        dull = 0.5, "Lost highs", 0.0, 1.0, "%";
        drive = 0.5, "Drive", 0.0, 1.0, "%";
        hiss = 0.4, "Hiss", 0.0, 1.0, "%";
        crackle = 0.0, "Crackle", 0.0, 1.0, "%";
        drops = 0.2, "Dropouts", 0.0, 1.0, "%";
        room = 0.0, "Room", 0.0, 1.0, "%";
    }
);

settings!(Exciter {
    freq = 3500.0, "Above", 1000.0, 10000.0, " Hz", log;
    drive = 18.0, "Drive", 0.0, 40.0, " dB";
    mix = 0.25, "Mix", 0.0, 1.0, "%";
});

settings!(Width {
    /// 0 mono, 1 as it is, 2 only what differs is doubled
    width = 1.4, "Width", 0.0, 2.0, "%";
    bass = 120.0, "Bass stays in the middle below", 20.0, 500.0, " Hz", log;
});

// space

sorts!(Space { Hall = "Hall", Plate = "Plate", Room = "Room" });
settings!(Reverb {
    /// seconds until it is 60 dB lower
    decay = 1.6, "Length", 0.2, 10.0, " s", log;
    /// milliseconds before it starts
    before = 12.0, "Starts after", 0.0, 100.0, " ms";
    /// Hz above which it dies away sooner
    tone = 6000.0, "Brightness", 500.0, 16000.0, " Hz", log;
    mix = 0.2, "Mix", 0.0, 1.0, "%";
} and { kind: Space = Space::Hall });

settings!(Delay {
    /// milliseconds
    time = 350.0, "Time", 10.0, 2000.0, " ms", log;
    /// how much of every echo comes back
    feedback = 0.35, "Repeats", 0.0, 0.95, "%";
    tone = 5000.0, "Brightness", 500.0, 16000.0, " Hz", log;
    mix = 0.25, "Mix", 0.0, 1.0, "%";
} and {
    /// echoes jump from side to side
    sides: bool = false
});

// movement

settings!(Chorus {
    rate = 0.8, "Speed", 0.02, 10.0, " Hz", log;
    depth = 3.0, "Depth", 0.0, 10.0, " ms";
    delay = 18.0, "Delay", 10.0, 40.0, " ms";
    mix = 0.5, "Mix", 0.0, 1.0, "%";
});
settings!(Flanger {
    rate = 0.25, "Speed", 0.02, 10.0, " Hz", log;
    depth = 2.0, "Depth", 0.0, 5.0, " ms";
    delay = 0.5, "Delay", 0.1, 10.0, " ms", log;
    feedback = 0.5, "Feedback", -0.95, 0.95, "%";
    mix = 0.5, "Mix", 0.0, 1.0, "%";
});
settings!(Phaser {
    rate = 0.4, "Speed", 0.02, 10.0, " Hz", log;
    /// octaves up and down
    depth = 1.5, "Depth", 0.0, 3.0, " oct";
    freq = 900.0, "Around", 100.0, 5000.0, " Hz", log;
    feedback = 0.4, "Feedback", 0.0, 0.95, "%";
    mix = 0.5, "Mix", 0.0, 1.0, "%";
});
settings!(Tremolo {
    rate = 5.0, "Speed", 0.05, 20.0, " Hz", log;
    depth = 0.6, "Depth", 0.0, 1.0, "%";
    /// 1: one side is loud while the other is quiet
    sides = 0.0, "From side to side", 0.0, 1.0, "%";
});

// voice

sorts!(Speech { Natural = "Natural", Robot = "Robot", Whisper = "Whisper" });
settings!(
    /// pitch and the size of the throat, apart from each other
    Voice {
        pitch = 0.0, "Pitch", -24.0, 24.0, " st";
        formant = 0.0, "Throat", -12.0, 12.0, " st";
    } and { kind: Speech = Speech::Natural }
);

// cleaning

/// How loud the noise is in 64 bands, in dB of a full scale sine.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Profile(pub [[f32; 32]; 2]);

impl Default for Profile {
    fn default() -> Self {
        Profile([[Self::NONE; 32]; 2])
    }
}

impl Profile {
    const NONE: f32 = -200.0;
    pub const BANDS: usize = 64;
    pub fn known(&self) -> bool {
        self.0.iter().flatten().any(|v| *v > Self::NONE)
    }
    pub fn get(&self, band: usize) -> f32 {
        self.0[band / 32][band % 32]
    }
    /// the middle of a band in Hz: even steps below some 700 Hz, even ratios above, like the ear
    pub fn freq(band: f32) -> f32 {
        700.0 * ((band + 0.5) * 0.0535).exp_m1()
    }
    /// the opposite of `freq`
    pub fn band(freq: f32) -> f32 {
        (freq / 700.0).ln_1p() / 0.0535 - 0.5
    }
}

settings!(Noise {
    amount = 15.0, "Take off", 0.0, 40.0, " dB";
    /// dB added to what was learned
    more = 0.0, "Sensitivity", -12.0, 12.0, " dB";
} and { profile: Profile = Profile::default() });

settings!(
    /// leaves only voices, it knows them without listening first
    Isolate { amount = 30.0, "Take off", 0.0, 40.0, " dB"; }
);

/// The level at which the tops of a recording were cut off, 0 where they were not.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Cut {
    pub up: f32,
    pub down: f32,
    /// How far the plateaus go up and down, as a share. MP3 and AAC leave them rough.
    pub soft: f32,
}

impl Cut {
    pub fn known(&self) -> bool {
        self.up > 0.0 || self.down > 0.0
    }
}

settings!(
    /// draws the tops again that were cut off
    Declip {
        amount = 1.0, "Amount", 0.0, 1.0, "%";
        /// new tops are higher than the old ones, without the limiter they need room
        level = 0.0, "Level", -24.0, 0.0, " dB";
    } and {
        cut: Cut = Cut::default(),
        /// it was looked for
        found: bool = false,
    }
);

settings!(Hum {
    freq = 50.0, "Hum", 40.0, 70.0, " Hz";
    tones = 12.0, "Overtones", 0.0, 24.0, "";
    amount = 40.0, "Take off", 0.0, 60.0, " dB";
} and {
    /// the frequency was looked for in the sound
    found: bool = false
});

settings!(Clicks {
    amount = 0.5, "Sensitivity", 0.0, 1.0, "%";
    longest = 2.0, "Longest click", 0.1, 5.0, " ms", log;
});
settings!(Mouth { amount = 0.5, "Sensitivity", 0.0, 1.0, "%"; });
settings!(Echo {
    amount = 0.6, "Take off", 0.0, 1.0, "%";
    length = 0.6, "Length of the echo", 0.1, 3.0, " s", log;
});
settings!(Wind {
    amount = 0.7, "Take off", 0.0, 1.0, "%";
    freq = 90.0, "Rumble below", 30.0, 300.0, " Hz", log;
});

settings!(
    /// a whole chain for speech behind one number
    Enhance {
        amount = 0.7, "Amount", 0.0, 1.0, "%";
        target = -16.0, "Loudness", -30.0, -8.0, " LUFS";
        /// dB that bring the speech to the target, measured
        gain = 0.0, "Level", -30.0, 40.0, " dB";
    } and {
        profile: Profile = Profile::default(),
        /// 0 for none
        hum: f32 = 0.0,
        /// LUFS of the voice as it was recorded
        voice: f32 = -20.0,
        /// where it was cut off because it was too loud
        cut: Cut = Cut::default(),
    }
);

impl Enhance {
    /// the effects it is made of
    pub fn chain(&self) -> Vec<Fx> {
        let a = self.amount;
        let mut all = vec![
            Fx::Hum(Hum {
                freq: self.hum.max(40.0),
                amount: if self.hum > 0.0 { 40.0 * a } else { 0.0 },
                found: true,
                ..Default::default()
            }),
            Fx::Noise(Noise { amount: 18.0 * a, more: 0.0, profile: self.profile }),
            Fx::Eq(Eq::with(&[(0, 20.0 + 60.0 * a, 0.0), (1, 180.0, a), (2, 350.0, -3.0 * a), (3, 3500.0, 2.5 * a), (4, 9000.0, 2.0 * a)])),
            Fx::DeEsser(DeEsser { threshold: self.voice - 12.0, amount: 6.0 * a, ..Default::default() }),
            Fx::Compressor(Compressor {
                threshold: self.voice - 2.0,
                ratio: 1.0 + 2.0 * a,
                attack: 8.0,
                release: 140.0,
                makeup: self.gain * a,
            }),
        ];
        // it takes time, so only where there is something to repair
        if self.cut.known() {
            all.insert(0, Fx::Declip(Declip { amount: (a * 2.0).min(1.0), cut: self.cut, found: true, ..Default::default() }));
        }
        all
    }
}

// all of them

/// the menu of effects in groups, plain names first
pub const GROUPS: [(&str, &[&str]); 6] = [
    ("Loudness", &["Compressor", "Gate", "Expander", "De-esser", "Transient shaper"]),
    ("Tone", &["Equaliser", "Exciter", "Distortion", "Old recording"]),
    ("Space", &["Reverb", "Delay", "Stereo width"]),
    ("Movement", &["Chorus", "Flanger", "Phaser", "Tremolo"]),
    ("Voice", &["Enhance voice", "Voice changer"]),
    (
        "Clean up",
        &[
            "Remove noise",
            "Isolate voice",
            "Remove hum",
            "Remove clicks",
            "Mouth noise",
            "Less echo",
            "Wind and rumble",
            "Repair distortion",
        ],
    ),
];

macro_rules! every {
    ($($v:ident, $name:literal, $hint:literal;)*) => {
        impl Fx {
            pub fn all() -> Vec<Fx> {
                vec![$(Fx::$v($v::default())),*]
            }
            pub fn name(&self) -> &'static str {
                match self { $(Fx::$v(_) => $name),* }
            }
            pub fn hint(&self) -> &'static str {
                match self { $(Fx::$v(_) => $hint),* }
            }
        }
    };
}

every! {
    Eq, "Equaliser", "Makes low, middle or high tones louder or quieter";
    Compressor, "Compressor", "Evens out loud and quiet";
    Gate, "Gate", "Silences the noise between words";
    DeEsser, "De-esser", "Softens sharp s sounds";
    Reverb, "Reverb", "Puts the sound into a room";
    Delay, "Delay", "Echoes";
    Expander, "Expander", "Makes quiet parts quieter, softer than a gate";
    Transients, "Transient shaper", "Makes drums and hits snappier or softer";
    Exciter, "Exciter", "Adds sparkle: new overtones above the voice";
    Width, "Stereo width", "Wider or narrower between left and right";
    Chorus, "Chorus", "Sounds like several at once";
    Flanger, "Flanger", "A sweeping, metallic whoosh";
    Phaser, "Phaser", "A soft sweep through the tones";
    Tremolo, "Tremolo", "Louder and quieter in a steady beat, or from side to side";
    Distortion, "Distortion", "Rough and loud: soft, hard, tube or bit crusher";
    Aged, "Old recording", "Like a worn cassette or an old record: wobble, hiss, crackle";
    Voice, "Voice changer", "Deeper, higher, robot, whisper";
    Noise, "Remove noise", "Takes away hiss and steady noise, after listening to it. Music stays too";
    Isolate, "Isolate voice", "Leaves only the voice: keys, traffic and fans get far quieter. Not for music, that suffers";
    Hum, "Remove hum", "Takes away the hum of mains power and its overtones";
    Clicks, "Remove clicks", "Repairs clicks, pops and crackle";
    Mouth, "Mouth noise", "Takes away small smacks and clicks of the mouth";
    Echo, "Less echo", "Makes a voice in an empty room sound closer";
    Wind, "Wind and rumble", "Takes away wind in the microphone, steps and rumble";
    Enhance, "Enhance voice", "One click: less noise, clearer, even and loud enough";
    Declip, "Repair distortion", "For recordings that were too loud: draws the tops of the wave again that were cut off";
}

impl Fx {
    /// Does it do the same to two sounds together as to each of them alone? What listens to how loud a sound is does not.
    pub fn adds_up(&self) -> bool {
        use Fx::*;
        matches!(self, Eq(_) | Reverb(_) | Delay(_) | Width(_) | Chorus(_) | Flanger(_) | Phaser(_) | Tremolo(_))
    }
    pub fn by_name(name: &str) -> Option<Fx> {
        Fx::all().into_iter().find(|f| f.name() == name)
    }
    pub fn knobs(&mut self) -> Vec<Knob<'_>> {
        match self {
            Fx::Eq(x) => x.knobs(),
            Fx::Compressor(x) => x.knobs(),
            Fx::Gate(x) => x.knobs(),
            Fx::DeEsser(x) => x.knobs(),
            Fx::Reverb(x) => x.knobs(),
            Fx::Delay(x) => x.knobs(),
            Fx::Expander(x) => x.knobs(),
            Fx::Transients(x) => x.knobs(),
            Fx::Exciter(x) => x.knobs(),
            Fx::Width(x) => x.knobs(),
            Fx::Chorus(x) => x.knobs(),
            Fx::Flanger(x) => x.knobs(),
            Fx::Phaser(x) => x.knobs(),
            Fx::Tremolo(x) => x.knobs(),
            Fx::Distortion(x) => x.knobs(),
            Fx::Voice(x) => x.knobs(),
            Fx::Noise(x) => x.knobs(),
            Fx::Hum(x) => x.knobs(),
            Fx::Clicks(x) => x.knobs(),
            Fx::Mouth(x) => x.knobs(),
            Fx::Echo(x) => x.knobs(),
            Fx::Wind(x) => x.knobs(),
            Fx::Enhance(x) => x.knobs(),
            Fx::Declip(x) => x.knobs(),
            Fx::Isolate(x) => x.knobs(),
            Fx::Aged(x) => x.knobs(),
        }
    }
    /// what sorts of this effect there are, and which it is
    pub fn sorts(&self) -> Option<(&'static [&'static str], usize)> {
        fn of<T: PartialEq>(all: &[T], names: &'static [&'static str], now: &T) -> Option<(&'static [&'static str], usize)> {
            Some((names, all.iter().position(|x| x == now)?))
        }
        match self {
            Fx::Distortion(d) => of(Dirt::ALL, Dirt::NAMES, &d.kind),
            Fx::Reverb(r) => of(Space::ALL, Space::NAMES, &r.kind),
            Fx::Voice(v) => of(Speech::ALL, Speech::NAMES, &v.kind),
            _ => None,
        }
    }
    pub fn set_sort(&mut self, i: usize) {
        match self {
            Fx::Distortion(d) => d.kind = Dirt::ALL[i],
            Fx::Reverb(r) => r.kind = Space::ALL[i],
            Fx::Voice(v) => v.kind = Speech::ALL[i],
            _ => {}
        }
    }
    /// seconds it goes on after the sound before it is over, 0 for all but echoes
    pub fn tail(&self) -> f64 {
        match self {
            Fx::Reverb(r) if r.mix > 0.0 => r.decay as f64,
            // until the repeats are 60 dB lower
            Fx::Delay(d) if d.mix > 0.0 => (d.time as f64 * 0.001 * (1.0 + 3.0 / -(d.feedback.max(0.001) as f64).log10())).min(15.0),
            _ => 0.0,
        }
    }
    /// is there something to hear when nothing comes in
    pub fn speaks(&self) -> bool {
        matches!(self, Fx::Aged(t) if t.age > 0.0 && (t.hiss > 0.0 || t.crackle > 0.0))
    }
    /// does it have to hear the sound once before it can work
    pub fn unlearned(&self) -> bool {
        match self {
            Fx::Noise(n) => !n.profile.known(),
            Fx::Hum(h) => !h.found,
            Fx::Enhance(e) => !e.profile.known(),
            Fx::Declip(d) => !d.found,
            _ => false,
        }
    }
}

impl Fx {
    /// take over what another one learned from the sound, and nothing else
    pub fn learn_from(&mut self, new: &Fx) {
        match (self, new) {
            (Fx::Noise(a), Fx::Noise(b)) => a.profile = b.profile,
            (Fx::Hum(a), Fx::Hum(b)) => (a.freq, a.amount, a.found) = (b.freq, b.amount, b.found),
            (Fx::Enhance(a), Fx::Enhance(b)) => (a.profile, a.hum, a.voice, a.gain, a.cut) = (b.profile, b.hum, b.voice, b.gain, b.cut),
            (Fx::Declip(a), Fx::Declip(b)) => (a.cut, a.found) = (b.cut, b.found),
            _ => {}
        }
    }

    /// what was learned from a sound that is so many dB louder now
    pub(super) fn louder(&mut self, db: f32) {
        let shift =
            |p: &mut Profile| p.0.iter_mut().flatten().filter(|v| **v > Profile::NONE).for_each(|v| *v = (*v + db).clamp(-199.0, 0.0));
        let scale = |c: &mut Cut| (c.up, c.down) = (c.up * from_db(db), c.down * from_db(db));
        match self {
            Fx::Noise(n) => shift(&mut n.profile),
            Fx::Declip(d) => scale(&mut d.cut),
            Fx::Enhance(e) => {
                shift(&mut e.profile);
                scale(&mut e.cut);
                e.voice += db;
            }
            _ => {}
        }
    }

    /// settings to start from
    pub fn presets(&self) -> Vec<(&'static str, Fx)> {
        let eq = |set: &[(usize, f32, f32)]| Fx::Eq(Eq::with(set));
        let comp = |threshold, ratio, attack, release, makeup| Fx::Compressor(Compressor { threshold, ratio, attack, release, makeup });
        let gate = |threshold, floor, hold, release| Fx::Gate(Gate { threshold, floor, attack: 1.0, hold, release });
        let expand = |threshold, ratio, most| Fx::Expander(Expander { threshold, ratio, most, ..Default::default() });
        let ess = |freq, threshold, amount| Fx::DeEsser(DeEsser { freq, threshold, amount });
        let hits = |attack, sustain| Fx::Transients(Transients { attack, sustain });
        let dirt = |kind, drive, tone, level, bits, rate| Fx::Distortion(Distortion { kind, drive, tone, level, mix: 1.0, bits, rate });
        let excite = |freq, drive, mix| Fx::Exciter(Exciter { freq, drive, mix });
        let wide = |width, bass| Fx::Width(Width { width, bass });
        let room = |kind, decay, before, tone, mix| Fx::Reverb(Reverb { decay, before, tone, mix, kind });
        let delay = |time, feedback, tone, mix, sides| Fx::Delay(Delay { time, feedback, tone, mix, sides });
        let chorus = |rate, depth, delay, mix| Fx::Chorus(Chorus { rate, depth, delay, mix });
        let flange = |rate, depth, delay, feedback| Fx::Flanger(Flanger { rate, depth, delay, feedback, mix: 0.5 });
        let phase = |rate, depth, freq, feedback| Fx::Phaser(Phaser { rate, depth, freq, feedback, mix: 0.5 });
        let trem = |rate, depth, sides| Fx::Tremolo(Tremolo { rate, depth, sides });
        let voice = |pitch, formant, kind| Fx::Voice(Voice { pitch, formant, kind });
        let clicks = |amount, longest| Fx::Clicks(Clicks { amount, longest });
        let mouth = |amount| Fx::Mouth(Mouth { amount });
        let echo = |amount, length| Fx::Echo(Echo { amount, length });
        let wind = |amount, freq| Fx::Wind(Wind { amount, freq });
        match self {
            Fx::Eq(_) => vec![
                ("Clear voice", eq(&[(0, 90.0, 0.0), (2, 300.0, -3.0), (3, 3500.0, 3.0), (4, 9000.0, 2.0)])),
                ("Warm voice", eq(&[(0, 60.0, 0.0), (1, 180.0, 3.0), (2, 400.0, -2.0), (4, 9000.0, -1.5)])),
                ("More bass", eq(&[(1, 100.0, 6.0)])),
                ("Room for a voice", eq(&[(2, 900.0, -2.0), (3, 2500.0, -4.0)])),
                ("Bass and sparkle", eq(&[(1, 90.0, 4.0), (2, 500.0, -2.0), (4, 9000.0, 4.0)])),
            ],
            Fx::Compressor(_) => vec![
                ("Gentle", comp(-18.0, 2.0, 20.0, 200.0, 1.5)),
                ("Voice", comp(-22.0, 3.0, 8.0, 120.0, 4.0)),
                ("Drums", comp(-16.0, 4.0, 25.0, 80.0, 3.0)),
                ("Loud", comp(-30.0, 8.0, 2.0, 80.0, 10.0)),
            ],
            Fx::Gate(_) => vec![
                ("Voice", gate(-45.0, -30.0, 120.0, 200.0)),
                ("Keyboard and fan", gate(-38.0, -60.0, 150.0, 150.0)),
                ("Drums", gate(-30.0, -80.0, 20.0, 60.0)),
            ],
            Fx::Expander(_) => {
                vec![("Soft", expand(-42.0, 1.5, 12.0)), ("Voice", expand(-40.0, 2.0, 24.0)), ("Strong", expand(-34.0, 4.0, 40.0))]
            }
            Fx::DeEsser(_) => {
                vec![("Soft", ess(6500.0, -28.0, 5.0)), ("Low voice", ess(5000.0, -30.0, 8.0)), ("Strong", ess(6000.0, -38.0, 14.0))]
            }
            Fx::Transients(_) => {
                vec![("Snappy", hits(8.0, -2.0)), ("Soft", hits(-7.0, 0.0)), ("Dry", hits(2.0, -10.0)), ("Long", hits(0.0, 8.0))]
            }
            Fx::Distortion(_) => vec![
                ("Warm", dirt(Dirt::Tube, 8.0, 12000.0, -4.0, 6.0, 12000.0)),
                ("Guitar", dirt(Dirt::Soft, 30.0, 5000.0, -12.0, 6.0, 12000.0)),
                ("Broken speaker", dirt(Dirt::Hard, 34.0, 3500.0, -14.0, 6.0, 12000.0)),
                ("8 bit game", dirt(Dirt::Crush, 0.0, 12000.0, -3.0, 5.0, 8000.0)),
            ],
            Fx::Aged(now) => {
                // a set says what sort of recording it is, how old it is stays
                let old = |[slow, fast, dull, drive, hiss, crackle, drops, room]: [f32; 8]| {
                    Fx::Aged(Aged { age: now.age, slow, fast, dull, drive, hiss, crackle, drops, room })
                };
                vec![
                    ("Favourite mixtape", old([0.35, 0.35, 0.5, 0.5, 0.4, 0.0, 0.2, 0.0])),
                    ("Found in the attic", old([0.7, 0.7, 0.85, 0.7, 0.8, 0.0, 0.9, 0.2])),
                    ("Flat batteries", old([1.0, 0.4, 0.6, 0.4, 0.45, 0.0, 0.3, 0.0])),
                    ("Sunday record", old([0.3, 0.05, 0.3, 0.4, 0.2, 0.55, 0.0, 0.1])),
                    ("Dusty beat", old([0.2, 0.1, 0.55, 0.9, 0.3, 0.8, 0.0, 0.0])),
                    ("Bent record", old([0.9, 0.0, 0.35, 0.3, 0.15, 0.4, 0.0, 0.0])),
                    ("Grandma's gramophone", old([0.6, 0.2, 0.95, 0.9, 0.6, 1.0, 0.0, 0.8])),
                ]
            }
            Fx::Exciter(_) => {
                vec![("Air", excite(6000.0, 14.0, 0.3)), ("Presence", excite(3000.0, 18.0, 0.25)), ("Strong", excite(3000.0, 28.0, 0.5))]
            }
            Fx::Width(_) => {
                vec![("Mono", wide(0.0, 20.0)), ("Narrow", wide(0.6, 20.0)), ("Wide", wide(1.4, 120.0)), ("Very wide", wide(1.8, 200.0))]
            }
            Fx::Reverb(_) => vec![
                ("Small room", room(Space::Room, 0.4, 2.0, 7000.0, 0.25)),
                ("Bathroom", room(Space::Room, 1.1, 4.0, 12000.0, 0.4)),
                ("Plate", room(Space::Plate, 1.8, 5.0, 9000.0, 0.25)),
                ("Hall", room(Space::Hall, 2.8, 25.0, 5000.0, 0.3)),
                ("Church", room(Space::Hall, 6.0, 40.0, 4000.0, 0.4)),
                ("Slowed", room(Space::Hall, 4.5, 30.0, 4500.0, 0.4)),
            ],
            Fx::Delay(_) => vec![
                ("Slap", delay(95.0, 0.1, 6000.0, 0.25, false)),
                ("Echo", delay(380.0, 0.4, 4500.0, 0.3, false)),
                ("Left and right", delay(300.0, 0.45, 5000.0, 0.3, true)),
                ("Canyon", delay(700.0, 0.55, 3000.0, 0.35, true)),
            ],
            Fx::Chorus(_) => vec![
                ("Soft", chorus(0.5, 2.0, 18.0, 0.35)),
                ("Rich", chorus(0.8, 4.0, 22.0, 0.5)),
                ("Seasick", chorus(2.5, 8.0, 20.0, 0.8)),
            ],
            Fx::Flanger(_) => {
                vec![("Slow", flange(0.1, 3.0, 0.5, 0.5)), ("Jet", flange(0.2, 4.0, 0.3, 0.8)), ("Metal", flange(0.05, 0.3, 4.0, 0.85))]
            }
            Fx::Phaser(_) => vec![
                ("Slow", phase(0.15, 1.5, 900.0, 0.3)),
                ("Classic", phase(0.5, 1.5, 900.0, 0.5)),
                ("Fast", phase(3.0, 1.0, 1200.0, 0.4)),
            ],
            Fx::Tremolo(_) => {
                vec![("Soft", trem(4.0, 0.4, 0.0)), ("Helicopter", trem(11.0, 1.0, 0.0)), ("From side to side", trem(0.4, 0.9, 1.0))]
            }
            Fx::Voice(_) => vec![
                ("Deep", voice(-4.0, -2.0, Speech::Natural)),
                ("High", voice(5.0, 2.0, Speech::Natural)),
                ("Child", voice(9.0, 4.0, Speech::Natural)),
                ("Giant", voice(-9.0, -6.0, Speech::Natural)),
                ("Helium", voice(7.0, 7.0, Speech::Natural)),
                ("Robot", voice(0.0, 0.0, Speech::Robot)),
                ("Whisper", voice(0.0, 0.0, Speech::Whisper)),
            ],
            Fx::Clicks(_) => vec![("Few", clicks(0.3, 1.0)), ("Normal", clicks(0.5, 2.0)), ("Old record", clicks(0.8, 3.0))],
            Fx::Mouth(_) => vec![("Soft", mouth(0.3)), ("Normal", mouth(0.5)), ("Strong", mouth(0.8))],
            Fx::Echo(_) => vec![("Living room", echo(0.5, 0.4)), ("Empty room", echo(0.6, 0.8)), ("Big hall", echo(0.8, 1.8))],
            Fx::Wind(_) => vec![("Rumble only", wind(0.35, 70.0)), ("Wind", wind(0.7, 90.0)), ("Storm", wind(1.0, 130.0))],
            // these listen instead
            Fx::Noise(_) | Fx::Hum(_) | Fx::Enhance(_) | Fx::Declip(_) | Fx::Isolate(_) => vec![],
        }
    }
}

/// ready-made chains, in groups for the menu
pub const PRESETS: [(&str, &[&str]); 5] = [
    ("Sound", &["Voice clear", "Voice warm", "Music under voice", "Punchy drums", "Slowed + reverb"]),
    ("Room", &["Hall", "Plate", "Small room"]),
    ("Voice changer", &["Deep", "High", "Chipmunk", "Helium", "Giant", "Monster", "Robot", "Alien", "Whisper", "Anonymous"]),
    ("Through a", &["Phone", "Radio", "Old radio", "Old cassette", "Old record", "Megaphone"]),
    ("Heard from", &["Under water", "Next room", "Cave", "Stadium"]),
];

/// The presets that make another voice out of a voice. A clip wears one at a time.
pub fn voices() -> impl Iterator<Item = &'static str> {
    PRESETS[2..].iter().flat_map(|g| g.1).copied()
}

/// the effects of a preset, none for an unknown name
pub fn preset(name: &str) -> Vec<Effect> {
    let eq = |set: &[(usize, f32, f32)]| Fx::Eq(Eq::with(set));
    let comp = |threshold, ratio, makeup| Fx::Compressor(Compressor { threshold, ratio, makeup, ..Default::default() });
    let voice = |pitch, formant, kind| Fx::Voice(Voice { pitch, formant, kind });
    let dirt = |kind, drive, tone, level| Fx::Distortion(Distortion { kind, drive, tone, level, ..Default::default() });
    // so that every voice is about as loud as the one it is made of
    let louder = |db| comp(0.0, 1.0, db);
    let old = |set: &str| {
        let sets = Fx::Aged(Aged { age: 1.0, ..Default::default() }).presets();
        sets.into_iter().filter(|s| s.0 == set).map(|s| s.1).collect::<Vec<_>>()
    };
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
        "Music under voice" => vec![eq(&[(2, 900.0, -2.0), (3, 2500.0, -4.0)])],
        "Punchy drums" => vec![Fx::Transients(Transients { attack: 7.0, sustain: -3.0 }), comp(-18.0, 3.0, 3.0)],
        "Slowed + reverb" => return slowed().to_vec(),
        "Radio" => vec![eq(&[(0, 100.0, 0.0), (1, 160.0, 4.0), (2, 450.0, -4.0), (3, 4000.0, 4.0)]), comp(-30.0, 6.0, 14.5)],
        "Phone" => {
            vec![eq(&[(0, 400.0, 0.0), (1, 300.0, -18.0), (3, 1700.0, 6.0), (4, 3800.0, -18.0), (5, 3200.0, 0.0)]), comp(-24.0, 5.0, 9.5)]
        }
        "Megaphone" => vec![
            eq(&[(0, 500.0, 0.0), (1, 400.0, -18.0), (3, 1800.0, 9.0), (4, 4500.0, -12.0), (5, 4500.0, 0.0)]),
            dirt(Dirt::Hard, 20.0, 5000.0, -16.0),
            Fx::Delay(Delay { time: 90.0, feedback: 0.15, tone: 2500.0, mix: 0.12, sides: false }),
        ],
        "Under water" => vec![
            eq(&[(1, 200.0, 5.0), (4, 700.0, -24.0), (5, 600.0, 0.0)]),
            eq(&[(5, 900.0, 0.0)]),
            louder(7.0),
            Fx::Chorus(Chorus { rate: 0.35, depth: 5.0, delay: 20.0, mix: 0.6 }),
            Fx::Reverb(Reverb { decay: 1.2, before: 0.0, tone: 900.0, mix: 0.25, kind: Space::Plate }),
        ],
        "Old radio" => vec![
            eq(&[(0, 450.0, 0.0), (1, 350.0, -12.0), (3, 1500.0, 7.0), (4, 3000.0, -18.0), (5, 2800.0, 0.0)]),
            dirt(Dirt::Tube, 22.0, 3200.0, -13.0),
            Fx::Distortion(Distortion { kind: Dirt::Crush, drive: 0.0, tone: 3200.0, level: 0.0, mix: 0.5, bits: 5.0, rate: 7000.0 }),
            Fx::Tremolo(Tremolo { rate: 0.6, depth: 0.25, sides: 0.0 }),
        ],
        "Old cassette" => old("Found in the attic"),
        "Old record" => old("Grandma's gramophone"),
        "Next room" => vec![
            eq(&[(1, 180.0, 6.0), (4, 900.0, -24.0), (5, 500.0, 0.0)]),
            louder(2.0),
            Fx::Reverb(Reverb { decay: 0.6, before: 6.0, tone: 900.0, mix: 0.45, kind: Space::Room }),
        ],
        "Cave" => vec![
            eq(&[(1, 200.0, -2.5), (2, 700.0, -2.5), (3, 2500.0, -2.0), (4, 7000.0, -3.0)]),
            Fx::Delay(Delay { time: 190.0, feedback: 0.45, tone: 2500.0, mix: 0.3, sides: true }),
            Fx::Reverb(Reverb { decay: 5.0, before: 30.0, tone: 3000.0, mix: 0.45, kind: Space::Hall }),
        ],
        "Stadium" => vec![
            eq(&[(0, 180.0, 0.0), (1, 200.0, -4.0), (2, 700.0, -3.0), (3, 2200.0, 1.0), (5, 7000.0, 0.0)]),
            Fx::Delay(Delay { time: 330.0, feedback: 0.4, tone: 2500.0, mix: 0.35, sides: true }),
            Fx::Reverb(Reverb { decay: 2.8, before: 60.0, tone: 3500.0, mix: 0.35, kind: Space::Hall }),
        ],
        "Hall" => vec![Fx::Reverb(Reverb { decay: 2.8, before: 25.0, tone: 5000.0, mix: 0.3, kind: Space::Hall })],
        "Plate" => vec![Fx::Reverb(Reverb { decay: 1.8, before: 5.0, tone: 9000.0, mix: 0.25, kind: Space::Plate })],
        "Small room" => vec![Fx::Reverb(Reverb { decay: 0.4, before: 2.0, tone: 7000.0, mix: 0.25, kind: Space::Room })],
        "Deep" => vec![voice(-4.0, -2.0, Speech::Natural)],
        "High" => vec![voice(5.0, 2.0, Speech::Natural)],
        "Robot" => {
            vec![
                voice(0.0, 0.0, Speech::Robot),
                Fx::Flanger(Flanger { rate: 0.1, depth: 0.5, delay: 3.0, feedback: 0.4, mix: 0.35 }),
                louder(7.5),
            ]
        }
        "Monster" => vec![voice(-9.0, -5.0, Speech::Natural), dirt(Dirt::Tube, 14.0, 5000.0, -11.0), eq(&[(1, 120.0, 6.0)])],
        "Chipmunk" => vec![voice(11.0, 6.0, Speech::Natural), eq(&[(0, 250.0, 0.0), (4, 8000.0, 2.0)])],
        // the gas makes the throat ring higher and leaves the cords nearly alone
        "Helium" => vec![voice(3.0, 9.0, Speech::Natural), eq(&[(0, 200.0, 0.0)])],
        "Giant" => vec![
            voice(-7.0, -7.0, Speech::Natural),
            eq(&[(1, 110.0, 5.0), (3, 2500.0, 3.0)]),
            Fx::Reverb(Reverb { decay: 1.4, before: 15.0, tone: 2500.0, mix: 0.2, kind: Space::Hall }),
        ],
        "Alien" => vec![
            voice(5.0, -5.0, Speech::Natural),
            Fx::Flanger(Flanger { rate: 0.6, depth: 1.5, delay: 2.5, feedback: 0.75, mix: 0.5 }),
            Fx::Tremolo(Tremolo { rate: 17.0, depth: 0.45, sides: 0.0 }),
            louder(1.5),
        ],
        "Whisper" => vec![voice(0.0, 0.0, Speech::Whisper), eq(&[(0, 200.0, 0.0), (4, 5000.0, 3.0)]), louder(5.5)],
        "Anonymous" => vec![voice(-3.0, 3.0, Speech::Natural), eq(&[(0, 150.0, 0.0), (5, 4000.0, 0.0)]), comp(-30.0, 6.0, 14.0)],
        _ => vec![],
    };
    let voice = if voices().any(|v| v == name) { name } else { "" };
    list.into_iter().map(|fx| Effect { voice: voice.into(), ..Effect::new(fx) }).collect()
}

/// What "slowed + reverb" puts on a clip: more bass, and a soft reverb that rings on.
pub fn slowed() -> [Effect; 2] {
    let soft = Reverb { decay: 4.5, before: 30.0, tone: 4500.0, mix: 0.4, kind: Space::Hall };
    [Fx::Eq(Eq::with(&[(1, 100.0, 4.0)])), Fx::Reverb(soft)].map(Effect::new)
}
