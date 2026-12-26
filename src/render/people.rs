//! Tells "No background" where people are in the picture of a clip, and `media::people_wanted` which pictures it needs.
use crate::media::{Seen, people_at};
use crate::model::*;
use crate::render::layout::pick;
use std::sync::Arc;

/// Everything in the project that needs to know where people are, for `media::people_wanted`: its file, the part of that, and which
/// moment of it frame `head` shows. Only clips that are seen in these frames, and in compound clips all of them.
pub fn people_in(p: &Project, head: i64, (from, to): (i64, i64)) -> Vec<(&Media, (f64, f64), Option<f64>)> {
    let mut out = vec![];
    for (open, track, i) in with_effect(p, (from, to), EffectKind::finds_people) {
        let c = &track.clips[i];
        if let Some(m) = p.film_of(c) {
            let now = (open && (c.start..c.end()).contains(&head)).then(|| c.source_at((head - c.start) as f64, p.fps));
            out.push((m, track.part_shown(i, m, p.fps), now));
        }
    }
    out
}

/// The clips with an effect of this kind that are seen in these frames of the open timeline, and all of those in others: whether it
/// lies in the open one, its track and its place there.
pub(super) fn with_effect(p: &Project, (from, to): (i64, i64), kind: fn(&EffectKind) -> bool) -> Vec<(bool, &Track, usize)> {
    let open = p.tracks.len();
    let all = p.all_tracks().enumerate().flat_map(|(n, t)| (0..t.clips.len()).map(move |i| (n < open, t, i)));
    all.filter(|(open, t, i)| {
        let c = &t.clips[*i];
        let on = |e: &VisualEffect| !e.off && e.kind().is_some_and(kind);
        !c.off && (!open || c.end() + t.tail(*i) > from && c.start - t.lead(*i) < to) && c.effects.iter().any(on)
    })
    .collect()
}

/// Fill in where people are at frame `k` of clip `i`, and put these effects before all others: they go by the picture as it is in
/// its file. False when nobody has looked at that picture yet, it stays as it is until then.
/// Nothing waits here: that can take minutes, and small pictures of the project are drawn on the way. An export has looked at all of it
/// before (`export::run`).
pub(super) fn tell(p: &Project, track: &Track, i: usize, k: i64, effects: &mut Vec<EffectNow>) -> bool {
    if !effects.iter().any(|e| e.kind.finds_people()) {
        return true;
    }
    let (mut first, rest): (Vec<_>, Vec<_>) = std::mem::take(effects).into_iter().partition(|e| e.kind.finds_people());
    *effects = rest;
    let c = &track.clips[i];
    let Some(m) = p.film_of(c) else { return true };
    let part = track.part_shown(i, m, p.fps);
    let now = c.source_at(k as f64, p.fps);
    let now = if m.loops && m.dur > 0.0 { now.rem_euclid(m.dur) } else { now };
    let mut lines = match people_at(m, now, part) {
        Seen::Here(l) => l,
        // an empty clip would only look broken, the panel says what is wrong
        Seen::Nobody => return true,
        Seen::NotYet => return false,
    };
    // a picture between two of the file, so its edges are between theirs
    if let Some((x, _)) = pick(p, c, m, (p.w, p.h), k, u32::MAX).mix
        && let Seen::Here(next) = people_at(m, now + 1.0 / m.fps.max(1.0), part)
        && next.at.len() == lines.at.len()
    {
        let mix = |(a, b): (&[u16; 2], &[u16; 2])| std::array::from_fn(|i| half(unhalf(a[i]) * (1.0 - x) + unhalf(b[i]) * x));
        lines = Arc::new(People { at: lines.at.iter().zip(&next.at).map(mix).collect(), ..*lines });
    }
    for e in &mut first {
        e.turn = [c.flip_h as u8 as f32, c.flip_v as u8 as f32, 0.0, 0.0];
        e.people = Some(lines.clone());
    }
    effects.splice(..0, first);
    true
}
