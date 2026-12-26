use super::ease::bounce;
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

/// where a clip comes from, or goes to when it leaves
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
}

impl Side {
    pub fn vec(self) -> [f32; 2] {
        match self {
            Side::Left => [-1.0, 0.0],
            Side::Right => [1.0, 0.0],
            Side::Up => [0.0, -1.0],
            Side::Down => [0.0, 1.0],
        }
    }
    /// 1 for right and down
    fn sign(self) -> f32 {
        self.vec()[0] + self.vec()[1]
    }
    fn flat(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }
}

/// The ready-made animations. Saved by name, so a name never changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum MotionKind {
    // in and out
    Fade,
    Rise,
    Slide,
    Overshoot,
    Whip,
    ZoomIn,
    ZoomOut,
    Pop,
    Slam,
    Spin,
    Roll,
    Drop,
    Swing,
    Stretch,
    Flip,
    Unfold,
    Wipe,
    Curtain,
    Iris,
    SwitchOn,
    Blur,
    Pixels,
    Glitch,
    Shake,
    Flicker,
    // in and out, letter by letter
    Typewriter,
    LettersRise,
    LettersPop,
    LettersGather,
    // loops
    Pulse,
    Float,
    Wiggle,
    Handheld,
    Drift,
    Sway,
    Turn,
    Tilt,
    Carousel,
    Hop,
    Jelly,
    Heartbeat,
    Breathe,
    Neon,
    Static,
    // loops, letter by letter
    Wave,
    Jitter,
    // once over the whole clip
    SlowIn,
    SlowOut,
    Pan,
    // more loops
    Beat,
    Walk,
    Quake,
}

pub struct MotionInfo {
    pub name: &'static str,
    /// usual length in seconds
    pub secs: f64,
    pub ease: Ease,
    /// the first one is the default, empty when there is no direction
    pub sides: &'static [Side],
    /// strength changes something
    pub strong: bool,
    /// easing changes something
    pub eased: bool,
    /// moves single letters, only for text
    pub letters: bool,
}

const OUT: fn(Curve) -> Ease = |c| Ease::Curve(c, Dir::Out);
const SOFT: Ease = Ease::Curve(Curve::Sine, Dir::InOut);

impl MotionKind {
    pub const IN: [MotionKind; 29] = {
        use MotionKind::*;
        [
            Fade,
            Rise,
            Slide,
            Overshoot,
            Whip,
            ZoomIn,
            ZoomOut,
            Pop,
            Slam,
            Spin,
            Roll,
            Drop,
            Swing,
            Stretch,
            Flip,
            Unfold,
            Wipe,
            Curtain,
            Iris,
            SwitchOn,
            Blur,
            Pixels,
            Glitch,
            Shake,
            Flicker,
            Typewriter,
            LettersRise,
            LettersPop,
            LettersGather,
        ]
    };
    pub const LOOP: [MotionKind; 23] = {
        use MotionKind::*;
        [
            SlowIn, SlowOut, Pan, Beat, Pulse, Float, Wiggle, Handheld, Walk, Quake, Drift, Sway, Turn, Tilt, Carousel, Hop, Jelly,
            Heartbeat, Breathe, Neon, Static, Wave, Jitter,
        ]
    };

    /// Goes over the clip once from its start to its end, `Motion::len` is as long as the clip was before it was cut.
    pub fn whole(self) -> bool {
        matches!(self, MotionKind::SlowIn | MotionKind::SlowOut | MotionKind::Pan)
    }

