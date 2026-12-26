//! Tells the effects that repair shaky or flickering footage what `media::camera_way` found out about it.
use crate::media::{Way, camera_way, steady_turn};
use crate::model::*;
use std::collections::HashMap;
use std::sync::Arc;

/// what the crop of a clip depends on: its file, which part of that is seen, strength, limit, shape
type Key = (usize, [u64; 2], [u32; 3]);

/// the file whose camera these effects go by, for a clip that has them
fn film<'a>(p: &'a Project, c: &Clip) -> Option<&'a Media> {
    p.media_of(c).filter(|m| m.video && !m.still && !m.is_line() && !c.freeze)
}

/// Every file that has to be looked at with `media::camera_way` before these frames can be drawn.
pub fn footage_in(p: &Project, range: (i64, i64)) -> Vec<&Media> {
    let mut all: Vec<&Media> = vec![];
    for (_, track, i) in super::people::with_effect(p, range, EffectKind::knows_footage) {
        all.extend(film(p, &track.clips[i]).filter(|m| !all.iter().any(|a| a.path == m.path)));
    }
    all
}

#[derive(Default)]
pub(super) struct Steady {
    /// how much larger a clip has to be, and which part of the repair fits then. The same for all of its frames, else it would breathe
    crops: HashMap<Id, (Key, (f32, f32))>,
}

impl Steady {
    /// Fill in what these effects have to know at frame `t` of clip `i`. False while somebody still looks at the file, the effect
    /// is left out until then. `wait` stays for it.
    pub fn tell(&mut self, p: &Project, track: &Track, i: usize, t: f64, effects: &mut Vec<EffectNow>, wait: bool) -> bool {
        if !effects.iter().any(|e| e.kind.knows_footage()) {
            return true;
        }
        let c = &track.clips[i];
        let film = film(p, c);
        let way = film.and_then(|m| camera_way(m, wait));
        let known = way.is_some() || film.is_none_or(|m| crate::media::camera_progress(&m.path) == Some(Err(())));
        effects.retain_mut(|e| {
            if !e.kind.knows_footage() {
                return true;
            }
            let (Some(way), Some(m)) = (&way, film) else { return false };
            let secs = c.source_at(t, p.fps);
            if e.kind.key == "deflicker" {
                e.turn[0] = way.even_light(secs);
                return true;
            }
            let (amount, aspect) = (e.get("amount"), m.w as f32 / m.h.max(1) as f32);
            let (zoom, part) = self.crop(p, track, i, way, [amount, 1.0 + e.get("most"), aspect]);
            e.turn = steady_turn(way.fix(secs, amount).map(|v| v * part), zoom);
            true
        });
        known
    }

    fn crop(&mut self, p: &Project, track: &Track, i: usize, way: &Arc<Way>, set: [f32; 3]) -> (f32, f32) {
        let c = &track.clips[i];
        // transitions show a little more of the file at both ends
        let ends = [-track.lead(i), c.len + track.tail(i)].map(|k| c.source_at(k as f64, p.fps));
        let (from, to) = c.part(p.fps);
        let [from, to] = [from.min(ends[0]).min(ends[1]), to.max(ends[0]).max(ends[1])];
        let key = (Arc::as_ptr(way) as usize, [from.to_bits(), to.to_bits()], set.map(f32::to_bits));
        if let Some((_, crop)) = self.crops.get(&c.id).filter(|k| k.0 == key) {
            return *crop;
        }
        let crop = way.crop(from, to, set[0], set[1], set[2]);
        // clips of timelines inside come by as well, so nobody knows here which ones are still used
        if self.crops.len() > 500 {
            self.crops.clear();
        }
        self.crops.insert(c.id, (key, crop));
        crop
    }
}
