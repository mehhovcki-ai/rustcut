//! Follows something through the pictures of a file, from one where somebody marked it, forwards and backwards. The tracker itself is
//! in tracker.rs. Something that finds faces by itself would only have to make a `Marked`.
use crate::media::tracker::{Grey, Tracker, Views};
use crate::media::*;
use crate::model::plane::{corners, onto};
use crate::model::*;
use std::collections::BTreeMap;
use std::io::Read;
use std::ops::Range;
use std::process::Stdio;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, sync_channel};

/// Here it is: a picture of the file, and the corners of the thing in it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Marked {
    pub n: i64,
    pub at: Quad,
}

/// What to do.
#[derive(Clone)]
pub struct Chase {
    pub mark: Marked,
    pub flat: bool,
    /// the pictures that are of interest
    pub range: Range<i64>,
    /// Where it was thought to be before somebody put it right. Pictures somebody marked by hand stay as they are, and once both
    /// agree again the rest does too.
    pub old: Option<(std::sync::Arc<Trail>, std::collections::BTreeSet<i64>)>,
}

/// How far it is, and the way to stop it.
#[derive(Default)]
pub struct Watch {
    stop: AtomicBool,
    seen: Mutex<BTreeMap<i64, Sight>>,
}

impl Watch {
    /// what was found until then stays
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
    #[cfg(test)]
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    pub fn count(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
    pub fn spot(&self, n: i64) -> Option<Sight> {
        self.seen.lock().unwrap().get(&n).copied()
    }
    pub fn spots(&self) -> Vec<(i64, Sight)> {
        self.seen.lock().unwrap().iter().map(|(n, s)| (*n, *s)).collect()
    }
}

/// The thing has about this many pixels along each side when it is looked at. Large ones are not found any better with more.
const SIDE: f32 = 120.0;
/// it may be hidden for so many seconds
const HIDDEN: f64 = 3.0;
/// bytes of pictures that are kept to go through them backwards
const KEEP: usize = 100 << 20;
/// below this the last pictures before it is lost are no good any more
const WEAK: f32 = 0.45;

fn spec(m: &Media, size: f32) -> Spec {
    // the least is for things that fill the picture
    let k = (SIDE / (size * m.h as f32).max(1.0)).max(270.0 / m.h as f32).min(1.0);
    let even = |x: u32| ((x as f32 * k / 2.0).round() as u32 * 2).max(16);
    Spec {
        path: m.path.clone(),
        src_in: 0.0,
        speed: 1.0,
        fps: Fps::nearest(m.fps),
        reverse: None,
        hold: false,
        still: false,
        w: even(m.w),
        h: even(m.h),
        alpha: false,
        hdr: m.hdr,
        matrix: m.matrix.clone(),
        vcodec: m.vcodec.clone(),
        dur: m.dur,
    }
}

/// Pictures `from..to` one after the other, each into `each` until that has enough.
fn read(s: &Spec, range: Range<i64>, mut each: impl FnMut(i64, Vec<u8>) -> bool) -> bool {
    if range.is_empty() {
        return true;
    }
    let mut c = s.filtered(ffmpeg(), range.start, false, None, ":out_range=pc,format=gray");
    c.args(["-frames:v", &(range.end - range.start).to_string(), "-f", "rawvideo", "pipe:1"]);
    let Ok(mut child) = gentle(c).stdout(Stdio::piped()).spawn() else { return false };
    let mut pipe = child.stdout.take().unwrap();
    let mut some = false;
    for n in range {
        let mut data = vec![0u8; (s.w * s.h) as usize];
        if pipe.read_exact(&mut data).is_err() || !each(n, data) {
            break;
        }
        some = true;
    }
    let _ = child.kill();
    let _ = child.wait();
    some
}

/// The pictures after `n`, or those before it with the last one first, made ready while the ones before are looked at.
fn pictures(s: Spec, n: i64, range: Range<i64>, back: bool) -> Receiver<(i64, Views)> {
    let (tx, rx) = sync_channel(4);
    std::thread::spawn(move || {
        let views = |data: Vec<u8>| Views::new(Grey::new(s.w as usize, s.h as usize, data.into_iter().map(|v| v as f32).collect()));
        if !back {
            read(&s, n..range.end, |n, data| tx.send((n, views(data))).is_ok());
            return;
        }
        let part = (KEEP / (s.w * s.h) as usize).clamp(8, 240) as i64;
        let mut end = n + 1;
        while end > range.start {
            let start = (end - part).max(range.start);
            let mut all = vec![];
            read(&s, start..end, |n, data| {
                all.push((n, data));
                true
            });
            if all.is_empty() || all.into_iter().rev().any(|(n, data)| tx.send((n, views(data))).is_err()) {
                return;
            }
            end = start;
        }
    });
    rx
}

fn apart(a: &Quad, b: &Quad, aspect: f32) -> f32 {
    (0..4).map(|i| ((a[i][0] - b[i][0]) * aspect).hypot(a[i][1] - b[i][1])).fold(0.0, f32::max)
}

/// One direction. False when the file could not be read at all.
fn chase(m: &Media, c: &Chase, back: bool, watch: &Watch) -> bool {
    let aspect = m.w as f32 / m.h.max(1) as f32;
    let heights = |q: &Quad| q.map(|p| [p[0] * aspect, p[1]]);
    let s = spec(m, about_quad(&heights(&c.mark.at)).1);
    let size = [s.w as f64, s.h as f64];
    let pixels = |q: &Quad| q.map(|p| [0, 1].map(|i| (p[i] as f64 + 0.5) * size[i]));
    // what somebody marked by hand is right
    let mut range = c.range.clone();
    if let Some((_, hand)) = &c.old {
        if let Some(n) = hand.range(c.mark.n + 1..).next() {
            range.end = range.end.min(*n);
        }
        if let Some(n) = hand.range(..c.mark.n).next_back() {
            range.start = range.start.max(*n + 1);
        }
    }
    let old = |n: i64| c.old.as_ref().and_then(|o| o.0.get(n)).filter(|s| s.sure > 0.0);
    // so far it was off
    let off = old(c.mark.n).map_or(0.0, |s| apart(&s.at, &c.mark.at, aspect));
    let all = pictures(s.clone(), c.mark.n, range, back);
    let Ok((_, first)) = all.recv() else { return false };
    let Some(on) = onto(&pixels(&c.mark.at)) else { return false };
    let mut tracker = Tracker::new(first, on, c.flat);
    let most = (HIDDEN * s.fps.f64()).ceil() as usize;
    let (mut gone, mut same) = (0, 0);
    let mut way: Vec<(i64, f32)> = vec![];
    for (n, pic) in all {
        if watch.stop.load(Ordering::Relaxed) {
            break;
        }
        let seen = tracker.step(pic);
        let at = corners(&seen.m).map(|p| [0, 1].map(|i| (p[i] / size[i] - 0.5) as f32));
        let spot = Sight { at, sure: seen.sure as f32 };
        let mut spots = watch.seen.lock().unwrap();
        if spot.sure == 0.0 && gone == 0 {
            // the last ones before that were half on something else already
            for (n, _) in way.iter().rev().take_while(|w| w.1 < WEAK) {
                spots.entry(*n).and_modify(|s| s.sure = 0.0);
            }
        }
        spots.insert(n, spot);
        way.push((n, spot.sure));
        gone = if spot.sure == 0.0 { gone + 1 } else { 0 };
        let agrees = |o: &Sight| spot.sure > DOUBTFUL && o.sure > DOUBTFUL && apart(&o.at, &spot.at, aspect) < (off * 0.15).max(1e-3);
        same = if old(n).is_some_and(agrees) { same + 1 } else { 0 };
        if gone > most || same >= 6 {
            break;
        }
    }
    true
}

/// Follow it both ways at once. An error when the file can not be read, a trail that ends early when it was lost.
pub fn follow_thing(m: &Media, c: &Chase, watch: &Watch) -> Result<Trail, String> {
    watch.seen.lock().unwrap().insert(c.mark.n, Sight { at: c.mark.at, sure: 1.0 });
    let good = std::thread::scope(|t| {
        let back = t.spawn(|| c.mark.n <= c.range.start || chase(m, c, true, watch));
        let good = chase(m, c, false, watch);
        back.join().unwrap_or(false) && good
    });
    if !good {
        return Err(tf!("{} could not be read", m.name));
    }
    let new = watch.seen.lock().unwrap().clone();
    Ok(joined(c, new, Fps::nearest(m.fps)))
}

/// What was found, together with what is still right of before.
fn joined(c: &Chase, new: BTreeMap<i64, Sight>, fps: Fps) -> Trail {
    let mut all = new;
    if let Some((old, hand)) = &c.old {
        let (first, last) = (*all.keys().next().unwrap_or(&c.mark.n), *all.keys().next_back().unwrap_or(&c.mark.n));
        let lost = |n: i64| all.get(&n).is_none_or(|s| s.sure == 0.0);
        // Up to the next place somebody marked, what was there before is wrong when it was lost on the way
        let from = if lost(last) { hand.range(last + 1..).next().copied().unwrap_or(i64::MAX) } else { last + 1 };
        let to = if lost(first) { hand.range(..first).next_back().map_or(i64::MIN, |n| n + 1) } else { first };
        let keep = (old.first..).zip(&old.spots).filter(|(n, _)| *n >= from || *n < to);
        let keep: Vec<_> = keep.map(|(n, s)| (n, *s)).collect();
        all.extend(keep);
    }
    // nothing is known at the ends where it was not seen any more
    let seen = |s: &Sight| s.sure > 0.0;
    let first = all.iter().find(|s| seen(s.1)).map_or(c.mark.n, |s| *s.0);
    let last = all.iter().rev().find(|s| seen(s.1)).map_or(c.mark.n, |s| *s.0);
    let gap = Sight { at: c.mark.at, sure: 0.0 };
    let mut trail = Trail { fps, first, spots: (first..=last).map(|n| all.get(&n).copied().unwrap_or(gap)).collect() };
    trail.fill_gaps();
    trail
}
