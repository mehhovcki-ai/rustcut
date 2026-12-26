//! Playing on a computer that can not draw every picture in time: the player gets smaller until it can, and sharp again when
//! one stops. What counts is for how long the window is away, next to how long a picture is up. Counting pictures would be
//! wrong: 60 a second on a screen of 60 Hz never fall together with it, some are seen twice and others not at all, and of 120
//! half are left out. Pictures that come late from a decoder are no business of this, for those there are proxies.

/// lines of the player, from sharp to smooth. Below that thin lines fall apart, and one sees nothing any more
const SIZES: [u32; 6] = [2160, 1440, 1080, 720, 540, 360];
/// The window is away for too long when it takes so much longer than a picture is up. Once is no reason, a program may have
/// started next door: it has to be for more than half of the time
const SLOW: f64 = 1.3;
/// seconds and rounds of the window one looks at before saying so
const LOOK: (f64, usize) = (0.7, 5);
/// smooth for so many seconds, then it may try to be sharper. Twice as long each time that went wrong
const PATIENCE: f64 = 4.0;

#[derive(Default)]
pub struct Smooth {
    wanted: u32,
    /// lines while playing, kept for the next time one plays
    lines: u32,
    /// when the window was drawn last, and how long each round took since the last look
    last: Option<f64>,
    took: Vec<f64>,
    trial: Option<Trial>,
    /// smaller was no quicker, so something else is slow. Until the end of this playing
    useless: bool,
    good: f64,
    /// how many times sharper was too slow
    failed: i32,
    said: bool,
}

enum Trial {
    /// from so many lines, where a round took so long
    Down(u32, f64),
    Up(u32),
}

impl Smooth {
    /// How many lines the player should have, and whether that is worth a word. `every` is how many seconds a picture is up, None
    /// while nothing plays.
    pub fn lines(&mut self, wanted: u32, every: Option<f64>, now: f64) -> (u32, bool) {
        if self.wanted != wanted {
            *self = Smooth { wanted, lines: wanted, said: self.said, ..Default::default() };
        }
        let Some(every) = every else {
            match self.trial.take() {
                Some(Trial::Down(n, _) | Trial::Up(n)) => self.lines = n,
                None => {}
            }
            (self.last, self.useless, self.good, self.failed) = (None, false, 0.0, 0);
            self.took.clear();
            return (wanted, false);
        };
        // the window was hidden: nothing one could learn from
        self.took.extend(self.last.replace(now).map(|t| now - t).filter(|t| *t < 1.0));
        let all: f64 = self.took.iter().sum();
        if all < LOOK.0 || self.took.len() < LOOK.1 {
            return (self.lines, false);
        }
        let one = all / self.took.len() as f64;
        let long: f64 = self.took.iter().filter(|t| **t > every * SLOW).sum();
        self.took.clear();
        let news = self.judge(one, long > all / 2.0, all);
        (self.lines, news && !std::mem::replace(&mut self.said, true))
    }

