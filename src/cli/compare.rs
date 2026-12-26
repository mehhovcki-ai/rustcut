//! Compare saved timelines without opening media, starting the editor or changing either file.
use crate::model::{Clip, Id, Kind, Media, Project, Track};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn run(args: &[&str]) -> Result<(), String> {
    const USAGE: &str = "rustcut compare old.rustcut new.rustcut";
    if matches!(args, ["--help" | "-h"]) {
        println!("{USAGE}\nCompare two saves of the same timeline. No media files are needed.");
        println!("Clips match by ID. Tracks without IDs match by kind and name, then by order.");
        println!("An edited marker appears as a removal and an addition. Clip marker offsets are relative to the clip.");
        return Ok(());
    }
    let [old, new] = args else { return Err(format!("usage: {USAGE}")) };
    let read = |path| read_project(path).map_err(|e| format!("{path}: {e}"));
    print!("{}", compare(read(old)?, read(new)?)?);
    Ok(())
}

fn read_project(path: &str) -> Result<Project, String> {
    // Project::load would try to relink missing files, possibly even on a network share.
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut p: Project = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    // The editor needs the next free ID after the highest one in the project.
    let mut media = BTreeSet::new();
    if p.media.iter().any(|m| m.id == Id::MAX || !media.insert(m.id)) {
        return Err("invalid or duplicate media ID".into());
    }
    let mut tracks = BTreeSet::new();
    let mut clips = BTreeSet::new();
    for t in p.tracks.iter().chain(&p.buses) {
        if t.id == Id::MAX || (t.id != 0 && !tracks.insert(t.id)) {
            return Err(format!("invalid or duplicate track ID {}", t.id));
        }
        for c in &t.clips {
            if c.id == 0 || !clips.insert(c.id) {
                return Err(format!("missing or duplicate clip ID {}", c.id));
            }
            if [c.id, c.kin, c.group.unwrap_or(0), c.follow.map_or(0, |f| f.to)].contains(&Id::MAX) {
                return Err("clip ID out of range".into());
            }
            if c.start.checked_add(c.len).is_none() {
                return Err(format!("invalid end of clip #{}", c.id));
            }
        }
    }
    p.check()?;
    p.open_line(p.main_line());
    Ok(p)
}

#[derive(Default)]
struct Changes {
    added: Vec<String>,
    removed: Vec<String>,
    changed: Vec<String>,
}

impl Changes {
    fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.changed.is_empty()
    }

    fn section(&self, name: &str, report: &mut String) {
        report.push_str(&format!("{name}    {} added, {} removed", self.added.len(), self.removed.len()));
        if !self.changed.is_empty() {
            report.push_str(&format!(", {} changed", self.changed.len()));
        }
        report.push('\n');
        for (prefix, items) in [('-', &self.removed), ('+', &self.added), ('~', &self.changed)] {
            for item in items {
                report.push_str(&format!("  {prefix} {item}\n"));
            }
        }
    }
}

// Compare the saved fields of an already matched clip or track. Show small values directly,
// but don't print entire effects, keyframe lists, text styles or sound profiles.
fn fields<T: Serialize + PartialEq>(a: &T, b: &T, skip: &[&str]) -> Result<Vec<String>, String> {
    if a == b {
        return Ok(vec![]);
    }
    let object = |item: &T| serde_json::to_value(item).map_err(|e| e.to_string());
    let (a, b) = (object(a)?, object(b)?);
    let keys: BTreeSet<_> = [&a, &b].into_iter().filter_map(|v| v.as_object()).flat_map(|m| m.keys()).collect();
    let mut edits = vec![];
    for key in keys {
        let (from, to) = (&a[key], &b[key]);
        if from == to || skip.contains(&key.as_str()) {
            continue;
        }
        let label = match key.as_str() {
            "len" => "length".into(),
            "src_in" => "source in (s)".into(),
            "trans" => "transition".into(),
            "params" => "parameters or keyframes".into(),
            "kind" if from.is_object() || to.is_object() => "content".into(),
            _ => key.replace('_', " "),
        };
        if from.is_object() || from.is_array() || to.is_object() || to.is_array() {
            edits.push(format!("{label} changed"));
        } else {
            let value = |v: &serde_json::Value| if v.is_null() { "default".to_owned() } else { v.to_string() };
            edits.push(format!("{label} {} -> {}", value(from), value(to)));
        }
    }
    Ok(edits)
}

