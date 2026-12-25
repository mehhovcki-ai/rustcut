//! Moves of faders and knobs while the video plays, written down as lines.
use crate::model::*;
use crate::ui::Editor;
use std::sync::Arc;

/// a control that is being recorded
pub struct Live {
    pub strip: usize,
    pub lane: Lane,
    /// where it was at which frame
    pub points: Vec<(i64, f32)>,
    value: f32,
    mode: Record,
}

impl Editor {
    pub fn record_mode(&self, strip: usize) -> Record {
        self.mixer.modes.get(&strip).copied().unwrap_or_default()
    }

    /// what a control of a strip stands on at this moment
    pub fn strip_value(&self, strip: usize, lane: Lane) -> f32 {
        let live = self.mixer.live.iter().find(|l| l.strip == strip && l.lane == lane);
        live.map(|l| l.value).unwrap_or_else(|| self.p.strip(strip).map_or(0.0, |t| t.value(lane, self.head() as f64)))
    }

    /// Somebody moved a control. Recorded when the strip is set to that, otherwise it goes into the project.
    pub fn set_strip(&mut self, strip: usize, lane: Lane, v: f32) {
        let (head, mode) = (self.head(), self.record_mode(strip));
        if self.rate > 0.0 {
            if mode != Record::Off {
                match self.mixer.live.iter_mut().find(|l| l.strip == strip && l.lane == lane) {
                    Some(l) => l.value = v,
                    None => self.mixer.live.push(Live { strip, lane, points: vec![(head, v)], value: v, mode }),
                }
                return;
            }
            if self.p.strip(strip).and_then(|t| t.lane(lane)).is_some_and(|a| !a.keys.is_empty()) {
                return; // the line plays, it would only jump back
            }
        }
        if let Some(t) = self.edit().strip_mut(strip) {
            t.set_value(lane, head, v);
        }
    }

    /// Write down where the controls are now, and give the project as it is to be heard while they are held.
    pub fn recorded(&mut self) -> Arc<Project> {
        let head = self.head();
        if self.rate > 0.0 {
            self.begin_write(head);
        }
        if self.mixer.live.is_empty() {
            return self.p.clone();
        }
        // around the loop, or somebody jumped
        let far = self.p.fps.f64().ceil() as i64;
        if self.mixer.live.iter().any(|l| l.points.last().is_some_and(|p| head < p.0 || head > p.0 + far)) {
            self.stop_recording();
            return self.p.clone();
        }
        let down = self.ctx.input(|i| i.pointer.any_down());
        for l in &mut self.mixer.live {
            match l.points.last_mut() {
                Some(p) if p.0 == head => p.1 = l.value,
                _ => l.points.push((head, l.value)),
            }
        }
        if !down {
            self.finish(|l| l.mode == Record::Touch);
        }
        let mut p = (*self.p).clone();
        for l in &self.mixer.live {
            if let Some(t) = p.strip_mut(l.strip) {
                t.hold(l.lane, l.value);
            }
        }
        Arc::new(p)
    }

    /// "Write" takes everything from the start on, touched or not
    fn begin_write(&mut self, head: i64) {
        let all: Vec<usize> = self.mixer.modes.iter().filter(|(_, m)| **m == Record::Write).map(|(i, _)| *i).collect();
        for strip in all {
            let Some(t) = self.p.strip(strip) else { continue };
            for lane in t.lanes(&self.p) {
                let main = matches!(lane, Lane::Volume | Lane::Pan) || t.lane(lane).is_some_and(|a| !a.keys.is_empty());
                if main && !self.mixer.live.iter().any(|l| l.strip == strip && l.lane == lane) {
                    let value = t.value(lane, head as f64);
                    self.mixer.live.push(Live { strip, lane, points: vec![(head, value)], value, mode: Record::Write });
                }
            }
        }
    }

    pub fn stop_recording(&mut self) {
        self.finish(|_| true);
    }

    /// recorded moves become part of the project, all of them in one undo step
    fn finish(&mut self, which: impl Fn(&Live) -> bool) {
        if !self.mixer.live.iter().any(&which) {
            return;
        }
        let (done, rest) = std::mem::take(&mut self.mixer.live).into_iter().partition(which);
        self.mixer.live = rest;
        let done: Vec<Live> = done;
        for l in done {
            let Some(t) = self.p.strip(l.strip) else { continue };
            let still = l.points.iter().all(|p| p.1 == l.points[0].1);
            // written, but never moved: a plain value stays a plain value
            if still && t.lane(l.lane).is_none_or(|a| a.keys.is_empty()) && t.plain(l.lane) == l.value {
                continue;
            }
            if let Some(t) = self.edit().strip_mut(l.strip) {
                t.record(l.lane, &l.points, l.mode == Record::Touch);
                t.shown = Some(l.lane);
            }
        }
    }
}
