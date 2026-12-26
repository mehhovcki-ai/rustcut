use crate::model::*;
use crate::render::{Uniform, bake, place};
use crate::ui::widgets::{self, icons};
use crate::ui::{Editor, saved, theme};
use eframe::egui::{self, Align2, Color32, Mesh, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};
use std::collections::BTreeSet;

/// what the section remembers between frames
#[derive(Clone, Copy, Default)]
struct View {
    tab: When,
    /// which of several animations the settings are for
    nth: usize,
    /// the animations saved by the user are open instead of `tab`
    saved: bool,
    /// who goes first when several clips are animated one after the other
    order: Order,
    /// changes to in or out go to both
    both: bool,
    /// playing an animation once: where to stop, where to leave the playhead
    once: Option<(i64, i64)>,
}

/// Ready-made animations of the clip `id`, and of every other selected clip with a picture.
pub fn show(ed: &mut Editor, ui: &mut egui::Ui, id: Id) {
    let key = egui::Id::unique("animation section");
    let mut view: View = ui.data(|d| d.get_temp(key)).unwrap_or_default();
    if let Some((stop, rest)) = view.once {
        if ed.head() >= stop {
            ed.play(0.0);
            ed.seek(rest);
            view.once = None;
        } else if ed.rate != 1.0 {
            view.once = None; // stopped by hand
        }
    }

    let p = ed.p.clone();
    let seen = |id: &Id| {
        let Some((t, i)) = p.find(*id) else { return false };
        let c = &p.tracks[t].clips[i];
        let picture = c.kind.drawn() || p.media_of(c).is_some_and(|m| m.video);
        p.tracks[t].kind == TrackKind::Video && !p.tracks[t].lock && picture
    };
    let ids: BTreeSet<Id> = ed.sel.iter().copied().chain([id]).filter(seen).collect();
    let Some(first) = ids.get(&id).and_then(|id| p.clip(*id)) else {
        ui.weak(t!("Unlock the track, or select a clip with a picture, to animate it."));
        return;
    };

    // a dot marks the tabs that hold something
    let used = |tab, name| match first.moves(tab).len() {
        0 => String::from(name),
        1 => format!("{name}  •"),
        n => format!("{name}  {n}"),
    };
    let all = [
        (When::In, crate::lang::text_in("animation", "In")),
        (When::Out, crate::lang::text_in("animation", "Out")),
        (When::Loop, crate::lang::text_in("animation", "Loop")),
    ]
    .map(|(tab, name)| (tab, used(tab, name)));
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::hover());
    let mut tabs = all.each_ref().map(|(tab, name)| (name.as_str(), "", view.tab == *tab && !view.saved)).to_vec();
    tabs.push((crate::lang::text_in("animation", "Saved"), t!("Your own animations, to use them on other clips"), view.saved));
    if let Some(i) = widgets::choice(ui, rect, &tabs) {
        view.saved = i == all.len();
        (view.tab, view.nth) = (all.get(i).map_or(view.tab, |t| t.0), 0);
    }
    if view.saved {
        yours(ed, ui, &ids, first);
        ui.data_mut(|d| d.insert_temp(key, view));
        return;
    }
    let tab = view.tab;
    let edges = tab != When::Loop;
    let list = first.moves(tab);
    view.nth = view.nth.min(list.len().saturating_sub(1));
    let nth = view.nth;
    let now = list.get(nth).cloned();
    let both = view.both && edges && first.anim_in == first.anim_out;
    let change = |ed: &mut Editor, both: bool, f: &dyn Fn(&mut Clip)| {
        let p = ed.edit();
        for id in &ids {
            let Some(c) = p.clip_mut(*id) else { continue };
            f(c);
            if both {
                let all = c.moves(tab).clone();
                (c.anim_in, c.anim_out) = (all.clone(), all);
            }
        }
    };

    let text = ids.iter().all(|id| p.clip(*id).is_some_and(|c| matches!(c.kind, Kind::Text(_))));
    let kinds: &[MotionKind] = if edges { &MotionKind::IN } else { &MotionKind::LOOP };
    let (letters, whole): (Vec<_>, Vec<_>) = kinds.iter().copied().partition(|k| k.info().letters);
    let tiles = std::iter::once(None).chain(letters.into_iter().filter(|_| text).chain(whole).map(Some));
    let mut picked = None;
    let mut added = None;
    ui.add_space(2.0);
    // the grid scrolls on its own, so the length below it stays in sight
    let tall = (ui.clip_rect().height() * 0.5).clamp(80.0, 330.0);
    egui::ScrollArea::vertical().id_salt(("animation grid", tab as u8)).max_height(tall).show(ui, |ui| {
        let columns = ((ui.available_width() / (76.0 * (0.6 + 0.4 * crate::lang::now().room))) as usize)
            .clamp(if crate::lang::now().room > 1.2 { 2 } else { 3 }, 12);
        let gap = 6.0;
        // the scroll bar gets its own space
        let w = (ui.available_width() - 8.0 - gap * (columns - 1) as f32) / columns as f32;
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for row in tiles.collect::<Vec<_>>().chunks(columns) {
            ui.horizontal(|ui| {
                for kind in row {
                    let mine = list.iter().find(|m| Some(m.kind) == *kind);
                    let on = mine.is_some() || kind.is_none() && list.is_empty();
                    let (r, plus) = tile(ui, w, *kind, tab, on, mine.cloned(), !list.is_empty() && !on, p.fps);
                    if plus {
                        added = *kind;
                    } else if r.clicked() {
                        picked = Some(*kind);
                    }
                }
            });
        }
    });

    let mut play = false;
    let mut keys = false;
    let mut gone = None;
    if let Some(kind) = added {
        change(ed, both, &|c| c.add_motion(tab, Motion::new(kind, p.fps)));
        (view.nth, play) = (list.len(), true);
    } else if let Some(kind) = picked {
        match (kind, list.iter().position(|m| Some(m.kind) == kind)) {
            (None, _) => change(ed, both, &|c| c.moves_mut(tab).clear()),
            (_, Some(i)) if i == nth => gone = Some(i),
            (_, Some(i)) => view.nth = i,
            // in place of the one whose settings are shown, the others stay
            (Some(kind), None) => {
                let mut new = Motion::new(kind, p.fps);
                // without known beats it would only run by itself, the music tells more
                if new.beat > 0 && p.beat_around(Hear::Mix, 1, p.duration() as f64).is_none() && super::listen::hears(&p, &ids) {
                    super::listen::start(ed, &mut new, &ids);
                }
                change(ed, both, &|c| {
                    let new = c.fitted(new.clone());
                    match c.moves_mut(tab).get_mut(nth) {
                        Some(m) => *m = Motion { seed: m.seed, ..new },
                        None => c.add_motion(tab, new),
                    }
                });
                play = true;
            }
        }
    }
    if list.len() > 1 {
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 4.0);
            for (i, m) in list.iter().enumerate() {
                if ui.add(egui::Button::selectable(i == nth, crate::lang::text_in("animation", m.kind.info().name))).clicked() {
                    view.nth = i;
                }
                let name = tf!("Remove {}", crate::lang::text_in("animation", m.kind.info().name));
                let (id, rect) = ui.allocate_space(vec2(20.0, theme::ROW));
                if widgets::icon_at(ui, rect, id, icons::X, None, &name).on_hover_text(name).clicked() {
                    gone = Some(i);
                }
                ui.add_space(6.0);
            }
        });
    }
    if let Some(i) = gone {
        let kind = list[i].kind;
        change(ed, both, &|c| {
            // another selected clip may have it in another place, or not at all
            let all = c.moves_mut(tab);
            if let Some(i) = all.iter().position(|m| m.kind == kind) {
                all.remove(i);
            }
        });
        view.nth = 0;
    }

    if let Some(mut m) = now.filter(|_| picked.is_none() && added.is_none() && gone.is_none()) {
        let info = m.kind.info();
        let before = m.clone();
        ui.add_space(4.0);
        // the clip or the music says how long the others take
        if !(m.kind.whole() || m.beat > 0 && m.listen.is_none()) {
            ui.horizontal(|ui| {
                ui.weak(if edges { t!("Length") } else { t!("One round") });
                ui.spacing_mut().slider_width = (ui.available_width() - 70.0).max(60.0);
                let mut secs = p.fps.secs(m.len);
                let longest = if edges { p.fps.secs(first.len).clamp(0.2, 10.0) } else { 30.0 };
                let top = longest.max(secs);
                let r = widgets::slider(ui, egui::Slider::new(&mut secs, 0.1..=top).logarithmic(!edges).max_decimals(2).suffix(t!(" s")));
                if r.changed() {
                    m.len = ((secs * p.fps.f64()).round() as i64).max(1);
                }
                play |= r.drag_stopped();
            });
        }
        if !edges && !m.kind.whole() {
            play |= on_the_beat(ed, ui, &mut m, &ids);
        }
        if ids.len() > 1 {
            let when = if both { vec![When::In, When::Out] } else { vec![tab] };
            play |= one_by_one(ed, ui, &ids, &when, nth, &mut view.order);
        }
        widgets::fold(ui, "More", "animation", |ui| {
            egui::Grid::new("animation numbers").num_columns(2).spacing([10.0, 7.0]).show(ui, |ui| {
                if info.strong {
                    ui.weak(t!("Strength"));
                    ui.spacing_mut().slider_width = (ui.available_width() - 66.0).max(60.0);
                    let mut percent = m.strength * 100.0;
                    let r = widgets::slider(ui, egui::Slider::new(&mut percent, 0.0..=200.0).max_decimals(0).suffix(" %"));
                    if r.changed() {
                        m.strength = percent / 100.0;
                    }
                    play |= r.drag_stopped();
                    ui.end_row();
                }
                if !info.sides.is_empty() {
                    ui.weak(match tab {
                        When::In => t!("From"),
                        When::Out => t!("To"),
                        When::Loop => t!("Direction"),
                    });
                    ui.horizontal(|ui| {
                        for side in info.sides {
                            if arrow(ui, *side, m.side == *side).clicked() {
                                m.side = *side;
                                play = true;
                            }
                        }
                    });
                    ui.end_row();
                }
                if info.eased {
                    ui.weak(t!("Easing"));
                    play |= ease_button(ui, &mut m.ease);
                    ui.end_row();
                }
            });
            if edges {
                let mut same = both;
                if ui
                    .checkbox(&mut same, t!("Same for in and out"))
                    .on_hover_text(t!("The clip leaves the way it came, played backwards"))
                    .changed()
                {
                    view.both = same;
                    if same {
                        change(ed, true, &|_| {});
                    }
                }
            }
            let tip = t!("Writes it as keyframes on position, size, rotation and opacity, to change it in the Keyframes panel");
            keys = ui.button(t!("Turn into keyframes")).on_hover_text(tip).clicked();
        });
        // only what was touched, other selected clips keep the rest of their settings
        if m != before {
            change(ed, both, &|c| {
                if let Some(x) = c.moves_mut(tab).get_mut(nth) {
                    x.len = if m.len != before.len { m.len } else { x.len };
                    x.beat = if m.beat != before.beat { m.beat } else { x.beat };
                    x.listen = if m.listen != before.listen { m.listen.clone() } else { x.listen.take() };
                    x.ease = if m.ease != before.ease { m.ease } else { x.ease };
                    x.side = if m.side != before.side { m.side } else { x.side };
                    x.strength = if m.strength != before.strength { m.strength } else { x.strength };
                }
            });
        }
    }

    if keys {
        let slots = if both { vec![When::In, When::Out] } else { vec![tab] };
        let mut done = 0;
        for id in &ids {
            for when in &slots {
                let p = ed.p.clone();
                let Some(c) = p.clip(*id) else { continue };
                let natural = ed.renderer.natural(&p, c);
                if let Some(new) = bake(&p, c, *when, nth, natural)
                    && let Some(c) = ed.edit().clip_mut(*id)
                {
                    *c = new;
                    done += 1;
                }
            }
        }
        if done == 0 {
            ed.complain("This one does more than keyframes can, such as a mask, blur or perspective");
        } else {
            ed.say("The animation is now keyframes, change them in the Keyframes panel");
        }
    }

    if play && let Some(c) = ed.p.clip(id).cloned() {
        let tail = ed.p.find(id).map_or(0, |(t, i)| ed.p.tracks[t].tail(i));
        let end = c.end() + tail;
        // until the last of the selected clips is done
        let all = ids.iter().filter_map(|id| ed.p.clip(*id)).flat_map(|c| c.moves(tab));
        // long enough to see it go with the music
        let some = (p.fps.f64() * 4.0) as i64;
        let len = all.map(|m| if m.listen.is_some() { some } else { m.len + m.wait }).max().unwrap_or(0).min(end - c.start);
        let (from, stop) = match tab {
            When::In => (c.start, c.start + len),
            When::Out => (end - len, end),
            When::Loop => {
                let from = if (c.start..c.end() - 1).contains(&ed.head()) { ed.head() } else { c.start };
                (from, (from + len).min(c.end()))
            }
        };
        ed.play(0.0);
        ed.seek(from);
        ed.play(1.0);
        // end on a frame where the clip is there
        let rest = if tab == When::In { stop.min(c.end() - 1) } else { from };
        view.once = Some((stop.min(ed.p.duration()), rest));
    }
    ui.data_mut(|d| d.insert_temp(key, view));
}

