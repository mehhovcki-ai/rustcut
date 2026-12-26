//! The parts every panel is made of. Panels put them together, they do not choose colours, corners or sizes of their own.
mod cards;
mod controls;
pub mod icons;

pub use cards::*;
pub use controls::*;

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{Color32, FontId, Painter, Pos2, vec2};

/// a number, or a sum like 1920/2 or 50+10
pub fn math(s: &str) -> Option<f64> {
    let s = s.trim().trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.').trim();
    // the last sign that stands between two numbers splits it, plus and minus before times and divide
    for signs in [['+', '-'], ['*', '/']] {
        let at = s.char_indices().skip(1).filter(|(i, c)| signs.contains(c) && !s[..*i].trim_end().ends_with(['+', '-', '*', '/'])).last();
        if let Some((i, sign)) = at {
            let (a, b) = (math(&s[..i])?, math(&s[i + 1..])?);
            let v = match sign {
                '+' => a + b,
                '-' => a - b,
                '*' => a * b,
                _ => a / b,
            };
            return Some(v).filter(|v| v.is_finite());
        }
    }
    s.replace(',', ".").parse().ok().filter(|v: &f64| v.is_finite())
}

/// a balance from -100 to 100: L20, C, R35
pub fn side_name(v: f64) -> String {
    match v.round() as i64 {
        0 => "C".into(),
        v if v < 0 => format!("L{}", -v),
        v => format!("R{v}"),
    }
}
pub fn side(s: &str) -> Option<f64> {
    let s = s.trim().to_lowercase();
    match s.chars().next()? {
        'c' => Some(0.0),
        'l' => math(&s[1..]).map(|v| -v),
        'r' => math(&s[1..]),
        _ => math(&s),
    }
}

/// 1:02:03, without the hours when there are none
pub fn clock(secs: f64) -> String {
    let s = secs as i64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// one line of text that ends in dots when it does not fit
pub fn elide(paint: &Painter, left_center: Pos2, width: f32, text: &str, font: FontId, color: Color32) {
    let galley = elided(paint, width, text, font, color);
    paint.galley(left_center - vec2(0.0, galley.size().y / 2.0), galley, color);
}

/// the same around its middle
pub fn elide_center(paint: &Painter, center: Pos2, width: f32, text: &str, font: FontId, color: Color32) {
    let galley = elided(paint, width, text, font, color);
    paint.galley(center - galley.size() / 2.0, galley, color);
}

pub fn elided(paint: &Painter, width: f32, text: &str, font: FontId, color: Color32) -> std::sync::Arc<eframe::egui::Galley> {
    let mut job = LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width.max(1.0));
    paint.layout_job(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_shows_hours_only_when_needed() {
        assert_eq!([clock(5.9), clock(65.0), clock(3723.0)], ["0:05", "1:05", "1:02:03"]);
    }

    #[test]
    fn balance_has_names() {
        assert_eq!([-20.0, 0.2, 35.0].map(side_name), ["L20", "C", "R35"]);
        assert_eq!(["l20", "c", "R 35", "-5", "left"].map(side), [Some(-20.0), Some(0.0), Some(35.0), Some(-5.0), None]);
    }

    #[test]
    fn numbers_can_be_sums() {
        let sums = ["50+10", "1920/2", " 2 * 3 - 4 ", "10--5", "-5*2", "1,5", "33.3 %", "8-2-1"].map(math);
        assert_eq!(sums, [60.0, 960.0, 2.0, 15.0, -10.0, 1.5, 33.3, 5.0].map(Some));
        assert_eq!(["", "mixed", "1/0", "nan", "-"].map(math), [None; 5]);
    }
}
