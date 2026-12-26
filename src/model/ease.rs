use crate::lang::text_in;
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Curve {
    Sine,
    Quad,
    Cubic,
    Quart,
    Quint,
    Expo,
    Circ,
    Back,
    Elastic,
    Bounce,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Dir {
    In,
    Out,
    InOut,
}

/// How a value gets from one key to the next.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Ease {
    Linear,
    Hold,
    // the first projects only had these three, the names have to stay
    In,
    Out,
    InOut,
    Curve(Curve, Dir),
    /// x1, y1, x2, y2 as in css
    Bezier(f32, f32, f32, f32),
    Steps(u32),
    /// the way between two keys counts as one second
    Spring {
        stiffness: f32,
        damping: f32,
        mass: f32,
    },
}

impl Curve {
    pub const ALL: [(Curve, &'static str); 10] = [
        (Curve::Sine, "Sine"),
        (Curve::Quad, "Quad"),
        (Curve::Cubic, "Cubic"),
        (Curve::Quart, "Quart"),
        (Curve::Quint, "Quint"),
        (Curve::Expo, "Expo"),
        (Curve::Circ, "Circ"),
        (Curve::Back, "Back"),
        (Curve::Elastic, "Elastic"),
        (Curve::Bounce, "Bounce"),
    ];

    /// the "in" shape, the other two are made from it
    fn start(self, x: f32) -> f32 {
        match self {
            Curve::Sine => 1.0 - (x * PI / 2.0).cos(),
            Curve::Quad => x * x,
            Curve::Cubic => x.powi(3),
            Curve::Quart => x.powi(4),
            Curve::Quint => x.powi(5),
            // the plain formula misses 0 by a thousandth
            Curve::Expo => (2f32.powf(10.0 * x) - 1.0) / 1023.0,
            Curve::Circ => 1.0 - (1.0 - x * x).max(0.0).sqrt(),
            Curve::Back => x * x * (2.70158 * x - 1.70158),
            Curve::Elastic => 2f32.powf(10.0 * x - 10.0) * ((x - 1.0) * PI * 20.0 / 3.0).cos() * x.min(0.1) * 10.0,
            Curve::Bounce => 1.0 - bounce(1.0 - x),
        }
    }
}

/// falls to 1 and jumps back up three times, lower each time
pub(super) fn bounce(x: f32) -> f32 {
    let hop = |at: f32, low: f32| 7.5625 * (x - at / 2.75).powi(2) + low;
    match x * 2.75 {
        t if t < 1.0 => hop(0.0, 0.0),
        t if t < 2.0 => hop(1.5, 0.75),
        t if t < 2.5 => hop(2.25, 0.9375),
        _ => hop(2.625, 0.984375),
    }
}

impl Ease {
    /// good starting points for the kinds with numbers of their own
    pub const BEZIER: Ease = Ease::Bezier(0.65, 0.0, 0.1, 1.0);
    pub const STEPS: Ease = Ease::Steps(6);
    pub const SPRING: Ease = Ease::Spring { stiffness: 170.0, damping: 12.0, mass: 1.0 };

    /// everything a menu should offer
    pub fn all() -> Vec<Ease> {
        let curves = Curve::ALL.iter().flat_map(|c| [Dir::In, Dir::Out, Dir::InOut].map(|d| Ease::Curve(c.0, d)));
        [Ease::Linear, Ease::Hold, Ease::InOut].into_iter().chain(curves).chain([Ease::BEZIER, Ease::STEPS, Ease::SPRING]).collect()
    }

    pub fn name(self) -> String {
        match self {
            Ease::Linear => t!("Linear").into(),
            Ease::Hold => t!("Hold").into(),
            Ease::InOut => t!("Smooth").into(),
            Ease::In => Ease::Curve(Curve::Cubic, Dir::In).name(),
            Ease::Out => Ease::Curve(Curve::Cubic, Dir::Out).name(),
            Ease::Curve(c, d) => {
                let name = Curve::ALL.iter().find(|x| x.0 == c).map_or("", |x| text_in("ease", x.1));
                let dir = [text_in("ease", "in"), text_in("ease", "out"), text_in("ease", "in-out")][d as usize];
                format!("{name} {dir}")
            }
            Ease::Bezier(..) => t!("Bezier").into(),
            Ease::Steps(_) => t!("Steps").into(),
            Ease::Spring { .. } => t!("Spring").into(),
        }
    }