/// Whether a loop starts over with the music, or goes by what is heard. True when it changed.
fn on_the_beat(ed: &mut Editor, ui: &mut egui::Ui, m: &mut Motion, ids: &BTreeSet<Id>) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::hover());
    let listens = m.listen.is_some();
    let beat = |n: u8, name, hint| (name, hint, n == m.beat && !listens);
    let mut all = vec![beat(0, t!("Free"), t!("At its own pace"))];
    // letters have a round of their own
    if !m.kind.info().letters {
        all.extend([beat(1, t!("Every beat"), ""), beat(2, "2nd", t!("Every second beat")), beat(4, "4th", t!("Every fourth beat"))]);
    }
    all.push((t!("Sound"), t!("By what is heard: a kick, a voice, the hats"), listens));
    let hit = widgets::choice(ui, rect, &all);
    if let Some(i) = hit {
        if i + 1 == all.len() {
            super::listen::start(ed, m, ids);
        } else {
            (m.beat, m.listen) = ([0, 1, 2, 4][i], None);
        }
    }
    if m.listen.is_some() {
        return super::listen::show(ed, ui, m, ids) || hit.is_some();
    }
    if m.beat > 0 && ed.p.beat_around(Hear::Mix, 1, ed.p.duration() as f64).is_none() {
        ui.horizontal(|ui| {
            ui.weak(t!("No beats are known yet"));
            if ui.button(t!("Find them")).clicked() {
                ed.act(crate::ui::Action::FindBeats);
            }
        });
    }
    hit.is_some()
}

