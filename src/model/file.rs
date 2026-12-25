use super::*;
use std::collections::BTreeSet;
use std::path::Path;

impl Project {
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("rustcut.tmp");
        let write = || -> std::io::Result<()> {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
            std::fs::rename(&tmp, path)
        };
        write().map_err(|e| format!("could not save {}: {e}", path.display()))
    }

    pub fn load(path: &Path) -> Result<Project, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("could not open {}: {e}", path.display()))?;
        let mut p: Project = serde_json::from_str(&text).map_err(|e| format!("{} is not a rustcut project: {e}", path.display()))?;
        if p.version > 1 {
            return Err("this project was made with a newer rustcut".into());
        }
        let ok = |x: f64, lo: f64, hi: f64| x.is_finite() && x >= lo && x <= hi;
        let mut bad = p.fps.den == 0 || !ok(p.fps.f64(), 1.0, 480.0) || !(16..=16384).contains(&p.w) || !(16..=16384).contains(&p.h);
        bad |= p.media.iter().any(|m| !ok(m.dur, 0.0, 1e7) || (m.video && (m.w == 0 || m.h == 0 || m.w > 32768 || m.h > 32768)));
        p.media.iter_mut().for_each(|m| m.parts.retain(|x| ok(x.from, 0.0, 1e7) && ok(x.to, x.from, 1e7)));
        let ids: BTreeSet<Id> = p.media.iter().map(|m| m.id).collect();
        let mut top = ids.iter().max().copied().unwrap_or(0);
        p.master.limit();
        for t in &mut p.tracks {
            t.sort();
            bad |= t.clips.windows(2).any(|w| w[0].end() > w[1].start);
            t.height = t.height.clamp(24.0, 400.0);
            t.limit_sound();
            top = top.max(t.id);
            for c in &mut t.clips {
                top = top.max(c.id).max(c.group.unwrap_or(0));
                bad |= !(0..FAR).contains(&c.start) || !(1..FAR).contains(&c.len) || !ok(c.src_in, 0.0, 1e7) || !ok(c.speed, 0.1, 100.0);
                bad |= matches!(c.kind, Kind::Media(m) if !ids.contains(&m));
                if let Kind::Text(s) = &mut c.kind {
                    s.size = s.size.clamp(4.0, 2000.0);
                    s.outline = s.outline.clamp(0.0, 40.0);
                    s.shadow = s.shadow.clamp(0.0, 100.0);
                }
                c.motions().for_each(|m| m.tidy());
                for a in c.params.values_mut() {
                    a.keys.iter_mut().for_each(|k| k.ease.tidy());
                    a.keys.sort_by_key(|k| k.t);
                    a.keys.dedup_by_key(|k| k.t);
                }
            }
        }
        if bad {
            return Err(format!("{} is damaged", path.display()));
        }
        p.next_id = p.next_id.max(top + 1);
        if let Some(dir) = path.parent() {
            p.relink(dir);
        }
        Ok(p)
    }

    /// point missing media at files with the same name in `dir`
    pub fn relink(&mut self, dir: &Path) -> usize {
        let mut found = 0;
        for m in self.media.iter_mut().filter(|m| !m.path.exists()) {
            // split by hand, a Windows path has to resolve on any system
            let full = m.path.to_string_lossy().into_owned();
            let near = dir.join(full.rsplit(['/', '\\']).next().unwrap_or(""));
            if near.is_file() {
                m.path = near;
                found += 1;
            }
        }
        found
    }
}
