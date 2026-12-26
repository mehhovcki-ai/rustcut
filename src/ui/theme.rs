//! Every colour, text size and radius of the interface. `docs/UI.md` says what each is for.
use crate::model::{Param, Slot};
use crate::render::Text;
use crate::ui::widgets::icons;
use eframe::egui::{
    self, Color32, CornerRadius, FallbackRequest, FontData, FontFamily, FontId, FontInsert, FontPriority, FontProvider, InsertFontFamily,
    Stroke, TextStyle, vec2,
};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

// Greys without any tint: a tint around a picture changes how its colours are seen.
/// around the picture, under the clips, inside fields
pub const BACK: Color32 = Color32::from_gray(16);
pub const PANEL: Color32 = Color32::from_gray(27);
/// anything that can be clicked
pub const RAISED: Color32 = Color32::from_gray(41);
pub const LINE: Color32 = Color32::from_gray(50);
/// under the mouse
pub const HOVER: Color32 = Color32::from_gray(57);
/// pressed, or switched on
pub const ON: Color32 = Color32::from_gray(74);
/// over all that a step of the tutorial is not about
pub const SHADE: Color32 = Color32::from_black_alpha(165);
/// names and hints, not on `ON`
pub const DIM: Color32 = Color32::from_gray(166);
pub const TEXT: Color32 = Color32::from_gray(232);

/// What `accent` can be with one click. The first is ours.
pub const ACCENTS: [([u8; 3], &str); 8] = [
    ([255, 128, 56], "Orange"),
    ([255, 132, 132], "Coral"),
    ([255, 140, 200], "Pink"),
    ([196, 160, 255], "Violet"),
    ([120, 180, 255], "Blue"),
    ([70, 205, 215], "Cyan"),
    ([110, 215, 140], "Green"),
    ([225, 225, 225], "White"),
];
static ACCENT: AtomicU32 = AtomicU32::new(u32::from_be_bytes([0, 255, 128, 56]));

/// The playhead, what is selected, and the export button. Nothing else. People choose it in the settings.
pub fn accent() -> Color32 {
    let [_, c @ ..] = ACCENT.load(Relaxed).to_be_bytes();
    rgb(c)
}
pub fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}
/// Dark colours come out lighter: there are dark words on it, and it has to show on a dark ground.
pub fn set_accent(c: [u8; 3]) {
    let mut c = rgb(c);
    while contrast(BACK, c) < 7.0 {
        c = c.lerp_to_gamma(Color32::WHITE, 0.1);
    }
    ACCENT.store(u32::from_be_bytes([0, c.r(), c.g(), c.b()]), Relaxed);
}

/// contrast as WCAG counts it, 1 to 21
fn contrast(a: Color32, b: Color32) -> f32 {
    let light = |c: Color32| {
        let l = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b()) + 0.05
    };
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}
/// keyframes, warnings, and where a drag snaps to
pub const KEY: Color32 = Color32::from_rgb(255, 214, 92);
pub const BAD: Color32 = Color32::from_rgb(240, 84, 92);
/// under text, for a track that is muted
pub const MUTED: Color32 = Color32::from_rgb(136, 28, 32);
pub const GOOD: Color32 = Color32::from_rgb(110, 190, 110);

/// the strip with the name on a clip, the rest of the clip is `body` of it
pub const VIDEO_CLIP: Color32 = Color32::from_rgb(36, 72, 98);
pub const AUDIO_CLIP: Color32 = Color32::from_rgb(30, 80, 58);
pub const TEXT_CLIP: Color32 = Color32::from_rgb(96, 56, 92);
pub const CONTROLLER: Color32 = Color32::from_gray(70);
pub const MATERIAL_CLIP: Color32 = Color32::from_rgb(70, 60, 112);
pub const ADJUST_CLIP: Color32 = Color32::from_rgb(84, 68, 36);

/// marker colours to pick from, they are saved in the project
pub const MARKERS: [[u8; 3]; 6] = [[255, 214, 92], [240, 84, 92], [110, 190, 110], [90, 160, 220], [180, 120, 210], [232, 232, 232]];

