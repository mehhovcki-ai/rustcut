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
    heard: Arc<Project>,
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
    ed.mixer.learning = Some(Learning { whose, fx, heard: ed.p.clone(), asked, stop, answer });
}

/// Would effect `fx` hear the same in both projects? A group is asked about everything that could go into it.
fn same(a: &Project, b: &Project, whose: Whose, fx: usize) -> bool {
    let effect = |p: &Project| whose.effects(p).and_then(|l| l.get(fx).cloned());
    let clips = |i: usize| a.tracks.get(i).map(|t| &t.clips) == b.tracks.get(i).map(|t| &t.clips);
    effect(a) == effect(b)
        && match whose {
            Whose::Clip(id) => a.clip(id) == b.clip(id),
            Whose::Strip(i) if i < b.tracks.len() => clips(i),
            Whose::Strip(_) => a.tracks.len() == b.tracks.len() && (0..b.tracks.len()).all(clips),
        }
}

pub fn follow(ed: &mut Editor) {
    if let Some(l) = &ed.mixer.learning {
        let Ok(r) = l.answer.try_recv() else { return };
        let (whose, fx, asked, heard) = (l.whose, l.fx, l.asked, l.heard.clone());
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
                ed.mixer.gave_up.retain(|g| (g.0, g.1) != (whose, fx));
                ed.mixer.gave_up.push((whose, fx, heard));
                if asked {
                    ed.complain(tf!("Could not listen to it: {e}"));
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
        (!ed.mixer.gave_up.iter().any(|(v, j, old)| (*v, *j) == (w, i) && same(old, &p, w, i))).then_some((w, i))
    });
    match new {
        Some((w, i)) => start(ed, w, i, None, false),
        None => ed.mixer.looked = Some(p),
    }
}

#[test]
fn an_effect_listens_as_soon_as_there_is_something() {
    use crate::media::tests::{clear, dir, make};
    use crate::render::{Gpu, Renderer};
    let d = dir("listenlater");
    let f = d.join("hiss.wav");
    make(&["-f", "lavfi", "-i", "aevalsrc='0.05*random(0)':d=3:s=48000"], &f);
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.replace_project(Project::default(), None);
    ed.edit().tracks[1].effects = vec![Effect::new(Fx::by_name("Remove noise").unwrap())];
    let wait = |ed: &mut Editor, done: &dyn Fn(&Editor) -> bool| {
        let start = std::time::Instant::now();
        while !done(ed) {
            assert!(start.elapsed().as_secs() < 30);
            std::thread::sleep(std::time::Duration::from_millis(5));
            follow(ed);
        }
    };
    wait(&mut ed, &|ed| !ed.mixer.gave_up.is_empty());
    wait(&mut ed, &|ed| ed.mixer.looked.is_some());
    // a recording goes on that track
    crate::export::tests::put(ed.edit(), 1, &f, 0, 90, 0);
    wait(&mut ed, &|ed| !ed.p.tracks[1].effects[0].fx.unlearned());
    clear(&d);
}
