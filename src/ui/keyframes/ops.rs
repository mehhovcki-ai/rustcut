//! What can be done to keyframes, without any drawing. All of it keeps the keys of a value sorted, one per frame.
use crate::model::*;
use std::collections::BTreeSet;
use std::sync::Arc;

/// keys by clip, value and frame in the clip
pub type Sel = BTreeSet<(Id, Slot, i64)>;

#[derive(Clone, Debug, PartialEq)]
pub struct Copied {
    /// which of the copied clips it came from
    nth: usize,
    /// that clip, to find the same value on another one
    from: Arc<Clip>,
    slot: Slot,
    /// `t` counts from the first copied key
    key: Key,
}

impl Copied {
    pub fn can_add(&self) -> bool {
        self.slot != Slot::Clip(Param::Time) && matches!(self.slot.kind(), ValueKind::Number | ValueKind::Angle | ValueKind::Point)
    }
}

/// a clip that may be changed
pub fn open(p: &mut Project, id: Id) -> Option<&mut Clip> {
    let (t, i) = p.find(id)?;
    let track = &mut p.tracks[t];
    if track.lock { None } else { Some(&mut track.clips[i]) }
}

/// the values that do something on this clip
pub fn values(p: &Project, id: Id) -> Vec<Slot> {
    let Some((t, i)) = p.find(id) else { return vec![] };
    let video = p.tracks[t].kind == TrackKind::Video;
    let c = &p.tracks[t].clips[i];
    let (picture, sound) = match &c.kind {
        k if k.drawn() => (true, false),
        _ => p.media_of(c).map_or((video, !video), |m| (video && m.video, m.audio)),
    };
    let text = |p: &Param| match &c.kind {
        Kind::Text(s) => *p != Param::BackR || s.back.is_some(),
        _ => false,
    };
    // one cannot see a controller, only where it is
    let seen = |v: &Param| c.kind != Kind::Controller || Param::PICTURE[..4].contains(v);
    let own = Param::PICTURE.into_iter().filter(|v| picture && seen(v)).chain(Param::TEXT_ROWS.into_iter().filter(text));
    let effects = c.picture_slots().into_iter().filter(|_| picture);
    let time = p.media_of(c).filter(|m| !m.still).map(|_| Param::Time);
    let heard = c.sound_effects.iter().filter(|_| sound).flat_map(|e| e.slots());
    let sound = Param::SOUND.into_iter().filter(|_| sound);
    let visual = Param::VISUAL_ROWS.into_iter().filter(|_| matches!(c.kind, Kind::Visual(_)));
    own.chain(visual).chain(time).chain(sound).map(Slot::Clip).chain(effects).chain(heard).collect()
}

/// Take the `old` frames out and put `new` in. A new key replaces the one that stood on its frame.
pub fn replace(a: &mut Anim, old: &BTreeSet<i64>, new: &[Key]) {
    let taken: BTreeSet<i64> = new.iter().map(|k| k.t).collect();
    let last = a.keys.last().copied();
    a.keys.retain(|k| !old.contains(&k.t) && !taken.contains(&k.t));
    a.keys.extend(new);
    a.keys.sort_by_key(|k| k.t);
    a.keys.dedup_by_key(|k| k.t);
    if let (true, Some(k)) = (a.keys.is_empty(), last) {
        a.v = k.v;
    }
}

/// add a key that goes on the way the one before it did
pub fn add(a: &mut Anim, t: i64, v: f32) {
    match a.keys.binary_search_by_key(&t, |k| k.t) {
        Ok(i) => a.keys[i].v = v,
        Err(i) => {
            let ease = i.checked_sub(1).map_or(Ease::InOut, |i| a.keys[i].ease);
            a.keys.insert(i, Key { t, v, ease });
        }
    }
}