/// one quiet colour per value for its curve, in the order of `Param::PICTURE` and `Param::SOUND`
const CURVES: [Color32; 15] = [
    Color32::from_rgb(208, 112, 104),
    Color32::from_rgb(124, 176, 112),
    Color32::from_rgb(110, 158, 208),
    Color32::from_rgb(150, 186, 222),
    Color32::from_rgb(92, 134, 180),
    Color32::from_rgb(178, 138, 204),
    Color32::from_rgb(208, 208, 200),
    Color32::from_rgb(200, 146, 140),
    Color32::from_rgb(156, 190, 146),
    Color32::from_rgb(86, 170, 170),
    Color32::from_rgb(140, 196, 196),
    Color32::from_rgb(124, 132, 196),
    Color32::from_rgb(164, 170, 214),
    Color32::from_rgb(196, 170, 104),
    Color32::from_rgb(196, 120, 164),
];

/// across, up and down, away: red, green and blue as in every program with a third dimension
pub const AXES: [Color32; 3] = [Color32::from_rgb(232, 92, 82), Color32::from_rgb(120, 200, 96), Color32::from_rgb(86, 150, 240)];

/// the only corner there is, for buttons, cards, clips and windows. Panels are square.
pub const ROUND: f32 = 3.0;
/// height of everything in a row of a panel
pub const ROW: f32 = 24.0;
/// height of buttons in toolbars and windows
pub const BAR: f32 = 28.0;

pub const SMALL: FontId = FontId::proportional(11.0);
pub const BODY: FontId = FontId::proportional(13.0);
pub const TITLE: f32 = 15.0;
pub const BIG: f32 = 24.0;

/// the second weight: titles and what a window is about
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}

pub fn curve(s: Slot) -> Color32 {
    let i = match s {
        Slot::Clip(p) => Param::PICTURE
            .into_iter()
            .chain(Param::SOUND)
            .chain(Param::TEXT_ROWS)
            .chain([Param::Time])
            .chain(Param::SPACE)
            .position(|x| x == p)
            .unwrap_or(0),
        // any, but the same one every time
        Slot::Sound(id, v) => v.key.bytes().map(usize::from).sum::<usize>() + id as usize * 3,
        Slot::Path((of, id), ..) => (of + id) as usize,
        Slot::Effect(id, v, part) | Slot::Mask((_, id), v, part) => {
            v.key.bytes().map(usize::from).sum::<usize>() + part as usize * 5 + id as usize * 3
        }
    };
    CURVES[i % CURVES.len()]
}

/// The strip with the name on a clip that got a colour of its own, dark enough for the words on it.
pub fn clip([r, g, b]: [u8; 3]) -> Color32 {
    let mut c = Color32::from_rgb(r, g, b);
    while contrast(TEXT, c) < 4.5 {
        c = c.lerp_to_gamma(Color32::BLACK, 0.05);
    }
    c
}
/// a clip under its name
pub const fn body(clip: Color32) -> Color32 {
    Color32::from_rgb((clip.r() as u16 * 5 / 8) as u8, (clip.g() as u16 * 5 / 8) as u8, (clip.b() as u16 * 5 / 8) as u8)
}

/// The loudness of a tone, 0 to 255: from the ground over the colour of sound clips to that of keys, lighter all the way.
pub fn heat(v: u8) -> Color32 {
    let steps = [BACK, AUDIO_CLIP, Color32::from_rgb(40, 150, 110), KEY, Color32::from_rgb(255, 250, 225)];
    // the lowest third is the noise of the room
    let x = (v as f32 / 255.0 - 0.25).max(0.0) / 0.75 * (steps.len() - 1) as f32;
    let i = (x as usize).min(steps.len() - 2);
    steps[i].lerp_to_gamma(steps[i + 1], x - i as f32)
}

/// A line that shows on any picture: orange alone is lost on skin, a dark edge brings it back.
pub fn edge(width: f32) -> Stroke {
    Stroke::new(width + 2.0, BACK.gamma_multiply(0.55))
}

