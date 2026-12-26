use crate::model::EffectKind;
use crate::ui::widgets::{self, choice, icons, ring};
use crate::ui::{Editor, theme, tutorial};
use eframe::egui::{self, Sense, Ui, vec2};

pub mod effects;
mod elements;
pub mod emoji;
pub mod freesound;
mod layouts;
pub mod looks;
pub mod luts;
pub mod materials;
pub mod media;
pub mod shapes;
mod sound;
pub mod space;
pub mod text;
pub mod transitions;
pub mod visuals;

pub use text::{pictures, styles, text_texture};

type Show = fn(&mut Editor, &mut Ui);

/// everything that can be added to the timeline, one line per tab
const TABS: [(&str, &str, Show); 7] = [
    ("Media", icons::FILM_STRIP, media::show),
    ("Text", icons::TEXT_T, text::show),
    ("Elements", icons::SHAPES, elements::show),
    ("Effects", icons::SPARKLE, effects::show),
    ("Looks", icons::PALETTE, looks::show),
    ("Transitions", icons::FLIP_HORIZONTAL, transitions::show),
    ("Sound", icons::MUSIC_NOTES, sound::show),
];

/// Can a card with these effects be drawn at once? Otherwise it stays empty for a moment and the window goes on.
fn ready(ed: &mut Editor, ui: &Ui, kinds: impl Iterator<Item = &'static EffectKind>) -> bool {
    let ready = ed.renderer.warm(kinds);
    if !ready {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
    }
    ready
}

/// The parts of a tab in one row: name, sign where there is no room for it, and what is there. Says which one is open, and
/// whether that was just chosen.
fn choose(ui: &mut Ui, id: &str, parts: &[(&str, &str, &str)]) -> (usize, bool) {
    let id = egui::Id::unique(id);
    let open: usize = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    let wide = ui.available_width() - 4.0;
    // words say more than signs, so they get a second row before they go
    let one = wide >= 60.0 * parts.len() as f32;
    let per = if one { parts.len() } else { parts.len().div_ceil(2) };
    let words = wide >= 60.0 * per as f32;
    let items: Vec<_> = parts.iter().enumerate().map(|(i, p)| (if words { p.0 } else { p.1 }, p.2, i == open)).collect();
    let mut new = None;
    for (n, part) in items.chunks(per).enumerate() {
        let row = ui.allocate_exact_size(vec2(wide, theme::ROW), Sense::hover()).0;
        new = new.or(choice(ui, row, part).map(|i| n * per + i));
    }
    ui.data_mut(|d| d.insert_temp(id, new.unwrap_or(open)));
    ui.add_space(4.0);
    (new.unwrap_or(open), new.is_some())
}

/// open this part of a tab the next time, by its number
fn go_to(ctx: &egui::Context, tab_name: &str, parts: &str, part: usize) {
    let at = TABS.iter().position(|t| t.0 == tab_name).unwrap_or(0);
    ctx.data_mut(|d| {
        d.insert_temp(tab(), at);
        d.insert_temp(egui::Id::unique(parts), part);
    });
}

fn tab() -> egui::Id {
    egui::Id::unique("library tab")
}

/// the name of the tab that is open
pub fn at(ctx: &egui::Context) -> &'static str {
    TABS[ctx.data(|d| d.get_temp(tab())).unwrap_or(0)].0
}
/// this tab, with the parts of all as they are at the start, for the tutorial
pub fn open_first(ctx: &egui::Context, name: &str) {
    ["texts", "sound"].into_iter().for_each(|parts| go_to(ctx, name, parts, 0));
}