/// Change the selected keys, value by value, and return where they are now. `f` sees frames of the timeline.
pub fn remap(p: &mut Project, sel: &Sel, copy: bool, mut f: impl FnMut(Slot, &mut Vec<Key>)) -> Sel {
    let all: Vec<_> = sel.iter().copied().collect();
    let mut out = Sel::new();
    for group in all.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        let (id, slot, _) = group[0];
        let Some(c) = open(p, id) else {
            out.extend(group);
            continue;
        };
        let start = c.start;
        let old: BTreeSet<i64> = group.iter().map(|k| k.2).collect();
        // the parts of a colour go together
        for part in slot.parts() {
            if c.anim_at(part).is_none() {
                continue;
            }
            let Some(a) = c.anim_mut(part) else { continue };
            let mut keys: Vec<Key> = a.keys.iter().filter(|k| old.contains(&k.t)).copied().collect();
            if keys.is_empty() {
                continue;
            }
            keys.iter_mut().for_each(|k| k.t += start);
            f(slot, &mut keys);
            keys.iter_mut().for_each(|k| k.t -= start);
            out.extend(keys.iter().map(|k| (id, slot, k.t)));
            replace(a, if copy { const { &BTreeSet::new() } } else { &old }, &keys);
        }
    }
    out
}

/// first and last selected frame on the timeline
pub fn span(p: &Project, sel: &Sel) -> Option<(i64, i64)> {
    let t = || sel.iter().filter_map(|k| Some(p.clip(k.0)?.start + k.2));
    Some((t().min()?, t().max()?))
}

/// `dv` is in the numbers shown on screen, so different values move by the same distance
pub fn shift(p: &mut Project, sel: &Sel, copy: bool, dt: i64, dv: f32) -> Sel {
    remap(p, sel, copy, |slot, keys| {
        let i = slot.info();
        for k in keys {
            k.t += dt;
            if dv != 0.0 {
                k.v = (k.v + dv / i.show).clamp(i.min, i.max);
            }
        }
    })
}

/// Move the left or right edge of the selection to `to`, the other edge stays. Squeezing never merges two keys.
pub fn stretch(p: &mut Project, sel: &Sel, left: bool, to: i64) -> Sel {
    let Some((lo, hi)) = span(p, sel).filter(|s| s.0 < s.1) else { return sel.clone() };
    let all: Vec<_> = sel.iter().map(|k| (k.0, k.1)).collect();
    let room = all.chunk_by(|a, b| a == b).map(|g| g.len() as i64 - 1).max().unwrap_or(0).max(1);
    let (still, from, to) = if left { (hi, lo, to.min(hi - room)) } else { (lo, hi, to.max(lo + room)) };
    let (by, end) = ((to - still) as f64 / (from - still) as f64, still.max(to));
    remap(p, sel, false, |_, keys| {
        for i in 0..keys.len() {
            let t = still + ((keys[i].t - still) as f64 * by).round() as i64;
            keys[i].t = if i > 0 { t.max(keys[i - 1].t + 1) } else { t };
        }
        let mut wall = end + 1;
        for k in keys.iter_mut().rev() {
            k.t = k.t.min(wall - 1);
            wall = k.t;
        }
    })
}

/// play the selected keys backwards
pub fn reverse(p: &mut Project, sel: &Sel) -> Sel {
    let Some((lo, hi)) = span(p, sel) else { return sel.clone() };
    remap(p, sel, false, |_, keys| {
        // an ease belongs to the way after its key, so it moves to the other end of that way
        let last = keys.last().map_or(Ease::Linear, |k| k.ease);
        let ways: Vec<Ease> = keys.iter().rev().skip(1).map(|k| mirror(k.ease)).chain([last]).collect();
        keys.reverse();
        for (k, ease) in keys.iter_mut().zip(ways) {
            (k.t, k.ease) = (lo + hi - k.t, ease);
        }
    })
}

fn mirror(e: Ease) -> Ease {
    match e {
        Ease::In => Ease::Out,
        Ease::Out => Ease::In,
        Ease::Curve(c, Dir::In) => Ease::Curve(c, Dir::Out),
        Ease::Curve(c, Dir::Out) => Ease::Curve(c, Dir::In),
        Ease::Bezier(x1, y1, x2, y2) => Ease::Bezier(1.0 - x2, 1.0 - y2, 1.0 - x1, 1.0 - y1),
        e => e,
    }
}

