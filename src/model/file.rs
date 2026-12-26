use super::*;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Write a file so that a crash or a full disk leaves the old one or the new one, never half of it.
pub fn replace_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    // Never truncate an unrelated .tmp file, even when two windows save at once.
    let (tmp, mut f) = loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_file_name(format!(".rustcut-{}-{n}.tmp", std::process::id()));
        match std::fs::File::create_new(&tmp) {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let write = || {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    };
    let r = write();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// why a file could not be written, without system codes
pub fn plain(e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    match e.kind() {
        PermissionDenied | ReadOnlyFilesystem => "this folder can not be written to".into(),
        StorageFull => "the disk is full".into(),
        NotFound | NotADirectory => "the folder does not exist".into(),
        _ => e.to_string(),
    }
}

const NEWER: &str = "this project was made with a newer rustcut";

impl Project {
    pub fn save(&self, path: &Path) -> Result<(), String> {
        // Preserve the portable link on subsequent autosaves, even when both the old
        // collection and a copied folder exist. Live media paths stay absolute.
        let mut snapshot = std::borrow::Cow::Borrowed(self);
        if let Some(dir) = path.parent() {
            let folder = dir.join("Media");
            for (i, m) in self.media.iter().enumerate() {
                if m.path.parent() == Some(&folder)
                    && let Some(name) = m.path.file_name()
                {
                    snapshot.to_mut().media[i].path = Path::new("./Media").join(name);
                }
            }
        }
        let text = serde_json::to_string(snapshot.as_ref()).map_err(|e| e.to_string())?;
        replace_file(path, text.as_bytes()).map_err(|e| format!("could not save {}: {}", path.display(), plain(&e)))
    }

    pub fn load(path: &Path) -> Result<Project, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("could not open {}: {e}", path.display()))?;
        let newer = |v: &serde_json::Value| v["version"].as_u64().is_some_and(|v| v > VERSION as u64);
        let mut p: Project = serde_json::from_str(&text).map_err(|e| {
            if serde_json::from_str(&text).is_ok_and(|v| newer(&v)) {
                return NEWER.into();
            }
            format!("{} is not a rustcut project: {e}", path.display())
        })?;
        p.check().map_err(|e| if e == NEWER { e } else { format!("{} {e}", path.display()) })?;
        if let Some(dir) = path.parent() {
            // Collected projects refer to the Media folder beside the project, even when the
            // process working directory also contains a file with that name.
            for m in &mut p.media {
                let name = m.path.to_string_lossy().replace('\\', "/");
                if let Some(leaf) = name.strip_prefix("./Media/")
                    && !leaf.is_empty()
                    && !leaf.contains(['/', ':'])
                    && leaf != "."
                    && leaf != ".."
                {
                    m.path = dir.join("Media").join(leaf);
                }
            }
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
        let mut bad = p.media.iter().any(|m| !ok(m.dur, 0.0, 1e7) || (m.video && (m.w == 0 || m.h == 0 || m.w > 32768 || m.h > 32768)));
        p.media.iter_mut().for_each(|m| m.parts.retain(|x| ok(x.from, 0.0, 1e7) && ok(x.to, x.from, 1e7)));
        for m in &mut p.media {
            m.beats.tidy();
            m.catalogue.tidy();
        }
        let ids: BTreeSet<Id> = p.media.iter().map(|m| m.id).collect();
        let files: BTreeSet<Id> = p.media.iter().filter(|m| !m.is_line()).map(|m| m.id).collect();
        bad |= files.len() < ids.len() && ids.len() < p.media.len();
        if bad {
            return Err("is damaged".into());
        }
        p.next_id = p.next_id.max(ids.iter().max().map_or(0, |top| top.saturating_add(1)));
        p.check_open(&ids, &files)?;
        p.check_lines(|p| p.check_open(&ids, &files))?;
        // above are the bits the renderer needs
        if p.next_id < 1 << 46 { Ok(()) } else { Err("is damaged".into()) }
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
                return Err("is damaged".into());
            }
            bad |= t.clips.windows(2).any(|w| w[0].end() > w[1].start);
            t.height = t.height.clamp(24.0, 400.0);
            t.under &= t.kind == TrackKind::Video;
            top = top.max(t.id);
            for c in &mut t.clips {
                top = top.max(c.id).max(c.kin).max(c.follow.map_or(0, |f| f.to)).max(c.group.unwrap_or(0));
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
                    s.set(Param::LineSpacing, s.line_spacing);
                    s.outline = s.outline.clamp(0.0, 40.0);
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
                c.tidy_motions();
                c.check_drives();
                c.timing = c.timing.fit(c.len);
                c.trans.iter_mut().for_each(|t| t.tidy());
                c.trans.iter_mut().for_each(|t| t.picture = t.picture.filter(|m| files.contains(m)));
                c.limit_sound();
                c.tidy_repairs();
                c.tidy_takes(files);
                bad |= !(-FAR..FAR).contains(&c.done);
                c.marks.retain(|m| (-FAR..FAR).contains(&m.t) && (0..FAR).contains(&m.len));
                tidy_effects(&mut c.effects);
                tidy_masks(&mut c.masks);
                c.anims_mut().for_each(Anim::tidy);
            }
        }
        // A clip address must be unique within its timeline. The renderer reserves the high bits.
        let mut unique = BTreeSet::new();
        bad |= ids.len() != p.media.len();
        bad |= p.tracks.iter().flat_map(|t| &t.clips).any(|c| !unique.insert(c.id));
        if bad || top.max(p.next_id) >= FAR as Id {
            return Err("is damaged".into());
        }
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
        for m in self.media.iter_mut().filter(|m| !m.is_line() && !m.path.exists()) {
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

#[test]
fn saves_never_truncate_the_neighbours() {
    let dir = crate::media::tests::dir("save-neighbours");
    let path = dir.join("editor.rustcut");
    let other = dir.join("editor.rustcut.tmp");
    std::fs::write(&other, "keep me").unwrap();
    replace_file(&path, b"old").unwrap();
    replace_file(&path, b"new").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"new");
    assert_eq!(std::fs::read(&other).unwrap(), b"keep me");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    crate::media::tests::clear(&dir);
}

#[test]
fn broken_identifiers_are_reported_on_load() {
    let mut p = Project { next_id: u64::MAX, ..Default::default() };
    assert!(p.check().is_err());
    p.next_id = 4;
    p.tracks[0].clips.push(Clip::new(u64::MAX, Kind::Adjust, 0, 3));
    assert!(p.check().is_err());
    p.tracks[0].clips[0].id = 3;
    p.tracks[0].clips.push(Clip::new(3, Kind::Adjust, 6, 3));
    assert!(p.check().is_err());
}
