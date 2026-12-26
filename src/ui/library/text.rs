use crate::model::*;
use crate::ui::widgets::{CARD_NAME, Card, grid, icons};
use crate::ui::{Action, Editor, theme};
use eframe::egui::{self, Color32, Painter, Rect, TextureHandle, Ui, pos2, vec2};
use std::collections::BTreeMap;

const WHITE: [u8; 4] = [255; 4];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const YELLOW: [u8; 4] = [255, 222, 60, 255];

/// name, look, and where it sits on the canvas. All in English, `written` has it for the video
pub fn styles() -> Vec<Style<&'static str>> {
    let s = |text: &str, size: f32, bold: bool| TextStyle { text: text.into(), size, bold, ..Default::default() };
    vec![
        ("Plain", s("Your text", 90.0, false), 0.0, 0.0),
        ("Title", TextStyle { shadow: 8.0, ..s("TITLE", 190.0, true) }, 0.0, 0.0),
        ("Subtitle", TextStyle { back: Some([0, 0, 0, 170]), ..s("What was said", 54.0, false) }, 0.0, 0.38),
        ("Caption", TextStyle { outline: 7.0, outline_color: BLACK, ..s("Say it loud", 84.0, true) }, 0.0, 0.3),
        ("Yellow caption", TextStyle { color: YELLOW, outline: 7.0, outline_color: BLACK, ..s("Say it loud", 84.0, true) }, 0.0, 0.3),
        ("Lower third", TextStyle { align: -1, back: Some([18, 19, 20, 225]), ..s("Name\nWhat they do", 50.0, true) }, -0.3, 0.32),
        ("Name tag", TextStyle { color: [18, 19, 20, 255], back: Some(WHITE), ..s("Name", 64.0, true) }, 0.0, 0.34),
        ("Quote", TextStyle { italic: true, shadow: 6.0, ..s("\u{201c}Something\nworth quoting\u{201d}", 84.0, false) }, 0.0, 0.0),
        ("Meme", TextStyle { outline: 12.0, outline_color: BLACK, ..s("TOP TEXT", 150.0, true) }, 0.0, -0.36),
        ("Alert", TextStyle { back: Some([208, 48, 44, 255]), ..s("WATCH THIS", 96.0, true) }, 0.0, 0.0),
        ("Comic", TextStyle { color: YELLOW, outline: 14.0, outline_color: [178, 34, 40, 255], ..s("BOOM!", 190.0, true) }, 0.0, 0.0),
        ("Soft shadow", TextStyle { shadow: 26.0, ..s("Good morning", 110.0, true) }, 0.0, 0.0),
    ]
}

fn written(look: &TextStyle) -> TextStyle {
    TextStyle { text: crate::lang::sample(&look.text), ..look.clone() }
}

/// What the styles look like. One is drawn per frame, so opening them does not stop the window.
pub fn pictures(ed: &mut Editor, ui: &Ui) -> BTreeMap<usize, TextureHandle> {
    let id = egui::Id::unique(("text styles", crate::lang::now().code));
    let mut all: BTreeMap<usize, TextureHandle> = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let styles = styles();
    if let Some(i) = (0..styles.len()).find(|i| !all.contains_key(i)) {
        all.insert(i, draw(ed, ui, &written(&styles[i].1)));
        ui.data_mut(|d| d.insert_temp(id, all.clone()));
        ui.ctx().request_repaint();
    }
    all
}

fn draw(ed: &mut Editor, ui: &Ui, look: &TextStyle) -> TextureHandle {
    let f = ed.renderer.text_picture(look, 960, 540);
    let image = egui::ColorImage::from_rgba_unmultiplied([f.w as usize, f.h as usize], &f.data);
    ui.ctx().load_texture("text", image, Default::default())
}

/// words as a picture, drawn again only when they change. `slot` keeps one picture.
pub fn text_texture(ed: &mut Editor, ui: &Ui, slot: egui::Id, look: &TextStyle) -> TextureHandle {
    let old: Option<(TextStyle, TextureHandle)> = ui.data(|d| d.get_temp(slot));
    if let Some((_, tex)) = old.filter(|o| o.0 == *look) {
        return tex;
    }
    let tex = draw(ed, ui, look);
    ui.data_mut(|d| d.insert_temp(slot, (look.clone(), tex.clone())));
    tex
}