/// the first selected key of every value lands on `head`
pub fn align(p: &mut Project, sel: &Sel, head: i64) -> Sel {
    remap(p, sel, false, |_, keys| {
        let d = head - keys[0].t;
        keys.iter_mut().for_each(|k| k.t += d);
    })
}

/// The keys of one clip after those of another: its first key comes `by` frames later for everybody before it in line.
/// Counted from the start of the clips, so doing it again with another number does not add up.
pub fn stagger(p: &mut Project, sel: &Sel, by: i64, order: Order) -> Sel {
    let mut first: std::collections::BTreeMap<Id, i64> = Default::default();
    sel.iter().for_each(|k| _ = first.entry(k.0).and_modify(|t| *t = k.2.min(*t)).or_insert(k.2));
    let Some(from) = first.values().min().copied() else { return Sel::new() };
    let line = p.in_line(&first.keys().copied().collect(), order);
    let mut out = Sel::new();
    for (id, t) in first {
        let mine: Sel = sel.iter().filter(|k| k.0 == id).copied().collect();
        let d = from + line.get(&id).unwrap_or(&0) * by - t;
        out.extend(remap(p, &mine, false, |_, keys| keys.iter_mut().for_each(|k| k.t += d)));
    }
    out
}

pub fn delete(p: &mut Project, sel: &Sel) {
    remap(p, sel, false, |_, keys| keys.clear());
}

pub fn set_ease(p: &mut Project, sel: &Sel, ease: Ease) {
    remap(p, sel, false, |_, keys| keys.iter_mut().for_each(|k| k.ease = ease));
}

pub fn copy(p: &Project, clips: &[Id], sel: &Sel) -> Vec<Copied> {
    let Some((first, _)) = span(p, sel) else { return vec![] };
    let used: Vec<Id> = clips.iter().copied().filter(|id| sel.iter().any(|k| k.0 == *id)).collect();
    let from: Vec<Arc<Clip>> = used.iter().filter_map(|id| p.clip(*id)).map(|c| Arc::new(c.clone())).collect();
    let mut out = vec![];
    for &(id, slot, t) in sel {
        let Some((nth, c)) = from.iter().enumerate().find(|c| c.1.id == id) else { continue };
        for slot in slot.parts() {
            let key = c.anim_at(slot).and_then(|a| a.keys.iter().find(|k| k.t == t));
            out.extend(key.map(|k| Copied { nth, from: c.clone(), slot, key: Key { t: t + c.start - first, ..*k } }));
        }
    }
    out
}

/// Keys of one clip go into all of `clips`, keys of several clips into the same number of them.
/// Those of an effect go to the same effect, when there is one. When adding, each key is an offset from
/// the value on its destination frame. Read them all before inserting any keys into that curve.
pub fn paste(p: &mut Project, clips: &[Id], from: &[Copied], head: i64, add: bool) -> Sel {
    let one = from.iter().all(|k| k.nth == 0);
    let mut out = Sel::new();
    for (i, &id) in clips.iter().enumerate() {
        let can = values(p, id);
        let Some(c) = open(p, id) else { continue };
        for slot in can {
            for part in slot.parts() {
                let mine = from.iter().filter(|k| k.nth == if one { 0 } else { i } && c.like(&k.from, k.slot) == Some(part));
                let keys: Vec<Key> = mine
                    .map(|k| {
                        let t = k.key.t + head - c.start;
                        let mut v = k.key.v;
                        if add && k.can_add() {
                            let info = part.info();
                            v = (v + c.get(part, t as f64)).clamp(info.min, info.max);
                        }
                        Key { t, v, ..k.key }
                    })
                    .collect();
                // anim_mut creates a value. In particular an empty source-time curve used to block Reverse.
                if !keys.is_empty()
                    && let Some(a) = c.anim_mut(part)
                {
                    out.extend(keys.iter().map(|k| (id, slot, k.t)));
                    replace(a, &BTreeSet::new(), &keys);
                }
            }
        }
    }
    out
}

