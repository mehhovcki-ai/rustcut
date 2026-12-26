use crate::media::reader::Reader;
use crate::media::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// All open decoders, by the clip they belong to, plus recent frames so scrubbing back is instant.
#[derive(Default)]
pub struct Pool {
    pub(crate) streams: HashMap<u64, Stream>,
    /// The same still can be layered repeatedly, often alternating preview and output sizes.
    /// Keep a small, bounded set even when no video frames are being cached.
    stills: VecDeque<(Spec, std::time::SystemTime, u64, Arc<Frame>)>,
    /// by source and frame number in the source, so both directions share them
    pub(super) recent: HashMap<(u64, i64), Arc<Frame>>,
    order: VecDeque<(u64, i64)>,
    pub(super) bytes: usize,
    /// bytes of recent frames to keep, 0 for exports
    pub keep: usize,
    pub ahead: usize,
    /// How far each picture is from the one before while playing: 1 forwards, -1 backwards, 4 shows every
    /// fourth. 0 stands still.
    pub step: i64,
    /// Pictures the next clip goes on by for one on the timeline, None for one. Only to guess how far ahead to start.
    pub rate: Option<f64>,
    /// seconds until a new decoder has its first frame, as seen lately, forwards and backwards
    delay: [Option<f64>; 2],
    /// small copies to show while the real picture is on its way. An export never gets any.
    proxies: Option<Proxies>,
    /// play them at normal speed too
    only_proxies: bool,
    reader: Option<Reader>,
    /// which picture each clip should show while nothing plays, since when, and whether all was still before that
    rest: HashMap<u64, ((u64, i64), Instant, bool)>,
    /// the newest of those
    moved: Option<(Instant, bool)>,
    /// How many of the pictures of a file come too late at normal speed, 0 to 1, and when that was too many.
    pub(super) late: HashMap<PathBuf, (f32, Option<Instant>)>,
}

/// The playhead has to stand still this long before a decoder starts, as long as there is a proxy to show.
const REST: Duration = Duration::from_millis(80);

/// a decoder numbers its frames in the order they are shown, backwards that is down from here
const FAR: i64 = 1 << 40;

/// set in the number of a clip for its second decoder
const AGAIN: u64 = 1 << 63;
/// set for the picture its transition goes by
pub const GUIDE: u64 = 1 << 62;
/// Set for the texture of an earlier picture of a clip, which number of it stands above `SLOT`. Such a clip has only one
/// decoder, what it showed before is among the recent frames.
pub const OLDER: u64 = 1 << 61;
pub const SLOT: u32 = 48;

/// Which decoder a frame comes from and its number there.
struct Want {
    spec: Spec,
    k: i64,
    source: u64,
}

impl Want {
    fn key(&self, k: i64) -> (u64, i64) {
        (self.source, if self.spec.reverse.is_some() { FAR - 1 - k } else { k })
    }
}

impl Pool {
    fn want(&self, spec: &Spec, k: i64) -> Want {
        use std::hash::{Hash, Hasher};
        let mut s = Spec { reverse: None, ..spec.clone() };
        let (mut back, mut k) = (false, if spec.hold { 0 } else { spec.reverse.map_or(k, |len| len - 1 - k).max(spec.floor()) });
        if !spec.hold {
            let every = self.step.abs().max(1);
            s.speed *= every as f64;
            k = k.div_euclid(every);
            back = spec.reverse.is_some() != (self.step < 0);
        }
        let mut h = std::hash::DefaultHasher::new();
        format!("{s:?}").hash(&mut h);
        if back {
            (s.reverse, k) = (Some(FAR), FAR - 1 - k);
        }
        Want { spec: s, k, source: h.finish() }
    }

    fn open(&self, spec: &Spec, first: i64, from: i64) -> Stream {
        Stream::open(spec.clone(), first, from, if self.ahead == 0 { 8 } else { self.ahead })
    }

    /// Show proxies from here on, `always` also at normal speed.
    pub fn use_proxies(&mut self, p: &Proxies, always: bool) {
        self.proxies = Some(p.clone());
        self.only_proxies = always;
    }

    /// Does the proxy do instead of the real picture?
    pub(super) fn enough(&self, spec: &Spec) -> bool {
        // the computer may have been busy with something else, so try the real thing again after a while
        let slow = || self.late.get(&spec.path).and_then(|l| l.1).is_some_and(|t| t.elapsed() < Duration::from_secs(60));
        match self.step {
            0 => false,
            1 => self.only_proxies || slow(),
            _ => true,
        }
    }