    pub fn info(self) -> MotionInfo {
        use Curve::*;
        use Side::*;
        const NONE: &[Side] = &[];
        const ANY: &[Side] = &[Left, Right, Up, Down];
        const BELOW: &[Side] = &[Down, Up, Left, Right];
        const ABOVE: &[Side] = &[Up, Down, Left, Right];
        const FLAT: &[Side] = &[Left, Right];
        const CLOCK: &[Side] = &[Right, Left];
        const ASIDE: &[Side] = &[Right, Left, Up, Down];
        const AXIS: &[Side] = &[Left, Up];
        // name, seconds, easing, sides, strength
        let (name, secs, ease, sides, strong) = match self {
            MotionKind::Fade => ("Fade", 0.5, SOFT, NONE, false),
            MotionKind::Rise => ("Rise", 0.7, OUT(Quint), BELOW, true),
            MotionKind::Slide => ("Slide", 0.7, OUT(Quint), ANY, false),
            MotionKind::Overshoot => ("Overshoot", 0.7, Ease::Linear, ANY, true),
            MotionKind::Whip => ("Whip", 0.5, OUT(Expo), ANY, true),
            MotionKind::ZoomIn => ("Zoom in", 0.6, OUT(Quint), NONE, true),
            MotionKind::ZoomOut => ("Zoom out", 0.6, OUT(Quint), NONE, true),
            MotionKind::Pop => ("Pop", 0.45, Ease::Linear, NONE, true),
            MotionKind::Slam => ("Slam", 0.7, Ease::Linear, NONE, true),
            MotionKind::Spin => ("Spin", 0.8, OUT(Quint), FLAT, true),
            MotionKind::Roll => ("Roll", 0.9, OUT(Cubic), ANY, true),
            MotionKind::Drop => ("Drop", 1.0, Ease::Linear, ABOVE, true),
            MotionKind::Swing => ("Swing", 1.4, Ease::Linear, FLAT, true),
            MotionKind::Stretch => ("Stretch", 0.8, Ease::Linear, AXIS, true),
            MotionKind::Flip => ("Flip", 0.7, OUT(Back), ANY, false),
            MotionKind::Unfold => ("Unfold", 0.8, OUT(Cubic), ANY, false),
            MotionKind::Wipe => ("Wipe", 0.7, SOFT, ANY, true),
            MotionKind::Curtain => ("Curtain", 0.7, SOFT, AXIS, true),
            MotionKind::Iris => ("Iris", 0.8, SOFT, NONE, true),
            MotionKind::SwitchOn => ("Switch on", 0.6, OUT(Cubic), NONE, false),
            MotionKind::Blur => ("Blur", 0.7, SOFT, NONE, true),
            MotionKind::Pixels => ("Pixels", 0.7, Ease::Linear, NONE, true),
            MotionKind::Glitch => ("Glitch", 0.6, Ease::Linear, NONE, true),
            MotionKind::Shake => ("Shake", 0.7, Ease::Linear, NONE, true),
            MotionKind::Flicker => ("Flicker", 0.8, Ease::Linear, NONE, false),
            MotionKind::Typewriter => ("Typewriter", 1.2, Ease::Linear, NONE, false),
            MotionKind::LettersRise => ("Letters rise", 1.0, OUT(Quint), BELOW, true),
            MotionKind::LettersPop => ("Letters pop", 1.0, OUT(Back), NONE, false),
            MotionKind::LettersGather => ("Letters fly", 1.2, OUT(Quint), NONE, true),
            MotionKind::Pulse => ("Pulse", 1.0, SOFT, NONE, true),
            MotionKind::Float => ("Float", 3.0, SOFT, NONE, true),
            MotionKind::Wiggle => ("Wiggle", 3.0, Ease::Linear, NONE, true),
            MotionKind::Handheld => ("Handheld", 8.0, Ease::Linear, NONE, true),
            MotionKind::Drift => ("Drift", 14.0, SOFT, ANY, true),
            MotionKind::Sway => ("Swing", 2.4, SOFT, NONE, true),
            MotionKind::Turn => ("Spin", 4.0, Ease::Linear, CLOCK, false),
            MotionKind::Tilt => ("Tilt", 4.0, SOFT, AXIS, true),
            MotionKind::Carousel => ("Carousel", 3.0, Ease::Linear, ANY, false),
            MotionKind::Hop => ("Bounce", 0.8, Ease::Linear, NONE, true),
            MotionKind::Jelly => ("Jelly", 1.2, Ease::Linear, NONE, true),
            MotionKind::Heartbeat => ("Heartbeat", 1.2, Ease::Linear, NONE, true),
            MotionKind::Breathe => ("Breathe", 2.0, SOFT, NONE, true),
            MotionKind::Neon => ("Flicker", 2.0, Ease::Linear, NONE, true),
            MotionKind::Static => ("Glitch", 2.5, Ease::Linear, NONE, true),
            MotionKind::SlowIn => ("Slow zoom in", 5.0, Ease::Linear, NONE, true),
            MotionKind::SlowOut => ("Slow zoom out", 5.0, Ease::Linear, NONE, true),
            MotionKind::Pan => ("Slow pan", 5.0, SOFT, ASIDE, true),
            MotionKind::Beat => ("Beat", 0.5, Ease::Linear, NONE, true),
            MotionKind::Walk => ("Walking", 1.1, Ease::Linear, NONE, true),
            MotionKind::Quake => ("Earthquake", 2.0, Ease::Linear, NONE, true),
            MotionKind::Wave => ("Wave", 1.6, Ease::Linear, NONE, true),
            MotionKind::Jitter => ("Jitter", 1.0, Ease::Linear, NONE, true),
        };
        use MotionKind::*;
        let eased = !matches!(self, Wiggle | Handheld | Beat | Walk | Quake | Hop | Jelly | Heartbeat | Neon | Static | Wave | Jitter);
        let letters = matches!(self, Typewriter | LettersRise | LettersPop | LettersGather | Wave | Jitter);
        MotionInfo { name, secs, ease, sides, strong, eased, letters }
    }
}