/// Start with a key at frame `t`, or go back to a value that stands still.
pub fn watch(c: &mut Clip, slot: Slot, t: i64) {
    let on = c.anim_at(slot).is_some_and(|a| !a.keys.is_empty());
    for s in slot.parts() {
        let v = c.get(s, t as f64);
        let Some(a) = c.anim_mut(s) else { continue };
        if on { (a.v, a.keys) = (v, vec![]) } else { add(a, t, v) }
    }
}

/// a key at frame `t` that changes nothing yet, or without `on` none
pub fn key(c: &mut Clip, slot: Slot, t: i64, on: bool) {
    for s in slot.parts() {
        let v = c.get(s, t as f64);
        let Some(a) = c.anim_mut(s) else { continue };
        if on { add(a, t, v) } else { replace(a, &[t].into(), &[]) }
    }
}

/// the value at frame `t`, with a key when it has keys
pub fn put(c: &mut Clip, slot: Slot, t: i64, v: f32) {
    if let Some(a) = c.anim_mut(slot) {
        if a.keys.is_empty() { a.v = v } else { add(a, t, v) }
    }
}

/// Turn the page when the playhead is on the clip but not in view: `at` and `len` count from the start of the clip.
pub fn page(scroll: f64, wide: f64, at: f64, len: f64) -> f64 {
    let seen = (scroll..=scroll + wide).contains(&at);
    if seen || !(0.0..=len).contains(&at) {
        scroll
    } else if at < scroll {
        at - wide * 0.9
    } else {
        at - wide * 0.1
    }
}

/// the target closest to `t`, not further away than `reach` frames
pub fn snap(t: f64, targets: impl Iterator<Item = i64>, reach: f64) -> Option<i64> {
    let far = |x: &i64| (*x as f64 - t).abs();
    targets.filter(|x| far(x) <= reach).min_by(|a, b| far(a).total_cmp(&far(b)))
}

/// the Bezier curve closest to an ease, exact for the plain ones
pub fn as_bezier(e: Ease) -> [f32; 4] {
    match e {
        Ease::Bezier(x1, y1, x2, y2) => return [x1, y1, x2, y2],
        Ease::Hold => return [1.0, 0.0, 1.0, 0.0],
        _ => {}
    }
    // with x1 and x2 at a third and two thirds only y1 and y2 are open: least squares
    let (mut aa, mut ab, mut bb, mut ar, mut br) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for i in 1..16 {
        let t = i as f32 / 16.0;
        let (a, b, r) = (3.0 * (1.0 - t) * (1.0 - t) * t, 3.0 * (1.0 - t) * t * t, e.at(t) - t * t * t);
        aa += a * a;
        ab += a * b;
        bb += b * b;
        ar += a * r;
        br += b * r;
    }
    let d = aa * bb - ab * ab;
    [1.0 / 3.0, ((ar * bb - br * ab) / d).clamp(-3.0, 4.0), 2.0 / 3.0, ((br * aa - ar * ab) / d).clamp(-3.0, 4.0)]
}

/// Where the handle after (`out`) or before key `i` is: frame and value. None without a way to shape there.
pub fn handle(a: &Anim, i: usize, out: bool) -> Option<(f64, f32)> {
    let i = if out { i } else { i.checked_sub(1)? };
    let (k, next) = (a.keys.get(i)?, a.keys.get(i + 1)?);
    let [x1, y1, x2, y2] = as_bezier(k.ease);
    let (x, y) = if out { (x1, y1) } else { (x2, y2) };
    let (dt, dv) = ((next.t - k.t) as f64, next.v - k.v);
    (dv != 0.0).then(|| (k.t as f64 + x as f64 * dt, k.v + y * dv))
}

/// value per frame of the line from key `i` to its handle, None when it stands upright
fn slope(a: &Anim, i: usize, out: bool) -> Option<f32> {
    let (t, v) = handle(a, i, out)?;
    let k = a.keys[i];
    let dt = (t - k.t as f64) as f32;
    (dt.abs() > 1e-3).then(|| (v - k.v) / dt)
}