    /// 0 at 0 and 1 at 1, some curves leave that range in between
    pub fn at(self, x: f32) -> f32 {
        if x <= 0.0 || x >= 1.0 {
            return (x >= 1.0) as u8 as f32;
        }
        match self {
            Ease::Linear => x,
            Ease::Hold => 0.0,
            Ease::In => x * x * x,
            Ease::Out => 1.0 - (1.0 - x).powi(3),
            Ease::InOut => x * x * (3.0 - 2.0 * x),
            Ease::Curve(c, Dir::In) => c.start(x),
            Ease::Curve(c, Dir::Out) => 1.0 - c.start(1.0 - x),
            Ease::Curve(c, Dir::InOut) if x < 0.5 => c.start(2.0 * x) / 2.0,
            Ease::Curve(c, Dir::InOut) => 1.0 - c.start(2.0 - 2.0 * x) / 2.0,
            Ease::Bezier(x1, y1, x2, y2) => {
                let on = |a: f32, b: f32, t: f32| 3.0 * (1.0 - t).powi(2) * t * a + 3.0 * (1.0 - t) * t * t * b + t.powi(3);
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..24 {
                    let mid = (lo + hi) / 2.0;
                    if on(x1.clamp(0.0, 1.0), x2.clamp(0.0, 1.0), mid) < x { lo = mid } else { hi = mid }
                }
                on(y1, y2, (lo + hi) / 2.0)
            }
            Ease::Steps(n) => (x * n.max(1) as f32).floor() / n.max(1) as f32,
            Ease::Spring { stiffness, damping, mass } => {
                let speed = (stiffness / mass).sqrt();
                let mut calm = damping / (2.0 * (stiffness * mass).sqrt());
                if (calm - 1.0).abs() < 1e-3 {
                    calm = 1.001; // the formulas divide by the distance to 1
                }
                let swing = |t: f32| {
                    if calm < 1.0 {
                        let w = speed * (1.0 - calm * calm).sqrt();
                        1.0 - (-calm * speed * t).exp() * ((w * t).cos() + calm * speed / w * (w * t).sin())
                    } else {
                        let root = (calm * calm - 1.0).sqrt();
                        let (a, b) = (-speed * (calm - root), -speed * (calm + root));
                        1.0 - (b * (a * t).exp() - a * (b * t).exp()) / (b - a)
                    }
                };
                // whatever is left after that second is spread over the way
                swing(x) + (1.0 - swing(1.0)) * x
            }
        }
    }

    /// the same way walked backwards
    pub(super) fn mirrored(self) -> Ease {
        match self {
            Ease::In => Ease::Out,
            Ease::Out => Ease::In,
            Ease::Curve(c, Dir::In) => Ease::Curve(c, Dir::Out),
            Ease::Curve(c, Dir::Out) => Ease::Curve(c, Dir::In),
            Ease::Bezier(x1, y1, x2, y2) => Ease::Bezier(1.0 - x2, 1.0 - y2, 1.0 - x1, 1.0 - y1),
            e => e, // hold, steps and springs have no mirror image, they start over from the other side
        }
    }

    /// speed at the end, 1 is the speed of a straight line
    pub(super) fn end_speed(self) -> f32 {
        const H: f32 = 1e-3;
        if matches!(self, Ease::Hold | Ease::Steps(_)) {
            return 0.0;
        }
        (3.0 - 4.0 * self.at(1.0 - H) + self.at(1.0 - 2.0 * H)) / (2.0 * H)
    }

    /// keep numbers from a file inside the range the formulas can take
    pub fn tidy(&mut self) {
        match self {
            Ease::Bezier(x1, y1, x2, y2) => {
                (*x1, *x2) = (x1.clamp(0.0, 1.0), x2.clamp(0.0, 1.0));
                (*y1, *y2) = (y1.clamp(-3.0, 4.0), y2.clamp(-3.0, 4.0));
            }
            Ease::Steps(n) => *n = (*n).clamp(1, 1000),
            Ease::Spring { stiffness, damping, mass } => {
                *stiffness = stiffness.clamp(1.0, 2000.0);
                *damping = damping.clamp(0.0, 200.0);
                *mass = mass.clamp(0.1, 20.0);
            }
            _ => {}
        }
    }
}
