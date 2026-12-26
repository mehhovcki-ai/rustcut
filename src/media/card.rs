//! Copy files from a camera card and verify their contents before adding them to a project.
#[cfg(test)]
mod tests;

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use std::path::{Path, PathBuf};

/// Use the same extensions as dropping a folder into Media.
pub fn media_file(p: &Path) -> bool {
    const KNOWN: &str = " mp4 m4v mov mkv webm avi gif ts mts m2ts flv wmv asf 3gp 3g2 mpg mpeg vob mxf ogv dv \
        mp3 m4a aac flac ogg oga opus wma aif aiff wav mka ac3 caf wv \
        jpg jpeg png apng webp bmp tif tiff tga avif heic heif hif ";
    p.extension().is_some_and(|e| KNOWN.split_ascii_whitespace().any(|ext| e.eq_ignore_ascii_case(ext)))
}

#[derive(Default)]
pub struct Report {
    pub verified: Vec<(PathBuf, u32)>,
    pub errors: Vec<String>,
    pub stopped: bool,
}

pub struct Progress<'a> {
    pub file: &'a Path,
    pub index: usize,
    pub count: usize,
    pub checking: bool,
    pub bytes: u64,
    pub size: u64,
}

/// Both folders already exist. Only the paths in the report are ready for import.
pub fn copy(from: &Path, to: &Path, stop: &AtomicBool, mut update: impl FnMut(Progress<'_>)) -> Result<Report, String> {
    let folder = |p: &Path| {
        let path = p.canonicalize().map_err(|e| format!("{}: {e}", p.display()))?;
        if path.is_dir() { Ok(path) } else { Err(format!("Choose a folder instead of {}", p.display())) }
    };
    let (from, to) = (folder(from)?, folder(to)?);
    if to.starts_with(&from) || from.starts_with(&to) {
        return Err("Choose separate folders. Neither folder may contain the other.".into());
    }
    let mut report = Report::default();
    let mut files = vec![];
    let mut folders = vec![PathBuf::new()];
    while let Some(dir) = folders.pop() {
        let entries = match fs::read_dir(from.join(&dir)) {
            Ok(entries) => entries,
            Err(e) => {
                report.errors.push(format!("{}: {e}", from.join(dir).display()));
                continue;
            }
        };
        for entry in entries {
            if stop.load(Ordering::Relaxed) {
                report.stopped = true;
                return Ok(report);
            }
            let entry = entry.map_err(|e| format!("{}: {e}", from.join(&dir).display()))?;
            let relative = dir.join(entry.file_name());
            let kind = entry.file_type().map_err(|e| format!("{}: {e}", relative.display()))?;
            // No links into the destination, other cards or back to this folder.
            if kind.is_dir() {
                folders.push(relative);
            } else if kind.is_file() && media_file(&relative) {
                files.push(relative);
            }
        }
    }
    if files.is_empty() && report.errors.is_empty() {
        return Err("No supported media found in this folder.".into());
    }
    files.sort();
    let mut buffer = vec![0; 1024 * 1024];
    for (i, file) in files.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            report.stopped = true;
            break;
        }
        let result = one(&from, &to, file, &mut buffer, |checking, bytes, size| {
            update(Progress { file, index: i + 1, count: files.len(), checking, bytes, size });
            if stop.load(Ordering::Relaxed) { Err(io::Error::other("Stopped")) } else { Ok(()) }
        });
        match result {
            Ok(crc) => report.verified.push((to.join(file), crc)),
            Err(_) if stop.load(Ordering::Relaxed) => {
                report.stopped = true;
                break;
            }
            Err(e) => report.errors.push(format!("{}: {e}", file.display())),
        }
    }
    Ok(report)
}

fn one(
    from: &Path,
    to: &Path,
    file: &Path,
    buffer: &mut [u8],
    mut update: impl FnMut(bool, u64, u64) -> io::Result<()>,
) -> io::Result<u32> {
    let source = from.join(file);
    let target = to.join(file);
    let before = source.symlink_metadata()?;
    if !before.is_file() || before.len() == 0 || target.to_str().is_none() {
        return Err(io::Error::other("Expected a non-empty media file with a name the project can save"));
    }
    // Never follow a link at the destination, even when only a parent folder exists.
    let mut dir = to.to_owned();
    for part in file.parent().unwrap() {
        dir.push(part);
        match fs::create_dir(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && dir.symlink_metadata()?.is_dir() => {}
            Err(e) => return Err(e),
        }
    }
    if target.symlink_metadata().is_ok() {
        return Err(io::Error::other("Already exists at the destination. Nothing replaced."));
    }
    let mut read = |mut input: File, mut output: Option<File>| {
        let mut hash = crc32fast::Hasher::new();
        let mut bytes = 0;
        loop {
            update(output.is_none(), bytes, before.len())?;
            let n = input.read(buffer)?;
            if n == 0 {
                break;
            }
            bytes += n as u64;
            if bytes > before.len() {
                return Err(io::Error::other("File grew during the copy"));
            }
            hash.update(&buffer[..n]);
            if let Some(out) = &mut output {
                out.write_all(&buffer[..n])?;
            }
        }
        if bytes != before.len() {
            return Err(io::Error::other("File was cut short during the copy"));
        }
        if let Some(out) = output {
            out.sync_all()?;
        }
        Ok(hash.finalize())
    };
    // A crash leaves a .part file, never a clip with its real name.
    let part = dir.join(format!(".rustcut-{}.part", std::process::id()));
    let output = File::create_new(&part)?;
    let result = (|| {
        let expected = read(File::open(&source)?, Some(output))?;
        let actual = read(File::open(&part)?, None)?;
        if actual != expected {
            return Err(io::Error::other(format!("CRC32 mismatch. Expected {expected:08x}, read {actual:08x}")));
        }
        let after = source.symlink_metadata()?;
        if !after.is_file() || before.len() != after.len() || before.modified().ok() != after.modified().ok() {
            return Err(io::Error::other("Original changed during the copy"));
        }
        publish(&part, &target)?;
        Ok(expected)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

// A second program might create the target while we copy. std::fs::rename would overwrite it.
#[cfg(target_os = "linux")]
fn publish(part: &Path, target: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(CWD, part, CWD, target, RenameFlags::NOREPLACE)?)
}

#[cfg(windows)]
fn publish(part: &Path, target: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn MoveFileW(from: *const u16, to: *const u16) -> i32;
    }
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (from, to) = (wide(part), wide(target));
    // Both paths come from the filesystem and stay NUL-terminated for the call.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn publish(part: &Path, target: &Path) -> io::Result<()> {
    fs::hard_link(part, target)?;
    fs::remove_file(part)
}