/// How much later each of the selected clips begins than the one before, and which one is first. True when it changed.
fn one_by_one(ed: &mut Editor, ui: &mut egui::Ui, ids: &BTreeSet<Id>, when: &[When], nth: usize, order: &mut Order) -> bool {
    let p = ed.p.clone();
    let line = p.in_line(ids, *order);
    let last = line.values().copied().max().unwrap_or(0).max(1);
    let wait = |id: &Id| p.clip(*id).and_then(|c| c.moves(when[0]).get(nth)).map_or(0, |m| m.wait);
    let mut secs = p.fps.secs(ids.iter().map(wait).max().unwrap_or(0)) / last as f64;
    let (mut changed, mut play) = (false, false);
    ui.horizontal(|ui| {
        ui.weak(t!("Apart")).on_hover_text(t!("How long each clip waits for the one before it"));
        ui.spacing_mut().slider_width = (ui.available_width() - 70.0).max(60.0);
        let r = widgets::slider(ui, egui::Slider::new(&mut secs, 0.0..=1.0).max_decimals(2).suffix(t!(" s")));
        changed |= r.changed();
        play |= r.drag_stopped();
    });
    if secs > 0.0 {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::hover());
        let hints =
            [t!("The one on the left begins"), t!("The one on the right begins"), t!("From the middle to both sides"), t!("In no order")];
        let all: Vec<_> = Order::ALL.iter().zip(hints).map(|((o, name), hint)| (*name, hint, o == order)).collect();
        if let Some(i) = widgets::choice(ui, rect, &all) {
            *order = Order::ALL[i].0;
            (changed, play) = (true, true);
        }
    }
    if changed {
        let by = (secs * p.fps.f64()).round() as i64;
        let p = ed.edit();
        when.iter().for_each(|w| p.stagger(ids, *w, nth, by, *order));
    }
    play
}