/// One ready-made animation on a clip.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Motion {
    pub kind: MotionKind,
    /// frames, for a loop the time until it starts over
    pub len: i64,
    pub ease: Ease,
    /// 1 is the normal look, 0 to 2
    pub strength: f32,
    pub side: Side,
    /// frames a loop has already done when the clip starts, so a cut does not make it jump
    #[serde(default)]
    pub done: i64,
    /// what random motion comes from, 0 takes the id of the clip
    #[serde(default)]
    pub seed: Id,
    /// frames it begins later than it could, for an out animation frames it is over earlier
    #[serde(default)]
    pub wait: i64,
    /// a loop starts over with every so manieth beat of the music, 0 when it does not care
    #[serde(default)]
    pub beat: u8,
    /// or it goes by what is heard, `beat` does not count then
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen: Option<Listen>,
}

impl Motion {
    pub fn new(kind: MotionKind, fps: Fps) -> Motion {
        let i = kind.info();
        let len = ((i.secs * fps.f64()).round() as i64).max(1);
        Motion {
            kind,
            len,
            ease: i.ease,
            strength: 1.0,
            side: i.sides.first().copied().unwrap_or(Side::Left),
            done: 0,
            seed: 0,
            wait: 0,
            beat: (kind == MotionKind::Beat) as u8,
            listen: None,
        }
    }

    /// rounds a loop has done at frame `t` of its clip
    fn round(&self, t: f64) -> f64 {
        (t + (self.done - self.wait) as f64) / self.len.max(1) as f64
    }

    pub(super) fn tidy(&mut self) {
        self.len = self.len.clamp(1, FAR);
        self.done = self.done.clamp(-FAR, FAR);
        self.wait = self.wait.clamp(0, FAR);
        self.beat = self.beat.min(64);
        self.strength = self.strength.clamp(0.0, 2.0);
        self.ease.tidy();
        self.listen.iter_mut().for_each(|l| l.tidy());
    }
}

/// What the animations do to a clip, or to one letter of it, at one moment.
/// Nothing in here is in pixels, so every size of the picture looks the same.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    /// fractions of the canvas, of the font size for a letter
    pub shift: [f32; 2],
    /// 1 is just outside the canvas on `side`
    pub travel: f32,
    pub side: Side,
    pub scale: [f32; 2],
    /// degrees
    pub turn: f32,
    /// degrees out of the picture, around the upright and the level axis
    pub tilt: [f32; 2],
    /// the point that stays in place, 0 to 1 in the visible part. None is the anchor.
    pub pivot: Option<[f32; 2]>,
    pub alpha: f32,
    /// visible part, l t r b
    pub mask: [f32; 4],
    /// radius of a round opening, 1 reaches the corners
    pub iris: f32,
    /// soft edge of both, as a part of the clip
    pub soft: f32,
    // the rest is in canvas heights
    pub blur: [f32; 2],
    /// how far red and blue move apart
    pub split: [f32; 2],
    /// size of the squares of a mosaic
    pub block: f32,
    /// how far strips of the picture jump sideways
    pub slice: f32,
    pub seed: f32,
}

impl Pose {
    pub const REST: Pose = Pose {
        shift: [0.0; 2],
        travel: 0.0,
        side: Side::Left,
        scale: [1.0; 2],
        turn: 0.0,
        tilt: [0.0; 2],
        pivot: None,
        alpha: 1.0,
        mask: [-9.0, -9.0, 9.0, 9.0],
        iris: 9.0,
        soft: 0.0,
        blur: [0.0; 2],
        split: [0.0; 2],
        block: 0.0,
        slice: 0.0,
        seed: 0.0,
    };
}

/// same input, same number from 0 to 1, on every machine
pub(super) fn random(seed: u64, n: i64) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (n as u64).wrapping_mul(0xD1B5_4A32_D192_ED03);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

/// -1 to 1
fn jump(seed: u64, n: i64) -> f32 {
    random(seed, n) * 2.0 - 1.0
}

/// Smooth random motion from -1 to 1 that is back where it began after 1. `waves` sets how busy it is.
fn noise(seed: u64, n: i64, u: f32, waves: &[f32]) -> f32 {
    let wave = |(i, w): (usize, &f32)| (TAU * (u * w + random(seed, n * 16 + i as i64))).sin() / (i + 1) as f32;
    let top: f32 = (1..=waves.len()).map(|i| 1.0 / i as f32).sum();
    waves.iter().enumerate().map(wave).sum::<f32>() / top
}

