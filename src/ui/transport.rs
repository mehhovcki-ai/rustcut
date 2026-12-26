use crate::export;
use crate::model::{Fps, Project, Timecode};
use crate::ui::editor::Msg;
use crate::ui::settings::UseProxies;
use crate::ui::widgets::{self, icons};
use crate::ui::{Action, Editor, keys, theme};
use eframe::egui::{self, Align, Layout, RichText, Sense, Ui, Vec2, vec2};
use std::path::PathBuf;

const HEIGHT: f32 = 32.0;

/// what is left out of the bar when the panel is narrow, the least important first
#[derive(Clone, Copy)]
struct Room {
    looks: bool,
    total: bool,
    steps: bool,
    view: bool,
}

/// The bar under the preview: time on the left, play in the middle, how it looks on the right.
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    ui.add_space(3.0);
    let w = ui.available_width();
    let room = Room { looks: w >= 520.0, total: w >= 400.0, steps: w >= 300.0, view: w >= 230.0 };
    let (row, _) = ui.allocate_exact_size(vec2(w, HEIGHT), Sense::hover());
    let mut part = |rect, layout, add: &mut dyn FnMut(&mut Ui)| {
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(layout), add);
    };
    let left = Layout::left_to_right(Align::Center);
    let middle = if room.steps { 112.0 } else { 44.0 };
    // in the middle, unless the time needs the place
    let before = if room.total { 210.0 } else { 106.0 };
    let from = row.min.x + ((w - middle) / 2.0).max(before);
    part(row.with_max_x(from), left, &mut |ui| time(ed, ui, room.total));
    part(row.with_min_x(from), left, &mut |ui| buttons(ed, ui, room.steps));
    part(row.with_min_x(from + middle), Layout::right_to_left(Align::Center), &mut |ui| looks(ed, ui, room));
}

fn button(ed: &mut Editor, ui: &mut Ui, a: Action, size: Vec2, on: bool) {
    let icon = match a {
        Action::Play if ed.rate != 0.0 => icons::PAUSE,
        Action::Play => icons::PLAY,
        Action::StepBack => icons::CARET_LINE_LEFT,
        Action::StepForward => icons::CARET_LINE_RIGHT,
        _ if on => icons::CORNERS_IN,
        _ => icons::CORNERS_OUT,
    };
    let (id, rect) = ui.allocate_space(size);
    let r = if a == Action::Play {
        widgets::play_at(ui, rect, id, icon, a.info().0)
    } else {
        widgets::icon_at(ui, rect, id, icon, None, a.info().0)
    };
    if r.on_hover_text(widgets::tip(ed, a)).clicked() {
        ed.act(a);
    }
}

fn buttons(ed: &mut Editor, ui: &mut Ui, steps: bool) {
    if steps {
        button(ed, ui, Action::StepBack, vec2(28.0, 28.0), false);
    }
    button(ed, ui, Action::Play, vec2(44.0, HEIGHT), false);
    if steps {
        button(ed, ui, Action::StepForward, vec2(28.0, 28.0), false);
    }
}

fn small(s: impl Into<String>) -> RichText {
    RichText::new(s).weak()
}

/// view menu, quality, shape and fullscreen, from right to left
fn looks(ed: &mut Editor, ui: &mut Ui, room: Room) {
    ui.spacing_mut().button_padding.x = 6.0;
    button(ed, ui, Action::Fullscreen, vec2(28.0, 28.0), ed.fullscreen);
    if room.looks {
        ui.menu_button(small(shape(&ed.p)), |ui| shapes(ed, ui)).response.on_hover_text("Shape of the video");
        let quality = ui.menu_button(small(format!("{}p", ed.settings.preview_height)), |ui| qualities(ed, ui));
        quality.response.on_hover_text("Preview quality and proxies, lower plays smoother");
    }
    if room.view {
        let stay = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let menu = egui::containers::menu::MenuButton::new(small("View")).config(stay);
        menu.ui(ui, |ui| view(ed, ui, room)).0.on_hover_text("Guides, sound level, loop, snapshot");
    }
}

