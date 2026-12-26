//! Phosphor icons, regular for normal and filled for what is on. Only the ones named here end up in the program.
use eframe::egui::{Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Painter, Pos2};

egui_phosphor::subset! {
    mod font {
        use regular::{
            COMMAND, OPTION, ARROW_FAT_UP, GEAR_SIX,
            ALIGN_LEFT_SIMPLE, ALIGN_RIGHT_SIMPLE, ARROWS_HORIZONTAL, ARROW_CLOCKWISE, ARROW_COUNTER_CLOCKWISE, ARROW_DOWN, ARROW_LEFT,
            ARROW_LINE_RIGHT, ARROW_RIGHT, ARROW_UP, CARET_DOWN, CARET_LEFT, CARET_LINE_LEFT, CARET_LINE_RIGHT, CARET_RIGHT, CIRCLE_HALF, EYEDROPPER, EAR, CORNERS_IN,
            CORNERS_OUT, CROSSHAIR_SIMPLE, ARROWS_OUT_CARDINAL, CURSOR, DIAMOND, DOTS_THREE, CROP, ERASER, COPY, CLIPBOARD, REWIND, TEXT_ALIGN_LEFT, TEXT_ALIGN_CENTER, TEXT_ALIGN_RIGHT, TEXT_B, TEXT_ITALIC, FLIP_VERTICAL, ARROW_U_UP_LEFT, ARROW_U_UP_RIGHT, EYE, EYE_SLASH, FILM_STRIP, FLAG_PENNANT, FLIP_HORIZONTAL, IMAGE, KNIFE, LINK_SIMPLE_HORIZONTAL,
            LIST_BULLETS, LOCK_SIMPLE, LOCK_SIMPLE_OPEN, MAGIC_WAND, MAGNET_STRAIGHT, MAGNIFYING_GLASS, MAGNIFYING_GLASS_MINUS, MAGNIFYING_GLASS_PLUS, PAUSE, PLAY, PLUS, STOP, FUNNEL,
            POWER, PROHIBIT, SPARKLE, DOTS_SIX_VERTICAL, BOOKMARK_SIMPLE, SNOWFLAKE, SPEAKER_HIGH, SPEAKER_SLASH, SQUARES_FOUR, SUBTITLES, TEXT_T, TIMER, TRASH, WAVEFORM, WIND, X,
            ROBOT, ALIEN, PHONE, RADIO, MEGAPHONE, WAVES, MOUNTAINS, DOOR, BALLOON, DETECTIVE, RABBIT, SKULL, CASSETTE_TAPE, FOOTPRINTS, COURT_BASKETBALL,
            SHAPES, SCRIBBLE, PEN_NIB, SMILEY, LAYOUT, HIGHLIGHTER, PENCIL_SIMPLE, CUBE, VIDEO_CAMERA, LIGHTBULB, SUN, HEADPHONES, LASSO, MICROPHONE, PAINT_BRUSH, PALETTE, SWATCHES, SELECTION, EQUALIZER, FOLDER_OPEN, RECORD, STACK, SCISSORS, MUSIC_NOTES, USER_SOUND, KEYBOARD, CHECK, CAR, FAN, VINYL_RECORD, BROADCAST, MONITOR, WEBCAM,
        };
        use fill::{
            SHAPES, SCRIBBLE, PEN_NIB, SMILEY, LAYOUT, HIGHLIGHTER, PENCIL_SIMPLE, CUBE, VIDEO_CAMERA, LIGHTBULB, SUN, ERASER, CORNERS_IN, WIND, WAVEFORM, CROP, REWIND, FLIP_VERTICAL, SNOWFLAKE, TEXT_ALIGN_LEFT, TEXT_ALIGN_CENTER, TEXT_ALIGN_RIGHT, TEXT_B, TEXT_ITALIC, CURSOR, DIAMOND, EYE_SLASH, FILM_STRIP, FLIP_HORIZONTAL, KNIFE, LIST_BULLETS, LOCK_SIMPLE, PAUSE, PLAY, STOP, FUNNEL,
            SPEAKER_SLASH, MUSIC_NOTES, SQUARES_FOUR, TEXT_T, TIMER, HEADPHONES, SPEAKER_HIGH, PAINT_BRUSH, PALETTE, SWATCHES, EQUALIZER, SPARKLE, TRASH, RECORD, MONITOR, WEBCAM,
        };
    }
}
pub use font::regular::*;

/// normal size of an icon
pub const SIZE: f32 = 16.0;

pub fn add(fonts: &mut FontDefinitions) {
    for (name, data) in [("icons", &font::regular::FONT[..]), ("filled icons", &font::fill::FONT[..])] {
        fonts.font_data.insert(name.into(), FontData::from_static(data).into());
        // an icon that has no filled one stays as it is
        fonts.families.insert(FontFamily::Name(name.into()), vec![name.into(), "icons".into()]);
    }
    // the signs of a Mac's keys stand in the middle of text
    fonts.families.get_mut(&FontFamily::Proportional).unwrap().push("icons".into());
}

pub fn paint(paint: &Painter, c: Pos2, icon: &str, size: f32, color: Color32, filled: bool) {
    let family = FontFamily::Name(if filled { "filled icons" } else { "icons" }.into());
    paint.text(c, Align2::CENTER_CENTER, icon, FontId::new(size, family), color);
}

/// icons live where Unicode leaves room for private use
pub fn is(text: &str) -> bool {
    text.chars().next().is_some_and(|c| ('\u{e000}'..='\u{f8ff}').contains(&c))
}