/// 0 to 1 over the first part of the way
fn ramp(x: f32, until: f32) -> f32 {
    Ease::InOut.at(x / until)
}

/// 0, up to 1 and back
fn there_and_back(u: f32) -> f32 {
    1.0 - (2.0 * u.rem_euclid(1.0) - 1.0).abs()
}

fn back(x: f32, over: f32) -> f32 {
    1.0 + (over + 1.0) * (x - 1.0).powi(3) + over * (x - 1.0).powi(2)
}

impl Motion {
    /// `x` goes from 0, gone, to 1, the untouched clip. Leaving plays the same way backwards.
    fn enter(&self, x: f32, secs: f32, seed: u64) -> Pose {
        if x >= 1.0 {
            return Pose::REST;
        }
        let mut p = Pose { side: self.side, ..Pose::REST };
        let s = self.strength;
        let e = self.ease.at(x);
        let t = e.clamp(0.0, 1.0);
        let left = 1.0 - e;
        let [dx, dy] = self.side.vec();
        let turn = self.side.sign();
        match self.kind {
            MotionKind::Fade => p.alpha = e,
            MotionKind::Rise => {
                p.shift = [dx * 0.12 * s * left, dy * 0.12 * s * left];
                p.alpha = ramp(x, 0.5);
            }
            MotionKind::Slide => p.travel = left,
            MotionKind::Overshoot => p.travel = 1.0 - back(t, 1.7 * s),
            MotionKind::Whip => {
                p.travel = left;
                let speed = (self.ease.at(x + 0.02) - self.ease.at(x - 0.02)).abs() / 0.04;
                let b = (speed * 0.03 * s).min(0.12);
                p.blur = [dx.abs() * b, dy.abs() * b];
            }
            MotionKind::ZoomIn => {
                p.scale = [(1.0 - 0.5 * s * left).max(0.0); 2];
                p.alpha = ramp(x, 0.4);
            }
            MotionKind::ZoomOut => {
                p.scale = [1.0 + 0.5 * s * left; 2];
                p.alpha = ramp(x, 0.4);
            }
            MotionKind::Pop => {
                p.scale = [back(t, 3.0 * s).max(0.0); 2];
                p.alpha = ramp(x, 0.2);
            }
            MotionKind::Slam => {
                const HIT: f32 = 0.35;
                let fall = (t / HIT).min(1.0);
                let far = 1.0 - fall.powf(2.5);
                let calm = ((1.0 - t) / (1.0 - HIT)).min(1.0).powi(3) * (t >= HIT) as u8 as f32;
                // lands a little too big, so the shaking does not show the edges of a full picture
                let big = if t < HIT { 1.0 } else { calm };
                p.scale = [1.0 + 2.0 * s * far + 0.05 * s * big; 2];
                p.shift = [0, 1].map(|n| 0.022 * s * calm * noise(seed, n, t, &[7.0, 11.0]));
                p.turn = 1.6 * s * calm * noise(seed, 2, t, &[6.0, 9.0]);
                p.alpha = ramp(fall, 0.8);
                p.blur = [0.02 * s * far * fall; 2];
            }
            MotionKind::Spin => {
                p.turn = turn * 180.0 * s * left;
                p.scale = [(1.0 - 0.7 * left).max(0.0); 2];
                p.alpha = ramp(x, 0.3);
            }
            MotionKind::Roll => {
                p.travel = left;
                p.turn = turn * 360.0 * s * left;
            }
            MotionKind::Drop => {
                p.travel = 1.0 - bounce(t);
                // flat for a moment at each of the three landings
                let hit = [(1.0, 1.0), (2.0, 0.5), (2.5, 0.25)].map(|(at, k)| k * (-((t - at / 2.75) / 0.035f32).powi(2)).exp());
                let k = 0.16 * s * hit.iter().sum::<f32>();
                p.scale = if self.side.flat() { [1.0 - k, 1.0 + k * 0.6] } else { [1.0 + k * 0.6, 1.0 - k] };
                p.pivot = Some([0.5 - dx * 0.5, 0.5 - dy * 0.5]);
            }
            MotionKind::Swing => {
                p.pivot = Some([0.5, 0.0]);
                p.turn = turn * 65.0 * s * (t * PI * 5.0).cos() * (1.0 - t).powi(2);
                p.alpha = ramp(x, 0.15);
            }
            MotionKind::Stretch => {
                let k = (0.75 * s * (t * PI * 4.0).cos() * (1.0 - t).powi(2)).exp();
                p.scale = if self.side.flat() { [k, 1.0 / k] } else { [1.0 / k, k] };
                p.alpha = ramp(x, 0.15);
            }
            MotionKind::Flip => {
                p.tilt = if self.side.flat() { [turn * 88.0 * left, 0.0] } else { [0.0, turn * 88.0 * left] };
                p.alpha = ramp(x, 0.12);
            }
            MotionKind::Unfold => {
                // the far edge comes from behind, towards the viewer it would leave the canvas
                p.tilt = if self.side.flat() { [-turn * 88.0 * left, 0.0] } else { [0.0, -turn * 88.0 * left] };
                p.pivot = Some([0.5 + dx * 0.5, 0.5 + dy * 0.5]);
                p.alpha = ramp(x, 0.12);
            }
            MotionKind::Wipe => {
                p.soft = 0.12 * s;
                let edge = e * (1.0 + p.soft) - p.soft / 2.0;
                match self.side {
                    Side::Left => p.mask[2] = edge,
                    Side::Right => p.mask[0] = 1.0 - edge,
                    Side::Up => p.mask[3] = edge,
                    Side::Down => p.mask[1] = 1.0 - edge,
                }
            }
            MotionKind::Curtain => {
                p.soft = 0.06 * s;
                let half = e * (0.5 + p.soft) - p.soft / 2.0;
                let (a, b) = (0.5 - half, 0.5 + half);
                p.mask = if self.side.flat() { [a, -9.0, b, 9.0] } else { [-9.0, a, 9.0, b] };
            }
            MotionKind::Iris => {
                p.soft = 0.06 * s;
                p.iris = e * (1.0 + p.soft) - p.soft / 2.0;
            }
            MotionKind::SwitchOn => {
                // a bright line first, then it opens, like an old screen
                let line = self.ease.at(x / 0.45);
                let open = self.ease.at((x - 0.4) / 0.6);
                p.scale = [line, 0.03 + 0.97 * open];
            }
            MotionKind::Blur => {
                p.blur = [(0.07 * s * left).max(0.0); 2];
                p.scale = [1.0 + 0.06 * s * left; 2];
                p.alpha = ramp(x, 0.4);
            }
            MotionKind::Pixels => {
                // halves in steps, squares that shrink slowly only shimmer
                p.block = 0.16 * s * 0.5f32.powf((t * 6.0).floor());
                p.alpha = ramp(x, 0.25);
            }
            MotionKind::Glitch => p = self.glitch(p, 1.0 - t, (t * (secs * 15.0).round().max(4.0)) as i64, seed),
            MotionKind::Shake => {
                let k = s * (1.0 - t).powi(2);
                let waves = [(secs * 9.0).round().max(1.0), (secs * 14.0).round().max(2.0)];
                p.shift = [0.05 * k * noise(seed, 0, t, &waves), 0.05 * k * noise(seed, 1, t, &waves)];
                p.turn = 7.0 * k * noise(seed, 2, t, &waves);
                p.scale = [1.0 + 0.1 * k; 2];
                p.alpha = ramp(x, 0.15);
            }
            MotionKind::Flicker => {
                // like a lamp that catches: first short flashes, then longer ones
                let slot = (t * (secs * 18.0).round().max(6.0)) as i64;
                let on = random(seed, slot) < 0.2 + 0.9 * t;
                p.alpha = if on { 0.6 + 0.4 * t } else { 0.12 * t };
            }
            _ => {}
        }
        p
    }

