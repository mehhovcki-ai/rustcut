//! Pictures that need no file: colours, gradients, patterns, film, clocks. A kind is an entry of the same tables that describe
//! effects, only that it is given no picture. So its values have sliders, limits and keyframes like those of any effect.
//! Next to each entry in this table there is a shader in render/materials/.
use crate::model::*;

/// the number of the material of a clip, where its effects count from 1
pub const MATERIAL: Id = 0;

/// Each handle is independently editable and can have keyframes. See render/materials/path.wgsl.
const PATH_POINTS: usize = 32;

/// a material as it is offered: a kind with values
pub struct MaterialPreset {
    pub name: &'static str,
    pub kind: &'static str,
    /// what else people call it
    pub search: &'static str,
    /// what differs from the defaults of the kind
    pub values: &'static [(&'static str, [f32; 4])],
    /// it belongs on top of the picture and not behind it
    pub top: bool,
}

const fn kind(key: &'static str, name: &'static str, room: Room, values: &'static [Value], shader: &'static str) -> EffectKind {
    EffectKind { key, name, group: "Material", search: "", values, passes: &[Pass { run: "made", size: PassSize::Full }], room, shader }
}
/// fills everything, as long as its colours do
const FULL: Room = Room::No;
/// one can always look through it somewhere
const OPEN: Room = Room::Open(&[]);

macro_rules! shader {
    ($name:literal) => {
        concat!(include_str!("../render/materials/common.wgsl"), include_str!(concat!("../render/materials/", $name, ".wgsl")))
    };
}

/// a colour as it is written in web pages
const fn hex(c: u32) -> [f32; 4] {
    [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, 1.0]
}
const fn clear(c: u32, alpha: f32) -> [f32; 4] {
    let [r, g, b, _] = hex(c);
    [r, g, b, alpha]
}
/// one number, for a preset
const fn n(x: f32) -> [f32; 4] {
    [x, 0.0, 0.0, 0.0]
}
const fn colour(key: &'static str, name: &'static str, c: u32) -> Value {
    Value::colour(key, name, hex(c))
}
const fn speed(default: f32) -> Value {
    Value::share("speed", "Speed", default).upto(5.0)
}
/// Random things look the same every time, and different with another number.
const LOOK: Value = Value::number("variation", "Variation", 0.0, 99.0, 0.0);

// The same paint controls apply to all drawings. The outline can animate independently of the fill.
macro_rules! drawing {
    ($key:literal, $name:literal, $shader:literal, $($value:expr),+ $(,)?) => {
        kind($key, $name, OPEN, &[
            $($value,)+
            Value::choice("paint", "Fill", &["Solid", "Linear", "Radial", "None"]),
            colour("colour", "Colour", 0xffc64a),
            colour("second", "Second", 0xfa506e),
            Value::angle("angle", "Angle", 35.0),
            colour("stroke", "Stroke", 0xffffff),
            Value::length("weight", "Thickness", 0.25, 0.009),
            Value::share("begin", "Trim start", 0.0),
            Value::share("end_at", "Trim end", 1.0),
        ], concat!(
            include_str!("../render/materials/common.wgsl"),
            include_str!("../render/materials/drawing.wgsl"),
            include_str!(concat!("../render/materials/", $shader, ".wgsl"))
        ))
    };
}

