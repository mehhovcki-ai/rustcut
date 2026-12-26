//! Things that are followed through a video: the list, how sure each is, and what goes along with them.
use super::Sel;
use super::row::{self, GAP, Num, Row, line, take};
use crate::model::*;
use crate::ui::preview::trace::{now, tone};
use crate::ui::tracing::{Then, range};
use crate::ui::widgets::{choice, dropdown, elide, empty, icon_at, icons, toggle};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Button, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

/// name of the tab
pub const TAB: &str = "Tracking";

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(c) = sel.clips().next().cloned() else { return };
    let traces = ed.p.media_of(&c).map_or(vec![], |m| m.traces.clone());
    let used = ed.p.trace_users(&traces);
    ui.add_space(8.0);
    let places = two(ui, t!("Follow a thing"), t!("Follow a surface"), 0.0);
    let hot = |flat: bool| ed.tracing.pick.as_ref().is_some_and(|p| p.clip == c.id && p.flat == flat);
    let (thing, surface) = (hot(false), hot(true));
    for (flat, on, name, hint) in [
        (
            false,
            thing,
            t!("Follow a thing"),
            t!("A face, a car, a hand: mark it in the player, and texts, blur and pictures can go with it"),
        ),
        (true, surface, t!("Follow a surface"), t!("A screen, a sign or a wall with its four corners, to put a picture on it")),
    ] {
        if ui.put(places[flat as usize], Button::new(name).selected(on).truncate()).on_hover_text(hint).clicked() {
            if on { ed.tracing.pick = None } else { ed.pick_thing(c.id, flat, Then::Nothing) }
        }
    }
    if traces.is_empty() {
        let area = line(ui, 130.0);
        empty(ui, area, icons::CROSSHAIR_SIMPLE, "Nothing is followed yet", "Texts, blur and pictures can go with it");
    }
    for t in &traces {
        head(ed, ui, &c, t, &used);
    }
}

/// Places for two buttons: side by side, or below each other where one of them would end in dots. `more`: for an icon in front.
fn two(ui: &mut Ui, a: &str, b: &str, more: f32) -> [Rect; 2] {
    let mut rest = line(ui, theme::BAR);
    let w = (rest.width().min(330.0) - GAP) / 2.0;
    let room = w - more - 2.0 * ui.spacing().button_padding.x;
    let long = |s: &str| ui.painter().layout_no_wrap(s.into(), theme::BODY, theme::TEXT).size().x > room;
    if !b.is_empty() && (long(a) || long(b)) { [rest, line(ui, theme::BAR)] } else { [take(&mut rest, w), take(&mut rest, w)] }
}

/// one of the list, with everything about it when it is the one that is worked on
fn head(ed: &mut Editor, ui: &mut Ui, c: &Clip, t: &Trace, used: &[(Id, usize)]) {
    let open = ed.tracing.open == Some((c.id, t.id));
    let id = egui::Id::unique(("trace", c.id, t.id));
    ui.add_space(2.0);
    let all = line(ui, theme::BAR);
    let r = ui.interact(all, id, Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, crate::lang::given(&t.name)));
    ui.painter().rect_filled(all, theme::ROUND, if r.hovered() || r.has_focus() { theme::HOVER } else { theme::RAISED });
    let bin = all.with_min_x(all.right() - 26.0).shrink2(vec2(0.0, 2.0));
    if icon_at(ui, bin, id.with("remove"), icons::X, None, "Remove")
        .on_hover_text(t!("Remove. What goes with it stays where it is now"))
        .clicked()
    {
        ed.forget_thing(t.id);
        return;
    }
    let caret = if open { icons::CARET_DOWN } else { icons::CARET_RIGHT };
    icons::paint(ui.painter(), all.left_center() + vec2(11.0, 0.0), caret, 12.0, theme::DIM, false);
    let looking = ed.tracing.progress(t.id);
    let count = used.iter().find(|u| u.0 == t.id).map_or(0, |u| u.1);
    let about = match (looking, count) {
        (Some(x), _) => format!("{:.0} %", x * 100.0),
        (_, 0) => String::new(),
        (_, n) => tf!("{n} on it"),
    };
    let right = pos2(bin.left() - 6.0, all.center().y);
    let wide = ui.painter().text(right, egui::Align2::RIGHT_CENTER, about, theme::SMALL, theme::DIM).width();
    elide(
        ui.painter(),
        all.left_center() + vec2(22.0, 0.0),
        right.x - wide - all.left() - 28.0,
        &crate::lang::given(&t.name),
        theme::BODY,
        theme::TEXT,
    );
    if r.clicked() {
        ed.tracing.pick = None;
        ed.masking.close();
        ed.tracing.open = (!open).then_some((c.id, t.id));
        if !open && !(c.start..c.end()).contains(&ed.head()) {
            ed.seek(c.start);
        }
    }
    if open {
        ui.push_id(id, |ui| body(ed, ui, c, t));
        ui.add_space(6.0);
    }
}

