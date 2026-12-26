//! Which files of the project are there. Everybody who has to know it asks here: timeline, library, menu, and what did not work
//! with a file and can be tried again.
use crate::model::Media;
use crate::ui::{Editor, Msg};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

const EVERY: Duration = Duration::from_secs(3);

/// when each file was changed, None for one that is not there
type Dates = HashMap<PathBuf, Option<SystemTime>>;

#[derive(Default)]
pub struct Watch {
    dates: Dates,
    looked: Option<Instant>,
    looking: bool,
    /// a project was opened just now, what it misses is shown at once
    pub(super) opened: bool,
    told: HashSet<PathBuf>,
}

impl Editor {
    pub fn is_gone(&self, m: &Media) -> bool {
        !m.is_line() && self.files.watch.dates.get(&m.path) == Some(&None)
    }
    pub fn has_missing(&self) -> bool {
        self.p.media.iter().any(|m| self.is_gone(m))
    }

    /// Once per frame. Looks at the files every few seconds and at new ones at once, in the background: a network drive can take long.
    pub(in crate::ui) fn watch_files(&mut self) {
        let unknown = self.p.media.iter().any(|m| !m.is_line() && !self.files.watch.dates.contains_key(&m.path));
        let sounds = if self.lacks.is_none() && !unknown { self.bank.news() } else { vec![] };
        for (path, e) in sounds {
            let Some(m) = self.p.media.iter().find(|m| m.path == path && !self.is_gone(m)) else { continue };
            if self.files.watch.told.insert(path) {
                self.complain(tf!("{} has no sound: {e}", m.shown()));
            }
        }
        let paths: Vec<PathBuf> = self.p.media.iter().filter(|m| !m.is_line()).map(|m| m.path.clone()).collect();
        if paths.is_empty() || self.files.watch.looking {
            return;
        }
        if !unknown && let Some(left) = self.files.watch.looked.and_then(|t| EVERY.checked_sub(t.elapsed())) {
            return self.ctx.request_repaint_after(left);
        }
        (self.files.watch.looking, self.files.watch.looked) = (true, Some(Instant::now()));
        self.spawn_here(move || {
            let date = |p: PathBuf| {
                let at = p.metadata().ok().map(|m| m.modified().unwrap_or(SystemTime::UNIX_EPOCH));
                (p, at)
            };
            let dates: Dates = paths.into_iter().map(date).collect();
            Msg::Do(Box::new(move |ed| ed.files_are(dates)))
        });
    }

    fn files_are(&mut self, now: Dates) {
        let w = &mut self.files.watch;
        let was = |p: &PathBuf| w.dates.get(p);
        let changed = now.iter().any(|(p, at)| was(p).is_some_and(|old| old != at));
        let back = now.iter().any(|(p, at)| at.is_some() && was(p) == Some(&None));
        (w.dates, w.looking) = (now, false);
        let opened = std::mem::take(&mut w.opened);
        if changed {
            self.try_again(back);
        }
        self.files.show_missing |= opened && self.has_missing();
    }
}