    /// a round took `one` seconds. True when being smaller has helped
    fn judge(&mut self, one: f64, slow: bool, all: f64) -> bool {
        let smaller = SIZES.into_iter().find(|n| *n < self.lines);
        match self.trial.take() {
            Some(Trial::Up(from)) if slow => {
                (self.lines, self.good) = (from, 0.0);
                self.failed += 1;
            }
            // one step can be too short for a screen that shows a picture for two of its rounds or for one
            Some(Trial::Down(from, was)) if slow && one > was * 0.85 => match smaller.filter(|_| self.lines * 2 > from) {
                Some(n) => (self.lines, self.trial) = (n, Some(Trial::Down(from, was))),
                None => (self.lines, self.useless) = (from, true),
            },
            Some(Trial::Down(..)) => return true,
            _ if slow && !self.useless => {
                if let Some(n) = smaller {
                    self.trial = Some(Trial::Down(self.lines, one));
                    self.lines = n;
                }
                self.good = 0.0;
            }
            _ if slow => {}
            _ => {
                self.good += all;
                if self.lines < self.wanted && self.good > PATIENCE * 2f64.powi(self.failed) {
                    self.trial = Some(Trial::Up(self.lines));
                    self.lines = SIZES.into_iter().rev().find(|n| *n > self.lines).unwrap_or(self.wanted).min(self.wanted);
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays for some seconds on a screen: a picture takes `cost` seconds for its lines, and is seen when the screen comes
    /// around. How many lines at the end, how many changes and how many words on the way.
    fn play(s: &mut Smooth, wanted: u32, (fps, screen): (f64, f64), secs: f64, cost: impl Fn(u32) -> f64) -> (u32, usize, usize) {
        let every = 1.0 / f64::min(fps, screen);
        let (mut t, mut lines, mut changes, mut words) = (0.0, 0, 0, 0);
        while t < secs {
            let (n, news) = s.lines(wanted, Some(every), 100.0 + t);
            changes += (lines != 0 && lines != n) as usize;
            words += news as usize;
            lines = n;
            t = ((t + cost(n)) * screen + 1e-6).floor() / screen + 1.0 / screen;
        }
        assert_eq!(s.lines(wanted, None, 200.0), (wanted, false), "sharp when it stops");
        (lines, changes, words)
    }

    /// a picture that takes so many ms at 720 lines, a tenth of it whatever its size
    fn heavy(ms: f64) -> impl Fn(u32) -> f64 {
        move |n| ms / 1e3 * (0.1 + 0.9 * (n as f64 / 720.0).powi(2))
    }

    #[test]
    fn a_quick_computer_never_gets_a_worse_picture() {
        for fps in [23.976, 25.0, 30.0, 50.0, 59.94, 60.0, 120.0, 240.0] {
            for screen in [48.0, 50.0, 59.95, 60.0, 75.0, 120.0, 144.0, 165.0, 240.0] {
                let got = play(&mut Smooth::default(), 1080, (fps, screen), 20.0, |_| 0.001);
                assert_eq!(got, (1080, 0, 0), "{fps} pictures on {screen} Hz");
            }
        }
    }

    #[test]
    fn a_slow_one_gets_a_smaller_picture_and_says_so_once() {
        let mut s = Smooth::default();
        assert_eq!(play(&mut s, 720, (60.0, 60.0), 3.5, heavy(30.0)), (360, 2, 1));
        // the next time it begins there, and is quiet
        assert_eq!(play(&mut s, 720, (60.0, 60.0), 3.0, heavy(30.0)), (360, 0, 0));
        // with nothing heavy on it, it gets sharp again while it plays
        assert_eq!(play(&mut s, 720, (60.0, 60.0), 15.0, heavy(1.0)), (720, 2, 0));
        // 24 pictures a second have more time
        assert_eq!(play(&mut Smooth::default(), 720, (24.0, 60.0), 5.0, heavy(30.0)), (720, 0, 0));
        // another choice begins anew
        assert_eq!(play(&mut s, 360, (60.0, 60.0), 3.0, heavy(30.0)), (360, 0, 0));
        assert_eq!(play(&mut Smooth::default(), 720, (60.0, 60.0), 9.0, |_| 0.3).0, 720, "it helps nobody");
    }

    #[test]
    fn what_is_not_the_fault_of_the_picture_leaves_it_alone() {
        // a screen that is slower than it says, or a window that is slow by itself
        let (lines, changes, words) = play(&mut Smooth::default(), 1080, (60.0, 60.0), 30.0, |_| 0.02);
        assert_eq!((lines, changes, words), (1080, 3, 0), "tried once, in two steps");
        // a hitch now and then
        let mut s = Smooth::default();
        for i in 0..600 {
            assert_eq!(s.lines(720, Some(1.0 / 60.0), i as f64 / 60.0 + (i / 50) as f64 * 0.25), (720, false));
        }
    }

    #[test]
    fn it_does_not_try_all_the_time() {
        // sharper would be too slow, for a minute
        let mut s = Smooth::default();
        let (lines, changes, _) = play(&mut s, 720, (60.0, 60.0), 60.0, heavy(22.0));
        assert!(lines <= 720 && changes <= 10, "{lines} after {changes} changes");
    }
}
