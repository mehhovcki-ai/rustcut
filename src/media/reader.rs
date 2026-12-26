use crate::lock::{Condvar, Mutex};
use crate::media::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// the last picture that was decoded for a clip
struct Shown {
    proxy: Arc<Proxy>,
    i: usize,
    frame: Arc<Frame>,
    used: Instant,
}

#[derive(Default)]
struct Desk {
    want: Vec<(u64, Arc<Proxy>, usize)>,
    have: HashMap<u64, Shown>,
    /// the clip it is decoding for right now
    busy: Option<u64>,
    over: bool,
}

/// Decodes pictures of proxies on a thread of its own. For every clip only the newest wish counts.
pub(super) struct Reader(Arc<(Mutex<Desk>, Condvar)>);

impl Reader {
    pub fn new() -> Reader {
        let desk = Arc::new((Mutex::new(Desk::default()), Condvar::new()));
        let me = desk.clone();
        std::thread::spawn(move || {
            let mut d = me.0.lock().unwrap();
            loop {
                d = me.1.wait_while(d, |d| d.want.is_empty() && !d.over).unwrap();
                if d.over {
                    return;
                }
                let (clip, proxy, i) = d.want.remove(0);
                d.busy = Some(clip);
                drop(d);
                let frame = proxy.picture(i);
                d = me.0.lock().unwrap();
                d.busy = None;
                if let Some(f) = frame {
                    d.have.insert(clip, Shown { proxy, i, frame: Arc::new(f), used: Instant::now() });
                }
                me.1.notify_all();
            }
        });
        Reader(desk)
    }

    /// Picture `i`, or the one before it when this takes longer than the window should wait.
    /// The bool says whether it is the right one.
    pub fn get(&self, clip: u64, proxy: &Arc<Proxy>, i: usize) -> Option<(Arc<Frame>, bool)> {
        let there = |d: &Desk| d.have.get(&clip).is_some_and(|s| s.i == i && Arc::ptr_eq(&s.proxy, proxy));
        let mut d = self.0.0.lock().unwrap();
        d.want.retain(|w| w.0 != clip);
        if !there(&d) {
            d.want.push((clip, proxy.clone(), i));
            self.0.1.notify_all();
            // Mostly it is there after one or two milliseconds. That is a whole refresh earlier than looking again.
            // With nothing at all to show a clip would flash black, so that is worth a longer wait.
            let old = d.have.get(&clip).is_some_and(|s| Arc::ptr_eq(&s.proxy, proxy));
            let most = Duration::from_millis(if old { 4 } else { 40 });
            let more = |d: &mut Desk| !there(d) && (d.want.iter().any(|w| w.0 == clip) || d.busy == Some(clip));
            d = self.0.1.wait_timeout_while(d, most, more).unwrap().0;
        }
        let right = there(&d);
        let s = d.have.get_mut(&clip).filter(|s| Arc::ptr_eq(&s.proxy, proxy))?;
        s.used = Instant::now();
        Some((s.frame.clone(), right))
    }

    pub fn forget(&self, after: Duration) {
        self.0.0.lock().unwrap().have.retain(|_, s| s.used.elapsed() < after);
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.0.0.lock().unwrap().over = true;
        self.0.1.notify_all();
    }
}
