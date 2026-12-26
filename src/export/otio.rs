//! OpenTimelineIO JSON for cuts. No decoder or renderer is involved.
use crate::model::{Project, Track, TrackKind, plain};
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

#[cfg(test)]
mod tests;

/// Returns the number of generated clips left out of the cut list.
pub fn write_otio(project: &Path, out: &Path) -> Result<usize, String> {
    if !out.extension().is_some_and(|s| s.eq_ignore_ascii_case("otio")) {
        return Err("choose a new file ending in .otio".into());
    }
    let mut p = Project::load(project)?;
    p.open_line(p.main_line());
    let timeline = timeline(&p, project)?;
    let error = |e| format!("could not write {}: {}", out.display(), plain(&e));
    let file = File::create_new(out).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            format!("{} already exists. Choose a new name", out.display())
        } else {
            error(e)
        }
    })?;
    let write = |file: File| -> std::io::Result<()> {
        let mut writer = BufWriter::new(file);
        serde_json::to_writer_pretty(&mut writer, &timeline)?;
        writer.flush()?;
        writer.get_ref().sync_all()
    };
    write(file).map_err(|e| {
        let _ = std::fs::remove_file(out);
        error(e)
    })?;
    Ok(p.tracks.iter().flat_map(|t| &t.clips).filter(|c| !c.off && c.kind.drawn()).count())
}

fn time(value: f64, rate: f64) -> Value {
    json!({"OTIO_SCHEMA": "RationalTime.1", "value": value, "rate": rate})
}

fn range(start: f64, len: f64, rate: f64) -> Value {
    json!({"OTIO_SCHEMA": "TimeRange.1", "start_time": time(start, rate), "duration": time(len, rate)})
}

fn timeline(p: &Project, project: &Path) -> Result<Value, String> {
    let dir = project.parent().unwrap_or(Path::new("."));
    let rate = p.fps.f64();
    // Effect tails do not travel with a cut list. An omitted layer still takes up its time.
    let end = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| !c.off).map(|c| c.end()).max().unwrap_or(0);
    let mut tracks = Vec::new();
    for kind in [TrackKind::Video, TrackKind::Audio] {
        for t in &p.tracks {
            if let Some(track) = track(p, t, kind, dir, end)? {
                tracks.push(track);
            }
        }
    }
    if tracks.is_empty() {
        return Err("no visible or audible media clips to export".into());
    }
    let markers: Vec<_> = p
        .markers
        .iter()
        .map(|m| {
            json!({
                "OTIO_SCHEMA": "Marker.2", "name": m.name, "comment": m.note,
                "marked_range": range(m.t as f64, m.len as f64, rate)
            })
        })
        .collect();
    let mut result = json!({
        "OTIO_SCHEMA": "Timeline.1",
        "name": project.file_stem().unwrap_or_default().to_string_lossy(),
        "global_start_time": time(0.0, rate),
        "tracks": {"OTIO_SCHEMA": "Stack.1", "name": "tracks", "markers": markers}
    });
    result["tracks"]["children"] = Value::Array(tracks);
    Ok(result)
}

/// In OTIO a video clip's sound needs its own synchronized audio track.
fn track(p: &Project, t: &Track, kind: TrackKind, dir: &Path, end: i64) -> Result<Option<Value>, String> {
    let audio = kind == TrackKind::Audio;
    let active = if audio { p.hears(t) } else { !t.hide && t.kind == TrackKind::Video };
    if !active {
        return Ok(None);
    }
    let rate = p.fps.f64();
    let gap = |len: i64| json!({"OTIO_SCHEMA": "Gap.1", "source_range": range(0.0, len as f64, rate)});
    let mut children = Vec::new();
    let mut at = 0;
    for c in t.clips.iter().filter(|c| !c.off) {
        let Some(m) = p.media_of(c) else { continue };
        if (audio && !p.sounds(c)) || (!audio && !m.video) {
            continue;
        }
        let name = p.called(c);
        if m.is_line() {
            return Err(format!("{} at frame {} contains a compound clip. Take it apart before OTIO export", t.name, c.start));
        }
        if !m.still && (c.speed != 1.0 || c.reverse || c.freeze || c.bent()) {
            return Err(format!(
                "{} at frame {}: {name} has a speed change, reverse or freeze. OTIO export needs normal speed",
                t.name, c.start
            ));
        }
        if audio && c.sound != 0 {
            return Err(format!("{} at frame {}: {name} uses another sound stream. OTIO export supports only the first", t.name, c.start));
        }
        if c.start > at {
            children.push(gap(c.start - at));
        }
        let url = file_url(&m.path, dir)?;
        let available = (!m.still && m.dur > 0.0).then(|| range(0.0, m.dur * rate, rate));
        // Source trims can lie between project frames. Durations and gaps are exact project frames.
        let start = if m.still { 0.0 } else { c.src_in * rate };
        children.push(json!({
            "OTIO_SCHEMA": "Clip.2", "name": name, "source_range": range(start, c.len as f64, rate),
            "active_media_reference_key": "DEFAULT_MEDIA",
            "media_references": {"DEFAULT_MEDIA": {
                "OTIO_SCHEMA": "ExternalReference.1", "target_url": url, "available_range": available
            }}
        }));
        at = c.end();
    }
    if children.is_empty() {
        return Ok(None);
    }
    if at < end {
        children.push(gap(end - at));
    }
    let name = if audio && t.kind == TrackKind::Video { format!("{} audio", t.name) } else { t.name.clone() };
    let mut track = json!({"OTIO_SCHEMA": "Track.1", "kind": kind, "name": name});
    track["children"] = Value::Array(children);
    Ok(Some(track))
}

/// Even offline media can come from the other operating system.
fn file_url(path: &Path, dir: &Path) -> Result<String, String> {
    let invalid = || format!("invalid media path: {}", path.display());
    let name = path.to_str().filter(|s| !s.is_empty() && !s.contains('\0')).ok_or_else(invalid)?;
    let drive = matches!(name.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic());
    let mut name = if drive || name.starts_with(r"\\") || name.starts_with('/') {
        name.to_owned()
    } else {
        let path = if path.exists() { path.to_owned() } else { dir.join(path) };
        std::path::absolute(path).map_err(|e| e.to_string())?.into_os_string().into_string().map_err(|_| invalid())?
    };
    if cfg!(windows) || drive || name.starts_with(r"\\") {
        name = name.replace('\\', "/");
    }
    if let Some(unc) = name.strip_prefix("//?/UNC/") {
        name = format!("//{unc}");
    }
    let name = name.strip_prefix("//?/").unwrap_or(&name);
    let mut url = match name {
        _ if name.starts_with("//") => "file:",
        _ if name.starts_with('/') => "file://",
        _ => "file:///",
    }
    .to_owned();
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/:".contains(&b) {
            url.push(b as char);
        } else {
            write!(url, "%{b:02X}").unwrap();
        }
    }
    Ok(url)
}