fn view(ed: &mut Editor, ui: &mut Ui, room: Room) {
    if !room.looks {
        ui.menu_button(format!("Shape of the video   {}", shape(&ed.p)), |ui| shapes(ed, ui));
        ui.menu_button(format!("Preview quality   {}p", ed.settings.preview_height), |ui| qualities(ed, ui));
        ui.separator();
    }
    let o = &mut ed.overlay;
    ui.checkbox(&mut o.thirds, "Grid of thirds");
    ui.checkbox(&mut o.safe, "Safe areas").on_hover_text("Keep action inside the outer frame and titles inside the inner one");
    ui.checkbox(&mut o.tall, "9:16 guide").on_hover_text("What a phone would show of this video");
    ui.menu_button("Vertical safe zones", |ui| o.vertical.menu(ui))
        .response
        .on_hover_text("Keep important details inside the yellow line, away from app controls and text");
    ui.separator();
    ui.checkbox(&mut o.meter, "Sound level");
    let mut review = ed.review.is_some();
    if ui
        .checkbox(&mut review, format!("Loop around cut   {}", keys::bound(&ed.settings.keys, Action::ReviewCut)))
        .on_hover_text("Two seconds either side of the nearest selected edge. Follows trims and keeps your marked range")
        .changed()
    {
        ed.act(Action::ReviewCut);
    }
    let mut looping = ed.looping;
    if ui.checkbox(&mut looping, format!("Loop   {}", keys::bound(&ed.settings.keys, Action::Loop))).changed() {
        ed.act(Action::Loop);
    }
    ui.separator();
    let on = ed.p.duration() > 0;
    if ui
        .add_enabled(on, egui::Button::new("Save this frame as a picture"))
        .on_hover_text("PNG in full size, next to the project")
        .clicked()
    {
        snapshot(ed);
        ui.close();
    }
}

fn shapes(ed: &mut Editor, ui: &mut Ui) {
    for (a, b) in SHAPES {
        let (w, h) = reshape(ed.p.w, ed.p.h, a, b);
        if ui.selectable_label((w, h) == (ed.p.w, ed.p.h), format!("{a}:{b}   {w} x {h}")).clicked() {
            if (w, h) != (ed.p.w, ed.p.h) {
                let p = ed.edit();
                (p.w, p.h) = (w, h);
            }
            ui.close();
        }
    }
}

fn qualities(ed: &mut Editor, ui: &mut Ui) {
    ui.label(small("Preview only, the export stays sharp"));
    for (q, name) in [(1080, "1080p, sharpest"), (720, "720p"), (540, "540p"), (360, "360p, smoothest")] {
        if ui.selectable_label(ed.settings.preview_height == q, name).clicked() {
            ed.settings.preview_height = q;
            if let Err(e) = ed.settings.save() {
                ed.complain(e);
            }
            ui.close();
        }
    }
    ui.separator();
    ui.label(small("Proxies, small copies for quick scrubbing"));
    for (when, name, tip) in [
        (UseProxies::Auto, "Automatic", "Playback uses them where the video itself is too slow"),
        (UseProxies::Always, "Always play them", "Softer picture, for slow computers and big files"),
        (UseProxies::Never, "Off", "Makes none and saves the space, scrubbing gets slower"),
    ] {
        if ui.selectable_label(ed.settings.proxies == when, name).on_hover_text(tip).clicked() {
            ed.settings.proxies = when;
            if let Err(e) = ed.settings.save() {
                ed.complain(e);
            }
            ui.close();
        }
    }
}

