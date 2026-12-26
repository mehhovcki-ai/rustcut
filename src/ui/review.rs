//! Compare versions by stable clip ID. Source checks are read only, including on locked tracks.
use super::{Editor, Msg, transport, widgets};
use crate::model::*;
use eframe::egui;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Default)]
pub struct Report {
    pub open: bool,
    version: Option<(String, Arc<Project>)>,
    last: Option<Arc<Project>>,
    rows: Vec<Row>,
    compare: bool,
}

#[derive(Debug)]
struct Row {
    at: i64,
    clip: Option<Id>,
    what: &'static str,
    detail: String,
}

fn changes(old: &Project, now: &Project) -> Vec<Row> {
    let mut list = Vec::new();
    let mut summary = |what, detail| list.push(Row { at: 0, clip: None, what, detail });
    if (old.fps, old.w, old.h) != (now.fps, now.w, now.h) {
        summary("Canvas", format!("{}×{} at {:.3} → {}×{} at {:.3} fps", old.w, old.h, old.fps.f64(), now.w, now.h, now.fps.f64()));
    }
    if old.markers != now.markers || old.range != now.range {
        summary("Markers or range", format!("{} → {} timeline markers", old.markers.len(), now.markers.len()));
    }
    if old.master != now.master || old.buses != now.buses || old.speakers != now.speakers {
        summary("Audio", "Master, buses or speaker layout changed".into());
    }
    if old.media != now.media {
        summary("Media", format!("{} → {} items or changes to their properties", old.media.len(), now.media.len()));
    }
    for i in 0..old.tracks.len().max(now.tracks.len()) {
        let header = |t: &Track| {
            let mut t = t.clone();
            t.clips.clear();
            t
        };
        match (old.tracks.get(i), now.tracks.get(i)) {
            (Some(a), Some(b)) if header(a) != header(b) => summary("Track settings", format!("{} · {} → {}", i + 1, a.name, b.name)),
            (Some(a), None) => summary("Track removed", a.name.clone()),
            (None, Some(b)) => summary("Track added", b.name.clone()),
            _ => {}
        }
    }
    let mut was = BTreeMap::new();
    for (i, t) in old.tracks.iter().enumerate() {
        for c in &t.clips {
            was.insert(c.id, (i, c));
        }
    }
    for (i, t) in now.tracks.iter().enumerate() {
        for c in &t.clips {
            let name = format!("{} · {}", t.name, now.called(c));
            let (what, detail) = match was.remove(&c.id) {
                None => ("Added", name),
                Some((j, prev)) if j == i && prev == c => continue,
                Some((j, prev)) => {
                    let before =
                        format!("{} · {} · {:.3}s for {} frames", old.tracks[j].name, old.called(prev), old.fps.secs(prev.start), prev.len);
                    let details = format!("{before} → {name} · {:.3}s for {} frames", now.fps.secs(c.start), c.len);
                    let what = if j != i || c.start != prev.start {
                        "Moved or edited"
                    } else if c.len != prev.len || c.src_in != prev.src_in {
                        "Trimmed or edited"
                    } else {
                        "Edited"
                    };
                    (what, details)
                }
            };
            list.push(Row { at: c.start, clip: Some(c.id), what, detail });
        }
    }
    for (_, (i, c)) in was {
        let at = (old.fps.secs(c.start) * now.fps.f64()).round() as i64;
        list.push(Row { at, clip: None, what: "Removed", detail: format!("{} · {}", old.tracks[i].name, old.called(c)) });
    }
    list.sort_by_key(|r| r.at);
    list
}