/// Animations somebody saved, each playing in its tile, and a way to save the one of this clip.
fn yours(ed: &mut Editor, ui: &mut egui::Ui, ids: &BTreeSet<Id>, first: &Clip) {
    let all = saved::all::<Project>(ui.ctx());
    ui.add_space(4.0);
    if all.is_empty() {
        let text = t!("Animate a clip, with keyframes or ready-made ones, and save it here to use it on others.");
        ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap());
        ui.add_space(4.0);
    }
    let tall = (ui.clip_rect().height() * 0.6).clamp(80.0, 400.0);
    egui::ScrollArea::vertical().id_salt("saved animations").max_height(tall).show(ui, |ui| {
        let columns = ((ui.available_width() / 92.0) as usize).clamp(2, 10);
        let gap = 6.0;
        let w = (ui.available_width() - 8.0 - gap * (columns - 1) as f32) / columns as f32;
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for row in all.chunks(columns) {
            ui.horizontal(|ui| {
                for item in row {
                    let (rect, r) = ui.allocate_exact_size(vec2(w, w * 0.6 + 19.0), Sense::click());
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &item.name));
                    let pic = rect.with_max_y(rect.bottom() - 19.0);
                    frame(ui, &r, pic, false);
                    let over = r.contains_pointer();
                    let color = if over { theme::TEXT } else { theme::DIM };
                    widgets::elide_center(ui.painter(), rect.center_bottom() - vec2(0.0, 8.0), w - 4.0, &item.name, theme::SMALL, color);
                    if let Some(c) = item.what.moving_clip() {
                        moving_picture(ui, &r, pic, c, item.what.fps);
                    }
                    if r.clicked() {
                        let p = ed.edit();
                        ids.iter().for_each(|id| p.put_moves(*id, &item.what));
                    }
                    if over {
                        widgets::ring(ui.painter(), pic, false);
                    }
                    saved::menu(ui, Rect::from_min_size(pic.right_top() + vec2(-24.0, 2.0), vec2(22.0, 18.0)), &r, item, |_| {});
                }
            });
        }
    });
    ui.add_space(4.0);
    ui.weak(t!("Save the animation of this clip"));
    // made anew for every frame, but only while this tab is open
    saved::field(ui, ed.p.moves_of(first.id).as_ref());
}