// A track gets its first ID when another track refers to it. Match known IDs before
// considering names, then pair remaining unnamed/renamed tracks in order within their kind.
fn match_tracks(a: &[Track], b: &[Track]) -> Vec<Option<usize>> {
    let by_id: BTreeMap<_, _> = b.iter().enumerate().filter(|(_, t)| t.id != 0).map(|(i, t)| (t.id, i)).collect();
    let mut pairs: Vec<_> = a.iter().map(|t| by_id.get(&t.id).copied()).collect();
    let mut free: BTreeSet<_> = (0..b.len()).collect();
    for j in pairs.iter().flatten() {
        free.remove(j);
    }
    for by_name in [true, false] {
        for (old, pair) in a.iter().zip(&mut pairs) {
            if pair.is_some() {
                continue;
            }
            if let Some(j) = free.iter().copied().find(|&j| {
                let new = &b[j];
                (old.id == 0 || new.id == 0) && old.kind == new.kind && (!by_name || old.name == new.name)
            }) {
                *pair = Some(j);
                free.remove(&j);
            }
        }
    }
    pairs
}

fn track(i: usize, t: &Track) -> String {
    format!("track {} {:?} {:?}", i + 1, t.kind, t.name)
}

fn tracks(a: &[Track], b: &[Track], pairs: &[Option<usize>]) -> Result<Changes, String> {
    let mut changes = Changes::default();
    let matched: BTreeSet<_> = pairs.iter().flatten().copied().collect();
    // Inserting one track doesn't reorder all those after it.
    let mut positions = matched.iter();
    for (i, old) in a.iter().enumerate() {
        let Some(j) = pairs[i] else {
            changes.removed.push(track(i, old));
            continue;
        };
        let mut edits = fields(old, &b[j], &["id", "height", "shown"])?;
        if positions.next() != Some(&j) {
            edits.push(format!("reordered to track {}", j + 1));
        }
        if !edits.is_empty() {
            changes.changed.push(format!("{}  {}", track(i, old), edits.join(", ")));
        }
    }
    for (j, new) in b.iter().enumerate() {
        if !matched.contains(&j) {
            changes.added.push(track(j, new));
        }
    }
    Ok(changes)
}

// Index the whole timeline so moving a clip to another track keeps its identity.
struct Index<'a> {
    project: &'a Project,
    media: BTreeMap<Id, &'a Media>,
    clips: BTreeMap<Id, (usize, &'a Clip)>,
}

impl<'a> Index<'a> {
    fn new(project: &'a Project) -> Self {
        let media = project.media.iter().map(|m| (m.id, m)).collect();
        let clips = project.tracks.iter().enumerate().flat_map(|(i, t)| t.clips.iter().map(move |c| (c.id, (i, c)))).collect();
        Self { project, media, clips }
    }

    fn describe(&self, i: usize, c: &Clip) -> String {
        let name: &str = match c.kind {
            Kind::Media(id) if c.name.is_empty() => &self.media[&id].name,
            _ => self.project.called(c),
        };
        format!("clip #{} {name:?} on {} at {}, length {}", c.id, track(i, &self.project.tracks[i]), c.start, c.len)
    }
}

fn clips(a: &Project, b: &Project, pairs: &[Option<usize>]) -> Result<Changes, String> {
    let mut changes = Changes::default();
    let (before, mut after) = (Index::new(a), Index::new(b));
    for (&id, &(i, old)) in &before.clips {
        let Some((j, new)) = after.clips.remove(&id) else {
            changes.removed.push(before.describe(i, old));
            continue;
        };
        let mut edits = if let (Kind::Media(left), Kind::Media(right)) = (&old.kind, &new.kind) {
            let mut edits = fields(old, new, &["marks", "kind"])?;
            let (x, y) = (before.media[left], after.media[right]);
            if left != right {
                edits.push(format!("source #{left} {:?} -> #{right} {:?}", x.name, y.name));
            } else if x.path != y.path {
                edits.push("source file changed".into());
            }
            edits
        } else {
            fields(old, new, &["marks"])?
        };
        if pairs[i] != Some(j) {
            edits.push(format!("moved to {}", track(j, &b.tracks[j])));
        }
        if !edits.is_empty() {
            changes.changed.push(format!("{}  {}", before.describe(i, old), edits.join(", ")));
        }
    }
    for &(j, new) in after.clips.values() {
        changes.added.push(after.describe(j, new));
    }
    Ok(changes)
}

