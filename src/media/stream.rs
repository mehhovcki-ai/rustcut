use crate::lock::Mutex;
use crate::media::*;
use std::io::{BufReader, Read};
use std::process::Child;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, sync_channel};
use std::time::{Duration, Instant};

/// Kills its ffmpeg when dropped. The thread reading from it notices and cleans up, so dropping never waits.
struct Kill(Arc<Mutex<Option<Child>>>, Arc<AtomicBool>);

impl Drop for Kill {
    fn drop(&mut self) {
        self.1.store(true, Ordering::Relaxed);
        if let Some(c) = self.0.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
    }
}

/// One clip being decoded, read ahead by a few frames.
pub struct Stream {
    pub spec: Spec,
    rx: Receiver<Arc<Frame>>,
    _kill: Kill,
    pub(super) cur: Option<(i64, Arc<Frame>)>,
    /// an older picture, stays up until frame `from` is there
    pub(super) held: Option<(i64, Arc<Frame>)>,
    from: i64,
    /// While playing, a decoder starts this many frames further on, as time passes until it is ready.
    pub(super) lead: i64,
    pub(super) next: i64,
    pub(super) first: i64,
    pub(super) ended: bool,
    /// ffmpeg was not happy, so the end of its pictures is not the end of the file
    failed: Arc<AtomicBool>,
    /// the processor reads because nobody knew yet whether the graphics card can
    early: Arc<AtomicBool>,
    /// Looks for the last frame of the source, for a place somewhere behind its end.
    pub(super) tail: bool,
    pub(crate) opened: Instant,
    /// somebody waits for it, so it tells how long opening takes
    pub(super) asked: bool,
    pub used: Instant,
    /// the picture of the player that wanted it last, see `Pool::thin_out`
    pub(super) picture: u64,
}

