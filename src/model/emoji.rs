//! The list of all emoji.
use crate::lang::{low, text_in};
use crate::model::*;
use std::sync::OnceLock;

/// the font with their pictures, assets/Twemoji.ttf
pub const EMOJI: &str = "Twemoji COLRv0";

pub struct Emoji {
    pub sign: &'static str,
    pub name: &'static str,
    pub words: &'static str,
    pub group: &'static str,
    /// it comes in skin colours
    pub tone: bool,
}

/// in the order of every keyboard for them, made by tools/emoji.sh
pub fn emoji() -> &'static [Emoji] {
    static ALL: OnceLock<Vec<Emoji>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut group = "";
        let line = |l: &'static str| {
            if let Some(name) = l.strip_prefix("# ") {
                group = name;
                return None;
            }
            let mut parts = l.split('\t');
            let (sign, name) = (parts.next()?, parts.next()?);
            Some(Emoji { sign, name: name.trim_end_matches('*'), words: parts.next()?, group, tone: name.ends_with('*') })
        };
        include_str!("../../assets/emoji.txt").lines().filter_map(line).collect()
    })
}

impl Emoji {
    /// the text that shows it, `sign` can be the one in another skin colour
    pub fn style(sign: &str) -> TextStyle {
        TextStyle { text: sign.into(), font: EMOJI.into(), size: 260.0, bold: false, ..Default::default() }
    }
    /// what it is called in the language of the window, with a large letter in front
    pub fn shown(&self) -> String {
        capital(text_in("emoji", self.name))
    }
    /// what it is found by, in that language and in English
    pub fn found_by(&self) -> String {
        let here = |w: &'static str| if w == self.name { "" } else { w };
        low(&format!("{} {} {}", here(text_in("emoji", self.name)), here(text_in("emoji words", self.name)), self.words))
    }
    /// 0 for the yellow ones, then from light to dark
    pub fn toned(&self, tone: usize) -> String {
        let mut signs = self.sign.chars();
        match (self.tone && tone > 0, signs.next()) {
            // the colour goes right after the first sign, an emoji selector behind it is dropped
            (true, Some(first)) => {
                let colour = char::from_u32(0x1f3fa + tone as u32).unwrap_or_default();
                format!("{first}{colour}{}", signs.as_str().trim_start_matches('\u{fe0f}'))
            }
            _ => self.sign.into(),
        }
    }
}

/// with a large letter in front
pub fn capital(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map_or(String::new(), |f| f.to_uppercase().chain(letters).collect())
}

/// the English name an emoji has as a clip, in the language of the window
pub fn emoji_shown(name: &str) -> String {
    let small = name.chars().next().map_or(String::new(), |f| f.to_lowercase().chain(name.chars().skip(1)).collect());
    match [name, &small].map(|n| text_in("emoji", n)) {
        [a, _] if a != name => capital(a),
        [_, b] if b != small => capital(b),
        _ => name.into(),
    }
}

/// Every word begins a word of the name, or of what else people say. Those with it in the name come first.
pub fn find_emoji(words: &str, group: &str) -> Vec<&'static Emoji> {
    let words = low(words);
    let has = |text: &str| {
        let starts = |w: &str| text.split(|c: char| !c.is_alphanumeric()).any(|t| low(t).starts_with(w));
        words.split_whitespace().all(starts)
    };
    let mut out: Vec<(u8, &Emoji)> = vec![];
    for e in emoji().iter().filter(|e| group.is_empty() || e.group == group) {
        match () {
            _ if words.trim() == e.name || words.trim() == low(text_in("emoji", e.name)) => out.push((0, e)),
            _ if has(e.name) || has(text_in("emoji", e.name)) => out.push((1, e)),
            _ if has(&format!("{} {}", e.name, e.found_by())) || !words.is_empty() && words.trim() == e.sign => out.push((2, e)),
            _ => {}
        }
    }
    out.sort_by_key(|e| e.0);
    out.into_iter().map(|e| e.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_by_name() {
        let first = |w: &str| find_emoji(w, "").first().map(|e| e.sign);
        for (word, sign) in [("fire", "🔥"), ("red heart", "❤️"), ("thumbs up", "👍"), ("germany", "🇩🇪"), ("Pizza", "🍕")] {
            assert_eq!(first(word), Some(sign), "{word}");
        }
        assert!(find_emoji("lol", "").iter().any(|e| e.sign == "😂") && find_emoji("asdf", "").is_empty());
        assert!(find_emoji("", "Flags").len() > 200);
        let e = |sign: &str| emoji().iter().find(|e| e.sign == sign).unwrap();
        assert_eq!((e("👍").toned(0), e("👍").toned(3)), ("👍".to_string(), "👍🏽".to_string()));
        assert_eq!((e("🔥").toned(3), e("👩‍🚒").toned(5)), ("🔥".to_string(), "👩🏿‍🚒".to_string()));
    }
}