    /// `u` counts periods, every whole number looks the same
    fn cycle(&self, u: f64, secs: f32, seed: u64) -> Pose {
        let mut p = Pose { side: self.side, ..Pose::REST };
        let u = if self.kind.whole() { u.clamp(0.0, 1.0) } else { u.rem_euclid(1.0) } as f32;
        let s = self.strength;
        // away from rest and back, and to both sides of it
        let one = self.ease.at(there_and_back(u));
        let both = 2.0 * self.ease.at(there_and_back(u + 0.25)) - 1.0;
        let [dx, dy] = self.side.vec();
        match self.kind {
            // the same part more in every moment, that looks even
            MotionKind::SlowIn => p.scale = [(1.0 + 0.25 * s).powf(self.ease.at(u)); 2],
            MotionKind::SlowOut => p.scale = [(1.0 + 0.25 * s).powf(1.0 - self.ease.at(u)); 2],
            MotionKind::Pan => {
                // as far as the zoom hides the edges of a full picture
                let far = 0.1 * s;
                p.scale = [1.0 + 2.0 * far; 2];
                p.shift = [dx, dy].map(|d| d * far * 0.98 * (1.0 - 2.0 * self.ease.at(u)));
            }
            MotionKind::Beat => p.scale = [1.0 + 0.15 * s * (1.0 - u / 0.7).max(0.0).powi(2); 2],
            MotionKind::Walk => {
                // two steps a round, the weight goes from side to side
                p.shift = [0.008 * s * (TAU * u).sin(), 0.014 * s * (TAU * u).sin().abs()];
                p.turn = 0.5 * s * (TAU * u).sin();
                p.scale = [1.0 + 0.05 * s; 2];
            }
            MotionKind::Quake => {
                let waves = [11.0, 17.0, 23.0, 31.0];
                p.shift = [0.035 * s * noise(seed, 0, u, &waves), 0.045 * s * noise(seed, 1, u, &waves)];
                p.turn = 2.2 * s * noise(seed, 2, u, &waves);
                p.scale = [1.0 + 0.1 * s; 2];
            }
            MotionKind::Pulse => p.scale = [1.0 + 0.1 * s * one; 2],
            MotionKind::Float => {
                p.shift = [0.0, -0.025 * s * both];
                p.turn = 1.2 * s * (TAU * u).cos();
            }
            MotionKind::Wiggle => {
                let waves = [2.0, 3.0, 5.0];
                p.shift = [0.025 * s * noise(seed, 0, u, &waves), 0.03 * s * noise(seed, 1, u, &waves)];
                p.turn = 5.0 * s * noise(seed, 2, u, &waves);
            }
            MotionKind::Handheld => {
                // slow drift of the arms, quick small steps on top, and enough zoom to hide the edges
                let waves = [2.0, 3.0, 5.0, 11.0, 17.0];
                p.shift = [0.014 * s * noise(seed, 0, u, &waves), 0.018 * s * noise(seed, 1, u, &waves)];
                p.turn = 0.7 * s * noise(seed, 2, u, &waves[..3]);
                p.scale = [1.0 + 0.07 * s; 2];
            }
            MotionKind::Drift => {
                p.scale = [1.0 + 0.14 * s * one; 2];
                p.shift = [-dx * 0.055 * s * one, -dy * 0.055 * s * one];
            }
            MotionKind::Sway => {
                p.pivot = Some([0.5, 0.0]);
                p.turn = 9.0 * s * both;
            }
            MotionKind::Turn => p.turn = self.side.sign() * 360.0 * self.ease.at(u),
            MotionKind::Tilt => {
                let small = 6.0 * s * (TAU * u).cos();
                p.tilt = if self.side.flat() { [28.0 * s * both, small] } else { [small, 28.0 * s * both] };
            }
            MotionKind::Carousel => {
                let a = self.side.sign() * 360.0 * self.ease.at(u);
                p.tilt = if self.side.flat() { [a, 0.0] } else { [0.0, a] };
            }
            MotionKind::Hop => {
                let h = 4.0 * u * (1.0 - u);
                let k = 0.13 * s * (1.0 - h / 0.35).max(0.0).powi(2);
                p.shift = [0.0, -0.09 * s * h];
                p.scale = [1.0 + k * 0.7, 1.0 - k];
                p.pivot = Some([0.5, 1.0]);
            }
            MotionKind::Jelly => {
                let k = 1.0 + 0.09 * s * (TAU * u).sin() + 0.03 * s * (2.0 * TAU * u).sin();
                p.scale = [k, 1.0 / k];
            }
            MotionKind::Heartbeat => {
                let beat = |at: f32| {
                    let d = (u - at).abs();
                    (-(d.min(1.0 - d) / 0.055).powi(2)).exp()
                };
                p.scale = [1.0 + 0.16 * s * (beat(0.12) + 0.6 * beat(0.34)); 2];
            }
            MotionKind::Breathe => p.alpha = (1.0 - 0.55 * s * one).max(0.0),
            MotionKind::Neon => {
                let slots = (secs * 14.0).round().max(4.0);
                let r = random(seed, (u * slots) as i64);
                p.alpha = (1.0 - s * if r < 0.16 { 0.75 } else { 0.12 * r }).max(0.0);
            }
            MotionKind::Static => {
                // two short bursts, calm in between
                let near = |from: f32, len: f32| if (from..from + len).contains(&u) { 1.0 } else { 0.0 };
                let k = near(0.1, 0.12) + 0.6 * near(0.62, 0.07);
                if k > 0.0 {
                    p = self.glitch(p, k * 0.7, (u * (secs * 15.0).round().max(8.0)) as i64, seed);
                    p.alpha = 1.0;
                }
            }
            _ => {}
        }
        p
    }

