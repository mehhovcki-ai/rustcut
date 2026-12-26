//! Small formulas for one value, like `value + wiggle(3, 20)`. They come from project files of strangers, so there is
//! nothing in here that repeats or remembers: a formula is read once from left to right and is worked out on the way.
use super::animation::random;
use std::f64::consts::PI;

/// longer than anybody types, short enough that reading it never takes time
pub const LONGEST: usize = 400;
const DEEPEST: usize = 32;

/// What names mean. The first is the clip in quotes in front of a name, if there is one.
pub type Names<'a> = &'a dyn Fn(Option<&str>, &str) -> Option<f64>;

/// every function and what it is for, for the help in the window
pub const FUNCTIONS: [(&str, &str); 12] = [
    ("wiggle(3, 20)", "restless, 3 times a second and up to 20 to each side"),
    ("noise(time)", "soft and random, -1 to 1"),
    ("random(frame)", "another number from 0 to 1 for every whole number"),
    ("sin(time * 2)", "swings from -1 to 1"),
    ("cos(time * 2)", "the same a quarter later"),
    ("if(time > 2, 10, 0)", "one or the other"),
    ("mix(0, 100, beat)", "from the first to the second"),
    ("clamp(value, 0, 50)", "never below or above"),
    ("min(a, b)", "the smaller one"),
    ("max(a, b)", "the larger one"),
    ("abs(x)", "without its sign"),
    ("floor(x)", "down to a whole number"),
];

struct Reader<'a> {
    text: &'a str,
    at: usize,
    deep: usize,
    names: Names<'a>,
    seed: u64,
}

type Got = Result<f64, String>;

/// The result, or what is wrong in words. `seed` makes random things different for every clip.
pub fn formula(text: &str, names: Names, seed: u64) -> Got {
    if text.len() > LONGEST {
        return Err(format!("too long, {LONGEST} letters are the most"));
    }
    let mut r = Reader { text, at: 0, deep: 0, names, seed };
    if r.rest().is_empty() {
        return Err("write something like value + 10".into());
    }
    let v = r.compare()?;
    match r.rest().chars().next() {
        Some(c) => Err(format!("did not expect \"{c}\" here")),
        None if v.is_finite() => Ok(v),
        None => Err("the result is not a number, something is divided by 0".into()),
    }
}

/// soft random movement from -1 to 1 through a new number at every whole `x`
fn noise(seed: u64, x: f64) -> f64 {
    let (n, f) = (x.floor(), x - x.floor());
    let at = |n: f64| random(seed, n as i64) as f64 * 2.0 - 1.0;
    at(n) + (at(n + 1.0) - at(n)) * f * f * (3.0 - 2.0 * f)
}