/// Keys start with "mat_", they share their names with those of effects.
pub static MATERIALS: [EffectKind; 16] = [
    kind("mat_solid", "Solid colour", FULL, &[colour("colour", "Colour", 0xffffff)], shader!("solid")),
    kind(
        "mat_gradient",
        "Gradient",
        FULL,
        &[
            Value::choice("shape", "Shape", &["Line", "Circle", "Cone"]),
            Value::choice("count", "Colours", &["2", "3", "4"]),
            colour("one", "First", 0xff9a62),
            colour("two", "Second", 0x7b3fa0),
            colour("three", "Third", 0x2b2d6e),
            colour("four", "Fourth", 0x101430),
            Value::angle("angle", "Angle", 90.0),
            Value::point("centre", "Centre"),
            Value::share("size", "Spread", 1.0).upto(4.0),
            Value::share("moves", "Movement", 0.0),
        ],
        shader!("gradient"),
    ),
    kind(
        "mat_clouds",
        "Colour clouds",
        FULL,
        &[
            colour("one", "First", 0x3a1c71),
            colour("two", "Second", 0xd76d77),
            colour("three", "Third", 0xffaf7b),
            colour("four", "Fourth", 0x2a5caa),
            Value::share("size", "Size", 1.0).upto(4.0),
            speed(1.0),
            LOOK,
        ],
        shader!("clouds"),
    ),
    kind(
        "mat_paper",
        "Paper",
        FULL,
        &[
            colour("colour", "Colour", 0xf4efe4),
            Value::share("grain", "Grain", 0.5),
            Value::share("fibres", "Fibres", 0.4),
            Value::share("creases", "Creases", 0.0),
            Value::share("edges", "Dark edges", 0.25),
            LOOK,
        ],
        shader!("paper"),
    ),
    kind(
        "mat_pattern",
        "Pattern",
        FULL,
        &[
            Value::choice("shape", "Shape", &["Grid", "Dots", "Stripes", "Checkerboard", "Rays"]),
            colour("colour", "Pattern", 0xffffff),
            colour("ground", "Ground", 0x1f4e9c),
            Value::length("size", "Size", 1.0, 0.1),
            Value::share("thick", "Thickness", 0.04),
            Value::angle("angle", "Angle", 0.0),
            Value::both_ways("speed", "Movement", 0.0),
        ],
        shader!("pattern"),
    ),
    kind(
        "mat_bokeh",
        "Bokeh lights",
        FULL,
        &[
            colour("one", "Light", 0xffb45e),
            colour("two", "Other light", 0xff5fa2),
            colour("ground", "Ground", 0x1a1030),
            Value::share("amount", "Amount", 0.4),
            Value::length("size", "Size", 0.5, 0.24),
            Value::share("strength", "Brightness", 0.6),
            speed(1.0),
            LOOK,
        ],
        shader!("bokeh"),
    ),
    kind(
        "mat_stars",
        "Starfield",
        FULL,
        &[
            colour("colour", "Stars", 0xffffff),
            colour("ground", "Ground", 0x05070f),
            Value::share("amount", "Amount", 0.5),
            Value::share("size", "Size", 1.0).upto(5.0),
            speed(1.0),
            LOOK,
        ],
        shader!("stars"),
    ),
    kind(
        "mat_beams",
        "Sunbeams",
        OPEN,
        &[
            colour("colour", "Light", 0xffe6b0),
            Value::point("centre", "Comes from").at(-0.35, -0.75),
            Value::share("strength", "Brightness", 0.6),
            Value::share("size", "Width", 1.0).upto(4.0),
            Value::share("reach", "Reach", 1.0).upto(3.0),
            speed(1.0),
            LOOK,
        ],
        shader!("beams"),
    ),
    kind(
        "mat_film",
        "Old film",
        OPEN,
        &[
            Value::share("dust", "Dust", 0.5),
            Value::share("scratches", "Scratches", 0.5),
            Value::share("grain", "Grain", 0.4),
            Value::share("flicker", "Flicker", 0.4),
            Value::share("edges", "Dark edges", 0.5),
            Value { unit: " fps", ..Value::number("rate", "Pictures", 1.0, 60.0, 16.0) },
            LOOK,
        ],
        shader!("film"),
    ),
    kind(
        "mat_static",
        "TV static",
        FULL,
        &[
            Value::length("size", "Size", 0.1, 0.005),
            Value::share("colour", "Colour", 0.0),
            Value::share("lines", "Bands", 0.5),
            Value { unit: " fps", ..Value::number("rate", "Pictures", 1.0, 60.0, 25.0) },
        ],
        shader!("static"),
    ),
    kind("mat_bars", "Colour bars", FULL, &[Value::choice("shape", "Standard", &["SMPTE", "EBU"])], shader!("bars")),
    kind(
        "mat_leader",
        "Countdown",
        FULL,
        &[
            Value { unit: " s", ..Value::number("start", "Counts from", 1.0, 99.0, 5.0) },
            colour("colour", "Ink", 0x1c1a18),
            colour("ground", "Ground", 0xcfc9bc),
            Value::share("worn", "Wear", 0.5),
            Value::choice("style", "Style", &["Film", "Ring"]),
            Value::choice("face", "Typeface", &["Rounded", "Digital"]),
        ],
        shader!("leader"),
    ),
    kind(
        "mat_progress",
        "Progress",
        OPEN,
        &[
            Value::share("done", "Done", 0.0),
            Value::choice("shape", "Shape", &["Bar", "Ring"]),
            colour("colour", "Colour", 0xff8038),
            Value::colour("ground", "Rest", clear(0xffffff, 0.3)),
            Value::point("centre", "Place").at(0.0, 0.46),
            Value::share("size", "Size", 0.94),
            Value::length("thick", "Thickness", 0.5, 0.016),
        ],
        shader!("progress"),
    ),
    kind(
        "mat_timer",
        "Timer",
        OPEN,
        &[
            Value::choice("way", "Counts", &["Up", "Down"]),
            Value { unit: " s", ..Value::number("start", "Starts at", 0.0, 35999.0, 0.0) },
            Value::switch("tenths", "Tenths", false),
            colour("colour", "Digits", 0xffffff),
            Value::colour("ground", "Box", clear(0x101010, 0.6)),
            Value::point("centre", "Place"),
            Value::length("size", "Size", 1.0, 0.2),
            Value::share("thick", "Thickness", 0.4),
            Value::choice("face", "Typeface", &["Rounded", "Digital"]),
        ],
        shader!("timer"),
    ),
    drawing!(
        "mat_shape",
        "Shape",
        "shape",
        Value::choice("shape", "Shape", &["Rectangle", "Ellipse", "Polygon", "Star", "Line", "Arrow"]),
        Value::point("centre", "Centre"),
        Value::switch("frame_size", "Size to frame", false),
        Value::length("wide", "Width", 2.0, 0.60),
        Value::length("high", "Height", 2.0, 0.35),
        Value::share("rounded", "Corners", 0.16),
        Value::number("sides", "Points", 3.0, 32.0, 5.0),
        Value::length("diameter", "Diameter", 2.0, 0.60),
        Value::share("inner", "Inner radius", 0.47),
        Value::point("tail", "Start").at(-0.2, 0.1),
        Value::point("tip", "End").at(0.2, -0.1),
        Value::length("head", "Arrow head", 0.50, 0.065),
    ),
    drawing!(
        "mat_path",
        "Free path",
        "path",
        Value::number("vertices", "Points", 2.0, PATH_POINTS as f32, 3.0),
        Value::switch("closed", "Join ends", false),
        Value::point("p01", "Point 1").at(-0.2, 0.0),
        Value::point("p02", "Point 2").at(-0.08, 0.13),
        Value::point("p03", "Point 3").at(0.20, -0.15),
        Value::point("p04", "Point 4"),
        Value::point("p05", "Point 5"),
        Value::point("p06", "Point 6"),
        Value::point("p07", "Point 7"),
        Value::point("p08", "Point 8"),
        Value::point("p09", "Point 9"),
        Value::point("p10", "Point 10"),
        Value::point("p11", "Point 11"),
        Value::point("p12", "Point 12"),
        Value::point("p13", "Point 13"),
        Value::point("p14", "Point 14"),
        Value::point("p15", "Point 15"),
        Value::point("p16", "Point 16"),
        Value::point("p17", "Point 17"),
        Value::point("p18", "Point 18"),
        Value::point("p19", "Point 19"),
        Value::point("p20", "Point 20"),
        Value::point("p21", "Point 21"),
        Value::point("p22", "Point 22"),
        Value::point("p23", "Point 23"),
        Value::point("p24", "Point 24"),
        Value::point("p25", "Point 25"),
        Value::point("p26", "Point 26"),
        Value::point("p27", "Point 27"),
        Value::point("p28", "Point 28"),
        Value::point("p29", "Point 29"),
        Value::point("p30", "Point 30"),
        Value::point("p31", "Point 31"),
        Value::point("p32", "Point 32"),
    ),
];

