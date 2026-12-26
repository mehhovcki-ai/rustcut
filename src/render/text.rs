use crate::media::Frame;
use crate::model::{EMOJI, How, TextStyle};
use cosmic_text::fontdb::{Database, FaceInfo, ID, Source};
use cosmic_text::{
    Align, Attrs, Buffer, Color, Fallback, Family, FontSystem, Metrics, PlatformFallback, Shaping, Style, SwashCache, Weight,
};
use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock};

/// how much larger a word gets while it is said
const POP: f32 = 0.14;

/// A place for the cursor in a text: before which byte, in which line as it is drawn, and where in the picture, from 0 to 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Caret {
    pub byte: usize,
    pub line: usize,
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
}

/// a text ready to be moved letter by letter
pub struct Letters {
    /// after the rgba pixels come two bytes for each pixel: the number of its letter, from 1
    pub frame: Frame,
    /// where each letter is in the frame, l t r b from 0 to 1. Turned around for a space.
    pub boxes: Vec<[f32; 4]>,
    /// font size in pixels of the frame
    pub size: f32,
    pub places: Vec<Caret>,
}

pub struct Text {
    fonts: FontSystem,
    cache: SwashCache,
    emoji: Vec<ID>,
    /// a font of this computer for figures that the wished one does not have
    figures: String,
}

/// Does a text begin with a sign that is a letter? The font of the emoji has figures too, as nothing, to put them on
/// keys, and a picture for ©. Such a picture is only meant with a mark behind the sign.
fn bare(text: &str) -> bool {
    let mut signs = text.chars();
    signs.next().is_some_and(|c| c <= '\u{2139}') && !matches!(signs.next(), Some('\u{fe0f}' | '\u{20e3}'))
}