impl<'a> Reader<'a> {
    fn rest(&mut self) -> &'a str {
        let rest = &self.text[self.at..];
        let next = rest.trim_start();
        self.at += rest.len() - next.len();
        next
    }
    fn eat(&mut self, what: &str) -> bool {
        let yes = self.rest().starts_with(what);
        self.at += if yes { what.len() } else { 0 };
        yes
    }
    fn need(&mut self, what: &str) -> Result<(), String> {
        if self.eat(what) { Ok(()) } else { Err(format!("a \"{what}\" is missing")) }
    }
    fn word(&mut self) -> &'a str {
        let rest = self.rest();
        let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
        self.at += end;
        &rest[..end]
    }

    fn compare(&mut self) -> Got {
        self.deep += 1;
        if self.deep > DEEPEST {
            return Err("too many brackets inside each other".into());
        }
        let mut a = self.sum()?;
        loop {
            // the longer signs first
            let Some(sign) = ["<=", ">=", "==", "!=", "<", ">"].into_iter().find(|s| self.eat(s)) else { break };
            let b = self.sum()?;
            let yes = match sign {
                "<=" => a <= b,
                ">=" => a >= b,
                "==" => (a - b).abs() < 1e-6,
                "!=" => (a - b).abs() >= 1e-6,
                "<" => a < b,
                _ => a > b,
            };
            a = yes as u8 as f64;
        }
        self.deep -= 1;
        Ok(a)
    }
    fn sum(&mut self) -> Got {
        let mut a = self.product()?;
        loop {
            if self.eat("+") {
                a += self.product()?;
            } else if self.eat("-") {
                a -= self.product()?;
            } else {
                return Ok(a);
            }
        }
    }
    fn product(&mut self) -> Got {
        let mut a = self.signed()?;
        loop {
            if self.eat("*") {
                a *= self.signed()?;
            } else if self.eat("/") {
                a /= self.signed()?;
            } else if self.eat("%") {
                // like the hours of a clock, also below 0
                a = a.rem_euclid(self.signed()?);
            } else {
                return Ok(a);
            }
        }
    }
    fn signed(&mut self) -> Got {
        let mut minus = false;
        while self.eat("-") {
            minus = !minus;
        }
        let a = self.one()?;
        let a = if self.eat("^") {
            self.deep += 1;
            if self.deep > DEEPEST {
                return Err("too many powers of each other".into());
            }
            let b = self.signed()?;
            self.deep -= 1;
            a.powf(b)
        } else {
            a
        };
        Ok(if minus { -a } else { a })
    }
    fn one(&mut self) -> Got {
        if self.eat("(") {
            let v = self.compare()?;
            self.need(")")?;
            return Ok(v);
        }
        if self.eat("\"") {
            let rest = &self.text[self.at..];
            let end = rest.find('"').ok_or("a quote is not closed")?;
            let clip = &rest[..end];
            self.at += end + 1;
            self.need(".")?;
            let name = self.name();
            return (self.names)(Some(clip), &name).ok_or(format!("there is no {name} on a clip \"{clip}\""));
        }
        match self.rest().chars().next() {
            Some(c) if c.is_ascii_digit() || c == '.' => {
                let rest = self.rest();
                let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
                self.at += end;
                rest[..end].parse().map_err(|_| format!("{} is not a number", &rest[..end]))
            }
            Some(c) if c.is_alphabetic() => {
                let name = self.name();
                if self.eat("(") {
                    return self.call(&name);
                }
                if name == "pi" {
                    return Ok(PI);
                }
                (self.names)(None, &name).ok_or(format!("nobody knows \"{name}\""))
            }
            Some(c) => Err(format!("did not expect \"{c}\" here")),
            None => Err("something is missing at the end".into()),
        }
    }
    /// a word, or two with a dot between them such as blur.radius
    fn name(&mut self) -> String {
        let mut name = self.word().to_lowercase();
        if self.text[self.at..].starts_with('.') {
            self.at += 1;
            name = format!("{name}.{}", self.word().to_lowercase());
        }
        name
    }
    fn call(&mut self, name: &str) -> Got {
        let mut v = vec![];
        while !self.eat(")") {
            if !v.is_empty() {
                self.need(",")?;
            }
            v.push(self.compare()?);
        }
        let time = || (self.names)(None, "time").unwrap_or(0.0);
        Ok(match (name, &v[..]) {
            ("sin", [x]) => x.sin(),
            ("cos", [x]) => x.cos(),
            ("abs", [x]) => x.abs(),
            ("floor", [x]) => x.floor(),
            ("min", [first, rest @ ..]) => rest.iter().fold(*first, |a, b| a.min(*b)),
            ("max", [first, rest @ ..]) => rest.iter().fold(*first, |a, b| a.max(*b)),
            // f64::clamp stops the program when the ends are the wrong way around
            ("clamp", [x, a, b]) => x.min(a.max(*b)).max(a.min(*b)),
            ("mix", [a, b, x]) => a + (b - a) * x,
            ("if", [c, a, b]) => {
                if *c != 0.0 {
                    *a
                } else {
                    *b
                }
            }
            ("random", [x]) => random(self.seed, x.floor() as i64) as f64,
            ("noise", [x]) => noise(self.seed, *x),
            // like people know it from After Effects, only that the value is added by hand
            ("wiggle", [often, far]) => {
                let x = time() * often;
                (noise(self.seed ^ 1, x) + 0.5 * noise(self.seed ^ 2, x * 2.0)) / 1.5 * far
            }
            (n, v) => match FUNCTIONS.iter().find(|f| f.0.split('(').next() == Some(n)) {
                Some(f) => return Err(format!("{n} is used like {}, not with {} numbers", f.0, v.len())),
                None => return Err(format!("there is no {n}( )")),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(clip: Option<&str>, name: &str) -> Option<f64> {
        Some(match (clip, name) {
            (None, "value") => 50.0,
            (None, "time") => 2.25,
            (None, "blur.radius") => 4.0,
            (Some("my logo.png"), "x") => 7.0,
            _ => return None,
        })
    }

    #[test]
    fn formulas_that_work() {
        for (text, want) in [
            ("1 + 2 * 3", 7.0),
            ("(1+2)*3 - -4", 13.0),
            ("-2^2", -4.0),
            ("2^3^2", 512.0),
            ("10 - 4 - 3", 3.0),
            ("-1 % 5", 4.0),
            ("Value / 4 + .5", 13.0),
            ("time > 2", 1.0),
            ("if(time >= 3, 10, value) + 1", 51.0),
            ("\"my logo.png\".x * blur.radius", 28.0),
            ("clamp(value, 60, 10) + clamp(5, 10, 20)", 60.0),
            ("mix(0, 100, .25) + min(3, 1, 2) + max(3, 9)", 35.0),
            ("floor(sin(pi / 2) * 10.5) + abs(-2) + cos(0)", 13.0),
        ] {
            let got = formula(text, &names, 1).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert!((got - want).abs() < 1e-9, "{text}: {got} instead of {want}");
        }
        // random, but always the same, within its limits, and without jumps
        let at = |t: f64| formula("wiggle(3, 20)", &move |_, n| (n == "time").then_some(t), 7).unwrap();
        let all: Vec<f64> = (0..3000).map(|i| at(i as f64 / 100.0)).collect();
        assert!(all.iter().all(|v| v.abs() <= 20.0) && all.iter().any(|v| *v > 8.0) && all.iter().any(|v| *v < -8.0));
        assert!(all.windows(2).all(|w| (w[0] - w[1]).abs() < 3.0));
        assert_eq!(at(1.23), at(1.23));
        assert_ne!(formula("noise(time)", &names, 1), formula("noise(time)", &names, 2));
        // the examples in the help are right
        for (example, _) in FUNCTIONS {
            formula(example, &|_, n| (n.len() < 6).then_some(1.0), 1).unwrap_or_else(|e| panic!("{example}: {e}"));
        }
    }

    #[test]
    fn formulas_that_do_not() {
        for (text, says) in [
            ("", "write something"),
            ("  ", "write something"),
            ("1 +", "missing at the end"),
            ("(1", "\")\" is missing"),
            ("1 2", "did not expect \"2\""),
            ("speed * 2", "nobody knows \"speed\""),
            ("sin(1, 2)", "is used like sin(time * 2)"),
            ("loop(1)", "there is no loop( )"),
            ("1 / 0", "not a number"),
            ("(0-1)^.5", "not a number"),
            ("\"logo", "quote is not closed"),
            ("\"logo\".x", "no x on a clip \"logo\""),
            ("1.2.3", "is not a number"),
            ("värde * 2", "nobody knows \"värde\""),
            ("min()", "is used like"),
        ] {
            let e = formula(text, &names, 1).unwrap_err();
            assert!(e.contains(says), "{text}: {e}");
        }
        assert!(formula(&"(".repeat(300), &names, 1).unwrap_err().contains("brackets"));
        assert!(formula(&"2^".repeat(150), &names, 1).unwrap_err().contains("powers"));
        assert!(formula(&"-".repeat(399), &names, 1).is_err());
        assert!(formula(&"1+".repeat(400), &names, 1).unwrap_err().contains("too long"));
        // whatever bytes a file holds, it only ever says no
        let signs: Vec<char> = "0123456789.+-*/%^()<>=!,\" abcdefsintimevalue_ü日".chars().collect();
        let mut n = 12345u64;
        for _ in 0..20_000 {
            let mut next = || {
                n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (n >> 33) as usize
            };
            let len = next() % 40;
            let text: String = (0..len).map(|_| signs[next() % signs.len()]).collect();
            let _ = formula(&text, &names, 1);
        }
    }
}
