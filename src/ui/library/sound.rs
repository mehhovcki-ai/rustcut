//! Everything about sound in one place: the files, the own voice, what can be done with music, and pictures that move with
//! it. rustcut has no music to give away and says so, but it can look for sounds at freesound.org.
use super::{choose, freesound, go_to, media, visuals};
use crate::ui::inspector::{Sel, sound};
use crate::ui::widgets::{CARD_NAME, elide, grid, icons, under};
use crate::ui::workspace::Panel;
use crate::ui::{Action, Editor, mixer, theme};
use eframe::egui::{Context, Role, ScrollArea, Sense, Ui, WidgetInfo, vec2};

type Show = fn(&mut Editor, &mut Ui);

const PARTS: [(&str, &str, &str, Show); 5] = [
    ("Files", icons::MUSIC_NOTES, "The music and sounds of this project", |ed, ui| media::bin(ed, ui, true)),
    ("Freesound", icons::MAGNIFYING_GLASS, "Search sounds and effects at freesound.org", freesound::show),
    ("Voice", icons::MICROPHONE, "Record yourself, and change how a voice sounds", voice),
    ("Music", icons::WAVEFORM, "Fit music to the video: its length, its beat, quieter under a voice", music),
    ("Visualisers", icons::EQUALIZER, "Pictures that move with the sound", visualisers),
];

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let (open, _) = choose(ui, "sound", &PARTS.map(|p| (p.0, p.1, p.2)));
    ui.push_id(open, |ui| PARTS[open].3(ed, ui));
}

/// bring one of the parts to the front
pub(super) fn open(ctx: &Context, part: &str) {
    // stays English, it is looked up
    go_to(ctx, "Sound", "sound", PARTS.iter().position(|p| p.0 == part).unwrap_or(0));
}

/// something to do, with a line about what one gets
pub(super) fn job(ui: &mut Ui, sign: &str, name: &str, about: &str) -> bool {
    let (name, about) = (t!(name), t!(about));
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, 42.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let color = under(ui.painter(), rect, &r, false, theme::RAISED);
    icons::paint(ui.painter(), rect.left_center() + vec2(20.0, 0.0), sign, 20.0, color, false);
    let (at, wide) = (rect.left_center() + vec2(40.0, 0.0), rect.width() - 46.0);
    elide(ui.painter(), at - vec2(0.0, 8.0), wide, name, theme::BODY, theme::TEXT);
    elide(ui.painter(), at + vec2(0.0, 9.0), wide, about, theme::SMALL, theme::DIM);
    r.on_hover_text(about).clicked()
}

fn voice(ed: &mut Editor, ui: &mut Ui) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        if job(ui, icons::MICROPHONE, "Record your voice", "It goes on the timeline, at the playhead") {
            ed.show_panel = Some(Panel::Record);
        }
        if job(ui, icons::TEXT_ALIGN_CENTER, "Teleprompter", "Your words in large letters while you speak") {
            ed.show_panel = Some(Panel::Prompter);
        }
        ui.add_space(8.0);
        let sel = Sel::new(&ed.p, &ed.sel, sound::fits);
        if sel.ids.is_empty() {
            ui.weak(t!("Select a clip with a voice to change how it sounds."));
            return;
        }
        sound::enhance(ed, ui, &sel);
        ui.add_space(4.0);
        sound::voice_tiles(ed, ui, &sel);
    });
}

fn music(ed: &mut Editor, ui: &mut Ui) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        for (a, sign, name, about) in [
            (Action::FitMusic, icons::ARROWS_HORIZONTAL, t!("Fit the length"), t!("Shorter or longer, its beginning and end stay")),
            (Action::FindBeats, icons::WAVEFORM, t!("Find the beat"), t!("Marks every beat, and cuts snap to it")),
            (Action::FindAlike, icons::CROSSHAIR_SIMPLE, t!("Find sounds like one"), t!("Point at a kick, and every kick gets a marker")),
            (Action::CutBeats, icons::SCISSORS, t!("Cut on the beat"), t!("The selected video gets a cut on every beat")),
        ] {
            if job(ui, sign, name, about) {
                ed.act(a);
            }
        }
        if job(ui, icons::SPEAKER_HIGH, "Quieter under a voice", "The music goes down while somebody speaks") {
            let at = ui.max_rect().right_top();
            mixer::lower_music(ed, at);
        }
        if job(ui, icons::CASSETTE_TAPE, "Make it sound old", "Like a worn cassette or an old record: wobble, hiss, crackle") {
            let at = ui.max_rect().right_top();
            mixer::make_old(ed, at);
        }
        if job(ui, icons::EQUALIZER, "Mixer", "Volume and effects of every track") {
            ed.show_panel = Some(Panel::Mixer);
        }
    });
}

fn visualisers(ed: &mut Editor, ui: &mut Ui) {
    let all = visuals::styles();
    grid(ui, all.len(), 104.0, |w| (w * 9.0 / 16.0).round() + CARD_NAME, &mut |ui, i, rect| visuals::card(ed, ui, rect, &all[i]));
}
