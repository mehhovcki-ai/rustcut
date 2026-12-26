//! A template adds a normal text clip. Moving, scaling or animating the plate carries the words with it.
use crate::model::*;
use crate::ui::Editor;
use eframe::egui::{Ui, Vec2, vec2};

struct Title {
    name: &'static str,
    text: TextStyle,
    /// Centre relative to the canvas middle, and the space available inside the plate, in canvas fractions.
    centre: Vec2,
    size: Vec2,
}

fn template(plate: &Clip) -> Option<Title> {
    let m = plate.material()?;
    let dark = [24, 34, 61, 255];
    Some(match m.material_name() {
        "Lower third" => Title {
            name: "Add name and role",
            text: TextStyle { text: "Your name\nYour role".into(), align: -1, size: 46.0, ..Default::default() },
            centre: vec2(-0.16, 0.34),
            size: vec2(0.52, 0.11),
        },
        "Chat bubble" => Title {
            name: "Add message",
            text: TextStyle { text: "Hello!".into(), size: 96.0, color: dark, ..Default::default() },
            centre: vec2(0.0, -0.015),
            size: vec2(0.42, 0.20),
        },
        _ => return None,
    })
}

pub(super) fn show(ed: &mut Editor, ui: &mut Ui, plate: &Clip) {
    let Some(title) = template(plate) else { return };
    if ui.button(title.name).on_hover_text("Add editable text that follows this layer").clicked() {
        add(ed, plate, title);
    }
}

fn add(ed: &mut Editor, plate: &Clip, title: Title) {
    let id = ed.edit().id();
    let mut text = Clip::new(id, Kind::Text(title.text), plate.start, plate.len);
    let canvas = vec2(ed.p.w as f32, ed.p.h as f32);
    let natural = Vec2::from(ed.renderer.natural(&ed.p, &text));
    let scale = (title.size * canvas / natural).min_elem().clamp(0.01, 1.0);
    text.anim(Param::X).v = title.centre.x;
    text.anim(Param::Y).v = title.centre.y;
    text.anim(Param::Scale).v = scale;
    // Both layers start in the untransformed canvas. Respect even a plate already moved away from its original place.
    let t = (ed.head() - plate.start).clamp(0, plate.len - 1) as f64;
    let [x, y] = [Param::AnchorX, Param::AnchorY].map(|p| 0.5 + 0.5 * plate.get(p, t));
    text.follow = Some(Follow { to: plate.family(), place: true, size: true, turn: true, rest: [x, y, 1.0, 0.0] });
    ed.edit().place_on_top(text);
    ed.sel = [id].into();
    ed.open_tab = Some("Text");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Gpu, Renderer, placed};

    #[test]
    fn titles_fit_inside_both_plates_and_follow_their_motion() {
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        for (w, h) in [(640, 360), (360, 640)] {
            let canvas = vec2(w as f32, h as f32);
            for name in ["Lower third", "Chat bubble"] {
                let mut p = Project { w, h, next_id: 2, ..Default::default() };
                let mut base = MATERIAL_PRESETS.iter().find(|m| m.name == name).unwrap().clip(p.fps, 0);
                base.id = 1;
                base.anim(Param::X).keys = [(0, 0.0), (30, 0.1)].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into();
                let title = template(&base).unwrap();
                p.place_on_top(base.clone());
                ed.replace_project(p.clone(), None);
                let (centre, size) = (title.centre, title.size);
                add(&mut ed, &base, title);
                ed.settle();
                let text = ed.p.clip(2).unwrap();
                assert!(matches!(text.kind, Kind::Text(_)));
                assert_eq!((text.start, text.len), (base.start, base.len));
                assert_eq!(text.follow.unwrap().to, 1);
                let natural = ed.renderer.natural(&ed.p, text);
                let leads = ed.renderer.leads(&ed.p, text);
                for (frame, x) in [(0, 0.0), (30, 0.1)] {
                    let u = placed(&ed.p, text, frame, natural, &leads);
                    let at = Vec2::from(u.at(0.5, 0.5)) / canvas;
                    assert!((at - centre - vec2(0.5 + x, 0.5)).length() < 1e-4);
                    for point in u.corners() {
                        assert!(((Vec2::from(point) / canvas - at).abs() - size * 0.5).max_elem() < 1e-4);
                    }
                }
                ed.undo();
                assert_eq!(*ed.p, p);
            }
        }
    }
}