    /// everything jumps at once, and the jumps get smaller with `k`
    fn glitch(&self, p: Pose, k: f32, slot: i64, seed: u64) -> Pose {
        let s = self.strength * (0.1 + 0.9 * k);
        let j = |n| jump(seed, slot * 8 + n);
        Pose {
            shift: [0.05 * s * j(0), 0.012 * s * j(1)],
            split: [0.022 * s * (0.4 + 0.6 * random(seed, slot * 8 + 2)) * j(3).signum(), 0.004 * s * j(4)],
            slice: 0.2 * s,
            seed: (random(seed, slot * 8 + 5) * 4096.0).floor(),
            alpha: if random(seed, slot * 8 + 6) < 0.45 * k * k { 0.0 } else { 1.0 },
            ..p
        }
    }

    /// letter `i` of `n`, on top of what the whole clip does
    fn enter_letter(&self, x: f32, i: usize, n: usize, seed: u64) -> Pose {
        if x >= 1.0 {
            return Pose::REST;
        }
        let mut p = Pose { side: self.side, ..Pose::REST };
        let at = i as f32 / n.max(1) as f32;
        if self.kind == MotionKind::Typewriter {
            p.alpha = (self.ease.at(x) * (n as f32 + 0.5) > i as f32 + 0.5) as u8 as f32;
            return p;
        }
        // each letter takes part of the time, the last one ends with the animation
        const PART: f32 = 0.45;
        let x = ((x - at * (1.0 - PART)) / PART).clamp(0.0, 1.0);
        let s = self.strength;
        let left = 1.0 - self.ease.at(x);
        let [dx, dy] = self.side.vec();
        let seed = seed ^ (i as u64) << 32;
        match self.kind {
            MotionKind::LettersRise => {
                p.shift = [dx * 0.8 * s * left, dy * 0.8 * s * left];
                p.alpha = ramp(x, 0.6);
            }
            MotionKind::LettersPop => {
                p.scale = [(1.0 - left).max(0.0); 2];
                p.alpha = ramp(x, 0.2);
            }
            MotionKind::LettersGather => {
                p.shift = [2.4 * s * left * jump(seed, 0), 1.8 * s * left * jump(seed, 1)];
                p.turn = 160.0 * s * left * jump(seed, 2);
                p.scale = [1.0 + 0.8 * s * left * random(seed, 3); 2];
                p.alpha = ramp(x, 0.5);
            }
            _ => {}
        }
        p
    }

