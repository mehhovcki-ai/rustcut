//! The parts every panel is made of. Panels put them together, they do not choose colours, corners or sizes of their own.
mod cards;
mod controls;
pub mod icons;

pub use cards::*;
pub use controls::*;

use crate::ui::theme;
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{Color32, FontId, Painter, Pos2, Response, vec2};
use std::borrow::Cow;
use unicode_bidi::{BidiInfo, Level};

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
        v if v < 0 => tf!("L{}", -v),
        v => tf!("R{v}"),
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

/// How long something is. Short ones with a tenth, or a clip of 0.9 seconds would be 0:00 long.
pub fn length(secs: f64) -> String {
    let tenths = (secs * 10.0).round() as i64;
    if (1..100).contains(&tenths) { format!("0:{:02}{}{}", tenths / 10, crate::lang::now().point, tenths % 10) } else { clock(secs) }
}

/// Hebrew, Arabic and what else is written from right to left
pub fn leftwards(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}' | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}')
}

/// A line that is read from right to left, by its first letter.
pub fn from_right(line: &str) -> bool {
    line.chars().find(|c| c.is_alphabetic()).is_some_and(leftwards)
}

/// One line as it has to be handed to egui, for text that is only shown. egui draws each word of Hebrew or Arabic from
/// right to left, but puts the words next to each other from left to right. So they are handed over the other way round.
pub fn seen(line: &str) -> Cow<'_, str> {
    ordered(line, from_right(line))
}

/// the same for a line out of a text whose direction is known
pub fn ordered(line: &str, right: bool) -> Cow<'_, str> {
    if !right && !line.chars().any(leftwards) {
        return line.into();
    }
    let info = BidiInfo::new(line, Some(if right { Level::rtl() } else { Level::ltr() }));
    let mut out = String::with_capacity(line.len());
    for p in &info.paragraphs {
        let (levels, runs) = info.visual_runs(p, p.range.clone());
        for run in runs {
            let part = &line[run.clone()];
            if levels[run.start].is_ltr() {
                out += part;
                continue;
            }
            // words stay as they are, everything between them is turned around sign by sign
            let mut end = part.len();
            for (i, c) in part.char_indices().rev() {
                if leftwards(c) && part[..i].chars().next_back().is_some_and(leftwards) {
                    continue; // still inside of a word
                }
                match c {
                    _ if leftwards(c) => out += &part[i..end],
                    '(' => out.push(')'),
                    ')' => out.push('('),
                    '[' => out.push(']'),
                    ']' => out.push('['),
                    c => out.push(c),
                }
                end = i;
            }
        }
    }
    out.into()
}

/// A field for a name that rustcut may have given: it shows that in the language of the window and changes it only when somebody types.
pub fn name_field(name: &mut String, field: impl FnOnce(&mut String) -> Response) -> Response {
    let mut shown = crate::lang::given(name).into_owned();
    let r = field(&mut shown);
    if r.changed() {
        *name = shown;
    }
    r
}

/// The letters for a name that has only so much room: a little smaller is better than dots at its end.
pub fn fitting(paint: &Painter, name: &str, width: f32) -> FontId {
    let wide = paint.layout_no_wrap(name.into(), theme::BODY, theme::TEXT).size().x;
    if wide > width { theme::SMALL } else { theme::BODY }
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
    let lay = |text: Cow<str>, width: f32| {
        let mut job = LayoutJob::simple_singleline(text.into(), font.clone(), color);
        job.wrap = TextWrapping::truncate_at_width(width);
        paint.layout_job(job)
    };
    let width = width.max(1.0);
    if !text.chars().any(leftwards) {
        return lay(text.into(), width);
    }
    let whole = lay(seen(text), f32::INFINITY);
    if whole.size().x <= width {
        return whole;
    }
    // The end of the name has to go, and that is on the left. egui would cut off the right.
    let most = (text.chars().count() as f32 * width / whole.size().x * 1.5) as usize;
    let mut short = text.char_indices().nth(most).map_or(text, |(i, _)| &text[..i]);
    loop {
        short = short.char_indices().next_back().map_or("", |(i, _)| &short[..i]);
        let g = lay(seen(&format!("{}…", short.trim_end())), f32::INFINITY);
        if g.size().x <= width || short.is_empty() {
            return g;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_shows_hours_only_when_needed() {
        assert_eq!([clock(5.9), clock(65.0), clock(3723.0)], ["0:05", "1:05", "1:02:03"]);
        assert_eq!([0.0, 0.92, 1.8, 9.97, 65.9].map(length), ["0:00", "0:00.9", "0:01.8", "0:09", "1:05"]);
    }

    #[test]
    fn words_from_right_to_left() {
        // egui turns the letters of a word around, so they stay, and the words change places
        for (line, shown) in [
            ("Ferien am Meer.mp4", "Ferien am Meer.mp4"),
            ("שלום עולם", "עולם שלום"),
            ("مرحبا بالعالم الجميل", "الجميل بالعالم مرحبا"),
            // numbers and Latin words in it keep their order, brackets open the other way
            ("טיול 2026 (חלק ב)", "(ב חלק) 2026 טיול"),
            // the ending belongs to the end, so it is on the left
            ("שלום עולם.mp4", "mp4.עולם שלום"),
            ("clip שלום עולם 2", "clip 2 עולם שלום"),
        ] {
            assert_eq!(seen(line), shown, "{line}");
        }
        // the last line of such a text has no letter of its own
        assert_eq!((&*ordered("2026.", true), &*ordered("2026.", false)), (".2026", "2026."));
        assert!(from_right("2026 שלום") && !from_right("clip שלום") && !from_right("12"));
        // the same letters, or the teleprompter would lose its place
        let long = "‏شكراً، يا أصدقاء! (abc 12) — نهاية";
        assert_eq!(seen(long).chars().count(), long.chars().count());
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