/// Whoever goes to the page Colour wants the tools for it, which come first among the effects, and not the files.
pub fn for_colour(ui: &Ui) {
    let at = |name: &str| TABS.iter().position(|t| t.0 == name);
    let open: Option<usize> = ui.data(|d| d.get_temp(tab()));
    // stays English, these are looked up
    let (effects, looks) = (at("Effects"), at("Looks"));
    if open.is_none() || ![effects, looks].contains(&open) {
        ui.data_mut(|d| d.insert_temp(tab(), effects.unwrap_or(0)));
    }
}

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let all = ui.max_rect();
    let id = tab();
    let mut open: usize = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    if let Some(i) = widgets::tabs(ui, &TABS.map(|(name, icon, _)| (name, Some(icon))), open) {
        open = i;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    for (name, ..) in TABS {
        let at = ui.ctx().read_response(ui.scope_id().with(("tab", name)));
        at.into_iter().for_each(|a| tutorial::spot(ui, ("tab", name), a.rect));
    }
    ui.add_space(6.0);
    ui.push_id(open, |ui| TABS[open].2(ed, ui));
    // let go over the library they only go in there, anywhere else one is also put on a clip
    if ui.rect_contains_pointer(all) && ed.dropped.iter().any(|f| luts::is_lut(f)) {
        let new = ed.dropped.extract_if(.., |f| luts::is_lut(f)).collect();
        luts::add(ed, new, None);
    }
    if !ed.over_tracks && ui.input(|i| !i.raw.hovered_files.is_empty()) {
        ring(ui.painter(), all, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use eframe::egui::text::Fonts;

    #[test]
    fn the_page_for_colours_leaves_looks_open() {
        for lang in &crate::lang::ALL {
            crate::lang::speak(lang.code);
            let named = |name: &str| TABS.iter().position(|t| t.0 == name).unwrap();
            for (before, after) in [("Looks", "Looks"), ("Effects", "Effects"), ("Media", "Effects")] {
                let ctx = egui::Context::default();
                ctx.data_mut(|d| d.insert_temp(tab(), named(before)));
                ctx.run_ui(Default::default(), |ui| for_colour(ui)).textures_delta.clear();
                assert_eq!(ctx.data(|d| d.get_temp(tab())), Some(named(after)), "{}: {before}", lang.code);
            }
        }
        crate::lang::speak("en");
    }

    /// A name that ends in dots says nothing. A card is never narrower than this. Languages with longer words get smaller letters
    /// where they need them, and more room beside the sliders.
    #[test]
    fn names_fit_under_their_cards() {
        for lang in &crate::lang::ALL {
            crate::lang::speak(lang.code);
            let mut fonts = Fonts::new(Default::default(), theme::fonts());
            let small = if lang.code == "en" { theme::BODY } else { theme::SMALL };
            let mut wide =
                |name: &str| fonts.with_pixels_per_point(1.0).layout_no_wrap(t!(name).into(), small.clone(), theme::TEXT).size().x;
            let layouts = crate::ui::layouts::LAYOUTS.iter().map(|l| l.name);
            let effects = EffectKind::all().map(|k| k.name).chain(TransKind::all().map(|k| k.look.name));
            let visuals = visuals::styles().into_iter().map(|v| v.0);
            let materials = MATERIAL_PRESETS.iter().map(|m| m.name).chain(Look::ALL.iter().map(|l| l.name));
            let space = SPACE_PRESETS.iter().map(|s| s.name).chain(SOLID_PRESETS.iter().map(|s| s.name));
            let all = layouts.chain(effects).chain(visuals).chain(materials).chain(space).map(|n| (n, 104.0));
            let long: Vec<_> = all.chain(SHAPE_PRESETS.iter().map(|s| (s.name, 88.0))).filter(|(n, w)| wide(n) > *w).collect();
            assert!(long.is_empty(), "{}: {long:?}", lang.code);
            // and next to their sliders
            let kinds = EffectKind::all().chain(TransKind::all().map(|k| &k.look)).chain(&SHAPES);
            let label = crate::ui::inspector::row::label(300.0);
            let long: Vec<_> = kinds.flat_map(|k| k.values).filter(|v| wide(v.name) > label).map(|v| v.name).collect();
            assert!(long.is_empty(), "{}: {long:?}", lang.code);
        }
    }
}