/// Emoji in any text are ours and not those of the system, or a project would look different on every computer.
struct Own(Vec<&'static str>);

impl Fallback for Own {
    fn common_fallback(&self) -> &[&'static str] {
        &self.0
    }
    fn forbidden_fallback(&self) -> &[&'static str] {
        PlatformFallback.forbidden_fallback()
    }
    fn script_fallback(&self, script: unicode_script::Script, locale: &str) -> &[&'static str] {
        PlatformFallback.script_fallback(script, locale)
    }
}

/// What this computer writes with, and its fonts. They are looked for once, every `Text` starts with a copy of the list.
static FONTS: LazyLock<(String, Database)> = LazyLock::new(|| {
    let (locale, mut db) = FontSystem::new().into_locale_and_db();
    db.load_font_source(Source::Binary(Arc::new(epaint_default_fonts::UBUNTU_LIGHT))); // a system without fonts would panic
    db.load_font_source(Source::Binary(Arc::new(include_bytes!("../../assets/Twemoji.ttf"))));
    // a font only stands in for another one of its weight, and there are no bold emoji
    let regular = db.faces().find(|f| f.families.iter().any(|f| f.0 == EMOJI)).cloned();
    regular.into_iter().for_each(|f| _ = db.push_face_info(FaceInfo { weight: Weight::BOLD, ..f }));
    (locale, db)
});

impl Default for Text {
    fn default() -> Self {
        let (locale, db) = FONTS.clone();
        let has = |name: &str| db.faces().any(|f| f.families.iter().any(|f| f.0 == name));
        let usual = PlatformFallback.common_fallback().iter().find(|n| !n.contains("Emoji") && !n.contains("Symbol") && has(n));
        let figures = usual.unwrap_or(&"Ubuntu").to_string();
        let emoji = db.faces().filter(|f| f.families.iter().any(|f| f.0 == EMOJI)).map(|f| f.id).collect();
        let fonts =
            FontSystem::new_with_locale_and_db_and_fallback(locale, db, Own([&[EMOJI], PlatformFallback.common_fallback()].concat()));
        Text { fonts, cache: SwashCache::new(), emoji, figures }
    }
}

/// a font file as the window takes it, and which font in it
pub type FontFile = (String, Arc<dyn AsRef<[u8]> + Send + Sync>, u32);

impl Text {
    pub fn fonts(&self) -> Vec<String> {
        let mut names: Vec<String> = self.fonts.db().faces().filter_map(|f| Some(f.families.first()?.0.clone())).collect();
        names.retain(|n| n != EMOJI);
        names.sort();
        names.dedup();
        names
    }

    /// The font a sign is drawn with that the usual ones do not have, the same one as in the picture. None: nobody has it.
    pub fn font_for(&mut self, sign: &str) -> Option<FontFile> {
        let mut b = Buffer::new(&mut self.fonts, Metrics::new(16.0, 20.0));
        b.set_text(sign, &Attrs::new(), Shaping::Advanced, None);
        b.shape_until_scroll(&mut self.fonts, false);
        let id = b.layout_runs().flat_map(|r| r.glyphs).find(|g| g.glyph_id != 0)?.font_id;
        let face = self.fonts.db().face(id)?;
        let data = match &face.source {
            Source::Binary(d) | Source::SharedFile(_, d) => d.clone(),
            Source::File(path) => Arc::new(std::fs::read(path).ok()?),
        };
        Some((face.post_script_name.clone(), data, face.index))
    }

    /// draw the text as it looks on a canvas of `w` by `h`, cut to its own size
    pub fn draw(&mut self, s: &TextStyle, w: u32, h: u32) -> Frame {
        self.paint(s, w, h, false).frame
    }

    /// The same without its background, with a map of which pixel belongs to which letter.
    pub fn letters(&mut self, s: &TextStyle, w: u32, h: u32) -> Letters {
        self.paint(s, w, h, true)
    }

    /// Where the cursor can stand, in reading order. Nothing for a text that shows nothing.
    pub fn places(&mut self, s: &TextStyle, w: u32, h: u32) -> Vec<Caret> {
        self.paint(s, w, h, false).places
    }

    fn paint(&mut self, s: &TextStyle, w: u32, h: u32, split: bool) -> Letters {
        let k = h as f32 / 1080.0;
        let size = (s.size * k).max(1.0);
        let mut b = Buffer::new(&mut self.fonts, Metrics::new(size, size * 1.2));
        b.set_size(Some(w as f32 * s.wide.unwrap_or(0.9)), None);
        let family = if s.font.is_empty() { Family::SansSerif } else { Family::Name(&s.font) };
        let attrs = Attrs::new().family(family).weight(if s.bold { Weight::BOLD } else { Weight::NORMAL }).style(if s.italic {
            Style::Italic
        } else {
            Style::Normal
        });
        let align = [Align::Left, Align::Center, Align::Right][(s.align.clamp(-1, 1) + 1) as usize];
        b.set_text(&s.text, &attrs, Shaping::Advanced, Some(align));
        b.shape_until_scroll(&mut self.fonts, false);
        // the wished font is not on this computer or has no figures: they must not come from the emoji
        let glyphs =
            b.layout_runs().flat_map(|r| r.glyphs.iter().filter(|g| self.emoji.contains(&g.font_id)).map(move |g| &r.text[g.start..]));
        let lost: BTreeSet<char> = glyphs.filter(|t| s.font != EMOJI && bare(t)).filter_map(|t| t.chars().next()).collect();
        if !lost.is_empty() {
            let own = attrs.clone().family(Family::Name(&self.figures));
            let spans = s.text.char_indices().map(|(i, c)| {
                let letter = lost.contains(&c) && bare(&s.text[i..]);
                (&s.text[i..i + c.len_utf8()], if letter { own.clone() } else { attrs.clone() })
            });
            b.set_rich_text(spans, &attrs, Shaping::Advanced, Some(align));
            b.shape_until_scroll(&mut self.fonts, false);
        }

        let long_line = w as f32 * s.wide.unwrap_or(0.9);
        let mut dots = vec![];
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for run in b.layout_runs() {
            // keep the full line height, so the text does not jump when letters change
            y0 = y0.min(run.line_top as i32);
            y1 = y1.max((run.line_top + run.line_height) as i32);
        }
        // glyphs that make up one character count as one letter, in reading order
        let mut names: Vec<_> = b.layout_runs().enumerate().flat_map(|(i, r)| r.glyphs.iter().map(move |g| (i, g.start))).collect();
        names.sort();
        names.dedup();
        let [r, g, bl, a] = s.color;
        let lit = s.say.zip(s.lit.as_ref());
        let starts: Vec<usize> = std::iter::once(0).chain(s.text.match_indices('\n').map(|(i, _)| i + 1)).collect();
        let mut boxes_behind: Vec<[f32; 4]> = vec![];
        for (i, run) in b.layout_runs().enumerate() {
            let from = starts.get(run.line_i).copied().unwrap_or(0);
            let now = |start: usize| lit.filter(|(_, l)| l.at.contains(&(from + start))).map(|(say, l)| (say, l.grown));
            let mine = run.glyphs.iter().filter(|g| now(g.start).is_some());
            let (left, right) = mine.fold((f32::MAX, f32::MIN), |r, g| (r.0.min(g.x), r.1.max(g.x + g.w)));
            if left < right && lit.is_some_and(|(say, _)| say.how == How::Box) {
                boxes_behind.push([left - size * 0.12, run.line_top + size * 0.06, right + size * 0.12, run.line_top + size * 1.2]);
            }
            // a long one grows less, or it would close the gaps beside it
            let most = POP.min(size * 0.3 / (right - left).max(1.0));
            for glyph in run.glyphs {
                let n = names.binary_search(&(i, glyph.start)).unwrap_or(0) as u32;
                let say = now(glyph.start).filter(|(say, _)| say.how != How::Box);
                let [r, g, bl] = say.map_or([r, g, bl], |(say, _)| [say.color[0], say.color[1], say.color[2]]);
                let pop = say.filter(|(say, _)| say.how == How::Pop).map(|(_, grown)| 1.0 + most * f32::from(grown) / 4.0);
                let at = glyph.physical((0.0, run.line_y), 1.0);
                self.cache.with_pixels(&mut self.fonts, at.cache_key, Color::rgba(r, g, bl, 255), |x, y, c| {
                    if c.a() == 0 {
                        return;
                    }
                    let (x, y) = (x + at.x, y + at.y);
                    // a word that pops does not make the picture larger, or the others would move
                    (x0, x1) = (x0.min(x), x1.max(x + 1));
                    (y0, y1) = (y0.min(y), y1.max(y + 1));
                    if pop.is_none() {
                        dots.push((x, y, c, n));
                    }
                });
                if let Some(k) = pop {
                    let at = glyph.physical(((left + right) / 2.0 * (1.0 - k), run.line_y + size * 0.3 * (k - 1.0)), k);
                    self.cache.with_pixels(&mut self.fonts, at.cache_key, Color::rgba(r, g, bl, 255), |x, y, c| {
                        if c.a() > 0 {
                            dots.push((x + at.x, y + at.y, c, n));
                        }
                    });
                }
            }
        }
        if dots.is_empty() {
            return Letters { frame: Frame { w: 2, h: 2, rgba: true, data: vec![0; 16] }, boxes: vec![], size, places: vec![] };
        }

        if let Some(wide) = s.wide {
            (x0, x1) = (x0.min(0), x1.max((w as f32 * wide).round() as i32));
        }
        let outline = s.outline * k;
        let shadow = s.shadow * k;
        let (pad, more) = room_around(s, h as f32);
        // an odd size keeps the middle of the ink on a pixel, so it is not drawn softer
        let long = |ink: i32, canvas: u32| ((ink + pad * 2) + ((ink ^ canvas as i32) & 1)).min(8192) as usize;
        let (w, h) = (long(x1 - x0, w), long(y1 - y0, h));
        let mut places = vec![];
        for (line, run) in b.layout_runs().enumerate() {
            let from = starts.get(run.line_i).copied().unwrap_or(0);
            let (top, bottom) = (run.line_top, run.line_top + run.line_height);
            let mut put = |byte: usize, x: f32| {
                let (x, y) = ((x - x0 as f32 + pad as f32) / w as f32, |y: f32| (y - y0 as f32 + pad as f32) / h as f32);
                places.push(Caret { byte: from + byte, line, x, top: y(top), bottom: y(bottom) });
            };
            for g in run.glyphs {
                let part = &run.text[g.start..g.end];
                let all = part.chars().count().max(1) as f32;
                for (i, (at, _)) in part.char_indices().enumerate() {
                    let along = i as f32 / all;
                    put(g.start + at, g.x + g.w * if g.level.is_rtl() { 1.0 - along } else { along });
                }
            }
            match run.glyphs.iter().max_by_key(|g| g.end) {
                Some(g) => put(g.end, if g.level.is_rtl() { g.x } else { g.x + g.w }),
                None => put(0, long_line * (s.align.clamp(-1, 1) + 1) as f32 / 2.0),
            }
        }
        places.sort_by_key(|p| (p.line, p.byte));
        places.dedup_by_key(|p| (p.line, p.byte));
        // premultiplied, 0..1
        let mut ink = vec![[0f32; 4]; w * h];
        let mut owner = vec![(u32::MAX, 0u8); if split { w * h } else { 0 }];
        for (x, y, c, n) in dots {
            let (x, y) = ((x - x0 + pad) as usize, (y - y0 + pad) as usize); // far too large when it is left of all
            if x < w && y < h {
                let a = c.a() as f32 / 255.0;
                let top = [c.r() as f32 / 255.0 * a, c.g() as f32 / 255.0 * a, c.b() as f32 / 255.0 * a, a];
                over(&mut ink[y * w + x], top);
                if split && c.a() > owner[y * w + x].1 {
                    owner[y * w + x] = (n, c.a());
                }
            }
        }
        let mut body: Vec<f32> = ink.iter().map(|p| p[3]).collect();
        if outline > 0.0 {
            let far = distance(&body, w, h);
            body = far.iter().map(|d| (outline + 0.5 - d).clamp(0.0, 1.0)).collect();
        }

        let mut out = vec![[0f32; 4]; w * h];
        if let Some(c) = s.back.filter(|_| !split) {
            let more = more as usize;
            for row in out.chunks_exact_mut(w).skip(more).take(h - 2 * more) {
                row[more..w - more].fill(premultiply(c, 1.0));
            }
        }
        for r in boxes_behind {
            let [l, t, r, b] = [r[0] - x0 as f32, r[1] - y0 as f32, r[2] - x0 as f32, r[3] - y0 as f32].map(|v| v + pad as f32);
            let color = s.say.map_or([0; 4], |say| say.color);
            let round = size * 0.14;
            for y in (t.max(0.0) as usize)..(b.ceil() as usize).min(h) {
                for x in (l.max(0.0) as usize)..(r.ceil() as usize).min(w) {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let dx = (l + round - px).max(px - r + round).max(0.0);
                    let dy = (t + round - py).max(py - b + round).max(0.0);
                    over(&mut out[y * w + x], premultiply(color, (round + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0)));
                }
            }
        }
        if shadow > 0.0 {
            let soft = blur(&body, w, h, (shadow / 2.0) as usize);
            let d = (shadow * 0.7) as usize;
            for y in d..h {
                for x in d..w {
                    over(&mut out[y * w + x], [0.0, 0.0, 0.0, soft[(y - d) * w + x - d] * 0.75]);
                }
            }
        }
        for (i, p) in out.iter_mut().enumerate() {
            if outline > 0.0 {
                over(p, premultiply(s.outline_color, body[i]));
            }
            over(p, ink[i].map(|v| v * a as f32 / 255.0));
        }
        let mut data: Vec<u8> = out
            .iter()
            .flat_map(|p| {
                let a = p[3].max(1e-6);
                [p[0] / a, p[1] / a, p[2] / a, p[3]].map(|v| (v * 255.0 + 0.5) as u8)
            })
            .collect();
        let mut boxes = vec![];
        if split {
            let owner = nearest(owner.into_iter().map(|o| o.0).collect(), w, h);
            // ponytail: past 1000 letters neighbours move together
            let group = names.len() as u32 / 1000 + 1;
            boxes = vec![[f32::MAX, f32::MAX, f32::MIN, f32::MIN]; names.len().div_ceil(group as usize)];
            data.reserve(w * h * 2);
            for (i, n) in owner.into_iter().enumerate() {
                let n = n / group;
                data.extend((n as u16 + 1).to_le_bytes());
                if out[i][3] > 0.0 {
                    let (x, y, b) = ((i % w) as f32, (i / w) as f32, &mut boxes[n as usize]);
                    *b = [b[0].min(x), b[1].min(y), b[2].max(x + 1.0), b[3].max(y + 1.0)];
                }
            }
            let (w, h) = (w as f32, h as f32);
            boxes.iter_mut().for_each(|b| *b = [b[0] / w, b[1] / h, b[2] / w, b[3] / h]);
        }
        Letters { frame: Frame { w: w as u32, h: h as u32, rgba: true, data }, boxes, size, places }
    }
}

/// How many pixels the text picture goes on around its letters, and how many are outside its background.
pub fn room_around(s: &TextStyle, h: f32) -> (i32, i32) {
    let k = h / 1080.0;
    let size = (s.size * k).max(1.0);
    let more = if s.say.is_some() { (size * 0.4).ceil() as i32 } else { 0 };
    let back = if s.back.is_some() { size * 0.3 } else { 0.0 };
    ((s.outline * k + s.shadow * k * 2.0 + back).ceil() as i32 + 2 + more, more)
}

/// give every pixel the letter closest to it, two passes are close enough to the true distance
fn nearest(owner: Vec<u32>, w: usize, h: usize) -> Vec<u32> {
    const NONE: u32 = u32::MAX;
    let mut from: Vec<u32> = owner.iter().enumerate().map(|(i, o)| if *o == NONE { NONE } else { i as u32 }).collect();
    let far = |i: usize, s: u32| {
        let s = s as usize;
        (i % w).abs_diff(s % w).pow(2) + (i / w).abs_diff(s / w).pow(2)
    };
    let mut look = |i: usize, dx: isize, dy: isize| {
        let (x, y) = ((i % w) as isize + dx, (i / w) as isize + dy);
        if x < 0 || y < 0 || x >= w as isize || y >= h as isize {
            return;
        }
        let s = from[y as usize * w + x as usize];
        if s != NONE && (from[i] == NONE || far(i, s) < far(i, from[i])) {
            from[i] = s;
        }
    };
    for i in 0..w * h {
        [(-1, 0), (-1, -1), (0, -1), (1, -1)].into_iter().for_each(|(x, y)| look(i, x, y));
    }
    for i in (0..w * h).rev() {
        [(1, 0), (1, 1), (0, 1), (-1, 1)].into_iter().for_each(|(x, y)| look(i, x, y));
    }
    from.into_iter().map(|s| owner.get(s as usize).copied().unwrap_or(0)).collect()
}

fn premultiply(c: [u8; 4], k: f32) -> [f32; 4] {
    let a = c[3] as f32 / 255.0 * k;
    [c[0] as f32 / 255.0 * a, c[1] as f32 / 255.0 * a, c[2] as f32 / 255.0 * a, a]
}

fn over(under: &mut [f32; 4], top: [f32; 4]) {
    for i in 0..4 {
        under[i] = top[i] + under[i] * (1.0 - top[3]);
    }
}

/// distance of every pixel to the letters (Felzenszwalb and Huttenlocher)
fn distance(cover: &[f32], w: usize, h: usize) -> Vec<f32> {
    let far = 1e10f32;
    let mut d: Vec<f32> = cover.iter().map(|a| if *a <= 0.0 { far } else { (1.0 - a).powi(2) }).collect();
    let line = |f: &[f32], out: &mut Vec<f32>| {
        let n = f.len();
        let (mut v, mut z) = (vec![0usize; n], vec![0f32; n + 1]);
        let mut k = 0;
        (z[0], z[1]) = (-far, far);
        for q in 1..n {
            loop {
                let p = v[k];
                let s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2 * (q - p)) as f32;
                if s <= z[k] && k > 0 {
                    k -= 1;
                    continue;
                }
                k += 1;
                (v[k], z[k], z[k + 1]) = (q, s, far);
                break;
            }
        }
        k = 0;
        out.clear();
        for q in 0..n {
            while z[k + 1] < q as f32 {
                k += 1;
            }
            out.push((q as f32 - v[k] as f32).powi(2) + f[v[k]]);
        }
    };
    let mut out = vec![];
    for y in 0..h {
        line(&d[y * w..][..w], &mut out);
        d[y * w..][..w].copy_from_slice(&out);
    }
    for x in 0..w {
        let col: Vec<f32> = (0..h).map(|y| d[y * w + x]).collect();
        line(&col, &mut out);
        for y in 0..h {
            d[y * w + x] = out[y];
        }
    }
    d.into_iter().map(f32::sqrt).collect()
}