/// The picture at the playhead as a file next to the project, or with the user's pictures before the first save.
fn snapshot(ed: &mut Editor) {
    let frame = ed.head().min(ed.p.duration() - 1);
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
    let pictures = Some(home.join("Pictures")).filter(|p| p.is_dir()).unwrap_or(home);
    let dir = ed.path.as_ref().and_then(|p| p.parent()).map_or(pictures, |p| p.to_path_buf());
    let name = ed.path.as_ref().and_then(|p| p.file_stem()).map_or("snapshot".into(), |n| n.to_string_lossy().into_owned());
    let name = format!("{name} {}", display_time(ed, frame).replace([':', ';'], "-"));
    let free = (1..).map(|n| if n == 1 { format!("{name}.png") } else { format!("{name} ({n}).png") }).map(|n| dir.join(n));
    let path = free.into_iter().find(|p| !p.exists()).unwrap();
    let (p, gpu) = (ed.p.clone(), ed.renderer.gpu.clone());
    ed.spawn(move || {
        let set = export::Settings {
            replace: false,
            path,
            format: export::Format::Png,
            w: p.w,
            h: p.h,
            fps: p.fps,
            encoder: String::new(),
            quality: 100,
            bitrate: None,
            sound_bitrate: 256,
            chapters: false,
            captions: vec![],
            stereo: false,
            range: Some((frame, frame + 1)),
        };
        let prog = export::Progress::default();
        export::run(&p, &set, gpu, &Default::default(), &prog);
        let end = prog.end.lock().unwrap().take();
        Msg::Said(end.unwrap_or(Err("the picture was not saved".into())).map(|p| format!("saved {}", p.display())))
    });
}

const SHAPES: [(u32, u32); 5] = [(16, 9), (9, 16), (1, 1), (4, 5), (21, 9)];

/// another shape with the same short side
fn reshape(w: u32, h: u32, a: u32, b: u32) -> (u32, u32) {
    // 7680 is as big as import goes, and even numbers are what encoders take
    let short = w.min(h).min(7680 * a.min(b) / a.max(b));
    let even = |x: u32| (x / 2 * 2).max(16);
    (even(short * a / a.min(b)), even(short * b / a.min(b)))
}

fn shape(p: &Project) -> String {
    let (w, h) = (p.w as f32, p.h as f32);
    let known = SHAPES.iter().find(|(a, b)| ((w * *b as f32) / (h * *a as f32) - 1.0).abs() < 0.01);
    known.map_or(format!("{} x {}", p.w, p.h), |(a, b)| format!("{a}:{b}"))
}

fn time(ed: &mut Editor, ui: &mut Ui, total: bool) {
    let id = egui::Id::unique("timecode");
    let now = display_time(ed, ed.head());
    // what is being typed, the time goes on under it
    let typing = ui.memory(|m| m.has_focus(id));
    let back = if typing { theme::BACK } else { theme::PANEL };
    let mut text = if typing { ui.data(|d| d.get_temp(id)).unwrap_or(now) } else { now };
    let field = egui::TextEdit::singleline(&mut text).id(id).desired_width(84.0).background_color(back);
    let mut out = field.show(ui);
    if out.response.gained_focus() {
        let all = egui::text::CCursorRange::select_all(&out.galley);
        out.state.cursor.set_char_range(Some(all));
        out.state.store(ui.ctx(), id);
    }
    let tip = if Timecode::new(ed.p.fps, ed.settings.drop_frame).can_drop() {
        "Type a time and press Enter. Use 01:00:00;00 for drop-frame or 01:00:00:00 for non-drop. Digits alone follow Settings."
    } else {
        "Type a time and press Enter to go there. 1512 is 15 seconds and 12 frames."
    };
    let r = out.response.response.on_hover_text(tip);
    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        match read_time(ed.p.fps, &text, ed.settings.drop_frame) {
            Some(f) => ed.seek(f.min(ed.p.duration())),
            None => ed.complain(format!("{text} is not a time")),
        }
    }
    ui.data_mut(|d| d.insert_temp(id, text));
    if total {
        ui.label(RichText::new(format!("/ {}", display_time(ed, ed.p.duration()))).weak()).on_hover_text("Length of the project");
    }
    if ed.rate != 0.0 && ed.rate != 1.0 {
        ui.label(RichText::new(format!("{}x", ed.rate)).font(theme::strong(theme::BODY.size)));
    }
}

pub fn display_time(ed: &Editor, frame: i64) -> String {
    Timecode::new(ed.p.fps, ed.settings.drop_frame).format(frame)
}

