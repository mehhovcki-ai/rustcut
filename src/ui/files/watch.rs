//! Which files of the project are there. Everybody who has to know it asks here: timeline, library, menu, and what did not work
//! with a file and can be tried again.
use crate::model::{Media, away};
use crate::ui::{Editor, Msg};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const EVERY: Duration = Duration::from_secs(3);
/// a disk that sleeps may take that long to answer in the background
const WAIT: Duration = Duration::from_secs(10);

/// when each file was changed, None for one that is not there
type Dates = BTreeMap<PathBuf, Option<SystemTime>>;

#[derive(Default)]
pub struct Watch {
    dates: Dates,
    asked: Vec<PathBuf>,
    looked: Option<Instant>,
    looking: bool,
    told: HashSet<PathBuf>,
}

fn date(p: &Path) -> Option<SystemTime> {
    p.metadata().ok().map(|m| m.modified().unwrap_or(SystemTime::UNIX_EPOCH))
}

impl Editor {
    pub fn is_gone(&self, m: &Media) -> bool {
        !m.is_line() && self.files.watch.dates.get(&m.path) == Some(&None)
    }
    pub fn has_missing(&self) -> bool {
        self.p.media.iter().any(|m| self.is_gone(m))
    }

    /// Looks at the files now, which can hold up the window for `PATIENCE`.
    pub(super) fn look_at_files(&mut self) {
        let paths = self.p.media.iter().filter(|m| !m.is_line()).map(|m| m.path.clone()).collect();
        self.files_are(away::each(paths, away::PATIENCE, date));
    }

    /// Once per frame. Looks at the files every few seconds and at new ones at once, in the background.
    pub(in crate::ui) fn watch_files(&mut self) {
        let paths: Vec<PathBuf> = self.p.media.iter().filter(|m| !m.is_line()).map(|m| m.path.clone()).collect();
        let w = &self.files.watch;
        if paths.is_empty() || w.looking {
            return;
        }
        if self.lacks.is_none() && paths == w.asked {
            self.say_what_is_silent();
        }
        let w = &mut self.files.watch;
        if paths == w.asked
            && let Some(left) = w.looked.and_then(|t| EVERY.checked_sub(t.elapsed()))
        {
            return self.ctx.request_repaint_after(left);
        }
        (w.looking, w.looked, w.asked) = (true, Some(Instant::now()), paths.clone());
        self.spawn_here(move || {
            let dates = away::each(paths, WAIT, date);
            Msg::Do(Box::new(move |ed| ed.files_are(dates)))
        });
    }

    fn say_what_is_silent(&mut self) {
        for (path, e) in self.bank.news() {
            let Some(m) = self.p.media.iter().find(|m| m.path == path && !self.is_gone(m)) else { continue };
            if self.files.watch.told.insert(path) {
                self.complain(tf!("{} has no sound: {e}", m.shown()));
            }
        }
    }

    fn files_are(&mut self, now: Dates) {
        let w = &mut self.files.watch;
        w.looking = false;
        let (mut changed, mut back) = (false, false);
        for (p, at) in now {
            let was = w.dates.insert(p, at);
            changed |= was.is_some_and(|old| old != at);
            back |= was == Some(None) && at.is_some();
        }
        if changed {
            self.try_again(back);
        }
    }
}