/// The clip in small. It plays while the mouse is on it, and rests at a moment that shows what it is about.
fn moving_picture(ui: &egui::Ui, r: &egui::Response, rect: Rect, c: &Clip, fps: Fps) {
    let since = r.id.with("since");
    let over = r.contains_pointer();
    let t = if over {
        let now = ui.input(|i| i.time);
        let since = ui.data_mut(|d| *d.get_temp_mut_or(since, now));
        ui.ctx().request_repaint();
        (now - since) * fps.f64() % c.len as f64
    } else {
        ui.data_mut(|d| d.remove::<f64>(since));
        // on the way from the first key to the next, or early in a ready-made one
        let mut t: Vec<i64> = c.anims().flat_map(|a| &a.keys).map(|k| k.t).collect();
        t.sort();
        t.dedup();
        match (t.get(..2), c.anim_in.first(), c.anim_loop.first(), c.anim_out.first()) {
            (Some(t), ..) => t[0] as f64 + (t[1] - t[0]) as f64 * 0.4,
            (_, Some(m), ..) | (_, _, Some(m), _) => m.len as f64 * 0.2,
            (.., Some(m)) => c.len as f64 - m.len as f64 * 0.2,
            _ => 0.0,
        }
    };
    example(&ui.painter().with_clip_rect(rect.shrink(1.5).intersect(ui.clip_rect())), rect, c, t, fps, !over);
}

fn frame(ui: &egui::Ui, r: &egui::Response, rect: Rect, on: bool) {
    let fill = if r.hovered() { theme::RAISED } else { theme::BACK };
    ui.painter().rect_filled(rect, theme::ROUND, fill);
    if on {
        widgets::ring(ui.painter(), rect, true);
    }
}

