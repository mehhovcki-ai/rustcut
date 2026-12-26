use super::drag::{BAR, Level, fade_handles, level};
use super::speed::Speed;
use super::{Lanes, View};
use crate::audio::{Heard, PEAK, Pcm};
use crate::model::*;
use crate::ui::thumbs::Strip;
use crate::ui::widgets::{elide, icons};
use crate::ui::{Editor, theme, tutorial};
use eframe::egui::{self, Align2, Color32, CornerRadius, Mesh, Painter, Rangef, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use std::time::Duration;

/// lanes and the clips that are on screen
pub(super) fn paint(ed: &Editor, v: &View, l: &Lanes, ui: &egui::Ui) {
    let missing = v.missing.lock().unwrap();
    for row in l.rows(&ed.p) {
        if row.bottom < l.rect.top() || row.top > l.rect.bottom() {
            continue;
        }
        let track = &ed.p.tracks[row.t];
        let mut paint = ui.painter().with_clip_rect(l.rect);
        let lane = Rect::from_x_y_ranges(l.rect.x_range(), row.top..=row.bottom - 1.0);
        let main = ed.p.of_kind(TrackKind::Video).first() == Some(&row.t);
        paint.rect_filled(lane, 0.0, theme::PANEL.gamma_multiply(if main { 1.0 } else { 0.6 }));
        if track.hide || track.lock || track.mute && track.kind == TrackKind::Audio {
            paint.set_opacity(0.4);
        }
        let first = track.clips.partition_point(|c| l.x(c.end()) < l.rect.left());
        let mut drawn = f32::MIN;
        for c in &track.clips[first..] {
            let (a, b) = (l.x(c.start), l.x(c.end()));
            if a > l.rect.right() {
                break;
            }
            // zoomed far out many clips share one pixel
            if b - drawn < 0.5 {
                continue;
            }
            drawn = b;
            let rect = Rect::from_x_y_ranges(a..=b.max(a + 1.0), lane.top() + 1.0..=lane.bottom() - 1.0);
            let gone = match c.kind {
                Kind::Media(_) => ed.p.media_of(c).is_none_or(|m| missing.contains(&m.path)),
                _ => false,
            };
            clip(ed, v, l, &paint, c, track.kind, rect, gone);
            if ed.tutorial.tour.is_some() {
                tutorial::spot(ui, ("clip", c.id), rect.intersect(l.rect));
            }
        }
        // over the clips, they reach into both
        for i in first..track.clips.len() {
            let from = l.x(track.clips[i].start - track.lead(i));
            if from > l.rect.right() {
                break;
            }
            if track.clips[i].trans.is_some() {
                turn(ed, l, &paint, track, i, lane);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn clip(ed: &Editor, v: &View, l: &Lanes, paint: &Painter, c: &Clip, kind: TrackKind, rect: Rect, gone: bool) {
    let fill = match c.kind {
        _ if gone => theme::MUTED,
        _ if c.color.is_some() => theme::clip(c.color.unwrap()),
        Kind::Text(_) => theme::TEXT_CLIP,
        Kind::Visual(_) => theme::AUDIO_CLIP,
        Kind::Controller | Kind::Camera(_) | Kind::Light(_) => theme::CONTROLLER,
        Kind::Material(_) | Kind::Shape(_) => theme::MATERIAL_CLIP,
        Kind::Adjust => theme::ADJUST_CLIP,
        Kind::Media(_) if kind == TrackKind::Audio => theme::AUDIO_CLIP,
        Kind::Media(_) => theme::VIDEO_CLIP,
    };
    let selected = ed.sel.contains(&c.id);
    let mut dim = paint.clone();
    if c.off {
        dim.set_opacity(paint.opacity() * 0.35);
    }
    // the name of a selected one stays bright, or it could not be read on the accent
    let (bright, paint) = (if selected { paint } else { &dim }, &dim);
    let round = if rect.width() > 8.0 { theme::ROUND } else { 0.0 };
    // the name stands on a strip of its own, the picture under it stays free
    let name = rect.with_max_y((rect.top() + BAR).min(rect.bottom()));
    let below = rect.with_min_y(name.bottom());
    paint.rect_filled(rect, round, theme::body(fill));
    let top = CornerRadius { sw: 0, se: 0, ..CornerRadius::from(round) };
    bright.rect_filled(name, top, if selected { theme::accent() } else { fill });
    let seen = rect.intersect(l.rect);
    let media = ed.p.media_of(c).filter(|_| !gone);

    if rect.width() > 6.0 && rect.height() > BAR + 8.0 {
        let mut body = below;
        let sound = media.filter(|m| m.audio && !c.muted && !c.freeze);
        if kind == TrackKind::Video {
            let share = if ed.searched(c) { 1.0 } else { 0.35 };
            let wave = if sound.is_some() && body.height() > 26.0 { body.height() * share } else { 0.0 };
            let mut pics = body;
            pics.max.y -= wave;
            body.min.y = pics.max.y;
            if let Some(strip) = ed.strip(c).filter(|_| !gone) {
                thumbs(paint, c, strip, pics, l.rect.x_range(), l.scale, ed.p.fps);
            }
        }
        if let Some(m) = sound.filter(|_| body.height() > 4.0) {
            match ed.bank.sound(&ed.p, m, c, false).or_else(|| ed.bank.before(m, Heard::by(c))) {
                Some(pcm) => wave(paint, c, &pcm, body, l.rect.x_range(), l.scale, ed.p.fps),
                None if ed.bank.error(m, Heard::by(c)).is_none() => ed.ctx.request_repaint_after(Duration::from_millis(200)),
                None => {}
            }
        }
    }

    if let Some(on) = Speed::new(rect, l, c).filter(|_| !gone) {
        on.paint(paint, seen, c, ed.p.fps, selected);
    }
    if !c.sound_effects.is_empty() && media.is_some() && !c.muted {
        // its echo rings on, the next clip is drawn over that
        let end = l.x(c.end() + (c.tail() * ed.p.fps.f64()) as i64);
        if end > rect.right() + 1.0 {
            let tail = vec![below.right_center(), pos2(end, below.bottom()), below.right_bottom()];
            paint.add(Shape::convex_polygon(tail, theme::body(fill).gamma_multiply(0.8), Stroke::NONE));
        }
        if rect.width() > 60.0 && below.height() > 16.0 {
            paint.text(below.right_bottom() - vec2(5.0, 3.0), Align2::RIGHT_BOTTOM, t!("fx"), theme::SMALL, theme::TEXT);
        }
    }
    if sound_marks(media, c) && below.height() > 8.0 {
        beats(ed, l, paint, c, below);
    }

    crate::ui::alike::paint(ed, paint, c, below, rect.left(), l.scale);

    let line = c.params.get(&level(kind)).filter(|_| !ed.searched(c));
    if (selected && !ed.searched(c) || line.is_some())
        && let Some(on) = Level::new(kind, rect, l, c)
    {
        let info = on.param.info();
        let y = |x: f32| on.y(line.map_or(info.default, |a| a.at(((x - rect.left()) / l.scale) as f64)));
        let stroke = Stroke::new(1.2, theme::TEXT.gamma_multiply(if selected { 0.9 } else { 0.4 }));
        if line.is_none_or(|a| a.keys.is_empty()) {
            paint.hline(seen.x_range(), y(0.0), stroke);
        } else {
            let n = (seen.width() / 3.0).ceil();
            let at = |i: usize| seen.left() + seen.width() * i as f32 / n;
            paint.line((0..=n as usize).map(|i| pos2(at(i), y(at(i)))).collect(), stroke);
        }
        for k in line.iter().flat_map(|a| &a.keys).filter(|_| selected) {
            paint.circle(pos2(l.x(c.start + k.t), on.y(k.v)), 3.5, theme::KEY, Stroke::new(1.0, theme::BACK));
        }
    }

    let shade = theme::BACK.gamma_multiply(0.5);
    for (len, from, to) in [(c.fade_in, rect.left(), l.x(c.start + c.fade_in)), (c.fade_out, rect.right(), l.x(c.end() - c.fade_out))] {
        if len > 0 {
            let (low, high) = (pos2(from, below.bottom()), pos2(to, below.top()));
            paint.add(Shape::convex_polygon(vec![low, pos2(from, below.top()), high], shade, Stroke::NONE));
            paint.line_segment([low, high], Stroke::new(1.0, theme::TEXT.gamma_multiply(0.6)));
        }
    }

    if seen.width() > 24.0 {
        let paint = bright;
        let ink = if selected { theme::BACK } else { theme::TEXT };
        let handles = fade_handles(c, l);
        let shown = handles.filter(|_| selected || v.hover == Some(c.id));
        // the kind of clip has its place where the handle of the fade comes up
        let room = handles.is_some() && rect.left() > l.rect.left() - 16.0;
        if room && shown.is_none() {
            let icon = match (&c.kind, kind) {
                _ if gone => icons::PROHIBIT,
                _ if c.off => icons::EYE_SLASH,
                (Kind::Text(s), _) if s.font == EMOJI => icons::SMILEY,
                (Kind::Text(_), _) => icons::TEXT_T,
                (Kind::Controller, _) => icons::ARROWS_OUT_CARDINAL,
                (Kind::Camera(_), _) => icons::VIDEO_CAMERA,
                (Kind::Light(_), _) => icons::LIGHTBULB,
                (Kind::Material(_), _) => icons::SWATCHES,
                (Kind::Shape(s), _) => {
                    if s.is_drawing() {
                        icons::SCRIBBLE
                    } else {
                        icons::SHAPES
                    }
                }
                (Kind::Adjust, _) => icons::CIRCLE_HALF,
                (_, TrackKind::Audio) if media.is_none_or(|m| !m.is_line()) => icons::WAVEFORM,
                (Kind::Visual(_), _) => icons::WAVEFORM,
                _ if media.is_some_and(|m| m.is_line()) => icons::STACK,
                _ if media.is_some_and(|m| m.still) => icons::IMAGE,
                _ => icons::FILM_STRIP,
            };
            icons::paint(paint, pos2(rect.left() + 11.0, name.center().y), icon, 12.0, ink, false);
        }
        let mut left = if room { rect.left() + 21.0 } else { seen.left() + 5.0 };
        let mut right = shown.map_or(seen.right() - 4.0, |x| seen.right().min(x[1] - 8.0));
        // the handle of a long fade stands in the middle, the name goes to where there is room
        if let Some([x, _]) = shown.filter(|x| x[0] > left - 6.0) {
            if x - 8.0 - left > 90.0 { right = right.min(x - 8.0) } else { left = x + 9.0 }
        }
        if right - left > 40.0 && (c.blend != Blend::Normal || !c.effects.is_empty() || !c.masks.is_empty() || c.matte.is_some()) {
            icons::paint(paint, pos2(right - 5.0, name.center().y), icons::SPARKLE, 12.0, ink, true);
            right -= 16.0;
        }
        elide(paint, pos2(left, name.center().y), right - left, &label(ed, c, gone), theme::SMALL, ink);
        for x in shown.into_iter().flatten() {
            let r = Rect::from_center_size(pos2(x, name.center().y), vec2(8.0, 8.0));
            paint.rect(r, 1.0, theme::TEXT, Stroke::new(1.0, theme::BACK), StrokeKind::Outside);
        }
    }

    // hundreds from a search would hide the name, so far out only their lines are left
    let near = |m: &&Marker| (0..c.len).contains(&m.t) && l.rect.expand(8.0).x_range().contains(l.x(c.start + m.t));
    let crowded = c.marks.iter().filter(near).filter(|m| m.found).count() as f32 * 16.0 > seen.width();
    for m in c.marks.iter().filter(near) {
        let (x, color) = (l.x(c.start + m.t), super::ruler::color(m.color));
        if m.found && crowded {
            paint.vline(x, below.center().y..=below.bottom(), Stroke::new(1.0, color.gamma_multiply(0.8)));
            continue;
        }
        if m.len > 0 {
            let to = l.x(c.start + (m.t + m.len).min(c.len));
            paint.rect_filled(Rect::from_x_y_ranges(x..=to, name.bottom() - 3.0..=name.bottom()), 0.0, color);
        }
        paint.vline(x, below.y_range(), Stroke::new(1.0, color.gamma_multiply(0.6)));
        let at = |dx: f32, dy: f32| pos2(x + dx, name.top() + dy);
        let flag = vec![at(-4.0, 2.0), at(4.0, 2.0), at(4.0, 8.0), at(0.0, 13.0), at(-4.0, 8.0)];
        paint.add(Shape::convex_polygon(flag, color, Stroke::new(1.0, theme::BACK)));
    }

    if selected {
        let line = c.anim_at(level(kind)).map(std::ptr::from_ref);
        for k in c.anims().filter(|a| Some(std::ptr::from_ref(*a)) != line).flat_map(|a| &a.keys).filter(|k| (0..=c.len).contains(&k.t)) {
            let at = pos2(l.x(c.start + k.t), rect.bottom() - 6.0);
            let d = [vec2(0.0, -4.0), vec2(4.0, 0.0), vec2(0.0, 4.0), vec2(-4.0, 0.0)].map(|d| at + d);
            paint.add(Shape::convex_polygon(d.to_vec(), theme::KEY, Stroke::new(1.0, theme::BACK)));
        }
        bright.rect_stroke(rect, round, Stroke::new(2.0, theme::accent()), StrokeKind::Inside);
    } else if v.target == Some(c.id) || ed.lit.is_some_and(|m| c.kind == Kind::Media(m)) {
        paint.rect_stroke(rect, round, Stroke::new(2.0, theme::TEXT), StrokeKind::Inside);
    } else if rect.width() > 3.0 {
        paint.rect_stroke(rect, round, Stroke::new(1.0, theme::BACK), StrokeKind::Inside);
    }
}

/// A transition is a dark band over the cut that rises to the new clip. Where a picture has to stand still because its
/// file has no more, it is striped.
fn turn(ed: &Editor, l: &Lanes, paint: &Painter, track: &Track, i: usize, lane: Rect) {
    let c = &track.clips[i];
    let (before, after) = track.around(i);
    let r = Rect::from_x_y_ranges(l.x(c.start - before)..=l.x(c.start + after), lane.top() + 1.0 + BAR..=lane.bottom() - 1.0);
    if r.width() < 1.0 || r.height() < 4.0 {
        return;
    }
    paint.rect_filled(r, 0.0, theme::BACK.gamma_multiply(0.55));
    let line = Stroke::new(1.0, theme::DIM);
    let (comes, goes) = ed.p.missing(track, i);
    for (from, to) in [(c.start - before, c.start - before + comes), (c.start + after - goes, c.start + after)] {
        let part = Rect::from_x_y_ranges(l.x(from)..=l.x(to), r.y_range()).intersect(l.rect);
        let paint = paint.with_clip_rect(part);
        let mut x = part.left() - r.height();
        while part.width() > 0.5 && x < part.right() {
            paint.line_segment([pos2(x, r.bottom()), pos2(x + r.height(), r.top())], Stroke::new(1.0, theme::KEY.gamma_multiply(0.5)));
            x += 6.0;
        }
    }
    paint.line_segment([r.left_bottom(), r.right_top()], line);
    paint.vline(r.left(), r.y_range(), line);
    paint.vline(r.right(), r.y_range(), line);
    if r.width() > 50.0 {
        let name = if track.kind == TrackKind::Audio { t!("Crossfade") } else { c.trans.as_ref().map_or("", |t| t!(t.kind().look.name)) };
        let at = r.left_bottom() + vec2(5.0, -3.0);
        paint.with_clip_rect(r.intersect(l.rect)).text(at, Align2::LEFT_BOTTOM, name, theme::SMALL, theme::TEXT);
    }
}

/// does this clip show where its music beats
fn sound_marks(m: Option<&Media>, c: &Clip) -> bool {
    m.is_some_and(|m| m.is_line() || !m.beats.at.is_empty()) && !c.muted
}

/// Fine marks under the name, longer ones where a bar starts. Far out only the bars, or nothing.
fn beats(ed: &Editor, l: &Lanes, paint: &Painter, c: &Clip, rect: Rect) {
    let all: Vec<(f32, bool)> = ed.p.beats(c).map(|(f, bar)| (l.x(f), bar)).collect();
    let gap = |bars: bool| {
        let mut on = all.iter().filter(|b| b.1 || !bars).map(|b| b.0);
        on.next().zip(on.next()).map_or(0.0, |(a, b)| (b - a).abs())
    };
    let bars = if gap(false) >= 5.0 {
        false
    } else if gap(true) >= 5.0 {
        true
    } else {
        return;
    };
    for (x, bar) in all.into_iter().filter(|b| (b.1 || !bars) && l.rect.x_range().contains(b.0)) {
        let high = if bar && !bars { 9.0 } else { 5.0 };
        paint.vline(x, rect.top()..=rect.top() + high, Stroke::new(1.0, theme::KEY.gamma_multiply(if bar { 0.95 } else { 0.6 })));
    }
}

/// the name and everything that is unusual about the clip
fn label(ed: &Editor, c: &Clip, gone: bool) -> String {
    let mut s = ed.p.shown(c).to_string();
    // separated parts of one sound would all have the same name
    let sound = ed.p.media_of(c).filter(|m| m.sounds.len() > 1 && c.name.is_empty()).and_then(|m| m.sounds.get(c.sound as usize));
    if let Some(sound) = sound.filter(|_| !c.muted) {
        s = format!("{}  {s}", crate::lang::given(&sound.name));
    }
    match c.side {
        Channel::Both => {}
        Channel::Left => s.insert_str(0, t!("Left  ")),
        Channel::Right => s.insert_str(0, t!("Right  ")),
    }
    if let Some(n) = c.take().filter(|_| c.takes.len() > 1) {
        s += &tf!("  take {} of {}", n + 1, c.takes.len());
    }
    if c.off {
        s.insert_str(0, t!("Off: "));
    }
    if gone {
        s.insert_str(0, t!("Missing: "));
    }
    if c.bent() {
        s += if c.remapped() { t!("  time keys") } else { t!("  curve") };
    // a clock that was corrected is nothing to tell
    } else if (c.speed - 1.0).abs() > 0.005 {
        s += &tf!("  {}x", crate::lang::point((c.speed * 100.0).round() / 100.0));
    }
    for (on, mark) in
        [(c.reverse, t!("  reverse")), (c.freeze, t!("  freeze")), (c.muted, t!("  muted")), (c.group.is_some(), t!("  group"))]
    {
        if on {
            s += mark;
        }
    }
    s
}

/// the pictures of a clip next to each other in `rect`, where it is `scale` points a frame wide
pub fn thumbs(paint: &Painter, c: &Clip, strip: &Strip, rect: Rect, seen: Rangef, scale: f32, fps: Fps) {
    let wide = rect.height() * strip.aspect;
    if wide < 1.0 {
        return; // no room, and the steps below would never get to the end
    }
    let mut mesh = Mesh::with_texture(strip.tex.id());
    let mut i = ((seen.min - rect.left()) / wide).floor().max(0.0);
    let end = rect.right().min(seen.max);
    loop {
        let x = rect.left() + i * wide;
        if x >= end {
            break;
        }
        let k = (i * wide / scale) as f64;
        let mut uv = strip.uv(c.moment(k, fps));
        let to = (x + wide).min(rect.right());
        uv.max.x = uv.min.x + uv.width() * (to - x) / wide;
        mesh.add_rect_with_uv(Rect::from_min_max(pos2(x, rect.top()), pos2(to, rect.bottom())), uv, Color32::WHITE);
        i += 1.0;
    }
    paint.add(mesh);
}

/// Loudness from the bottom up, one column per point.
pub fn wave(paint: &Painter, c: &Clip, pcm: &Pcm, rect: Rect, seen: Rangef, scale: f32, fps: Fps) {
    let peak = |k: f64| c.moment(k, fps) * (SR / PEAK) as f64;
    let color = theme::TEXT.gamma_multiply(0.5);
    let mut mesh = Mesh::default();
    let (from, to) = (rect.left().max(seen.min), rect.right().min(seen.max));
    let mut x = from;
    let mut last = peak(((x - rect.left()) / scale) as f64);
    while x < to {
        let k = ((x - rect.left()) / scale) as f64;
        let k2 = k + 1.0 / scale as f64;
        let next = peak(k2);
        let (a, b) = (last.min(next).max(0.0) as usize, last.max(next).max(0.0) as usize);
        last = next;
        let b = b.clamp(a + 1, pcm.peaks.len().max(a + 1));
        let loud = pcm.peaks.get(a..b).and_then(|s| s.iter().max()).copied().unwrap_or(0);
        // the root lifts quiet sounds, closer to how loud they seem
        let h = (loud as f32 / 255.0 * c.get(Param::Volume, k) * c.fade(k)).clamp(0.0, 1.0).sqrt() * (rect.height() - 1.0);
        let n = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(x, rect.bottom() - h), color);
        mesh.colored_vertex(pos2(x, rect.bottom()), color);
        if n > 0 {
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
        x += 1.0;
    }
    paint.add(mesh);
}
