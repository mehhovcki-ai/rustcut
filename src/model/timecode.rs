//! SMPTE timecode for a timeline starting at frame zero. Hours keep counting past 24.
use super::Fps;

#[derive(Clone, Copy)]
pub struct Timecode {
    base: i128,
    /// Numbers to skip per short minute, zero for rates without drop-frame timecode.
    skip: i128,
    drop_frame: bool,
}

impl Timecode {
    pub fn new(fps: Fps, drop_frame: bool) -> Self {
        let (num, den) = (i128::from(fps.num), i128::from(fps.den));
        let base = (num + den / 2).checked_div(den).unwrap_or_default();
        let skip = if matches!(base, 30 | 60) && num * 1001 == base * 1000 * den { base / 15 } else { 0 };
        Self { base, skip, drop_frame: drop_frame && skip != 0 }
    }

    pub fn can_drop(self) -> bool {
        self.skip != 0
    }

    /// The first minute of each ten is full. The next nine skip numbers, never pictures.
    pub fn format(self, frame: i64) -> String {
        if self.base == 0 {
            return "--:--:--:--".into();
        }
        let mut n = i128::from(frame.max(0));
        let sep = if self.drop_frame {
            let short = 60 * self.base - self.skip;
            let ten = 600 * self.base - 9 * self.skip;
            let minutes = 9 * (n / ten) + (n % ten - self.skip).max(0) / short;
            n += minutes * self.skip;
            ';'
        } else {
            ':'
        };
        let s = n / self.base;
        format!("{:02}:{:02}:{:02}{sep}{:02}", s / 3600, s / 60 % 60, s % 60, n % self.base)
    }

    /// A final semicolon selects drop-frame, colons select non-drop. Compact digits and
    /// the older all-dot and all-semicolon shortcuts use the current display mode.
    pub fn parse(self, text: &str) -> Option<i64> {
        let text = text.trim();
        let drop_frame = match text.split_once(';') {
            Some((_, tail)) if tail.contains(';') && !text.contains([':', '.']) => self.drop_frame,
            Some((head, tail)) if self.can_drop() && !head.contains('.') && !tail.contains([':', ';', '.']) => true,
            Some(_) => return None,
            None if text.contains(':') && text.contains('.') => return None,
            None => self.drop_frame && !text.contains(':'),
        };
        let [f, s, m, h] = self.fields(text)?;
        if f >= self.base || s >= 60 || m >= 60 {
            return None;
        }
        let minutes = 60 * h + m;
        let mut n = (60 * minutes + s) * self.base + f;
        if drop_frame {
            if m % 10 != 0 && s == 0 && f < self.skip {
                return None;
            }
            n -= (minutes - minutes / 10) * self.skip;
        }
        n.try_into().ok()
    }

    /// Fill from the right, with three frame digits above 100 fps.
    fn fields(self, text: &str) -> Option<[i128; 4]> {
        let number = |part: &str| {
            let part = part.trim();
            if !part.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            part.parse::<i64>().ok().map(i128::from)
        };
        if !text.contains([':', ';', '.']) {
            let n = number(text)?;
            let by = if self.base > 100 { 1000 } else { 100 };
            let rest = n / by;
            return Some([n % by, rest % 100, rest / 100 % 100, rest / 10000]);
        }
        let mut fields = [0; 4];
        for (i, part) in text.rsplit([':', ';', '.']).enumerate() {
            *fields.get_mut(i)? = number(part)?;
        }
        Some(fields)
    }
}