/// One kind with a small example of it, which moves while the mouse is on it. With `more` a small plus adds it to
/// those that are there, which is the second thing it returns.
#[allow(clippy::too_many_arguments)]
fn tile(
    ui: &mut egui::Ui,
    w: f32,
    kind: Option<MotionKind>,
    tab: When,
    on: bool,
    now: Option<Motion>,
    more: bool,
    fps: Fps,
) -> (egui::Response, bool) {
    let (all, r) = ui.allocate_exact_size(vec2(w, w * 0.62 + 19.0), Sense::click());
    if !ui.is_rect_visible(all) {
        return (r, false);
    }
    let name = kind.map_or(t!("None"), |k| crate::lang::text_in("animation", k.info().name));
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    let rect = Rect::from_min_size(all.min, vec2(w, w * 0.62));
    frame(ui, &r, rect, on);
    let color = if on || r.hovered() { theme::TEXT } else { theme::DIM };
    ui.painter().text(all.center_bottom() - vec2(0.0, 1.0), Align2::CENTER_BOTTOM, name, theme::SMALL, color);
    let Some(kind) = kind else {
        icons::paint(ui.painter(), rect.center(), icons::PROHIBIT, 20.0, theme::DIM, false);
        return (r, false);
    };

    let m = Motion { wait: 0, ..now.unwrap_or_else(|| Motion::new(kind, fps)) };
    // a clip as the renderer would get it: the animation, and a moment of rest next to it
    let pause = (fps.f64() * 0.6) as i64;
    let mut c = Clip::new(kind as Id + 2, Kind::Text(TextStyle::default()), 0, if tab == When::Loop { m.len } else { m.len + pause });
    c.moves_mut(tab).push(m.clone());
    let time = r.id.with("since");
    let t = if r.contains_pointer() {
        let now = ui.input(|i| i.time);
        let since = ui.data_mut(|d| *d.get_temp_mut_or(time, now));
        ui.ctx().request_repaint();
        (now - since) * fps.f64() % c.len as f64
    } else {
        ui.data_mut(|d| d.remove::<f64>(time));
        // a moment that shows what it is about
        let half = matches!(kind, MotionKind::Wipe | MotionKind::Curtain | MotionKind::Iris | MotionKind::SwitchOn | MotionKind::Pixels);
        let part = m.len as f64 * if half { 0.55 } else { 0.2 };
        if tab == When::Out { c.len as f64 - part } else { part }
    };
    example(&ui.painter().with_clip_rect(rect.shrink(1.5).intersect(ui.clip_rect())), rect, &c, t, fps, !r.contains_pointer());
    let corner = Rect::from_min_size(rect.max - vec2(22.0, 22.0), vec2(20.0, 20.0));
    let plus = more
        && r.contains_pointer()
        && widgets::chip(ui, ui.painter(), corner, r.id.with("add"), icons::PLUS)
            .on_hover_text(tf!("Add {name} to what is there"))
            .clicked();
    (r, plus)
}

const A: &[[f32; 4]] = &[[0.24, 0.82, 0.5, 0.18], [0.5, 0.18, 0.76, 0.82], [0.34, 0.6, 0.66, 0.6]];
const T: &[[f32; 4]] = &[[0.1, 0.1, 0.9, 0.1], [0.5, 0.1, 0.5, 0.9]];
const E: &[[f32; 4]] = &[[0.2, 0.1, 0.2, 0.9], [0.2, 0.1, 0.85, 0.1], [0.2, 0.5, 0.75, 0.5], [0.2, 0.9, 0.85, 0.9]];
const X: &[[f32; 4]] = &[[0.12, 0.1, 0.88, 0.9], [0.88, 0.1, 0.12, 0.9]];

