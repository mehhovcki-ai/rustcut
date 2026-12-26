//! A project snapshot with full originals. A collection can be moved without looking for media again.
use crate::model::*;
use std::collections::{BTreeSet, HashMap};
use std::fs::{File, create_dir, remove_dir, remove_file};
use std::path::{Path, PathBuf};

impl Project {
    /// The project is written last. Only files created by this request are removed on failure.
    pub fn collect(&self, parent: &Path, used_only: bool) -> Result<PathBuf, String> {
        let mut p = self.clone();
        if used_only {
            let mut used = BTreeSet::new();
            for c in p.all_tracks().flat_map(|t| &t.clips) {
                if let Kind::Media(id) = c.kind {
                    used.insert(id);
                }
                used.extend(c.takes.iter().map(|t| t.media));
                used.extend(c.trans.iter().filter_map(|tr| tr.picture));
            }
            p.media.retain(|m| m.is_line() || used.contains(&m.id));
        }
        let mut n = 1u32;
        let folder = loop {
            let path = parent.join(if n == 1 { "RustCut project".into() } else { format!("RustCut project {n}") });
            match create_dir(&path) {
                Ok(()) => break path,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
                Err(e) => return Err(plain(&e)),
            }
        };
        let media = folder.join("Media");
        let mut made = vec![];
        let mut copies = HashMap::new();
        let mut write = || {
            create_dir(&media).map_err(|e| plain(&e))?;
            for m in p.media.iter_mut().filter(|m| !m.is_line()) {
                if let Some(path) = copies.get(&m.path) {
                    m.path = PathBuf::clone(path);
                    continue;
                }
                let source = &m.path;
                let Some(name) = source.file_name().filter(|_| source.is_file()) else {
                    return Err(format!("Missing file. {}", source.display()));
                };
                // IDs keep different files with the same name apart, even across case-insensitive drives.
                let leaf = format!("{}-{}", m.id, name.to_string_lossy());
                let target = media.join(&leaf);
                let mut copy = || -> std::io::Result<()> {
                    let mut input = File::open(source)?;
                    let before = input.metadata()?;
                    let mut output = File::create_new(&target)?;
                    made.push(target.clone());
                    let count = std::io::copy(&mut input, &mut output)?;
                    output.sync_all()?;
                    let after = input.metadata()?;
                    if count != before.len() || count != after.len() || before.modified().ok() != after.modified().ok() {
                        return Err(std::io::Error::other("the original changed during copying"));
                    }
                    Ok(())
                };
                copy().map_err(|e| format!("Could not copy {}. {}", source.display(), plain(&e)))?;
                let relative = Path::new("./Media").join(leaf);
                copies.insert(source.clone(), relative.clone());
                m.path = relative;
            }
            let project = folder.join("Project.rustcut");
            p.save(&project)?;
            Ok(project)
        };
        let result = write();
        if result.is_err() {
            for path in made {
                let _ = remove_file(path);
            }
            let _ = remove_dir(media);
            let _ = remove_dir(folder);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::tests::{clear, dir};

    #[test]
    fn collecting_from_a_different_timeline_keeps_the_main_edit() {
        let d = dir("collect-closed-timeline");
        let path = d.join("sound.wav");
        std::fs::write(&path, b"synthetic file").unwrap();
        let mut p = Project::default();
        p.media.push(Media { id: 1, path, audio: true, dur: 1.0, ..Default::default() });
        p.tracks[1].clips.push(Clip::new(2, Kind::Media(1), 0, 12));
        p.next_id = 3;
        let other = p.new_line();
        let main = p.main_line();
        assert!(p.open_line(other));
        for all in [true, false] {
            let file = p.collect(&d, all).unwrap();
            let mut loaded = Project::load(&file).unwrap();
            assert_eq!(loaded.open, other);
            assert!(loaded.open_line(main));
            assert_eq!(loaded.clip(2).unwrap().media(), Some(1));
            let original = &loaded.media(1).unwrap().path;
            assert!(original.starts_with(file.parent().unwrap().join("Media")));
            assert_eq!(std::fs::read(original).unwrap(), b"synthetic file");
        }
        clear(&d);
    }

    #[test]
    fn a_collection_moves_and_keeps_alternate_takes_without_overwriting_names() {
        let d = dir("collect-project");
        let mut p = Project::default();
        for id in 1..=3 {
            let base = d.join(format!("source-{id}"));
            create_dir(&base).unwrap();
            let path = base.join("take ä.wav");
            std::fs::write(&path, [id as u8; 7]).unwrap();
            p.media.push(Media { id, path, name: "take ä.wav".into(), audio: true, dur: 1.0, ..Default::default() });
        }
        let mut c = Clip::new(4, Kind::Media(1), 0, 24);
        c.takes = vec![Recorded { media: 1, at: 0.0 }, Recorded { media: 2, at: 0.0 }];
        p.tracks[1].clips.push(c);
        p.next_id = 5;
        let originals = p.clone();
        let all = p.collect(&d, false).unwrap();
        let used = p.collect(&d, true).unwrap();
        assert_ne!(all, used);
        assert_eq!(Project::load(&all).unwrap().media.len(), 3);
        let moved = d.join("Moved");
        std::fs::rename(used.parent().unwrap(), &moved).unwrap();
        let path = moved.join("Project.rustcut");
        let loaded = Project::load(&path).unwrap();
        assert_eq!(loaded.media.len(), 2);
        loaded.save(&path).unwrap();
        let another = d.join("Another copy");
        create_dir(&another).unwrap();
        let local = another.join("Media");
        create_dir(&local).unwrap();
        for m in &loaded.media {
            std::fs::copy(&m.path, local.join(m.path.file_name().unwrap())).unwrap();
        }
        let next = another.join("Edited.rustcut");
        std::fs::copy(&path, &next).unwrap();
        assert!(Project::load(&next).unwrap().media.iter().all(|m| m.path.starts_with(&local)));
        for m in loaded.media {
            assert!(m.path.starts_with(&moved));
            assert_eq!(std::fs::read(m.path).unwrap(), [m.id as u8; 7]);
        }
        assert_eq!(p, originals);
        p.media[1].path = d.join("missing");
        let count = || std::fs::read_dir(&d).unwrap().count();
        let before = count();
        assert!(p.collect(&d, false).is_err());
        assert_eq!(count(), before);
        clear(&d);
    }
}