impl Stream {
    /// Decode from frame `first` on, and show nothing new before `from`. `wait` rather begins late than without the
    /// graphics card.
    pub fn open(spec: Spec, first: i64, from: i64, ahead: usize, wait: bool) -> Stream {
        let (tx, rx) = sync_channel(ahead);
        let child = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let failed = Arc::new(AtomicBool::new(false));
        let early = Arc::new(AtomicBool::new(false));
        let (slot, stopped, nothing, s) = (child.clone(), stop.clone(), failed.clone(), spec.clone());
        let unsure = early.clone();
        std::thread::spawn(move || {
            let bytes = s.frame_bytes();
            // how many pictures came, and whether ffmpeg was happy at the end
            let run = |first: i64, count: Option<usize>, hwaccel: bool, out: &mut dyn FnMut(Arc<Frame>) -> bool| {
                let Ok(mut c) = s.command(first, count, hwaccel).spawn() else { return (0, false) };
                let mut pipe = BufReader::with_capacity(1 << 20, c.stdout.take().unwrap());
                {
                    let mut slot = slot.lock().unwrap();
                    if stopped.load(Ordering::Relaxed) {
                        let _ = c.kill();
                    }
                    *slot = Some(c);
                }
                let (mut got, mut wanted) = (0, true);
                while wanted {
                    let mut data = Vec::with_capacity(bytes);
                    match pipe.by_ref().take(bytes as u64).read_to_end(&mut data) {
                        Ok(n) if n == bytes => {}
                        _ => break,
                    }
                    got += 1;
                    wanted = out(Arc::new(Frame { w: s.w, h: s.h, rgba: s.alpha, data }));
                }
                let Some(mut c) = slot.lock().unwrap().take() else { return (got, true) };
                // it closed its output, so it is about to end
                let closed = Instant::now();
                while wanted && !stopped.load(Ordering::Relaxed) && closed.elapsed() < Duration::from_secs(10) {
                    match c.try_wait() {
                        Ok(Some(status)) => return (got, status.success()),
                        Ok(None) => std::thread::sleep(Duration::from_millis(2)),
                        Err(_) => break,
                    }
                }
                let _ = c.kill();
                let _ = c.wait();
                (got, !wanted || stopped.load(Ordering::Relaxed))
            };
            // behind the last picture ffmpeg is never happy
            let over = |k: i64| !s.hold && s.src_in + s.fps.secs(k) * s.speed > s.dur - 0.25;
            let pass = |first: i64, count: Option<usize>, out: &mut dyn FnMut(Arc<Frame>) -> bool| {
                let hwaccel = !s.alpha && !s.still && {
                    let card = hardware::usable(&s, wait);
                    unsure.store(card.is_none(), Ordering::Relaxed);
                    card == Some(true)
                };
                let (mut got, mut good) = run(first, count, hwaccel, out);
                // The graphics card gave up: the processor goes on from there. It gave up too: a busy computer may have no
                // room for one more program just now, and what is missing would be black in a finished video.
                for (n, pause) in [0, 100, 600].into_iter().enumerate().skip(!hwaccel as usize) {
                    if good || count.is_some_and(|n| got >= n) || stopped.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(pause));
                    let more;
                    (more, good) = run(first + got as i64, count.map(|n| n - got), false, out);
                    if n == 0 && (more > 0 || good) {
                        hardware::give_up(&s.vcodec, false);
                    }
                    got += more;
                    good |= got > 0 && over(first + got as i64);
                }
                if !good && !count.is_some_and(|n| got >= n) {
                    nothing.store(true, Ordering::Relaxed);
                }
            };
            match s.reverse {
                Some(len) if !s.hold => {
                    // Decode a piece forward, hand it out backwards, step to the piece before it. Another
                    // thread hands out, so the next piece is ready when this one is used up.
                    let (pieces, done) = sync_channel::<Vec<Arc<Frame>>>(0);
                    std::thread::spawn(move || done.into_iter().flat_map(|p| p.into_iter().rev()).all(|f| tx.send(f).is_ok()));
                    let second = s.fps.f64().ceil() as i64;
                    let most = second.min(((128 << 20) / bytes.max(1)) as i64).max(1);
                    let mut top = len - 1 - first;
                    // the first piece is shorter, somebody is waiting for it
                    let mut piece = (most / 2).max(1);
                    let mut owed = 0;
                    while top >= s.floor() && !stopped.load(Ordering::Relaxed) {
                        let low = (top - piece + 1).max(s.floor());
                        let want = (top - low + 1) as usize;
                        let mut frames = vec![];
                        pass(low, Some(want), &mut |f| {
                            frames.push(f);
                            true
                        });
                        top = low - 1;
                        piece = (piece * 2).min(most);
                        if !frames.is_empty() && frames.len() < want && nothing.load(Ordering::Relaxed) {
                            return;
                        }
                        let Some(last) = frames.last().cloned() else {
                            // past the end of the source, its last frame stands in for these
                            owed += want;
                            if owed as i64 > 4 * second {
                                return;
                            }
                            continue;
                        };
                        frames.resize(want + owed, last);
                        owed = 0;
                        if pieces.send(frames).is_err() {
                            return;
                        }
                    }
                }
                _ => pass(first, s.hold.then_some(1), &mut |f| tx.send(f).is_ok()),
            }
        });
        let now = Instant::now();
        let kill = Kill(child, stop);
        Stream {
            spec,
            rx,
            _kill: kill,
            cur: None,
            held: None,
            from,
            lead: 0,
            next: first,
            first,
            ended: false,
            failed,
            early,
            tail: false,
            opened: now,
            asked: false,
            used: now,
            picture: 0,
        }
    }

    /// Will this decoder get to frame `k` soon? Reading on is quicker than starting over for a short way.
    pub(super) fn serves(&self, spec: &Spec, k: i64) -> bool {
        let skip = (spec.fps.f64() * 0.8) as i64;
        let low = self.cur.as_ref().map(|c| c.0).filter(|i| *i > self.first).unwrap_or(self.first - self.lead);
        k >= low && (k <= self.next + skip || self.ended || self.tail) && self.spec == *spec
    }

    /// The graphics card could do this by now.
    pub(super) fn outdated(&self) -> bool {
        self.early.load(Ordering::Relaxed) && hardware::usable(&self.spec, false) == Some(true)
    }

    /// still looking for its first frame
    pub(super) fn busy(&self) -> bool {
        self.next == self.first && !self.ended && self.opened.elapsed() < Duration::from_secs(2)
    }

    /// The frame for `k`, or the closest one so far while it is still being decoded.
    /// The bool says whether it is the right one. `wait` blocks until it is.
    pub(super) fn get(&mut self, k: i64, wait: bool, mut seen: impl FnMut(i64, &Arc<Frame>)) -> (Option<(i64, Arc<Frame>)>, bool) {
        self.used = Instant::now();
        while !self.ended && self.cur.as_ref().is_none_or(|(i, _)| *i < k) {
            let got = if wait {
                self.rx.recv_timeout(Duration::from_secs(30)).map_err(|e| e == RecvTimeoutError::Disconnected)
            } else {
                self.rx.try_recv().map_err(|e| e == TryRecvError::Disconnected)
            };
            match got {
                Ok(f) => {
                    seen(self.next, &f);
                    self.cur = Some((self.next, f));
                    self.next += 1;
                }
                Err(true) => self.ended = true,
                Err(false) => break,
            }
        }
        self.from = self.from.min(k);
        let at = self.cur.as_ref().map(|c| c.0);
        if self.ended || at.is_some_and(|i| i >= self.from) {
            self.from = i64::MIN;
            self.held = None;
        }
        // the player shows nothing then, an export has to say so
        let broken = wait && self.failed.load(Ordering::Relaxed);
        let right = at == Some(k) || (self.ended && at.is_none_or(|i| i < k) && !broken);
        (self.held.clone().or(self.cur.clone()), right)
    }
}