pub fn fonts() -> egui::FontDefinitions {
    let mut f = egui::FontDefinitions::default();
    // the fonts of egui stay behind ours, for other scripts
    let rest = f.families[&FontFamily::Proportional].clone();
    let ours: [(&str, &[u8]); 2] =
        [("text", include_bytes!("../../assets/FiraSans-Regular.ttf")), ("strong", include_bytes!("../../assets/FiraSans-Medium.ttf"))];
    for (name, data) in ours {
        f.font_data.insert(name.into(), FontData::from_static(data).into());
        f.families.insert(FontFamily::Name(name.into()), std::iter::once(name.to_string()).chain(rest.clone()).collect());
    }
    // all its figures are equally wide, see tools/fonts.sh, so numbers need no other font
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        f.families.insert(family, f.families[&FontFamily::Name("text".into())].clone());
    }
    icons::add(&mut f);
    f
}

/// Finds a font of this computer for letters that ours do not have, once such a letter is on the screen. Emoji are ours.
#[derive(Default)]
struct Others(std::sync::Mutex<Option<Text>>);

impl FontProvider for Others {
    fn font_for(&self, r: &FallbackRequest<'_>) -> Option<FontInsert> {
        let mut text = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let (name, data, index) = text.get_or_insert_default().font_for(r.cluster)?;
        let family = InsertFontFamily { family: r.family.clone(), priority: FontPriority::Lowest };
        Some(FontInsert::new(&name, FontData::from_blob(data, index), vec![family]))
    }
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_font_providers(vec![std::sync::Arc::new(Others::default())]);
    ctx.set_theme(egui::Theme::Dark);
    ctx.options_mut(|o| o.zoom_with_keyboard = false); // those keys zoom the timeline
    ctx.global_style_mut(|s| {
        let round = CornerRadius::same(ROUND as u8);
        let v = &mut s.visuals;
        (v.panel_fill, v.window_fill, v.extreme_bg_color, v.faint_bg_color) = (PANEL, PANEL, BACK, RAISED);
        (v.weak_text_color, v.warn_fg_color, v.error_fg_color, v.hyperlink_color) = (Some(DIM), KEY, BAD, TEXT);
        (v.selection.bg_fill, v.selection.stroke) = (ON, Stroke::new(1.0, TEXT));
        v.window_stroke = Stroke::new(1.0, LINE);
        (v.window_corner_radius, v.menu_corner_radius) = (round, round);
        (v.window_shadow, v.popup_shadow) = (egui::Shadow::NONE, egui::Shadow::NONE);
        v.window_highlight_topmost = false;
        v.indent_has_left_vline = false;
        let w = &mut v.widgets;
        w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        for (w, fill, ring) in [
            (&mut w.inactive, RAISED, Stroke::NONE),
            (&mut w.hovered, HOVER, Stroke::NONE),
            (&mut w.active, ON, Stroke::new(1.0, DIM)), // also what the keyboard is on
            (&mut w.open, HOVER, Stroke::NONE),
        ] {
            (w.bg_fill, w.weak_bg_fill, w.bg_stroke, w.fg_stroke) = (fill, fill, ring, Stroke::new(1.5, TEXT));
            (w.corner_radius, w.expansion) = (round, 0.0);
        }
        // the box of a checkbox has to be found on a panel
        (w.inactive.bg_fill, w.hovered.bg_fill) = (ON, ON);
        s.text_styles = [
            (TextStyle::Small, SMALL),
            (TextStyle::Body, BODY),
            (TextStyle::Button, BODY),
            (TextStyle::Monospace, BODY),
            (TextStyle::Heading, strong(TITLE)),
        ]
        .into();
        s.spacing.item_spacing = vec2(6.0, 4.0);
        s.spacing.button_padding = vec2(8.0, 4.0);
        s.spacing.interact_size.y = ROW;
        s.spacing.window_margin = egui::Margin::same(12);
        s.spacing.menu_margin = egui::Margin::same(4);
        s.spacing.menu_spacing = 2.0;
        s.spacing.slider_rail_height = 3.0;
        s.spacing.combo_height = 320.0;
        s.spacing.tooltip_width = 320.0;
        s.interaction.selectable_labels = false;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_can_be_read() {
        let clips = [VIDEO_CLIP, AUDIO_CLIP, TEXT_CLIP, ADJUST_CLIP, MATERIAL_CLIP];
        for on in [BACK, PANEL, RAISED, HOVER, ON, MUTED].into_iter().chain(clips).chain(clips.map(body)) {
            assert!(contrast(TEXT, on) >= 7.0, "text on {on:?}: {}", contrast(TEXT, on));
        }
        for c in MARKERS.into_iter().chain([[255; 3]]) {
            assert!(contrast(TEXT, clip(c)) >= 4.5, "{c:?}");
        }
        for on in [BACK, PANEL, RAISED, HOVER] {
            assert!(contrast(DIM, on) >= 4.5, "dim text on {on:?}: {}", contrast(DIM, on));
        }
        // dark words on the export button, a selected clip and a solo switch
        assert!(contrast(BACK, KEY) >= 7.0);
        for (c, name) in ACCENTS {
            assert!(contrast(BACK, rgb(c)) >= 7.0, "{name}");
        }
        // whatever somebody chooses
        for c in [[0, 0, 0], [0, 0, 255], [90, 0, 0]] {
            set_accent(c);
            assert!(contrast(BACK, accent()) >= 7.0, "{c:?}");
        }
        set_accent(ACCENTS[0].0);
        for text in [BAD, KEY, GOOD] {
            assert!(contrast(text, PANEL) >= 4.5 && contrast(text, BACK) >= 4.5, "{text:?}");
        }
    }

    #[test]
    fn every_letter_finds_a_font() {
        use eframe::egui::text::{Fonts, LayoutJob};
        let others = std::sync::Arc::new(Others::default());
        let mut f = Fonts::new(Default::default(), fonts()).with_font_providers(vec![others.clone()]);
        // most people never need another one, and then none is looked for
        assert!(f.has_glyphs(&BODY, "Größe, Ñandú, Žluťoučký, Отпуск на море, Ελλάδα … 12:30 ©"));
        assert!(others.0.lock().unwrap().is_none());
        // ours is there on every computer
        let g = f.with_pixels_per_point(1.0).layout_job(LayoutJob::simple("🎉👨\u{200d}👩\u{200d}👧".into(), BODY, TEXT, 1e4));
        let seen: Vec<_> = g.rows[0].glyphs.iter().filter(|g| !g.uv_rect.is_nothing()).collect();
        assert!(seen.len() == 2 && seen.iter().all(|g| g.is_color), "{seen:?}");
        // the rest is as good as the fonts of the computer
        for (word, c) in [("日本語", '本'), ("한국어", '국'), ("العربية", 'ع'), ("עברית", 'ב'), ("ภาษาไทย", 'ภ'), ("हिन्दी", 'ह')]
        {
            let known = Text::default().font_for(word).is_some();
            assert_eq!(f.has_glyph(&strong(TITLE), c), known, "{word}");
        }
    }

    /// Colours, corners and text sizes come from this file, or in a year every panel looks different again.
    #[test]
    fn panels_choose_nothing_themselves() {
        fn files(dir: std::path::PathBuf, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                if e.path().is_dir() { files(e.path(), out) } else { out.push(e.path()) }
            }
        }
        let mut all = vec![];
        files("src/ui".into(), &mut all);
        // the last one is a colour the user made: a marker, a swatch, or a picture's own
        let mine = ["theme.rs", "mark.rs", "thumbs.rs", "icons.rs"];
        for f in all.iter().filter(|f| !mine.iter().any(|m| f.ends_with(m))) {
            for (i, line) in std::fs::read_to_string(f).unwrap().lines().enumerate() {
                let own = line.contains("from_rgb(r, g, b)") || line.contains("from_rgba_");
                let bad = ["Color32::from_", "FontId::proportional", "FontId::monospace", ".size(1", ".size(2", "CornerRadius::same("];
                assert!(own || !bad.iter().any(|b| line.contains(b)), "{}:{}: {line}", f.display(), i + 1);
            }
        }
    }

    #[test]
    fn greys_have_no_tint_and_go_up() {
        let all = [BACK, PANEL, RAISED, LINE, HOVER, ON, DIM, TEXT];
        assert!(all.iter().all(|c| c.r() == c.g() && c.g() == c.b()));
        assert!(all.windows(2).all(|c| c[0].r() + 5 < c[1].r()));
    }
}