    fn cycle_letter(&self, u: f64, i: usize, secs: f32, seed: u64) -> Pose {
        let mut p = Pose { side: self.side, ..Pose::REST };
        let u = u.rem_euclid(1.0) as f32;
        let s = self.strength;
        match self.kind {
            MotionKind::Wave => p.shift = [0.0, -0.14 * s * (TAU * (u - i as f32 * 0.09)).sin()],
            MotionKind::Jitter => {
                // drawn anew a few times a second, like animation on paper
                let slots = (secs * 8.0).round().max(2.0);
                let j = |n| jump(seed ^ (i as u64) << 32, (u * slots) as i64 * 4 + n);
                p.shift = [0.035 * s * j(0), 0.045 * s * j(1)];
                p.turn = 6.0 * s * j(2);
            }
            _ => {}
        }
        p
    }
}

/// which part of a clip a ready-made animation is for
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum When {
    #[default]
    In,
    Out,
    Loop,
}

impl When {
    /// in the order they are applied
    pub const ALL: [When; 3] = [When::Loop, When::In, When::Out];
}

/// more at once than anybody can follow, a file with thousands would only be there to hang the program
const MOST: usize = 16;

/// Lists of animations in project files. There used to be one or none, and that is still how those are written,
/// so older versions open them.
pub(super) mod one_or_many {
    use super::Motion;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved {
        One(Option<Motion>),
        Many(Vec<Motion>),
    }

    pub fn serialize<S: Serializer>(all: &Vec<Motion>, s: S) -> Result<S::Ok, S::Error> {
        if all.len() < 2 { all.first().serialize(s) } else { all.serialize(s) }
    }
    pub fn deserialize<'a, D: Deserializer<'a>>(d: D) -> Result<Vec<Motion>, D::Error> {
        Ok(match Saved::deserialize(d)? {
            Saved::One(m) => m.into_iter().collect(),
            Saved::Many(all) => all,
        })
    }
}