    /// The picture for frame `k` or the best there is so far. The bool says whether anything better is still to come.
    /// `wait` blocks until it is the real one, never a proxy.
    pub fn get(&mut self, clip: u64, spec: &Spec, k: i64, wait: bool) -> (Option<Arc<Frame>>, bool) {
        let proxy = if wait { None } else { self.proxies.as_ref().and_then(|p| p.find(spec, k)) };
        let Some((proxy, i)) = proxy else {
            if wait && spec.still && spec.hold && self.keep == 0 {
                return self.still(clip, spec);
            }
            let (f, right) = self.exact(clip, spec, k, wait);
            // End of input without a single decoded frame is not a successful export.
            let ready = right && (!wait || f.is_some());
            return (f.map(|f| f.1), ready);
        };
        let w = self.want(spec, k);
        if self.enough(spec) {
            if let Some(f) = self.reader.get_or_insert_with(Reader::new).get(clip, &proxy, i) {
                self.streams.remove(&clip);
                return (Some(f.0), f.1);
            }
            let last = self.streams.get(&clip).and_then(|s| s.cur.clone());
            return (last.map(|f| f.1), false);
        }
        if self.step == 0 {
            let key = w.key(w.k);
            let here = self.recent.contains_key(&key) || self.streams.get(&clip).is_some_and(|s| s.serves(&w.spec, w.k));
            if self.rest.get(&clip).is_none_or(|r| r.0 != key) {
                // A single jump needs no waiting, only a mouse that keeps moving does. The other clips on
                // screen jump at the same moment.
                let still = self.moved.is_none_or(|(t, still)| t.elapsed() > REST * 4 || (still && t.elapsed().as_millis() < 5));
                self.moved = Some((Instant::now(), still));
                self.rest.insert(clip, (key, Instant::now(), still));
            }
            let (_, since, still) = self.rest[&clip];
            if !here
                && !still
                && since.elapsed() < REST
                && let Some(f) = self.reader.get_or_insert_with(Reader::new).get(clip, &proxy, i)
            {
                return (Some(f.0), false);
            }
            // the proxy is up already, so a decoder on its way to an older wish has nothing to show first
            if !here && self.streams.get(&clip).is_some_and(|s| s.busy() && s.opened < since) {
                self.streams.remove(&clip);
            }
        }
        let (f, right) = self.exact(clip, spec, k, false);
        let off = f.as_ref().map_or(i64::MAX, |f| f.0.saturating_sub(w.k));
        // a decoder gets a second to begin, after that every picture counts
        if self.step == 1
            && let Some(s) = self.streams.get(&clip).filter(|s| s.next > s.first || s.opened.elapsed().as_secs() > 0)
        {
            let behind = !right && s.cur.as_ref().is_none_or(|c| c.0 < w.k);
            let l = self.late.entry(spec.path.clone()).or_default();
            l.0 += (behind as u8 as f32 - l.0) * 0.03;
            if l.0 > 0.5 {
                *l = (0.0, Some(Instant::now()));
            }
        }
        // one or two frames behind while playing is better than jumping between sharp and soft
        if right || (self.step == 1 && off.abs() <= 2) {
            return (f.map(|f| f.1), right);
        }
        match self.reader.get_or_insert_with(Reader::new).get(clip, &proxy, i) {
            Some(p) => (Some(p.0), false),
            None => (f.map(|f| f.1), false),
        }
    }

    /// Reuse a decoded image with the same dimensions, pixel format and source metadata.
    fn still(&mut self, clip: u64, spec: &Spec) -> (Option<Arc<Frame>>, bool) {
        const LIMIT: usize = 16 << 20;
        if spec.frame_bytes() > LIMIT {
            let (frame, ready) = self.exact(clip, spec, 0, true);
            let ok = ready && frame.is_some();
            return (frame.map(|f| f.1), ok);
        }
        let Ok(meta) = spec.path.metadata() else { return (None, false) };
        let stamp = meta.modified().ok();
        if let Some(i) = self.stills.iter().position(|(s, _, _, _)| s == spec) {
            let cached = self.stills.remove(i).unwrap();
            if Some(cached.1) == stamp && cached.2 == meta.len() {
                let frame = cached.3.clone();
                self.stills.push_back(cached);
                return (Some(frame), true);
            }
        }
        // A still has no useful future frames. Don't keep an obsolete decoder or
        // take a stale frame from a stream after an image has changed on disk.
        self.streams.remove(&clip);
        let (f, ready) = self.exact(clip, spec, 0, true);
        self.streams.remove(&clip);
        let Some((_, frame)) = f else { return (None, false) };
        if ready && let Some(modified) = stamp {
            let mut used = self.stills.iter().map(|s| s.3.data.len()).sum::<usize>() + frame.data.len();
            while used > LIMIT || self.stills.len() >= 8 {
                let Some(old) = self.stills.pop_front() else { break };
                used -= old.3.data.len();
            }
            self.stills.push_back((spec.clone(), modified, meta.len(), frame.clone()));
        }
        (Some(frame), ready)
    }