/// ready text styles
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    if super::sound::job(ui, icons::SUBTITLES, "Captions", "From an SRT, VTT or ASS file, or written here") {
        ed.act(Action::ShowCaptions);
    }
    ui.add_space(4.0);
    let parts = [
        (t!("Flat"), icons::TEXT_T, t!("Titles, captions and names on the video")),
        ("3D", icons::CUBE, t!("Titles of gold, glass or neon, and one in a room")),
    ];
    if super::choose(ui, "texts", &parts).0 == 1 {
        return super::space::titles(ed, ui);
    }
    let (styles, pictures) = (styles(), pictures(ed, ui));
    let mut add = None;
    grid(ui, styles.len(), 104.0, |w| (w * 9.0 / 16.0).round() + CARD_NAME, &mut |ui, i, rect| {
        let (name, look, x, y) = &styles[i];
        let card = Card::new(ui, rect, crate::lang::text_in("text style", name));
        let draw = |paint: &Painter, r: Rect| {
            let Some(t) = pictures.get(&i) else { return };
            let size = t.resolution_vec2();
            // small texts stay smaller than titles, wide ones have to fit
            let k = (r.width() / 430.0).min((r.width() - 12.0) / size.x).min((r.height() - 8.0) / size.y);
            paint.image(t.id(), Rect::from_center_size(r.center(), size * k), whole(), Color32::WHITE);
        };
        // dark outlines and shadows would not show on black
        ui.painter().rect_filled(card.pic, theme::ROUND, theme::LINE);
        if card.over {
            behind(ed, ui.painter(), card.pic);
        }
        draw(ui.painter(), card.pic);
        if card.plus(ui, ed.settings.one_click, "Add at the playhead") {
            add = Some(&styles[i]);
        }
        // the timeline gives it an id and a place
        let clip = clip(look, *x, *y, ed.p.fps);
        card.drag(ui, (TrackKind::Video, clip), crate::lang::text_in("text style", name), |paint, r| {
            paint.rect_filled(r, theme::ROUND, theme::LINE);
            draw(paint, r)
        });
    });
    if let Some(style) = add {
        put(ed, style);
    }
}

/// its name is in English, others look for it
pub type Style<S = &'static str> = (S, TextStyle, f32, f32);

/// a new text at the playhead
pub fn put(ed: &mut Editor, (_, look, x, y): &Style) {
    let mut c = clip(look, *x, *y, ed.p.fps);
    c.start = ed.head();
    let p = ed.edit();
    c.id = p.id();
    // ready to type over it, or the letters would be shortcuts
    (ed.sel, ed.focus_text) = ([c.id].into(), true);
    ed.edit().place_above(c);
}

fn whole() -> Rect {
    Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0))
}

/// the video at the playhead, to see how a style looks on it
fn behind(ed: &Editor, paint: &Painter, rect: Rect) {
    let head = ed.head();
    let clips = ed.p.tracks.iter().filter(|t| t.kind == TrackKind::Video).filter_map(|t| Some(&t.clips[t.at(head)?]));
    for c in clips {
        let Some(m) = ed.p.media_of(c) else { continue };
        let Some(s) = ed.strip_of(m) else { continue };
        let h = (rect.width() / s.aspect).max(rect.height());
        let secs = c.source_at((head - c.start) as f64, ed.p.fps);
        let paint = paint.with_clip_rect(rect.intersect(paint.clip_rect()));
        paint.image(s.tex.id(), Rect::from_center_size(rect.center(), vec2(h * s.aspect, h)), s.uv(secs), Color32::GRAY);
        return;
    }
}

fn clip(look: &TextStyle, x: f32, y: f32, fps: Fps) -> Clip {
    let mut c = Clip::new(0, Kind::Text(written(look)), 0, (fps.f64() * 3.0).round() as i64);
    for (p, v) in [(Param::X, x), (Param::Y, y)] {
        if v != 0.0 {
            c.anim(p).v = v;
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_never_lands_on_the_main_track() {
        let mut p = Project::default();
        for id in 1..=3 {
            let mut c = clip(&TextStyle::default(), 0.0, 0.3, p.fps);
            (c.id, c.start) = (id, if id == 3 { 500 } else { 0 });
            p.place_above(c);
        }
        let rows: Vec<usize> = p.of_kind(TrackKind::Video).iter().map(|&t| p.tracks[t].clips.len()).collect();
        assert_eq!(rows, [0, 2, 1]);
        assert_eq!(p.clip(1).unwrap().get(Param::Y, 0.0), 0.3);
    }
}
