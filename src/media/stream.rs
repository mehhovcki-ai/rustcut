use crate::media::*;
use std::io::{BufReader, Read};
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Kills its ffmpeg when dropped, which also ends the thread reading from it.
struct Kill(Arc<Mutex<Option<Child>>>, Arc<AtomicBool>);

impl Drop for Kill {
    fn drop(&mut self) {
        self.1.store(true, Ordering::Relaxed);
        if let Some(mut c) = self.0.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// One clip being decoded, read ahead by a few frames.
pub struct Stream {
    pub spec: Spec,
    rx: Receiver<Arc<Frame>>,
    _kill: Kill,
    pub(super) cur: Option<(i64, Arc<Frame>)>,
    pub(super) next: i64,
    pub(super) first: i64,
    pub(super) ended: bool,
    pub(super) opened: Instant,
    pub used: Instant,
}

impl Stream {
    pub fn open(spec: Spec, first: i64, ahead: usize) -> Stream {
        let (tx, rx) = sync_channel(ahead);
        let child = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let (slot, stopped, s) = (child.clone(), stop.clone(), spec.clone());
        std::thread::spawn(move || {
            let bytes = s.frame_bytes();
            let pass = |first: i64, count: Option<usize>, out: &mut dyn FnMut(Arc<Frame>) -> bool| {
                let Ok(mut c) = s.command(first, count).spawn() else { return };
                let mut pipe = BufReader::with_capacity(1 << 20, c.stdout.take().unwrap());
                {
                    let mut slot = slot.lock().unwrap();
                    if stopped.load(Ordering::Relaxed) {
                        let _ = c.kill();
                    }
                    *slot = Some(c);
                }
                loop {
                    let mut data = Vec::with_capacity(bytes);
                    match pipe.by_ref().take(bytes as u64).read_to_end(&mut data) {
                        Ok(n) if n == bytes => {}
                        _ => break,
                    }
                    if !out(Arc::new(Frame { w: s.w, h: s.h, rgba: s.alpha, data })) {
                        break;
                    }
                }
                if let Some(mut c) = slot.lock().unwrap().take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            };
            match s.reverse {
                Some(len) if !s.hold => {
                    // decode a piece forward, hand it out backwards, step to the piece before it
                    let most = (256 << 20) / bytes.max(1);
                    let piece = (s.fps.f64().ceil() as usize).min(most).max(1) as i64;
                    let mut top = len - 1 - first;
                    let floor = -(s.src_in * s.fps.f64() / s.speed + 0.01).floor() as i64;
                    while top >= floor && !stopped.load(Ordering::Relaxed) {
                        let low = (top - piece + 1).max(floor);
                        let mut frames = vec![];
                        pass(low, Some((top - low + 1) as usize), &mut |f| {
                            frames.push(f);
                            true
                        });
                        let Some(last) = frames.last().cloned() else { return };
                        // the source can end a little early
                        frames.resize((top - low + 1) as usize, last);
                        if frames.into_iter().rev().any(|f| tx.send(f).is_err()) {
                            return;
                        }
                        top = low - 1;
                    }
                }
                _ => pass(first, s.hold.then_some(1), &mut |f| tx.send(f).is_ok()),
            }
        });
        let now = Instant::now();
        Stream { spec, rx, _kill: Kill(child, stop), cur: None, next: first, first, ended: false, opened: now, used: now }
    }

    /// The frame for `k`, or the closest one so far while it is still being decoded.
    /// The bool says whether it is the right one. `wait` blocks until it is.
    pub(super) fn get(&mut self, k: i64, wait: bool, mut seen: impl FnMut(i64, &Arc<Frame>)) -> (Option<Arc<Frame>>, bool) {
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
        let right = self.ended || self.cur.as_ref().is_some_and(|(i, _)| *i >= k);
        (self.cur.as_ref().map(|c| c.1.clone()), right)
    }
}