    /// The picture from the source itself with its number, or the closest one while it is still being decoded.
    fn exact(&mut self, clip: u64, spec: &Spec, k: i64, wait: bool) -> (Option<(i64, Arc<Frame>)>, bool) {
        let w = self.want(spec, k);
        let recent = self.recent.get(&w.key(w.k)).cloned();
        self.change_over(clip, &w, w.k);
        let old = self.streams.get(&clip);
        if !old.is_some_and(|s| s.serves(&w.spec, w.k)) {
            if let Some(f) = recent {
                if self.step != 0 {
                    self.run_on(clip, &w, w.k + 1, Some(w.k).filter(|_| !wait));
                }
                if let Some(s) = self.streams.get_mut(&clip) {
                    s.used = Instant::now();
                    s.held = Some((w.k, f.clone()));
                }
                return (Some((w.k, f)), true);
            }
            // while scrubbing let the running seek show something before starting the next one
            if wait || !old.is_some_and(|s| s.busy()) {
                // Going back a little usually goes on. The frames before this one cost hardly more, as
                // decoding starts at the key frame anyway.
                let fps = w.spec.fps.f64();
                let near = w.k + 1..=w.k + fps as i64;
                let back = old.is_some_and(|s| s.spec == w.spec && s.cur.as_ref().is_some_and(|c| near.contains(&c.0)));
                let mut s = if self.step != 0 && !wait {
                    let lead = self.lead(&w);
                    let mut s = self.open(&w.spec, w.k + lead, w.k + lead);
                    s.lead = lead;
                    s
                } else if back && !wait && self.keep > 0 {
                    self.open(&w.spec, (w.k - fps as i64 / 2).max(0).min(w.k), w.k)
                } else {
                    self.open(&w.spec, w.k, w.k)
                };
                s.asked = true;
                if let Some(old) = self.streams.remove(&clip).filter(|s| !wait && s.spec.w == w.spec.w && s.spec.alpha == w.spec.alpha) {
                    s.held = old.held.or(old.cur);
                }
                self.streams.insert(clip, s);
            }
        }

        let mut seen = vec![];
        let mut s = self.streams.remove(&clip).unwrap();
        let (mut frame, mut right) = s.get(w.k, wait, |i, f| seen.push((i, f.clone())));
        if s.asked && s.next > s.first {
            s.asked = false;
            let d = &mut self.delay[w.spec.reverse.is_some() as usize];
            let took = s.opened.elapsed().as_secs_f64();
            *d = Some((d.unwrap_or(took) + took) / 2.0);
        }
        let half = (w.spec.fps.f64() / 2.0).ceil() as i64;
        // past the end of the source, look for its last frame
        while s.ended && s.next == s.first && s.first > 0 && w.spec.reverse.is_none() && s.first > w.k - 7 * half {
            let back = (s.first - half).max(0);
            s = self.open(&w.spec, back, back);
            s.tail = true;
            (frame, right) = s.get(w.k, wait, |_, _| {});
        }
        self.streams.insert(clip, s);
        if self.keep > 0 {
            for (i, f) in seen {
                self.bytes += f.data.len();
                match self.recent.insert(w.key(i), f) {
                    Some(old) => self.bytes -= old.data.len(),
                    None => self.order.push_back(w.key(i)),
                }
            }
            while self.bytes > self.keep
                && let Some(old) = self.order.pop_front()
            {
                self.bytes -= self.recent.remove(&old).map_or(0, |f| f.data.len());
            }
            if !right && recent.is_some() {
                return (recent.map(|f| (w.k, f)), true);
            }
            // while scrubbing, a picture from close by beats an old one from far away
            let off = frame.as_ref().map_or(i64::MAX, |f| (f.0 - w.k).saturating_abs());
            let near = (1..=half * 2).filter(|d| d + 4 < off).flat_map(|d| [w.k - d, w.k + d]);
            if !right && let Some((k, f)) = near.into_iter().find_map(|k| Some((k, self.recent.get(&w.key(k))?.clone()))) {
                self.streams.get_mut(&clip).unwrap().held = Some((k, f.clone()));
                return (Some((k, f)), false);
            }
        }
        (frame, right)
    }