/// Put a handle somewhere else. Two handles in one line stay in one line, unless `alone`.
pub fn bend(a: &mut Anim, i: usize, out: bool, t: f64, v: f32, alone: bool) {
    if handle(a, i, out).is_none() {
        return;
    }
    let bezier = |a: &Anim, i: usize| matches!(a.keys[i].ease, Ease::Bezier(..));
    let line = !alone
        && i > 0
        && bezier(a, i)
        && bezier(a, i - 1)
        && match (slope(a, i, true), slope(a, i, false)) {
            (Some(x), Some(y)) => (x - y).abs() <= 0.02 * x.abs().max(y.abs()) + 1e-6,
            _ => false,
        };
    let put = |a: &mut Anim, out: bool, t: Option<f64>, v: &dyn Fn(f32) -> f32| {
        let i = if out { i } else { i - 1 };
        let (k, next) = (a.keys[i], a.keys[i + 1]);
        let (dt, dv) = ((next.t - k.t) as f64, next.v - k.v);
        let mut b = as_bezier(k.ease);
        let at = if out { 0 } else { 2 };
        if let Some(t) = t {
            b[at] = (((t - k.t as f64) / dt) as f32).clamp(0.0, 1.0);
        }
        let frames = b[at] * dt as f32 - if out { 0.0 } else { dt as f32 };
        b[at + 1] = ((v(frames) - k.v) / dv).clamp(-3.0, 4.0);
        a.keys[i].ease = Ease::Bezier(b[0], b[1], b[2], b[3]);
    };
    put(a, out, Some(t), &|_| v);
    if let (true, Some(s)) = (line, slope(a, i, out)) {
        let here = a.keys[i].v;
        put(a, !out, None, &|frames| here + s * frames);
    }
}

/// Frames past the last key where the keys come around again, inside `from..to`.
pub fn echoes(a: &Anim, from: i64, to: i64) -> Vec<i64> {
    let [first, .., last] = &a.keys[..] else { return vec![] };
    let len = last.t - first.t;
    if len <= 0 {
        return vec![];
    }
    let rounds = match a.after {
        After::Loop | After::PingPong => i64::MAX,
        After::Times(n) => n as i64 - 1,
        _ => 0,
    };
    let start = ((from - last.t) / len).max(0);
    let end = ((to - last.t).max(0) / len + 1).min(rounds);
    let mut out = vec![];
    for n in start..end {
        let base = last.t + n * len;
        let back = a.after == After::PingPong && n % 2 == 0;
        out.extend(a.keys.iter().map(|k| base + if back { last.t - k.t } else { k.t - first.t }));
    }
    out.retain(|t| *t > last.t && (from..=to).contains(t));
    out.sort();
    out.dedup();
    out
}

/// frames between two labels of a ruler, at least `px` pixels apart
pub fn ruler_step(scale: f32, fps: i64, px: f32) -> i64 {
    let frames = (1..fps).filter(|f| fps % f == 0);
    let seconds = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800, 3600].map(|s| s * fps);
    frames.chain(seconds).find(|f| *f as f32 * scale >= px).unwrap_or(36000 * fps)
}

/// 1, 2 or 5 times a power of ten, at least `min`
pub fn value_step(min: f32) -> f32 {
    let ten = 10f32.powf(min.max(1e-6).log10().floor());
    [1.0, 2.0, 5.0, 10.0].map(|k| k * ten).into_iter().find(|s| *s >= min).unwrap_or(ten * 10.0)
}

/// "2s" on whole seconds, "15f" between them
pub fn frame_name(t: i64, fps: i64) -> String {
    let (sign, t) = (if t < 0 { "-" } else { "" }, t.abs());
    if t % fps == 0 { format!("{sign}{}s", t / fps) } else { format!("{sign}{}f", t % fps) }
}

/// "2s 15f"
pub fn time_name(t: i64, fps: i64) -> String {
    format!("{}{}s {}f", if t < 0 { "-" } else { "" }, t.abs() / fps, t.abs() % fps)
}
