use crate::media::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// All open decoders, by the clip they belong to, plus recent frames so scrubbing back is instant.
#[derive(Default)]
pub struct Pool {
    streams: HashMap<u64, Stream>,
    recent: HashMap<(u64, i64), Arc<Frame>>,
    order: VecDeque<(u64, i64)>,
    bytes: usize,
    /// bytes of recent frames to keep, 0 for exports
    pub keep: usize,
    pub ahead: usize,
}

impl Pool {
    pub fn get(&mut self, clip: u64, spec: &Spec, k: i64, wait: bool) -> (Option<Arc<Frame>>, bool) {
        let k = if spec.hold { 0 } else { k };
        let hash = {
            use std::hash::{Hash, Hasher};
            let mut h = std::hash::DefaultHasher::new();
            format!("{spec:?}").hash(&mut h);
            h.finish()
        };
        let recent = self.recent.get(&(hash, k)).cloned();
        let ahead = if self.ahead == 0 { 8 } else { self.ahead };

        // jumping a little forward is quicker by reading on than by starting over
        let skip = (spec.fps.f64() * 0.8) as i64;
        let old = self.streams.get(&clip);
        let usable =
            old.is_some_and(|s| s.spec == *spec && k >= s.cur.as_ref().map_or(s.first, |c| c.0) && (k <= s.next + skip || s.ended));
        if !usable {
            if let Some(f) = recent {
                return (Some(f), true);
            }
            // while scrubbing let the running seek show something before starting the next one
            let busy = old.is_some_and(|s| s.cur.is_none() && !s.ended && s.opened.elapsed() < Duration::from_secs(2));
            if wait || !busy {
                let last = self.streams.remove(&clip).filter(|s| s.spec.w == spec.w && s.spec.alpha == spec.alpha).and_then(|s| s.cur);
                let mut s = Stream::open(spec.clone(), k, ahead);
                if !wait {
                    s.cur = last.map(|(_, f)| (i64::MIN, f)); // keep the old picture up until the new one is there
                }
                self.streams.insert(clip, s);
            }
        }

        let mut seen = vec![];
        let s = self.streams.get_mut(&clip).unwrap();
        let (mut frame, mut right) = s.get(k, wait, |i, f| seen.push((i, f.clone())));
        if s.ended && s.next == s.first && !spec.hold && k > 0 {
            // past the end of the source, hold its last frame
            let back = s.first - (spec.fps.f64() / 2.0).ceil() as i64;
            if back > k - 4 * spec.fps.f64() as i64 && s.first > 0 {
                *s = Stream::open(spec.clone(), back.max(0), ahead);
                (frame, right) = s.get(k, wait, |_, _| {});
            }
        }
        if self.keep > 0 {
            for (i, f) in seen {
                self.bytes += f.data.len();
                if self.recent.insert((hash, i), f).is_none() {
                    self.order.push_back((hash, i));
                }
            }
            while self.bytes > self.keep
                && let Some(old) = self.order.pop_front()
            {
                self.bytes -= self.recent.remove(&old).map_or(0, |f| f.data.len());
            }
            if !right && recent.is_some() {
                return (recent, true);
            }
        }
        (frame, right)
    }

    /// start a decoder before its clip is on screen
    pub fn prepare(&mut self, clip: u64, spec: &Spec, k: i64) {
        let ahead = if self.ahead == 0 { 8 } else { self.ahead };
        if self.streams.get(&clip).is_none_or(|s| s.spec != *spec || (s.first != k && s.cur.is_some())) {
            self.streams.insert(clip, Stream::open(spec.clone(), k, ahead));
        }
        self.streams.get_mut(&clip).unwrap().used = Instant::now();
    }

    pub fn close_unused(&mut self, after: Duration) {
        self.streams.retain(|_, s| s.used.elapsed() < after);
    }
    pub fn keep_only(&mut self, clips: &HashSet<u64>) {
        self.streams.retain(|id, _| clips.contains(id));
    }
}
