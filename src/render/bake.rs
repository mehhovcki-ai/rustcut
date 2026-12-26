//! Turns a ready-made animation of a clip into keys, so the graph can change it.
use crate::model::*;
use crate::render::place;

/// Ready-made animations one can turn into keys: they only move, scale, turn or fade the whole clip.
fn plain(p: &Pose) -> bool {
    let same = Pose { shift: p.shift, travel: p.travel, side: p.side, scale: [p.scale[0]; 2], turn: p.turn, alpha: p.alpha, ..Pose::REST };
    *p == same
}

/// The clip with one of its animations written as keys instead, so it can be changed in the graph.
/// It is number `i` of those for `when`. None when keys can not do what the animation does.
pub fn bake(p: &Project, c: &Clip, when: When, i: usize, natural: (f32, f32)) -> Option<Clip> {
    let canvas = (p.w as f32, p.h as f32);
    let tail = p.find(c.id).map_or(0, |(t, i)| p.tracks[t].tail(i));
    let end = c.len + tail;
    let m = c.moves(when).get(i)?;
    // it goes by the music, keys would not
    if m.beat > 0 || m.listen.is_some() {
        return None;
    }
    let only = Clip { anim_loop: vec![], anim_in: vec![], anim_out: vec![], ..c.clone() };
    let mut out = c.clone();
    out.moves_mut(when).remove(i);
    // in and out count from the middle of a frame, keys sit on its start
    let half = if when == When::Loop { 0.0 } else { 0.5 };
    let pose = |t: i64| c.pose(when, i, t as f64 - half, tail, p.fps);
    let len = m.len.min(end);
    let (from, to) = match when {
        When::Loop if m.kind.whole() => (0, end),
        When::Loop => {
            let done = (m.done - m.wait).rem_euclid(m.len);
            (-done, m.len - done)
        }
        When::In => (m.wait.min(end - len), (m.wait + len).min(end)),
        When::Out => ((end - len - m.wait).max(0), (end - m.wait).max(len)),
    };
    if m.kind.info().letters || !(from..=to).all(|t| plain(&pose(t))) {
        return None;
    }
    let anchor = [c.get(Param::AnchorX, 0.0) * 0.5, c.get(Param::AnchorY, 0.0) * 0.5];
    let value = |param: Param, t: i64| {
        let now = only.get(param, t as f64);
        let q = pose(t);
        match param {
            Param::Scale => now * q.scale[0],
            Param::Rotation => now + q.turn,
            Param::Opacity => now * q.alpha.clamp(0.0, 1.0),
            _ if q.shift == [0.0; 2] && q.travel == 0.0 => now,
            _ => {
                let at = place(&only, t as f64, &[q], natural, canvas).at(0.5 + anchor[0], 0.5 + anchor[1]);
                if param == Param::X {
                    (at[0] - anchor[0] * natural.0) / canvas.0 - 0.5
                } else {
                    (at[1] - anchor[1] * natural.1) / canvas.1 - 0.5
                }
            }
        }
    };
    for (param, close) in [(Param::X, 0.001), (Param::Y, 0.001), (Param::Scale, 0.003), (Param::Rotation, 0.1), (Param::Opacity, 0.01)] {
        if (from..=to).all(|t| (value(param, t) - only.get(param, t as f64)).abs() < close * 0.1) {
            continue;
        }
        let old: Vec<i64> = c.params.get(&param).map_or(vec![], |a| a.keys.iter().map(|k| k.t).collect());
        let own = !old.is_empty();
        // keys that are there already get mixed in, for that the whole clip is written anew
        let (low, high) = if own { (0, end) } else { (from, to) };
        // where one movement ends and the next begins there has to be a key
        let mut stops: Vec<i64> = old.into_iter().chain([from, to, low, high]).filter(|t| (low..=high).contains(t)).collect();
        stops.sort();
        stops.dedup();
        let mut keys: Vec<Key> = vec![];
        for w in stops.windows(2) {
            keys.pop();
            keys.extend(fit(&(w[0]..=w[1]).map(|t| value(param, t)).collect::<Vec<_>>(), w[0], m.ease, close));
        }
        let a = out.anim(param);
        a.keys = keys;
        a.after = if when == When::Loop && !own && !m.kind.whole() { After::Loop } else { After::Hold };
    }
    Some(out)
}

/// few keys that come `close` to one value per frame
fn fit(v: &[f32], start: i64, first: Ease, close: f32) -> Vec<Key> {
    let eases: Vec<Ease> = [Ease::Linear, Ease::Hold, first]
        .into_iter()
        .chain(Ease::all().into_iter().filter(|e| !matches!(e, Ease::Bezier(..) | Ease::Steps(_) | Ease::Spring { .. })))
        .collect();
    let mut keys = vec![];
    let mut i = 0;
    while i + 1 < v.len() {
        let fits = |j: usize, e: Ease| {
            let at = |k: usize| v[i] + (v[j] - v[i]) * e.at((k - i) as f32 / (j - i) as f32);
            (i + 1..j).all(|k| (at(k) - v[k]).abs() <= close)
        };
        // the longest way one curve can go, the next frame always works
        let far = (i + 1..v.len()).rev().find_map(|j| Some((j, *eases.iter().find(|e| fits(j, **e))?)));
        let (j, ease) = far.unwrap_or((i + 1, Ease::Linear));
        keys.push(Key { t: start + i as i64, v: v[i], ease });
        i = j;
    }
    keys.push(Key { t: start + i as i64, v: v[i], ease: Ease::InOut });
    keys
}