/// how sure it is at each frame of the clip, None where nobody looked
fn sureness(ed: &Editor, c: &Clip, t: &Trace, k: i64) -> Option<f32> {
    let n = ed.p.picture_at(c, k)?;
    match ed.tracing.watch(t.id).and_then(|w| w.spot(n)) {
        Some(s) => Some(s.sure),
        None => t.trail.get(n).map(|s| s.sure),
    }
}

fn body(ed: &mut Editor, ui: &mut Ui, c: &Clip, t: &Trace) {
    let mut row = Row::new(ui, "Name");
    let area = row.wide();
    let mut name = t.name.clone();
    if crate::ui::widgets::name_field(&mut name, |n| row.ui.put(area, egui::TextEdit::singleline(n).char_limit(120))).changed()
        && let Some(t) = ed.edit().trace_mut(t.id)
    {
        t.name = name;
    }
    bar(ed, ui, c, t);
    if ed.tracing.progress(t.id).is_some() {
        let mut rest = line(ui, theme::ROW);
        let button = take(&mut rest, 60.0);
        if ui.put(button, Button::new(t!("Stop"))).on_hover_text(t!("What was found until now stays")).clicked() {
            ed.tracing.stop(t.id);
        }
        elide(
            ui.painter(),
            rest.left_center() + vec2(4.0, 0.0),
            rest.width(),
            t!("Looking for it in every picture"),
            theme::BODY,
            theme::DIM,
        );
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    } else {
        let here = now(ed, c, t.id, ed.head()).map_or(0.0, |x| x.1);
        let part = c.part(ed.p.fps);
        let fps = t.trail.fps.f64();
        let misses = part.1 * fps > t.trail.end() as f64 + 1.5 || part.0 * fps < t.trail.first as f64 - 1.5;
        let words = match () {
            _ if here < DOUBTFUL => t!("Not sure here. Put the box right in the player, and it goes on from there"),
            _ if misses => t!("It was not followed through all of the clip"),
            _ => t!("Pull the box in the player where it is wrong, and it goes on from there"),
        };
        ui.add(egui::Label::new(egui::RichText::new(words).weak()).wrap());
        if misses && range(&ed.p, c).is_some() {
            let button = take(&mut line(ui, theme::ROW), 90.0);
            if ui.put(button, Button::new(t!("Go on"))).on_hover_text(t!("Look for it in the rest of the clip")).clicked() {
                ed.go_on_with(c.id, t.id);
            }
        }
    }
    let n = Num { min: 0.0, max: 100.0, slide: (0.0, 100.0), log: false, step: 0.5, decimals: 0, unit: "%" };
    if let Some(v) =
        row::plain(ui, crate::lang::text_in("tracking", "Smooth"), (t.smooth as f64 * 100.0, false), &n, if t.flat { 0.0 } else { 20.0 })
        && let Some(t) = ed.edit().trace_mut(t.id)
    {
        t.smooth = (v / 100.0) as f32;
    }
    if !t.flat {
        let [blur, name] = two(ui, t!("Blur it"), t!("Add a name"), 0.0);
        if ui.put(blur, Button::new(t!("Blur it")).truncate()).on_hover_text(t!("A face or a number plate, on this clip")).clicked() {
            ed.hide_thing(c.id, t.id);
            ed.say("Hidden with the effect \"Hide an area\", it is under Effects");
        }
        if ui.put(name, Button::new(t!("Add a name")).truncate()).on_hover_text(t!("A text above it that goes along")).clicked() {
            ed.name_thing(c.id, t.id);
        }
    }
    attach(ed, ui, c, t);
    if !t.flat {
        film(ed, ui, c, t);
    }
}