    /// how many frames pass until a new decoder is ready
    fn lead(&self, w: &Want) -> i64 {
        (self.delay[w.spec.reverse.is_some() as usize].unwrap_or(0.3).min(1.0) * w.spec.fps.f64() * self.rate.unwrap_or(1.0)) as i64
    }

    /// Have a decoder ready for the first frame from `k` on that is not among the recent ones, and that will
    /// not be over before the decoder is there: `k` is `now` or later.
    fn run_on(&mut self, clip: u64, w: &Want, k: i64, now: Option<i64>) {
        let second = w.spec.fps.f64() as i64;
        let Some(k) = (k..=k + second).find(|k| !self.recent.contains_key(&w.key(*k))) else { return };
        self.change_over(clip, w, k);
        if !self.streams.get(&clip).is_some_and(|s| s.serves(&w.spec, k) || s.busy()) && !(w.spec.hold && k > 0) {
            let first = now.map_or(k, |now| k.max(now + self.lead(w)));
            let mut s = self.open(&w.spec, first, first);
            s.lead = first - k;
            self.streams.insert(clip, s);
        }
    }

    /// The same clip comes again from frame `k` on, but is still playing somewhere else. A second decoder waits there.
    pub fn prepare_again(&mut self, clip: u64, spec: &Spec, k: i64) {
        self.prepare(clip ^ AGAIN, spec, k);
    }

    /// the decoder that waits takes over when the first one is of no use for frame `k`
    fn change_over(&mut self, clip: u64, w: &Want, k: i64) {
        let good = |s: Option<&Stream>| s.is_some_and(|s| s.serves(&w.spec, k));
        if clip & AGAIN == 0 && !good(self.streams.get(&clip)) && good(self.streams.get(&(clip ^ AGAIN))) {
            let s = self.streams.remove(&(clip ^ AGAIN)).unwrap();
            self.streams.insert(clip, s);
        }
    }

    /// start a decoder before its clip is on screen
    pub fn prepare(&mut self, clip: u64, spec: &Spec, k: i64) {
        if self.enough(spec) && self.proxies.as_ref().is_some_and(|p| p.find(spec, k).is_some()) {
            return;
        }
        let w = self.want(spec, k);
        self.run_on(clip, &w, w.k, None);
        if let Some(s) = self.streams.get_mut(&clip) {
            s.used = Instant::now();
        }
    }

    pub fn close_unused(&mut self, after: Duration) {
        self.streams.retain(|_, s| s.used.elapsed() < after);
        self.rest.retain(|_, r| r.1.elapsed() < after);
        if let Some(r) = &self.reader {
            r.forget(after);
        }
    }
    pub fn keep_only(&mut self, clips: &HashSet<u64>) {
        self.streams.retain(|id, _| clips.contains(&(id & !(AGAIN | GUIDE))));
    }
}

#[test]
fn export_reuses_identical_stills_but_rejects_broken_replacements() {
    use crate::media::tests::{clear, dir, make, spec};
    let d = dir("still-reuse");
    let path = d.join("card.png");
    make(&["-f", "lavfi", "-i", "color=blue:s=320x180", "-frames:v", "1", "-update", "1"], &path);
    let s = spec(&probe(&path).unwrap(), crate::model::Fps::nearest(30.0));
    let mut pool = Pool::default();
    let (a, true) = pool.get(1, &s, 0, true) else { panic!("first decode failed") };
    let big = Spec { w: 320, h: 180, ..s.clone() };
    let (b, true) = pool.get(2, &big, 0, true) else { panic!("resized decode failed") };
    assert_eq!(b.unwrap().w, 320);
    let (c, true) = pool.get(3, &s, 45, true) else { panic!("repeat failed") };
    assert!(Arc::ptr_eq(&a.unwrap(), &c.unwrap()));
    assert!(pool.streams.is_empty());
    assert_eq!(pool.stills.len(), 2);
    std::fs::write(&path, b"broken").unwrap();
    let (f, ready) = pool.get(3, &s, 45, true);
    assert!(!ready && f.is_none());
    std::fs::remove_file(&path).unwrap();
    assert!(!pool.get(2, &big, 0, true).1);
    clear(&d);
}