/// Place and visibility come from the renderer. Blur, colour split, strips and squares are only hinted at.
fn example(painter: &egui::Painter, rect: Rect, c: &Clip, t: f64, fps: Fps, still: bool) {
    let canvas = (rect.width(), rect.height());
    let poses = c.poses(t, 0, fps);
    let to = |p: [f32; 2]| rect.min + vec2(p[0], p[1]);
    let faint = |a: f32| if still { a.max(0.45) } else { a };
    if When::ALL.iter().any(|w| c.moves(*w).iter().any(|m| m.kind.info().letters)) {
        let size = canvas.1 * 0.36;
        let frame = (size * 3.6, size);
        let u = place(c, t, &poses, frame, canvas);
        for (i, lines) in [T, E, X, T].iter().enumerate() {
            let part = [i as f32 / 4.0, 0.0, (i + 1) as f32 / 4.0, 1.0];
            let l = u.letter(i, part, &c.letter(t, 0, fps, i, 4), frame, size);
            // letters that are not there yet stay away, or it would not read as one by one
            let color = theme::TEXT.gamma_multiply(l.more[0]);
            for [x0, y0, x1, y1] in *lines {
                let at = |x: f32, y: f32| to(l.at((i as f32 + 0.1 + x * 0.8) / 4.0, y));
                painter.line_segment([at(*x0, *y0), at(*x1, *y1)], Stroke::new(2.0, color));
            }
        }
        return;
    }

    let size = canvas.1 * 0.58;
    let u = place(c, t, &poses, (size, size), canvas);
    let a = faint(u.more[0]);
    let blur = [u.blur[0], u.blur[1]];
    let split = u.blur[2];
    if split != 0.0 {
        // added up they are white again
        for (d, [r, g, b]) in [(-split, [200, 0, 0]), (0.0, [0, 200, 0]), (split, [0, 0, 200])] {
            let k = |v: u8| (v as f32 * a) as u8;
            square(painter, &to, &u, [d, 0.0], Color32::from_rgba_premultiplied(k(r), k(g), k(b), 0));
        }
    } else if blur != [0.0; 2] {
        for i in 0..9 {
            let d = [(i % 3 - 1) as f32 * blur[0] * 0.7, (i / 3 - 1) as f32 * blur[1] * 0.7];
            square(painter, &to, &u, d, theme::TEXT.gamma_multiply(a * 0.22));
        }
    } else {
        square(painter, &to, &u, [0.0; 2], theme::TEXT.gamma_multiply(a));
    }
    let soft = blur[0].max(blur[1]) / size;
    let ink = theme::BACK.gamma_multiply(a * (1.0 - soft * 4.0).clamp(0.0, 1.0));
    // the letter in short pieces, so a wipe can cut it
    for [x0, y0, x1, y1] in A {
        let n = if u.fx != [0.0; 4] || u.mask[2] - u.mask[0] < 9.0 || u.mask[3] - u.mask[1] < 9.0 || u.iris[2] < size { 6 } else { 1 };
        let at = |i: usize| {
            let k = i as f32 / n as f32;
            let (x, y) = (x0 + (x1 - x0) * k, y0 + (y1 - y0) * k);
            // squares: the corners of the letter snap to them
            let b = (u.fx[0] / size).min(0.34);
            if b > 0.02 { (((x / b).floor() + 0.5) * b, ((y / b).floor() + 0.5) * b) } else { (x, y) }
        };
        for i in 0..n {
            let (p, q) = (at(i), at(i + 1));
            let open = u.open((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
            let wide = if u.fx[0] > 1.0 { u.fx[0].clamp(2.2, 8.0) } else { 2.2 };
            let shift = vec2(strip(&u, p.1), 0.0);
            painter.line_segment([to(u.at(p.0, p.1)) + shift, to(u.at(q.0, q.1)) + shift], Stroke::new(wide, ink.gamma_multiply(open)));
        }
    }
}

/// sideways jump of a strip of the picture
fn strip(u: &Uniform, y: f32) -> f32 {
    let n = (y.clamp(0.0, 0.99) * 6.0) as i32 * 7 + u.fx[2] as i32;
    if u.fx[1] > 0.0 && n % 5 < 2 { u.fx[1] * ((n * 13 % 11) as f32 / 10.0 - 0.5) } else { 0.0 }
}

fn square(painter: &egui::Painter, to: &dyn Fn([f32; 2]) -> Pos2, u: &Uniform, by: [f32; 2], color: Color32) {
    const N: usize = 12;
    let mut mesh = Mesh::default();
    for row in 0..N {
        let jump = strip(u, (row as f32 + 0.5) / N as f32);
        for (y, x) in [row, row + 1].into_iter().flat_map(|y| (0..=N).map(move |x| (y, x))) {
            let (x, y) = (x as f32 / N as f32, y as f32 / N as f32);
            mesh.colored_vertex(to(u.at(x, y)) + vec2(by[0] + jump, by[1]), color.gamma_multiply(u.open(x, y)));
        }
        let first = (row * 2 * (N + 1)) as u32;
        for x in first..first + N as u32 {
            let below = x + N as u32 + 1;
            mesh.add_triangle(x, x + 1, below);
            mesh.add_triangle(x + 1, below, below + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn arrow(ui: &mut egui::Ui, side: Side, on: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(32.0, 28.0), Sense::click());
    let name = [t!("Left"), t!("Right"), t!("Top"), t!("Bottom")][side as usize];
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    let icon = [icons::ARROW_LEFT, icons::ARROW_RIGHT, icons::ARROW_UP, icons::ARROW_DOWN][side as usize];
    let color = widgets::under(ui.painter(), rect, &r, on, theme::BACK);
    icons::paint(ui.painter(), rect.center(), icon, icons::SIZE, color, false);
    r.on_hover_text(name)
}

fn curve(painter: &egui::Painter, rect: Rect, e: Ease, stroke: Stroke) {
    // room above and below for the curves that overshoot
    let r = rect.shrink2(vec2(rect.width() * 0.12, rect.height() * 0.24));
    let points = (0..=48).map(|i| i as f32 / 48.0).map(|x| pos2(r.left() + x * r.width(), r.bottom() - e.at(x) * r.height()));
    painter.with_clip_rect(rect.intersect(painter.clip_rect())).add(Shape::line(points.collect(), stroke));
}

/// Shows an easing and opens a menu of all of them. True when one was picked.
pub fn ease_button(ui: &mut egui::Ui, ease: &mut Ease) -> bool {
    let mut done = false;
    ui.vertical(|ui| {
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width().min(170.0), 28.0), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tf!("Easing: {}", ease.name())));
        frame(ui, &r, rect, false);
        curve(ui.painter(), Rect::from_min_size(rect.min, vec2(44.0, 28.0)), *ease, Stroke::new(1.5, theme::TEXT));
        ui.painter().text(
            rect.left_center() + vec2(50.0, 0.0),
            Align2::LEFT_CENTER,
            ease.name(),
            widgets::fitting(ui.painter(), &ease.name(), rect.width() - 54.0),
            theme::TEXT,
        );
        // a name is typed in there, so clicks must not close it
        egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            ui.set_width(3.0 * 84.0 + 2.0 * 4.0 + 12.0);
            let mine = saved::all::<Ease>(ui.ctx());
            let now = *ease;
            let mut tile = |ui: &mut egui::Ui, e: Ease, name: &str, on: bool| {
                let (rect, r) = ui.allocate_exact_size(vec2(84.0, 52.0), Sense::click());
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
                frame(ui, &r, rect, on);
                let color = if on || r.hovered() { theme::TEXT } else { theme::DIM };
                curve(ui.painter(), Rect::from_min_size(rect.min, vec2(84.0, 36.0)), e, Stroke::new(1.5, color));
                widgets::elide_center(ui.painter(), rect.center_bottom() - vec2(0.0, 9.0), 80.0, name, theme::SMALL, color);
                if r.clicked() {
                    *ease = e;
                    done = true;
                    ui.close();
                }
                (rect, r)
            };
            egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                for row in mine.chunks(3) {
                    ui.horizontal(|ui| {
                        for item in row {
                            let (rect, r) = tile(ui, item.what, &item.name, item.what == now);
                            let dots = Rect::from_min_size(rect.right_top() + vec2(-22.0, 2.0), vec2(20.0, 16.0));
                            saved::menu(ui, dots, &r, item, |_| {});
                        }
                    });
                }
                // the list comes in threes: in, out, both
                for row in Ease::all().chunks(3) {
                    ui.horizontal(|ui| {
                        for e in row {
                            tile(ui, *e, &e.name(), e.name() == now.name() && !mine.iter().any(|m| m.what == now));
                        }
                    });
                }
            });
            ui.add_space(2.0);
            ui.weak(t!("Save this curve to use it again"));
            saved::field(ui, Some(&now));
        });
        let mut number = |ui: &mut egui::Ui, v: &mut f32, name: &str, low: f32, high: f32| {
            let r = ui.add(egui::DragValue::new(v).range(low..=high).speed((high - low) / 300.0).max_decimals(2)).on_hover_text(name);
            done |= r.drag_stopped() || r.lost_focus();
        };
        match ease {
            Ease::Bezier(x1, y1, x2, y2) => {
                ui.horizontal(|ui| {
                    number(ui, x1, t!("First handle, time"), 0.0, 1.0);
                    number(ui, y1, t!("First handle, value"), -3.0, 4.0);
                    number(ui, x2, t!("Second handle, time"), 0.0, 1.0);
                    number(ui, y2, t!("Second handle, value"), -3.0, 4.0);
                });
            }
            Ease::Steps(n) => {
                done |= widgets::slider(ui, egui::Slider::new(n, 1..=60).text("steps")).drag_stopped();
            }
            Ease::Spring { stiffness, damping, mass } => {
                ui.horizontal(|ui| {
                    number(ui, stiffness, t!("Stiffness"), 1.0, 2000.0);
                    number(ui, damping, t!("Damping"), 0.0, 200.0);
                    number(ui, mass, t!("Mass"), 0.1, 20.0);
                });
            }
            _ => {}
        }
    });
    done
}