/// the clip itself moves so that the thing stays in view
fn film(ed: &mut Editor, ui: &mut Ui, c: &Clip, t: &Trace) {
    let on = c.aim.is_some_and(|a| a.to == t.id);
    let wide = ed.p.w > ed.p.h;
    let [keep, upright] = two(ui, t!("Keep in view"), if wide { t!("Make it upright") } else { "" }, 20.0);
    let hint = t!("The clip moves calmly so that this stays in the picture. Where on the canvas is up to its position");
    if toggle(ui, keep, icons::CROSSHAIR_SIMPLE, "Keep in view", on).on_hover_text(hint).clicked() {
        ed.film_thing(c.id, (!on).then_some(t.id), false);
    }
    if wide {
        let hint = t!("Makes the whole video 9:16 for phones, and this stays in the picture");
        if ui.put(upright, Button::new(t!("Make it upright")).truncate()).on_hover_text(hint).clicked() {
            ed.film_thing(c.id, Some(t.id), true);
        }
    }
    let Some(aim) = c.aim.filter(|_| on) else { return };
    let n = Num { min: 0.0, max: 100.0, slide: (0.0, 100.0), log: false, step: 0.5, decimals: 0, unit: "%" };
    if let Some(v) = row::plain(ui, "Calm", (aim.calm as f64 * 100.0, false), &n, 50.0)
        && let Some(a) = ed.edit().clip_mut(c.id).and_then(|c| c.aim.as_mut())
    {
        a.calm = (v / 100.0) as f32;
    }
}

/// what lies over the clip can go with the thing
fn attach(ed: &mut Editor, ui: &mut Ui, c: &Clip, t: &Trace) {
    let p = ed.p.clone();
    let shown = |o: &&Clip| o.start < c.end() && c.start < o.end() && !o.unseen() && o.kind != Kind::Adjust;
    let all: Vec<&Clip> = p.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.lock).flat_map(|t| &t.clips).filter(shown).collect();
    let all: Vec<&Clip> = all.into_iter().filter(|o| p.can_follow(o.id, c.family())).collect();
    let mut row = Row::new(ui, "Carries");
    let area = row.wide();
    let on = all.iter().filter(|o| o.follow.is_some_and(|f| f.trace == Some(t.id))).count();
    let words = match (all.len(), on) {
        (0, _) => t!("Nothing lies over it").into(),
        (_, 0) => t!("Choose a clip").to_string(),
        (_, 1) => t!("1 clip").into(),
        (_, n) => tf!("{n} clips"),
    };
    let mut hit = None;
    let mut list = row.ui.new_child(UiBuilder::new().max_rect(area).id_salt("along"));
    list.add_enabled_ui(!all.is_empty(), |ui| {
        dropdown("along", area.width() - 8.0, words).height(300.0).show_ui(ui, |ui| {
            for o in &all {
                let on = o.follow.is_some_and(|f| f.trace == Some(t.id));
                if ui.selectable_label(on, p.shown(o).lines().next().unwrap_or("").to_string()).clicked() {
                    hit = Some((o.id, on));
                }
            }
        });
    });
    if let Some((id, on)) = hit {
        let (head, mut p) = (ed.head(), (*ed.p).clone());
        let picture = p.clip(id).is_some_and(|c| c.media().is_some());
        self::put(ed, &mut p, id, (!on).then_some((c.family(), t.id)), head);
        // a picture for a screen covers it at once, a word on a wall stays as large as it is
        if t.flat && picture && !on {
            if let Some(c) = p.clip_mut(id) {
                c.follow.iter_mut().for_each(|f| f.fill = true);
                // a small picture in a corner would be small in a corner of the screen
                [Param::X, Param::Y, Param::Scale, Param::Width, Param::Height, Param::Rotation]
                    .iter()
                    .for_each(|v| _ = c.params.remove(v));
            }
        }
        *ed.edit() = p;
    }
}

pub(super) fn put(ed: &mut Editor, p: &mut Project, id: Id, to: Option<(Id, Id)>, head: i64) {
    ed.renderer.follow_thing(p, id, to.map(|t| t.0), to.map(|t| t.1), head);
}