const fn solid(name: &'static str, search: &'static str, values: &'static [(&'static str, [f32; 4])]) -> MaterialPreset {
    ground(name, "mat_solid", search, values)
}
const fn ground(
    name: &'static str,
    kind: &'static str,
    search: &'static str,
    values: &'static [(&'static str, [f32; 4])],
) -> MaterialPreset {
    MaterialPreset { name, kind, search, values, top: false }
}
const fn top(name: &'static str, kind: &'static str, search: &'static str, values: &'static [(&'static str, [f32; 4])]) -> MaterialPreset {
    MaterialPreset { name, kind, search, values, top: true }
}

/// in the order of the library, what is used most comes first
pub static MATERIAL_PRESETS: [MaterialPreset; 43] = [
    solid("White", "solid blank empty background fon colour", &[]),
    solid("Black", "solid blank empty background fon colour dark", &[("colour", hex(0x000000))]),
    solid("Grey", "gray solid background fon colour neutral", &[("colour", hex(0x808080))]),
    solid("Green screen", "chroma key solid background fon colour", &[("colour", hex(0x00b140))]),
    solid("Blue screen", "chroma key solid background fon colour", &[("colour", hex(0x0047bb))]),
    ground(
        "Sunset",
        "mat_gradient",
        "orange purple evening background fon",
        &[("count", n(2.0)), ("one", hex(0x2b1b54)), ("two", hex(0x9a3b74)), ("three", hex(0xf2705a)), ("four", hex(0xffc371))],
    ),
    ground(
        "Night",
        "mat_gradient",
        "dark blue background fon",
        &[("count", n(1.0)), ("one", hex(0x070a18)), ("two", hex(0x14224a)), ("three", hex(0x35508a))],
    ),
    ground(
        "Mint",
        "mat_gradient",
        "green turquoise fresh light background fon",
        &[("one", hex(0xc6f7e2)), ("two", hex(0x3bb6a4)), ("angle", n(60.0))],
    ),
    ground(
        "Peach",
        "mat_gradient",
        "pink orange soft light background fon",
        &[("one", hex(0xffe3c9)), ("two", hex(0xff9e9b)), ("angle", n(60.0))],
    ),
    ground("Ocean", "mat_gradient", "blue sea water background fon", &[("one", hex(0x35c3e6)), ("two", hex(0x0b3d91))]),
    ground(
        "Candy",
        "mat_gradient",
        "pink violet purple neon background fon",
        &[("one", hex(0xff7ac6)), ("two", hex(0x6a5cff)), ("angle", n(45.0)), ("moves", n(0.5))],
    ),
    ground(
        "Studio",
        "mat_gradient",
        "white grey gray product spotlight circle background fon",
        &[("shape", n(1.0)), ("one", hex(0xfafafa)), ("two", hex(0xaeb2b8)), ("size", n(1.3))],
    ),
    ground(
        "Spotlight",
        "mat_gradient",
        "dark circle stage vignette background fon",
        &[("shape", n(1.0)), ("one", hex(0x5a6072)), ("two", hex(0x0c0d12))],
    ),
    ground("Clouds", "mat_clouds", "colour moving soft blurry mesh background fon", &[]),
    ground(
        "Aurora",
        "mat_clouds",
        "northern lights green dark moving background fon",
        &[("one", hex(0x04101f)), ("two", hex(0x0f6e5c)), ("three", hex(0x46e0a0)), ("four", hex(0x2a2f7d))],
    ),
    ground(
        "Pastel",
        "mat_clouds",
        "soft light moving background fon",
        &[("one", hex(0xfde2e4)), ("two", hex(0xcddafd)), ("three", hex(0xe2ece9)), ("four", hex(0xfff1c9))],
    ),
    ground(
        "Lava",
        "mat_clouds",
        "red orange fire warm moving background fon",
        &[("one", hex(0x23040a)), ("two", hex(0xb3131b)), ("three", hex(0xff7a18)), ("four", hex(0x5b0a2e))],
    ),
    ground("Paper", "mat_paper", "texture white sheet background fon", &[]),
    ground(
        "Kraft paper",
        "mat_paper",
        "texture brown cardboard background fon",
        &[("colour", hex(0xc19a6b)), ("grain", n(0.7)), ("fibres", n(0.8))],
    ),
    ground(
        "Creased paper",
        "mat_paper",
        "texture wrinkled crumpled folded old background fon",
        &[("colour", hex(0xe4e0d6)), ("creases", n(0.9)), ("fibres", n(0.0)), ("grain", n(0.35)), ("edges", n(0.35))],
    ),
    ground("Grid", "mat_pattern", "lines blueprint squares pattern background fon", &[]),
    ground(
        "Squared paper",
        "mat_pattern",
        "grid school maths lines pattern background fon",
        &[("colour", hex(0xa9c6e8)), ("ground", hex(0xfbfbf8)), ("size", n(0.05)), ("thick", n(0.05))],
    ),
    ground(
        "Polka dots",
        "mat_pattern",
        "points circles pattern background fon",
        &[
            ("shape", n(1.0)),
            ("colour", hex(0xffffff)),
            ("ground", hex(0xf2858e)),
            ("size", n(0.16)),
            ("thick", n(0.42)),
            ("angle", n(45.0)),
        ],
    ),
    ground(
        "Stripes",
        "mat_pattern",
        "lines diagonal pattern background fon",
        &[
            ("shape", n(2.0)),
            ("colour", hex(0xffd23f)),
            ("ground", hex(0xffbe0b)),
            ("size", n(0.16)),
            ("thick", n(0.5)),
            ("angle", n(45.0)),
            ("speed", n(0.2)),
        ],
    ),
    ground(
        "Checkerboard",
        "mat_pattern",
        "chess squares pattern background fon",
        &[("shape", n(3.0)), ("colour", hex(0xf2f2f2)), ("ground", hex(0x202020)), ("size", n(0.125))],
    ),
    ground(
        "Sunburst",
        "mat_pattern",
        "rays comic retro pattern background fon",
        &[("shape", n(4.0)), ("colour", hex(0xffa630)), ("ground", hex(0xf2662b)), ("thick", n(0.5)), ("speed", n(0.15))],
    ),
    ground("Bokeh", "mat_bokeh", "lights blurry circles night background fon", &[]),
    ground(
        "Golden lights",
        "mat_bokeh",
        "bokeh glitter christmas party gold background fon",
        &[("one", hex(0xffd27a)), ("two", hex(0xff9d2e)), ("ground", hex(0x2a1404)), ("size", n(0.11)), ("amount", n(0.6))],
    ),
    ground("Stars", "mat_stars", "space night sky universe background fon", &[("speed", n(0.0))]),
    ground("Flight through stars", "mat_stars", "space starfield warp moving background fon", &[("speed", n(3.0))]),
    ground("TV static", "mat_static", "noise snow no signal television", &[]),
    ground("Colour bars", "mat_bars", "test picture smpte ebu signal television", &[]),
    top("Countdown", "mat_leader", "film leader numbers 5 4 3 2 1 start intro", &[]),
    top("Old film", "mat_film", "dust scratches retro vintage grain overlay", &[]),
    top(
        "Dust",
        "mat_film",
        "specks film dirt overlay",
        &[("scratches", n(0.0)), ("grain", n(0.0)), ("flicker", n(0.0)), ("edges", n(0.0)), ("dust", n(0.6))],
    ),
    top("Sunbeams", "mat_beams", "light rays sun god rays overlay", &[]),
    top("Progress bar", "mat_progress", "line time left watch overlay", &[]),
    top("Timer", "mat_timer", "clock stopwatch seconds minutes count time overlay", &[]),
    top(
        "Digital timer",
        "mat_timer",
        "clock stopwatch race seconds tenths time overlay",
        &[("face", n(1.0)), ("tenths", n(1.0)), ("colour", hex(0x7dffb3)), ("ground", clear(0x101c22, 0.92))],
    ),
    top(
        "Ring countdown",
        "mat_leader",
        "intro digital seconds start circle",
        &[("style", n(1.0)), ("face", n(1.0)), ("colour", hex(0x8fffe7)), ("ground", hex(0x122336))],
    ),
    top(
        "Progress ring",
        "mat_progress",
        "time circle watch overlay",
        &[("shape", n(1.0)), ("centre", [0.0; 4]), ("size", n(0.55)), ("thick", n(0.034)), ("colour", hex(0x55ded3))],
    ),
    top(
        "Lower third",
        "mat_shape",
        "title bar banner name plate text background overlay",
        &[
            ("frame_size", n(1.0)),
            ("wide", n(0.58)),
            ("high", n(0.13)),
            ("centre", [-0.16, 0.34, 0.0, 0.0]),
            ("weight", n(0.0)),
            ("paint", n(1.0)),
            ("colour", clear(0x0d182d, 0.95)),
            ("second", clear(0x165278, 0.9)),
        ],
    ),
    top(
        "Chat bubble",
        "mat_path",
        "speech callout comic text box overlay shape",
        &[
            ("closed", n(1.0)),
            ("vertices", n(7.0)),
            ("colour", hex(0xffffff)),
            ("stroke", hex(0x18223d)),
            ("p01", [-0.24, -0.14, 0.0, 0.0]),
            ("p02", [0.24, -0.14, 0.0, 0.0]),
            ("p03", [0.24, 0.11, 0.0, 0.0]),
            ("p04", [-0.06, 0.11, 0.0, 0.0]),
            ("p05", [-0.17, 0.22, 0.0, 0.0]),
            ("p06", [-0.14, 0.11, 0.0, 0.0]),
            ("p07", [-0.24, 0.11, 0.0, 0.0]),
        ],
    ),
];

impl MaterialPreset {
    pub fn kind(&self) -> &'static EffectKind {
        EffectKind::find(self.kind).expect("a preset of a kind that is in the table")
    }
    pub fn make(&self) -> VisualEffect {
        let mut e = VisualEffect::new(MATERIAL, self.kind());
        for (key, now) in self.values {
            let v = self.kind().values.iter().find(|v| v.key == *key).expect("a value that is in the table");
            for i in 0..v.parts() {
                e.anim(v, i).unwrap().v = now[i as usize];
            }
        }
        e
    }
    /// Five seconds of it, without an id. A progress bar takes `rest`, the time that is left, if that is longer.
    pub fn clip(&self, fps: Fps, rest: i64) -> Clip {
        let five = (fps.f64() * 5.0).round() as i64;
        let len = if self.kind == "mat_progress" { five.max(rest) } else { five };
        let mut c = Clip::new(0, Kind::Material(self.make()), 0, len);
        self.put(&mut c);
        c
    }
    /// Make this what a clip shows. Its place, length, effects and everything else stay.
    pub fn put(&self, c: &mut Clip) {
        let mut m = self.make();
        if let Some(v) = m.kind().and_then(|k| k.values.iter().find(|v| v.key == "done")) {
            // keys that stretch with the clip: it is full where the clip ends, however long that gets
            c.timing = Timing::Stretch;
            m.anim(v, 0).unwrap().keys = [(0, 0.0), (c.len, 1.0)].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into();
        }
        c.kind = Kind::Material(m);
    }
    pub fn found(&self, words: &str) -> bool {
        let all = format!("{} {} {}", self.name, self.kind().name, self.search).to_lowercase();
        words.to_lowercase().split_whitespace().all(|w| all.contains(w))
    }
}

impl VisualEffect {
    /// what people call it: the preset it still is, else its kind
    pub fn material_name(&self) -> &str {
        let ready = MATERIAL_PRESETS.iter().find(|p| p.kind == self.kind && p.make().values == self.values);
        ready.map(|p| p.name).or(self.kind().map(|k| k.name)).unwrap_or(&self.kind)
    }
}

impl Clip {
    pub fn material(&self) -> Option<&VisualEffect> {
        if let Kind::Material(m) = &self.kind { Some(m) } else { None }
    }
    /// The material at frame `t`. None also when this version does not know it.
    pub fn material_at(&self, t: f64) -> Option<EffectNow> {
        let m = self.material()?;
        Some(m.now(m.kind()?, 1.0, |s| self.get(s, t)))
    }
}

impl Project {
    /// video tracks below the main one, the closest to it first
    pub fn under(&self) -> Vec<usize> {
        (0..self.tracks.len()).rev().filter(|&i| self.tracks[i].under).collect()
    }
    /// A new track right below the main one. All tracks from there on count one more.
    pub(super) fn add_under(&mut self) -> usize {
        let main = self.of_kind(TrackKind::Video).first().copied().unwrap_or_else(|| self.add_track(TrackKind::Video));
        let track = Track { under: true, ..Track::new(TrackKind::Video, "Background".into()) };
        self.tracks.insert(main, track);
        main
    }
    /// Put a clip below the main track, where it moves nothing.
    pub fn place_under(&mut self, clip: Clip) {
        let near = self.under().first().copied();
        let near = near.filter(|&t| !self.tracks[t].lock && self.tracks[t].free(clip.start, clip.end()));
        // a new one goes over the other backgrounds, or nobody would see it
        let t = near.unwrap_or_else(|| self.add_under());
        self.tracks[t].clips.push(clip);
        self.tracks[t].sort();
    }
    /// Put a background where it is seen and nothing has to move: into the main track when that has a place right there, else
    /// below it. True when it is below.
    pub fn place_ground(&mut self, clip: Clip) -> bool {
        let main = self.of_kind(TrackKind::Video).first().copied().filter(|&t| {
            let track = &self.tracks[t];
            let end = track.clips.last().map_or(0, |c| c.end());
            !track.lock && track.free(clip.start, clip.end()) && (!self.magnetic || clip.start == end)
        });
        match main {
            Some(t) => {
                self.tracks[t].clips.push(clip);
                self.tracks[t].sort();
            }
            None => self.place_under(clip),
        }
        main.is_none()
    }
}