impl Clip {
    /// every ready-made animation, for the few places that treat them alike
    pub fn motions(&mut self) -> impl Iterator<Item = &mut Motion> {
        self.anim_in.iter_mut().chain(&mut self.anim_out).chain(&mut self.anim_loop)
    }
    pub fn moves(&self, w: When) -> &Vec<Motion> {
        match w {
            When::In => &self.anim_in,
            When::Out => &self.anim_out,
            When::Loop => &self.anim_loop,
        }
    }
    pub fn moves_mut(&mut self, w: When) -> &mut Vec<Motion> {
        match w {
            When::In => &mut self.anim_in,
            When::Out => &mut self.anim_out,
            When::Loop => &mut self.anim_loop,
        }
    }
    /// One more on top of those that are there.
    pub fn add_motion(&mut self, w: When, m: Motion) {
        let n = self.moves(w).len();
        if n < MOST {
            // two random ones must not shake the same way
            let seed = if n == 0 { 0 } else { (if self.seed == 0 { self.id } else { self.seed }) ^ (n as Id) << 40 };
            let m = self.fitted(m);
            self.moves_mut(w).push(Motion { seed, ..m });
        }
    }
    /// one that goes over the whole clip gets its length
    pub fn fitted(&self, m: Motion) -> Motion {
        if m.kind.whole() { Motion { len: self.len, done: 0, ..m } } else { m }
    }
    pub(super) fn whole_motions(&mut self) -> impl Iterator<Item = &mut Motion> {
        self.anim_loop.iter_mut().filter(|m| m.kind.whole())
    }
    pub(super) fn tidy_motions(&mut self) {
        When::ALL.iter().for_each(|w| self.moves_mut(*w).truncate(MOST));
        self.motions().for_each(|m| m.tidy());
    }

    /// How far an in or out animation is at frame `t`, from 0, gone, to 1. When the clip is too short for both ends they
    /// share it. `tail`: frames the clip goes on under the transition of the next one.
    fn progress(&self, m: &Motion, out: bool, t: f64, tail: i64) -> f32 {
        let all = (self.len + tail) as f64;
        let long = |l: &[Motion]| l.iter().map(|m| m.len + m.wait).max().unwrap_or(0) as f64;
        let fit = (all / (long(&self.anim_in) + long(&self.anim_out)).max(1.0)).min(1.0);
        // the middle of the frame, so in and out are exact mirrors
        let t = t + 0.5;
        let t = if out { all - t } else { t } - m.wait as f64 * fit;
        (t / (m.len as f64 * fit).max(1e-6)).clamp(0.0, 1.0) as f32
    }

    fn seed(&self, m: &Motion, w: When) -> u64 {
        (if m.seed == 0 { self.id } else { m.seed }) << 2 | (w != When::Loop) as u64
    }

    /// what one ready-made animation does at frame `t`
    pub fn pose(&self, w: When, i: usize, t: f64, tail: i64, fps: Fps) -> Pose {
        let m = &self.moves(w)[i];
        let (secs, seed) = (fps.secs(m.len) as f32, self.seed(m, w));
        match w {
            When::Loop => m.cycle(m.round(t), secs, seed),
            _ => m.enter(self.progress(m, w == When::Out, t, tail), secs, seed),
        }
    }

    /// what all of them do, to apply in this order
    pub fn poses(&self, t: f64, tail: i64, fps: Fps) -> Vec<Pose> {
        self.numbered().map(|(w, i)| self.pose(w, i, t, tail, fps)).collect()
    }

    fn numbered(&self) -> impl Iterator<Item = (When, usize)> {
        When::ALL.into_iter().flat_map(|w| (0..self.moves(w).len()).map(move |i| (w, i)))
    }

    /// Letters move on their own at frame `t`. Otherwise the text can be drawn in one piece.
    pub fn moves_letters(&self, t: f64, tail: i64) -> bool {
        let on = |w: When, m: &Motion| m.kind.info().letters && (w == When::Loop || self.progress(m, w == When::Out, t, tail) < 1.0);
        matches!(self.kind, Kind::Text(_)) && When::ALL.iter().any(|w| self.moves(*w).iter().any(|m| on(*w, m)))
    }

    /// the same as `poses` for letter `k` of `n`
    pub fn letter(&self, t: f64, tail: i64, fps: Fps, k: usize, n: usize) -> Vec<Pose> {
        let one = |(w, i)| {
            let m: &Motion = &self.moves(w)[i];
            let seed = self.seed(m, w);
            match w {
                When::Loop => m.cycle_letter(m.round(t), k, fps.secs(m.len) as f32, seed),
                _ => m.enter_letter(self.progress(m, w == When::Out, t, tail), k, n, seed),
            }
        };
        self.numbered().map(one).collect()
    }
}