/// The clip as a bar: where it was sure, where not, and a click goes there.
fn bar(ed: &mut Editor, ui: &mut Ui, c: &Clip, t: &Trace) {
    let mut all = line(ui, 22.0);
    all.max.x = all.right().min(all.left() + 360.0);
    let (back, next) = (all.with_max_x(all.left() + 22.0), all.with_min_x(all.right() - 22.0));
    let bar = Rect::from_x_y_ranges(back.right() + GAP..=next.left() - GAP, all.y_range().shrink(4.0));
    let at = ed.head() - c.start;
    let weak = |k: i64| sureness(ed, c, t, k).is_some_and(|s| s < DOUBTFUL);
    // where each part begins that is worth a look
    let find = |mut way: Box<dyn Iterator<Item = i64>>| way.find(|k| weak(*k) && (*k == 0 || !weak(*k - 1)));
    let (before, after) = (find(Box::new((0..at.clamp(0, c.len)).rev())), find(Box::new((at + 1).max(0)..c.len)));
    let mut go = None;
    for (rect, sign, to, hint) in [
        (back, icons::CARET_LEFT, before, t!("To the place before, where it was not sure")),
        (next, icons::CARET_RIGHT, after, t!("To the next place where it was not sure")),
    ] {
        let hit = ui.add_enabled_ui(to.is_some(), |ui| icon_at(ui, rect, ui.scope_id().with(hint), sign, None, hint)).inner;
        if hit.on_hover_text(hint).clicked() {
            go = to;
        }
    }
    let r = ui.interact(bar, ui.scope_id().with("sure"), Sense::click_and_drag());
    let paint = ui.painter().with_clip_rect(bar);
    paint.rect_filled(bar, theme::ROUND, theme::BACK);
    let frame = |x: f32| (((x - bar.left()) / bar.width()) as f64 * c.len as f64).floor().clamp(0.0, c.len as f64 - 1.0) as i64;
    // one colour after the other, no more than there are pixels
    let steps = bar.width() as i64;
    let mut run: Option<(f32, egui::Color32)> = None;
    for i in 0..=steps {
        let x = bar.left() + i as f32;
        let color = (i < steps).then(|| sureness(ed, c, t, frame(x))).flatten().map(tone);
        if run.map(|r| r.1) != color {
            if let Some((from, color)) = run {
                paint.rect_filled(Rect::from_x_y_ranges(from..=x, bar.y_range().shrink(3.0)), 0.0, color.gamma_multiply(0.8));
            }
            run = color.map(|c| (x, c));
        }
    }
    if (0..c.len).contains(&at) {
        let x = bar.left() + (at as f32 + 0.5) / c.len as f32 * bar.width();
        paint.vline(x, bar.y_range(), Stroke::new(2.0, theme::TEXT));
    }
    if let Some(p) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on() || r.clicked()) {
        go = Some(frame(p.x));
    }
    r.on_hover_text(t!("How sure it was: orange is good, yellow is worth a look, red was not seen"));
    if let Some(k) = go {
        ed.scrub(c.start + k);
    }
}

/// what goes with a thing in the picture of its own clip
#[derive(Clone, Copy, PartialEq)]
pub enum On {
    Mask(MaskAt),
    Effect(Id),
}

impl On {
    fn of(self, c: &mut Clip) -> Option<&mut Option<Stick>> {
        match self {
            On::Mask(at) => c.mask_mut(at).map(|m| &mut m.stick),
            On::Effect(id) => c.effects.iter_mut().find(|e| e.id == id).map(|e| &mut e.stick),
        }
    }
    /// what it covers at a frame, as corners in the picture
    fn covers(self, p: &Project, c: &Clip, t: f64) -> Option<Quad> {
        let size = p.picture_size(c);
        let part = |[x, y]: [f32; 2]| [x / size[0], y / size[1]];
        match self {
            On::Mask(at) => {
                let m = c.mask(at)?;
                let [l, t0, r, b] = m.bounds(t);
                Some([[l, t0], [r, t0], [r, b], [l, b]].map(|q| part(m.outside(q, size, t))))
            }
            On::Effect(id) => {
                let e = c.effect(id)?;
                let get = |key: &str, part: u8, or: f32| e.slot(key, part).map_or(or, |s| c.get(s, t));
                let point = e.slots().into_iter().find(|s| s.kind() == ValueKind::Point)?;
                let Slot::Effect(_, v, _) = point else { return None };
                let mid = [get(v.key, 0, 0.0) * size[0], get(v.key, 1, 0.0) * size[1]];
                let (w, h) = (get("width", 0, 0.2) / 2.0, get("height", 0, 0.2) / 2.0);
                Some([[-w, -h], [w, -h], [w, h], [-w, h]].map(|[x, y]| part([mid[0] + x, mid[1] + y])))
            }
        }
    }
}