fn through(a: &Clip, b: &Clip, fps: Fps) -> bool {
    if !matches!(a.kind, Kind::Media(_))
        || a.kind != b.kind
        || a.end() != b.start
        || a.off
        || b.off
        || a.bent()
        || b.bent()
        || a.freeze
        || b.freeze
        || a.fade_out != 0
        || b.fade_in != 0
        || b.trans.is_some()
        || !a.anim_out.is_empty()
        || !b.anim_in.is_empty()
        || !a.anim_loop.is_empty()
        || !a.effects.is_empty()
        || !a.sound_effects.is_empty()
        || !a.drives.is_empty()
        || !a.masks.is_empty()
        || !a.repairs.is_empty()
        || a.follow.is_some()
        || a.matte.is_some()
        || a.params.values().any(|a| !a.keys.is_empty())
        || (a.moment(a.len as f64, fps) - b.moment(0.0, fps)).abs() > 0.000001
    {
        return false;
    }
    // Normalize the identity and outer edges only. A change to e.g. gain, flip or pan is a real cut.
    let normalize = |c: &Clip| {
        let mut c = c.clone();
        c.id = 0;
        c.start = 0;
        c.len = 1;
        c.src_in = 0.0;
        c.done = 0;
        c.kin = 0;
        c.seed = 0;
        c.group = None;
        c.color = None;
        c.name.clear();
        c.marks.clear();
        c.timing = Default::default();
        c.fade_in = 0;
        c.fade_out = 0;
        c.trans = None;
        c.anim_in.clear();
        c.anim_out.clear();
        c
    };
    normalize(a) == normalize(b)
}

fn sources(p: &Project) -> Vec<Row> {
    let mut rows = vec![];
    let mut spans = BTreeMap::new();
    for t in &p.tracks {
        if t.kind != TrackKind::Video {
            continue;
        }
        for pair in t.clips.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if through(a, b, p.fps) {
                rows.push(Row { at: b.start, clip: Some(b.id), what: "Continuous cut", detail: format!("{} · {}", t.name, p.called(b)) });
            }
        }
        for c in &t.clips {
            let Some(m) = p.media_of(c).filter(|m| m.video && !m.still) else { continue };
            if c.off || c.freeze || c.remapped() {
                continue;
            }
            let a = c.moment(0.0, p.fps);
            let b = c.moment(c.len as f64, p.fps);
            spans.entry(&m.path).or_insert_with(Vec::new).push((a.min(b), a.max(b), c, t));
        }
    }
    // Report each repeated use once, even if a long shot occurs hundreds of times.
    for clips in spans.values_mut() {
        clips.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.start.cmp(&b.2.start)));
        let mut farthest: Option<(f64, &Clip)> = None;
        for &(from, to, c, t) in clips.iter() {
            if let Some((end, other)) = farthest
                && end - from > 0.000001
            {
                let frame = c.frame_at(if c.reverse { to.min(end) } else { from }, p.fps).unwrap_or_default().round() as i64;
                rows.push(Row {
                    at: c.start + frame.clamp(0, c.len - 1),
                    clip: Some(c.id),
                    what: "Reused footage",
                    detail: format!(
                        "{} · {} · {:.3}s also used by the clip at {:.3}s",
                        t.name,
                        p.called(c),
                        to.min(end) - from,
                        p.fps.secs(other.start)
                    ),
                });
            }
            if farthest.is_none_or(|(end, _)| end < to) {
                farthest = Some((to, c));
            }
        }
    }
    rows.sort_by_key(|r| r.at);
    rows
}

pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    if !ed.report.open {
        return;
    }
    let mut report = std::mem::take(&mut ed.report);
    let mut jump = None;
    widgets::window(
        ctx,
        "Timeline report",
        "timeline report",
        &mut report.open,
        (ctx.content_rect().width() - 60.0).clamp(230.0, 610.0),
        None,
        |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_value(&mut report.compare, false, "Repeated footage and cuts").changed()
                    || ui.selectable_value(&mut report.compare, true, "Compare versions").changed()
                {
                    report.last = None;
                }
            });
            if report.compare {
                ui.label("Use two versions of the same project. Clips are matched by ID. Click a change to visit it in the current edit.");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Keep current version").clicked() {
                        report.version = Some(("Session snapshot".into(), ed.p.clone()));
                        report.last = None;
                    }
                    if ui.button("Choose earlier project…").clicked() {
                        ed.spawn(|| {
                            let loaded = rfd::FileDialog::new()
                                .add_filter("RustCut project", &["rustcut"])
                                .pick_file()
                                .map(|path| Project::load(&path).map(|p| (path.display().to_string(), Arc::new(p))));
                            Msg::Do(Box::new(move |ed| match loaded {
                                Some(Ok(version)) => {
                                    ed.report.version = Some(version);
                                    ed.report.last = None;
                                }
                                Some(Err(e)) => ed.complain(e),
                                None => {}
                            }))
                        });
                    }
                    if report.version.is_some() && ui.button("Forget reference").clicked() {
                        report.version = None;
                        report.last = None;
                    }
                });
                ui.weak(report.version.as_ref().map_or("Comparing against the last save or initial state", |v| v.0.as_str()));
            } else {
                ui.weak(
                    "Checks active video clips for overlapping source time and continuous cuts. Skips freezes, stills and time keyframes.",
                );
            }
            if report.last.as_ref().is_none_or(|p| !Arc::ptr_eq(p, &ed.p)) {
                report.rows =
                    if report.compare { changes(report.version.as_ref().map_or(&ed.saved, |v| &v.1), &ed.p) } else { sources(&ed.p) };
                report.last = Some(ed.p.clone());
            }
            ui.separator();
            if report.rows.is_empty() {
                ui.label("No matches");
            }
            egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                for (i, row) in report.rows.iter().enumerate() {
                    let label = format!("{}   {} · {}", transport::display_time(ed, row.at), row.what, row.detail);
                    if ui.push_id(i, |ui| ui.selectable_label(false, label)).inner.clicked() {
                        jump = Some((row.at, row.clip));
                    }
                }
            });
        },
    );
    if let Some((at, id)) = jump {
        ed.play(0.0);
        ed.seek(at.min(ed.p.duration()));
        ed.sel = id.filter(|&c| ed.p.find(c).is_some_and(|(t, _)| !ed.p.tracks[t].lock)).into_iter().collect();
    }
    if !report.open {
        report.last = None;
        report.rows.clear();
    }
    ed.report = report;
}

#[cfg(test)]
mod tests {
    use super::*;
    fn project() -> Project {
        let mut p = Project { magnetic: false, next_id: 10, ..Default::default() };
        p.media.push(Media { id: 1, path: "original.mp4".into(), name: "Original".into(), video: true, dur: 15.0, ..Default::default() });
        p.tracks[0].clips.push(Clip::new(2, Kind::Media(1), 0, 100));
        p
    }
    #[test]
    fn cuts_are_distinguished_from_repeats_and_real_changes() {
        for reverse in [false, true] {
            let mut p = project();
            p.tracks[0].clips[0].reverse = reverse;
            let right = p.split(2, 40).unwrap();
            let list = sources(&p);
            assert_eq!(list.len(), 1, "{list:?}");
            assert_eq!((list[0].what, list[0].at, list[0].clip), ("Continuous cut", 40, Some(right)));
            p.clip_mut(right).unwrap().gain = 1.5;
            assert!(sources(&p).is_empty());
            p.tracks[0].clips.push(Clip::new(6, Kind::Media(1), 120, 27));
            let list = sources(&p);
            assert_eq!(list.len(), 1);
            assert_eq!((list[0].what, list[0].at), ("Reused footage", 120));
        }
    }
    #[test]
    fn compare_finds_trims_moves_and_removals_at_the_new_rate() {
        let mut p = project();
        let other = p.split(2, 40).unwrap();
        let saved = p.clone();
        assert!(changes(&saved, &p).is_empty());
        p.clip_mut(2).unwrap().len = 30;
        p.clip_mut(other).unwrap().start = 43;
        p.tracks[0].clips.push(Clip::new(6, Kind::Text(Default::default()), 130, 8));
        assert_eq!(changes(&saved, &p).iter().map(|r| r.what).collect::<Vec<_>>(), ["Trimmed or edited", "Moved or edited", "Added"]);
        p.tracks[0].clips.remove(1);
        p.fps = Fps::nearest(60.0);
        assert!(changes(&saved, &p).iter().any(|r| r.what == "Removed" && r.at == 80 && r.clip.is_none()));
    }
}