// Markers have no IDs. Count identical occurrences per owner, independently of storage
// order. A changed marker shows both versions, without guessing which note became which.
fn markers(a: &Project, b: &Project) -> Changes {
    let mut counts = BTreeMap::new();
    for (p, sign) in [(a, -1i32), (b, 1)] {
        let line = p.markers.iter().map(|m| (None, m));
        let local = p.tracks.iter().flat_map(|t| &t.clips).flat_map(|c| c.marks.iter().map(move |m| (Some(c.id), m)));
        for (owner, m) in line.chain(local) {
            *counts.entry((owner, m.t, m.len, &m.name, &m.note, m.color)).or_insert(0) += sign;
        }
    }
    let mut changes = Changes::default();
    for ((owner, t, len, name, note, [r, g, b]), count) in counts {
        if count == 0 {
            continue;
        }
        let place = owner.map_or_else(|| format!("timeline frame {t}"), |id| format!("clip #{id} offset {t}"));
        let entry = format!("{place}, length {len} {name:?} {note:?} #{r:02x}{g:02x}{b:02x}");
        let list = if count > 0 { &mut changes.added } else { &mut changes.removed };
        list.extend(std::iter::repeat_n(entry, count.unsigned_abs() as usize));
    }
    changes
}

fn compare(mut a: Project, mut b: Project) -> Result<String, String> {
    let notes = markers(&a, &b);
    let pairs = match_tracks(&a.tracks, &b.tracks);
    let clips = clips(&a, &b, &pairs)?;
    // Only the tracks' own settings remain to be compared.
    for t in a.tracks.iter_mut().chain(&mut b.tracks) {
        t.clips.clear();
    }
    let tracks = tracks(&a.tracks, &b.tracks, &pairs)?;
    let mut report = String::new();
    if a.fps.num as u64 * b.fps.den as u64 != b.fps.num as u64 * a.fps.den as u64 {
        report.push_str(&format!("Frame rate {}/{} -> {}/{} fps\n", a.fps.num, a.fps.den, b.fps.num, b.fps.den));
    }
    if (a.w, a.h) != (b.w, b.h) {
        report.push_str(&format!("Canvas {}x{} -> {}x{}\n", a.w, a.h, b.w, b.h));
    }
    if a.range != b.range {
        let range = |p: &Project| p.range.map_or_else(|| "none".into(), |(lo, hi)| format!("{lo}..{hi}"));
        report.push_str(&format!("Range {} -> {}\n", range(&a), range(&b)));
    }
    if a.magnetic != b.magnetic {
        report.push_str(&format!("Magnet {} -> {}\n", a.magnetic, b.magnetic));
    }
    if a.linked != b.linked {
        report.push_str(&format!("Linked clips {} -> {}\n", a.linked, b.linked));
    }
    if a.shutter != b.shutter {
        report.push_str(&format!("Shutter angle {} -> {} degrees\n", a.shutter, b.shutter));
    }
    if a.master != b.master || a.speakers != b.speakers || a.buses != b.buses {
        report.push_str("Sound mix changed\n");
    }
    if report.is_empty() && tracks.is_empty() && clips.is_empty() && notes.is_empty() {
        return Ok("No timeline changes.\n".into());
    }
    report.push_str("Positions and lengths are in frames.\n");
    tracks.section("Tracks", &mut report);
    clips.section("Clips", &mut report);
    notes.section("Markers", &mut report);
    if !notes.removed.is_empty() && !notes.added.is_empty() {
        report.push_str("Edited markers appear as a removal and an addition.\n");
    }
    Ok(report)
}
