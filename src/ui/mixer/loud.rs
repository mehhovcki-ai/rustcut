//! Measures the loudness of the whole project in the background, for the panels that show it.
use crate::audio::{Course, measure};
use crate::model::*;
use crate::ui::Editor;
use eframe::egui::{RichText, Ui};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// Measures the loudness of the whole project again after every change, in the background.
/// ponytail: always all of it, some minutes for a project of hours. Keep the hops of unchanged parts if that annoys.
#[derive(Default)]
pub struct Loud {
    of: Option<Arc<Project>>,
    /// when a change was made that is not measured yet
    changed: Option<Instant>,
    job: Option<(Arc<AtomicBool>, Receiver<Result<Course, String>>)>,
    last: Option<Result<Course, String>>,
}

/// once per frame by every panel that shows it
pub fn follow(ed: &mut Editor) {
    let mut l = std::mem::take(&mut ed.loud);
    l.follow(ed);
    ed.loud = l;
}

impl Drop for Loud {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Loud {
    fn stop(&mut self) {
        if let Some((stop, _)) = self.job.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }

    fn follow(&mut self, ed: &Editor) {
        const WAIT: Duration = Duration::from_millis(800);
        if self.of.as_ref().is_none_or(|p| !Arc::ptr_eq(p, &ed.p)) {
            if self.of.as_ref().is_none_or(|p| **p != *ed.p) {
                self.stop();
                self.changed = Some(Instant::now());
                ed.ctx.request_repaint_after(WAIT);
            }
            self.of = Some(ed.p.clone());
        }
        if let Some((_, rx)) = &self.job
            && let Ok(r) = rx.try_recv()
        {
            (self.last, self.job) = (Some(r), None);
        }
        if self.changed.is_none_or(|c| c.elapsed() < WAIT) || ed.ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        self.changed = None;
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.job = Some((stop.clone(), rx));
        let (p, bank, ctx) = (ed.p.clone(), ed.bank.clone(), ed.ctx.clone());
        std::thread::spawn(move || {
            let p = p.ended().map_or(p, Arc::new);
            let range = (0, p.fps.sample(p.duration()));
            let r = bank.wait_all(&p, &stop).map(|_| measure(&p, &bank, range, 1.0, &stop).map(|g| g.course()));
            let _ = tx.send(r.and_then(|r| r.ok_or("stopped".into())));
            ctx.request_repaint();
        });
    }

    /// what was measured last, and whether that is out of date
    pub fn course(&self) -> (Option<&Result<Course, String>>, bool) {
        (self.last.as_ref(), self.job.is_some() || self.changed.is_some())
    }

    pub fn show(&self, ui: &mut Ui, target: Option<f32>) {
        let busy = self.job.is_some() || self.changed.is_some();
        let (mut a, mut b) = (String::from(t!("- LUFS")), String::from(t!("Peak -")));
        let mut hint = String::from(t!("Loudness of the whole project (ITU-R BS.1770) and its true peak"));
        match &self.last {
            Some(Ok(Course { total: l, .. })) if l.lufs.is_finite() => {
                (a, b) = (tf!("{:.1} LUFS", l.lufs), tf!("Peak {:.1} dB", l.peak));
                if let Some(t) = target {
                    hint = tf!("{hint}. The export gets {:+.1} dB to reach {t}", t - l.lufs);
                }
            }
            Some(Err(e)) => hint = e.clone(),
            _ => {}
        }
        let a = RichText::new(a);
        ui.label(if busy { a.weak() } else { a }).on_hover_text(&hint);
        ui.label(RichText::new(if busy { t!("measuring").into() } else { b }).small().weak()).on_hover_text(hint);
    }
}