fn read_time(fps: Fps, text: &str, drop: bool) -> Option<i64> {
    Timecode::new(fps, drop).parse(text)
}

/// Non-drop labels for callers without a display preference.
pub fn timecode(fps: Fps, frame: i64) -> String {
    Timecode::new(fps, false).format(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(fps: Fps, text: &str) -> Option<i64> {
        read_time(fps, text, false)
    }

    fn drop_time(fps: Fps, frame: i64) -> String {
        Timecode::new(fps, true).format(frame)
    }

    #[test]
    fn entry_accepts_explicit_modes_in_either_display_setting() {
        let fps = Fps { num: 30_000, den: 1001 };
        for drop in [false, true] {
            assert_eq!(read_time(fps, "01:00:00;00", drop), Some(107_892));
            assert_eq!(read_time(fps, "01:00:00:00", drop), Some(108_000));
            assert_eq!(read_time(fps, "01000000", drop), Some(if drop { 107_892 } else { 108_000 }));
            assert_eq!(read_time(fps, "00:01:00;00", drop), None);
            assert_eq!(read_time(fps, "00:00:00:30", drop), None);
        }
    }

    #[test]
    fn timecodes_there_and_back() {
        let fps = Fps { num: 30000, den: 1001 };
        assert_eq!(timecode(fps, 30 * 3661 + 7), "01:01:01:07");
        for f in [0, 29, 30, 1799, 107_892, 5_000_000] {
            assert_eq!(parse(fps, &timecode(fps, f)), Some(f));
        }
        for (text, want) in
            [("1512", Some(15 * 30 + 12)), ("7", Some(7)), ("2:05", Some(65)), (" 1:00:00 ", Some(1800)), ("1;00;00;00", Some(108_000))]
        {
            assert_eq!(parse(fps, text), want, "{text}");
        }
        for bad in ["", "a", "1:2:3:4:5", "-5", "1::2", "99999999999999"] {
            assert_eq!(parse(fps, bad), None, "{bad}");
        }
        assert_eq!(parse(Fps { num: 240, den: 1 }, "1200"), Some(240 + 200));
    }

    #[test]
    fn drop_frame_round_trip_includes_minute_and_hour_boundaries() {
        for (rate, scale) in [(30000, 1), (60000, 2)] {
            let fps = Fps { num: rate, den: 1001 };
            assert_eq!(drop_time(fps, 1800 * scale), format!("00:01:00;{:02}", 2 * scale));
            assert_eq!(drop_time(fps, 17982 * scale), "00:10:00;00");
            assert_eq!(drop_time(fps, 107892 * scale), "01:00:00;00");
            assert_eq!(read_time(fps, "00:01:00;00", true), None);
            assert_eq!(read_time(fps, "00:01:00;01", true), None);
            for f in (0..215784 * scale).step_by(67).chain([0, 1799 * scale, 1800 * scale, 17982 * scale]) {
                assert_eq!(read_time(fps, &drop_time(fps, f), true), Some(f));
            }
        }
        let fps = Fps { num: 24, den: 1 };
        assert_eq!(drop_time(fps, 1440), "00:01:00:00");
        assert_eq!(read_time(fps, "00:01:00:00", true), Some(1440));
    }

    #[test]
    fn shapes_keep_the_short_side() {
        assert_eq!(reshape(1920, 1080, 9, 16), (1080, 1920));
        assert_eq!(reshape(1080, 1920, 16, 9), (1920, 1080));
        assert_eq!(reshape(1920, 1080, 4, 5), (1080, 1350));
        assert_eq!(reshape(1920, 1080, 21, 9), (2520, 1080));
        assert_eq!(reshape(3840, 2160, 1, 1), (2160, 2160));
        for (a, b) in SHAPES {
            let (w, h) = reshape(7680, 4320, a, b);
            assert!(w <= 7680 && h <= 7680);
            assert_eq!(shape(&Project { w, h, ..Default::default() }), format!("{a}:{b}"));
        }
    }
}
