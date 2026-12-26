use super::*;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Write a file so that a crash, a full disk or a power cut leaves the old one or the new one, never half of it.
pub fn replace_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    static N: AtomicUsize = AtomicUsize::new(0);
    // the file and not the link that leads to it
    let path = &path.canonicalize().unwrap_or(path.into());
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let tmp = dir.join(format!(".rustcut-{}-{}.tmp", std::process::id(), N.fetch_add(1, Relaxed)));
    let write = || {
        let mut f = std::fs::File::create(&tmp)?;
        #[cfg(unix)]
        if let Ok(old) = path.metadata() {
            f.set_permissions(old.permissions())?;
        }
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        rename(&tmp, path)?;
        // the new name is only safe from a power cut once the folder is written too
        #[cfg(unix)]
        let _ = std::fs::File::open(dir).and_then(|d| d.sync_all());
        Ok(())
    };
    let r = write();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// Virus scanners and programs like OneDrive hold a file for a moment, on Windows nobody can replace it then.
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut r = std::fs::rename(from, to);
    for _ in 0..20 {
        // no access, somebody has it open, somebody has locked it
        if !cfg!(windows) || !r.as_ref().is_err_and(|e| matches!(e.raw_os_error(), Some(5 | 32 | 33))) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        r = std::fs::rename(from, to);
    }
    r
}

/// why a file could not be written, without system codes
pub fn plain(e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    match e.kind() {
        PermissionDenied | ReadOnlyFilesystem => t!("this folder can not be written to").into(),
        StorageFull => t!("the disk is full").into(),
        NotFound | NotADirectory => t!("the folder does not exist").into(),
        _ => e.to_string(),
    }
}

/// Reads a project. JSON has no word for a number that is none, it says null then: such a one becomes 0.
fn numbers(text: &str) -> serde_json::Result<Project> {
    let mut e = match serde_json::from_str(text) {
        Ok(p) => return Ok(p),
        Err(e) => e,
    };
    let mut text = text.to_string();
    for _ in 0..1000 {
        // the error stands right behind the word
        let line: usize = text.split_inclusive('\n').take(e.line().saturating_sub(1)).map(str::len).sum();
        let at = (line + e.column()).saturating_sub(4);
        if text.get(at..at + 4) != Some("null") {
            break;
        }
        text.replace_range(at..at + 4, "0   ");
        match serde_json::from_str(&text) {
            Ok(p) => return Ok(p),
            Err(next) => e = next,
        }
    }
    Err(e)
}

const NEWER: &str = "this project was made with a newer rustcut";