/// the row that lets a mask or an effect go along
pub fn goes_with(ed: &mut Editor, ui: &mut Ui, sel: &Sel, c: &Clip, on: On) {
    if sel.ids.len() != 1 || !ed.p.traceable(c) {
        return;
    }
    let p = ed.p.clone();
    let mut mine = c.clone();
    let Some(now) = on.of(&mut mine).map(|s| *s) else { return };
    let traces = p.media_of(c).map_or(&[][..], |m| &m.traces);
    let name = |id: Id| traces.iter().find(|t| t.id == id).map_or("?".into(), |t| crate::lang::given(&t.name));
    let mut row = Row::new(ui, "Goes with");
    let area = row.wide();
    let mut pick: Option<Option<Id>> = None;
    let mut new = false;
    let mut list = row.ui.new_child(UiBuilder::new().max_rect(area).id_salt("goes with"));
    dropdown("things", area.width() - 8.0, now.map_or(t!("Nothing").into(), |s| name(s.to))).height(300.0).show_ui(&mut list, |ui| {
        if ui.selectable_label(now.is_none(), t!("Nothing")).clicked() {
            pick = Some(None);
        }
        let hint = t!("Follow what it covers right now through the video");
        new = ui.selectable_label(false, t!("What it covers now")).on_hover_text(hint).clicked();
        if !traces.is_empty() {
            ui.separator();
        }
        for t in traces {
            if ui.selectable_label(now.is_some_and(|s| s.to == t.id), crate::lang::given(&t.name)).clicked() {
                pick = Some(Some(t.id));
            }
        }
    });
    let at = row::inside(c, ed.head());
    if new {
        // where it is seen, and that is where it goes along already
        let there = on.covers(&p, &p.loose(c, at as f64), at as f64);
        if !(c.start..c.end()).contains(&ed.head()) {
            ed.seek(c.start + at);
        }
        if let Some(q) = there {
            let q = q.map(|p| p.map(|v| v.clamp(-0.5, 0.5)));
            pick = ed.mark_thing(c.id, q, false, Then::Nothing).map(Some);
        }
    }
    if let Some(to) = pick {
        let p = ed.p.clone();
        let Some(mut c) = p.clip(c.id).cloned() else { return };
        // it stays where it is seen
        let loose = p.loose(&c, at as f64).into_owned();
        c.masks = if matches!(on, On::Mask((0, _))) { swapped(&c.masks, &loose.masks, on) } else { c.masks };
        let (On::Effect(id) | On::Mask((id, _))) = on;
        for (e, l) in c.effects.iter_mut().zip(&loose.effects).filter(|e| e.0.id == id) {
            match on {
                On::Effect(_) if e.stick.is_some() => (e.stick, e.values) = (None, l.values.clone()),
                On::Mask(_) => e.masks = swapped(&e.masks, &l.masks, on),
                _ => {}
            }
        }
        let rest = to.and_then(|id| p.traced(&c, id, at as f64));
        if let Some(s) = on.of(&mut c) {
            *s = to.zip(rest).map(|(to, rest)| Stick { to, place: true, size: true, turn: p.trace(to).is_some_and(|t| t.1.flat), rest });
        }
        if let Some(old) = ed.edit().clip_mut(c.id) {
            *old = c;
        }
    } else if let Some(s) = now {
        let rect = line(ui, theme::ROW);
        let parts = [
            (t!("Position"), t!("Goes where it goes"), s.place),
            (t!("Size"), t!("Grows and shrinks with it"), s.size),
            (t!("Turn"), t!("Turns with it"), s.turn),
        ];
        if let Some(i) = choice(ui, rect, &parts) {
            sel.change(ed, |c| {
                if let Some(Some(s)) = on.of(c) {
                    let part = [&mut s.place, &mut s.size, &mut s.turn].into_iter().nth(i).unwrap();
                    *part = !*part;
                }
            });
        }
    }
}

/// the mask that is meant takes the place it has while it goes along
fn swapped(own: &[Mask], loose: &[Mask], on: On) -> Vec<Mask> {
    let mine = |m: &Mask| matches!(on, On::Mask((_, id)) if id == m.id) && m.stick.is_some();
    own.iter().zip(loose).map(|(m, l)| if mine(m) { l.clone() } else { m.clone() }).collect()
}
