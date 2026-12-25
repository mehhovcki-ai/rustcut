//! Effects that have to hear the sound first are taught here, in the background, as soon as they are there.
use crate::audio::{Whose, learn};
use crate::model::*;
use crate::ui::Editor;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, channel};

pub struct Learning {
    pub whose: Whose,
    pub fx: usize,
    /// somebody asked for it, so it can be undone
    asked: bool,
    stop: Arc<AtomicBool>,
    answer: Receiver<Result<Fx, String>>,
}

impl Drop for Learning {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// `range`: frames with nothing but noise
pub fn start(ed: &mut Editor, whose: Whose, fx: usize, range: Option<(i64, i64)>, asked: bool) {
    let (tx, answer) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let (p, bank, ctx, s) = (ed.p.clone(), ed.bank.clone(), ed.ctx.clone(), stop.clone());
    std::thread::spawn(move || {
        let _ = tx.send(learn(&p, &bank, whose, fx, range, &s));
        ctx.request_repaint();
    });
    ed.mixer.learning = Some(Learning { whose, fx, asked, stop, answer });
}

pub fn follow(ed: &mut Editor) {
    if let Some(l) = &ed.mixer.learning {
        let Ok(r) = l.answer.try_recv() else { return };
        let (whose, fx, asked) = (l.whose, l.fx, l.asked);
        ed.mixer.learning = None;
        match r {
            Ok(new) => {
                let take = |p: &mut Project| {
                    if let Some(e) = whose.effects_mut(p).and_then(|l| l.get_mut(fx)) {
                        e.fx.learn_from(&new);
                    }
                };
                if asked { take(ed.edit()) } else { ed.quietly(take) }
            }
            Err(e) => {
                ed.mixer.gave_up.push((whose, fx));
                if asked {
                    ed.complain(format!("Could not listen to it: {e}"));
                }
            }
        }
    }
    // look again only when something changed
    if ed.mixer.looked.as_ref().is_some_and(|p| Arc::ptr_eq(p, &ed.p)) || ed.ctx.input(|i| i.pointer.any_down()) {
        return;
    }
    let p = ed.p.clone();
    let strips = (0..p.tracks.len() + p.buses.len()).map(Whose::Strip);
    let clips = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| p.sounds(c) && !c.sound_effects.is_empty()).map(|c| Whose::Clip(c.id));
    let new = strips.chain(clips).find_map(|w| {
        let i = w.effects(&p)?.iter().position(|e| e.fx.unlearned())?;
        (!ed.mixer.gave_up.contains(&(w, i))).then_some((w, i))
    });
    match new {
        Some((w, i)) => start(ed, w, i, None, false),
        None => ed.mixer.looked = Some(p),
    }
}