impl Project {
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let p = self.packed();
        let mut text = serde_json::to_string(&p).map_err(|e| e.to_string())?;
        // Older versions can not read these. With the number they say "made with a newer rustcut" and not "no project".
        // A text with one of the words in it costs nothing.
        const NEW: [&str; 4] = ["\"Shape\"", "\"Declip\"", "\"Polygon\"", "\"Bubble\""];
        let hears =
            |c: &Clip| c.anim_loop.iter().any(|m| m.listen.is_some()) || c.drives.iter().any(|d| matches!(d.by, Source::Marks { .. }));
        let hears = self.all_tracks().flat_map(|t| &t.clips).any(hears);
        let says = |c: &Clip| !c.said.is_empty() || matches!(&c.kind, Kind::Text(s) if s.say.is_some());
        let says = self.all_tracks().flat_map(|t| &t.clips).any(says);
        let sounds = ["\"Isolate\"", "\"Aged\""].iter().any(|fx| text.contains(&format!("\"fx\":{{{fx}")));
        let needs = match () {
            _ if sounds => VERSION,
            _ if self.all_tracks().flat_map(|t| &t.clips).any(|c| c.hides_background()) => VERSION,
            _ if self.all_tracks().flat_map(|t| &t.clips).any(|c| c.stretches()) => STRETCHED,
            _ if says || self.media.iter().any(|m| !m.traces.is_empty()) => TRACED,
            _ if self.media.iter().any(|m| m.credit.as_ref().is_some_and(|c| c.licence != Licence::Zero)) => TRACED,
            _ if self.sound_end || hears => LISTENS,
            _ if self.all_tracks().any(|t| t.captions) || self.around() => TABLES,
            _ if self.spacious() => SPACE,
            _ if NEW.iter().any(|w| text.contains(w)) => LINES,
            _ => 1,
        };
        if p.version < needs {
            text = serde_json::to_string(&Project { version: needs, ..p }).map_err(|e| e.to_string())?;
        }
        replace_file(path, text.as_bytes()).map_err(|e| tf!("could not save {}: {}", path.display(), plain(&e)))
    }

    pub fn load(path: &Path) -> Result<Project, String> {
        // whoever opened it has gone to this computer already
        away::computer(path).iter().for_each(|c| away::allow(c));
        let text = std::fs::read_to_string(path).map_err(|e| tf!("could not open {}: {e}", path.display()))?;
        let newer = |v: &serde_json::Value| v["version"].as_u64().is_some_and(|v| v > VERSION as u64);
        let mut p: Project = numbers(&text).map_err(|e| {
            if serde_json::from_str(&text).is_ok_and(|v| newer(&v)) {
                return NEWER.into();
            }
            tf!("{} is not a rustcut project: {e}", path.display())
        })?;
        p.check().map_err(|e| if e == NEWER { e } else { format!("{} {e}", path.display()) })?;
        // more is only written for older versions, see `save`
        p.version = if p.open == 0 { 1 } else { LINES };
        if let Some(dir) = path.parent() {
            p.relink(dir);
        }
        Ok(p)
    }

    /// Projects come from strangers. Repair what can be repaired, refuse the rest.
    pub fn check(&mut self) -> Result<(), String> {
        let p = self;
        if p.version > VERSION {
            return Err(NEWER.into());
        }
        let ok = |x: f64, lo: f64, hi: f64| x.is_finite() && x >= lo && x <= hi;
        // what is said about a timeline is counted anew below
        let mut bad = p
            .media
            .iter()
            .filter(|m| !m.is_line())
            .any(|m| !ok(m.dur, 0.0, 1e7) || (m.video && (m.w == 0 || m.h == 0 || m.w > 32768 || m.h > 32768)));
        p.media.iter_mut().for_each(|m| m.parts.retain(|x| ok(x.from, 0.0, 1e7) && ok(x.to, x.from, 1e7)));
        p.media.iter_mut().for_each(|m| m.beats.tidy());
        p.media.iter_mut().filter(|m| !m.matrix.is_empty()).for_each(|m| m.matrix = matrix(&m.matrix).into());
        p.hold();
        p.tidy_traces();
        p.media.iter_mut().filter_map(|m| m.credit.as_mut()).for_each(|c| c.tidy());
        p.next_id = p.next_id.max(p.media.iter().map(|m| m.id).max().map_or(0, |top| top.saturating_add(1)));
        let mut ids: BTreeSet<Id> = p.media.iter().filter(|m| m.is_line()).map(|m| m.id).collect();
        // which of two timelines is the open one nobody can tell
        bad |= ids.len() < p.media.iter().filter(|m| m.is_line()).count();
        if bad {
            return Err(t!("is damaged").into());
        }
        // A number that is there twice: the second one gets its own, what asks for it goes on with the first.
        for m in p.media.iter_mut().filter(|m| !m.is_line()) {
            if !ids.insert(m.id) {
                (m.id, p.next_id) = (p.next_id, p.next_id.saturating_add(1));
                ids.insert(m.id);
            }
        }
        let files: BTreeSet<Id> = p.media.iter().filter(|m| !m.is_line()).map(|m| m.id).collect();
        p.check_open(&ids, &files)?;
        p.check_lines(|p| p.check_open(&ids, &files))?;
        p.in_all_lines(|p| {
            let mut seen = BTreeSet::new();
            for c in p.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| !seen.insert(c.id)) {
                (c.id, p.next_id) = (p.next_id, p.next_id + 1);
            }
        });
        p.unpack();
        // above are the bits the renderer needs
        if p.next_id < 1 << 46 { Ok(()) } else { Err(t!("is damaged").into()) }
    }

    /// the timeline that is open, `files` are those of the media `ids` that are not timelines
    fn check_open(&mut self, ids: &BTreeSet<Id>, files: &BTreeSet<Id>) -> Result<(), String> {
        let p = self;
        let ok = |x: f64, lo: f64, hi: f64| x.is_finite() && x >= lo && x <= hi;
        let mut bad = p.fps.den == 0 || !ok(p.fps.f64(), 1.0, 480.0) || !(16..=16384).contains(&p.w) || !(16..=16384).contains(&p.h);
        let mut top = 0;
        p.master.limit();
        if let Some((most, _)) = p.script.char_indices().nth(200_000) {
            p.script.truncate(most);
        }
        p.shutter = p.shutter.clamp(0.0, 360.0);
        top = p.buses.iter().map(|b| b.id).fold(top, Id::max);
        p.limit_buses();
        for t in &mut p.tracks {
            t.sort();
            if t.clips.iter().any(|c| !(0..FAR).contains(&c.start) || !(1..FAR).contains(&c.len)) {
                return Err(t!("is damaged").into());
            }
            bad |= t.clips.windows(2).any(|w| w[0].end() > w[1].start);
            t.height = t.height.clamp(24.0, 400.0);
            t.under &= t.kind == TrackKind::Video;
            t.captions &= t.kind == TrackKind::Video && !t.under;
            top = top.max(t.id);
            for c in &mut t.clips {
                top = c.traces().fold(top, Id::max);
                top = top
                    .max(c.id)
                    .max(c.kin)
                    .max(c.space.map_or(0, |s| s.focus))
                    .max(c.follow.map_or(0, |f| f.to))
                    .max(c.group.unwrap_or(0));
                if c.remapped() {
                    c.settle_source(); // earlier builds wrote these after a slip
                }
                bad |= !ok(c.src_in, 0.0, 1e7) || !ok(c.speed, 0.1, 100.0);
                c.ramp.iter_mut().for_each(|r| r.tidy());
                c.shutter = c.shutter.map(|s| s.clamp(0.0, 360.0));
                bad |=
                    c.params.get(&Param::Time).is_some_and(|a| a.keys.iter().map(|k| k.v).chain([a.v]).any(|v| !ok(v as f64, -1e7, 1e7)));
                bad |= matches!(c.kind, Kind::Media(m) if !ids.contains(&m)) || c.sound >= 64;
                if let Kind::Text(s) = &mut c.kind {
                    s.size = s.size.clamp(4.0, 2000.0);
                    s.outline = s.outline.clamp(0.0, 40.0);
                    s.wide = s.wide.filter(|w| w.is_finite()).map(|w| w.clamp(LINES_FROM, LINES_TO));
                    s.shadow = s.shadow.clamp(0.0, 100.0);
                }
                if let Kind::Visual(v) = &mut c.kind {
                    v.tidy();
                }
                if let Kind::Material(m) = &mut c.kind {
                    m.id = MATERIAL;
                    m.values.values_mut().for_each(|v| v.truncate(16));
                }
                if let Kind::Shape(s) = &mut c.kind {
                    s.tidy();
                }
                c.tidy_space();
                c.tidy_body();
                c.tidy_globe();
                c.tidy_motions();
                c.check_drives();
                c.timing = c.timing.fit(c.len);
                c.trans.iter_mut().for_each(|t| t.tidy());
                c.aim.iter_mut().for_each(|a| a.calm = if a.calm.is_finite() { a.calm.clamp(0.0, 1.0) } else { 0.5 });
                c.trans.iter_mut().for_each(|t| t.picture = t.picture.filter(|m| files.contains(m)));
                c.limit_sound();
                c.tidy_repairs();
                c.tidy_takes(files);
                bad |= !(-FAR..FAR).contains(&c.done);
                c.marks.retain(|m| (-FAR..FAR).contains(&m.t) && (0..FAR).contains(&m.len));
                c.marks.truncate(200_000);
                c.tidy_said();
                tidy_effects(&mut c.effects);
                tidy_masks(&mut c.masks);
                c.anims_mut().for_each(Anim::tidy);
            }
        }
        // they are counted up from 1, and the renderer uses the upper bits
        if bad || top.max(p.next_id) >= FAR as Id {
            return Err(t!("is damaged").into());
        }
        p.keep_a_main();
        p.tidy_follow();
        p.markers.retain(|m| (0..FAR).contains(&m.t) && (0..FAR).contains(&m.len));
        p.range = p.range.filter(|&(a, b)| 0 <= a && a < b && b < FAR);
        p.next_id = p.next_id.max(top.saturating_add(1));
        Ok(())
    }

    /// Point missing media at files with the same name in `dir`, or in the folders they were in before:
    /// /old/film/shots/a.mp4 is looked for as film/shots/a.mp4, shots/a.mp4 and a.mp4.
    pub fn relink(&mut self, dir: &Path) -> usize {
        let mut found = 0;
        let gone = away::gone(self.media.iter().filter(|m| !m.is_line()).map(|m| m.path.clone()).collect(), away::PATIENCE);
        for m in self.media.iter_mut().filter(|m| !m.is_line() && gone.contains(&m.path)) {
            // split by hand, a Windows path has to resolve on any system
            let full = m.path.to_string_lossy().into_owned();
            let parts: Vec<&str> = full.split(['/', '\\']).filter(|s| !s.is_empty() && *s != ".." && !s.contains(':')).collect();
            let tails = (parts.len().saturating_sub(4)..parts.len()).map(|i| dir.join(parts[i..].iter().collect::<PathBuf>()));
            if let Some(near) = tails.into_iter().find(|p| p.is_file()) {
                m.path = near;
                found += 1;
            }
        }
        found
    }
}