/// three box blurs look like a gaussian
fn blur(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut a = src.to_vec();
    if r == 0 {
        return a;
    }
    let mut run = |n: usize, lines: usize, at: &dyn Fn(usize, usize) -> usize| {
        for l in 0..lines {
            let line: Vec<f32> = (0..n).map(|i| a[at(l, i)]).collect();
            let mut sum: f32 = line[..r.min(n)].iter().sum();
            for i in 0..n {
                sum += if i + r < n { line[i + r] } else { 0.0 };
                sum -= if i > r { line[i - r - 1] } else { 0.0 };
                a[at(l, i)] = sum / (2 * r + 1) as f32;
            }
        }
    };
    for _ in 0..3 {
        run(w, h, &|l, i| l * w + i);
        run(h, w, &|l, i| i * w + l);
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Emoji, emoji};

    #[test]
    fn figures_are_letters_and_no_emoji() {
        let mut t = Text::default();
        for font in ["", "a font nobody has"] {
            for text in ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "#", "*"] {
                let f =
                    t.draw(&TextStyle { text: text.into(), font: font.into(), size: 100.0, shadow: 0.0, ..Default::default() }, 1920, 1080);
                assert!(f.data.chunks(4).filter(|p| p[3] > 127).count() > 100, "{text} in {font:?}");
            }
        }
        let wide = |t: &mut Text, text: &str| {
            let f =
                t.draw(&TextStyle { text: text.into(), size: 100.0, shadow: 0.0, color: [0, 0, 0, 255], ..Default::default() }, 1920, 1080);
            (f.w, f.data.chunks(4).filter(|p| p[3] > 200 && p[..3].iter().any(|v| *v > 40)).count())
        };
        for sign in ["1\u{fe0f}\u{20e3}", "👨\u{200d}👩\u{200d}👧", "👋🏽", "🇩🇪"] {
            let (alone, with) = (wide(&mut t, sign), wide(&mut t, &format!("{sign}7")));
            assert!(
                alone.1 > 500 && with.1.abs_diff(alone.1) < 100 && (alone.0 + 30..alone.0 + 90).contains(&with.0),
                "{sign}: {alone:?} {with:?}"
            );
        }
        assert_eq!(wide(&mut t, "© 2026").1, 0);
    }

    #[test]
    fn the_word_that_is_said_stands_out_and_nothing_moves() {
        use crate::model::{How, Lit, Say};
        let mut t = Text::default();
        let text = "one two\nthree four";
        let red = [250, 10, 10, 255];
        let mut draw = |how: Option<How>, word: Option<&str>| {
            let at = word.map(|w| text.find(w).unwrap()..text.find(w).unwrap() + w.len());
            let say = how.map(|how| Say { how, color: red });
            t.draw(&TextStyle { text: text.into(), say, lit: at.map(|at| Lit { at, grown: 4 }), ..Default::default() }, 1920, 1080)
        };
        let is = |f: &Frame, c: [u8; 4]| -> Vec<(i32, i32)> {
            let near = |p: &[u8]| p[3] > 200 && p.iter().zip(c).all(|(a, b)| a.abs_diff(b) < 6);
            let all = f.data.chunks(4).enumerate().filter(|(_, p)| near(p));
            all.map(|(i, _)| (i as i32 % f.w as i32 - f.w as i32 / 2, i as i32 / f.w as i32 - f.h as i32 / 2)).collect()
        };
        let plain = is(&draw(None, None), [255; 4]);
        for how in [How::Colour, How::Box, How::Pop] {
            let quiet = draw(Some(how), None);
            assert_eq!(is(&quiet, [255; 4]), plain, "{how:?}: until somebody speaks it is as before");
            let mut found = vec![];
            for word in ["one", "two", "three", "four"] {
                let f = draw(Some(how), Some(word));
                assert_eq!((f.w, f.h), (quiet.w, quiet.h), "{how:?} {word}");
                let (lit, rest) = (is(&f, red), is(&f, [255; 4]));
                assert!(lit.len() > 400, "{how:?} {word}: {}", lit.len());
                let gone = plain.iter().filter(|p| !rest.contains(p)).count();
                let share = gone as f32 / plain.len() as f32;
                assert!(if how == How::Box { share == 0.0 } else { (0.1..0.45).contains(&share) }, "{how:?} {word}: {share}");
                let middle = lit.iter().map(|p| p.0 as f32).sum::<f32>() / lit.len() as f32;
                let row = lit.iter().map(|p| p.1 as f32).sum::<f32>() / lit.len() as f32;
                found.push((middle, row, lit.len()));
            }
            assert!(found[0].0 < found[1].0 && found[2].0 < found[3].0, "left to right: {found:?}");
            assert!(found[1].1 < 0.0 && found[2].1 > 0.0, "and the second line below the first: {found:?}");
        }
        let mut count = |how| is(&draw(Some(how), Some("three")), red).len() as f32;
        let more = count(How::Pop) / count(How::Colour);
        assert!((1.12..1.45).contains(&more), "{more}");
        let text = "a photographically b";
        let long = Lit { at: 2..18, grown: 4 };
        let say = Some(Say { how: How::Pop, color: red });
        let f = t.draw(&TextStyle { text: text.into(), say, lit: Some(long), ..Default::default() }, 1920, 1080);
        let column = |x: u32, c: [u8; 3]| {
            (0..f.h)
                .any(|y| f.data[((y * f.w + x) * 4) as usize..][..4].iter().zip(c.iter().chain(&[255])).all(|(a, b)| a.abs_diff(*b) < 60))
        };
        let (lit, rest): (Vec<u32>, Vec<u32>) =
            ((0..f.w).filter(|x| column(*x, [250, 10, 10])).collect(), (0..f.w).filter(|x| column(*x, [255; 3])).collect());
        let (left, right) = (rest.iter().filter(|x| **x < lit[0]).max().unwrap(), rest.iter().find(|x| **x > lit[lit.len() - 1]).unwrap());
        assert!(lit[0] - left > 8 && right - lit[lit.len() - 1] > 8, "{left} {} {} {right}", lit[0], lit[lit.len() - 1]);
    }

    #[test]
    fn every_emoji_has_a_picture() {
        let mut t = Text::default();
        let mut count = 0;
        for e in emoji() {
            let f = t.draw(&TextStyle { size: 64.0, ..Emoji::style(e.sign) }, 1080, 1080);
            let seen = f.data.chunks(4).filter(|p| p[3] > 127).count();
            assert!(f.w < 110 && seen > 250, "{} {}: {} wide, {seen} pixels", e.sign, e.name, f.w);
            count += 1;
        }
        assert!(count > 1800, "{count}");
        let f = t.draw(&TextStyle { text: "ab \u{1f525}".into(), ..Default::default() }, 1080, 1080);
        assert!(f.data.chunks(4).filter(|p| p[3] > 250 && p[0] > 200 && p[2] < 90).count() > 100);
    }

    #[test]
    fn the_cursor_has_a_place_before_every_letter() {
        let mut t = Text::default();
        let style = |text: &str, align: i8| TextStyle { text: text.into(), align, ..Default::default() };
        let of = |t: &mut Text, s: &TextStyle| t.places(s, 960, 540).into_iter().map(|p| (p.byte, p.line)).collect::<Vec<_>>();
        assert_eq!(of(&mut t, &style("ab\n\nж!", 0)), [(0, 0), (1, 0), (2, 0), (3, 1), (4, 2), (6, 2), (7, 2)]);
        assert_eq!(of(&mut t, &style("ab\n", 0)).last(), Some(&(3, 1)), "the empty line at the end");
        // letters that are drawn as one, and a line that is too long
        assert_eq!(of(&mut t, &style("office", 0)).len(), 7);
        let long = "word ".repeat(30);
        let places = t.places(&style(&long, -1), 960, 540);
        assert!(places.last().unwrap().line > 1 && places.iter().all(|p| p.top < p.bottom));
        for s in [style("abc", -1), style("abc", 1)] {
            let p = t.places(&s, 960, 540);
            assert!(p.windows(2).all(|p| p[0].x < p[1].x) && p[0].x >= 0.0 && p[3].x < 1.05, "{p:?}");
        }
    }
}
